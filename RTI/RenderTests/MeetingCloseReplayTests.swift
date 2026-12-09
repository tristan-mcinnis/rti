import Foundation
import RTICore
import XCTest

/// Sends invented transcript snapshots through the actual foreground Ask and
/// Recap paths. Stop at the request boundary: CI stays offline and the same
/// prompts can be compared by a separate, opt-in evaluator.
@MainActor
final class MeetingCloseReplayTests: RenderProofTestCase {
    private struct Turn: Decodable {
        let minute: Int
        let speaker: String
        let text: String

        init(from decoder: Decoder) throws {
            var values = try decoder.unkeyedContainer()
            minute = try values.decode(Int.self)
            speaker = try values.decode(String.self)
            text = try values.decode(String.self)
        }

        var entry: LiveEntry {
            LiveEntry(speakerId: speaker, text: text, startMs: minute * 60000,
                      confidence: nil, translationStatus: "none", language: nil, sourceLanguage: nil)
        }
    }

    private struct Scenario: Decodable {
        let id: String
        let callType: String
        let question: String
        let turns: [Turn]
        let check: String
    }

    private struct Request: Encodable {
        let scenario: String
        let arm: String
        let messages: [LLMMessage]
    }

    private actor RequestRecorder {
        var calls: [[LLMMessage]] = []

        func add(_ messages: [LLMMessage]) {
            calls.append(messages)
        }
    }

    func testExportActualRequests() async throws {
        let environment = ProcessInfo.processInfo.environment
        let development = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("Tests/Fixtures/MeetingClose/development.json")
        let holdout = environment["RTI_CLOSE_REPLAY_FIXTURE"].map { URL(fileURLWithPath: $0) }
        let candidateAction = environment["RTI_CLOSE_REPLAY_ACTION"]
        let cases = try JSONDecoder().decode([Scenario].self, from: Data(contentsOf: holdout ?? development))
        if holdout == nil {
            XCTAssertEqual(cases.count, 12)
        }
        XCTAssertFalse(cases.isEmpty)
        XCTAssertEqual(Set(cases.map(\.id)).count, cases.count)
        let session = SessionCoordinator.shared
        MeetingContextStore.shared.resetAfterSession()
        defer {
            session.seedForRenderProof(entries: [], interim: nil, phase: .idle, startedAt: nil)
            session.usesSeededTranscript = false
        }
        var requests: [Request] = []
        for scenario in cases {
            let first = try XCTUnwrap(scenario.turns.first)
            let last = try XCTUnwrap(scenario.turns.last)
            XCTAssertGreaterThan(last.minute - first.minute, 15, scenario.id)
            XCTAssertFalse(scenario.check.isEmpty, scenario.id)
            session.seedForRenderProof(entries: scenario.turns.map(\.entry), interim: nil, phase: .recording,
                                       startedAt: Date().addingTimeInterval(Double(-last.minute * 60)))
            for arm in ["ask", "recap"] {
                let messages = try await request(for: scenario, arm: arm, candidateAction: candidateAction)
                let text = messages.compactMap(\.content).joined(separator: "\n")
                XCTAssertTrue(text.contains(last.text), "\(scenario.id) \(arm) lost even the last captured line")
                if arm == "recap" || candidateAction != nil {
                    XCTAssertTrue(text.contains(first.text), "\(scenario.id) Recap must be a whole-call reference")
                }
                XCTAssertFalse(text.contains(scenario.check), "Do not leak the judge's answer key")
                requests.append(Request(scenario: scenario.id, arm: arm, messages: messages))
            }
        }
        if let path = environment["RTI_CLOSE_REPLAY_OUTPUT"], !path.isEmpty {
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(requests).write(to: URL(fileURLWithPath: path), options: .atomic)
        }
    }

    private func request(for scenario: Scenario, arm: String, candidateAction: String?) async throws -> [LLMMessage] {
        let callType = try XCTUnwrap(CallType(rawValue: scenario.callType))
        XCTAssertTrue(callType == .client || callType == .internal)
        let recorder = RequestRecorder()
        let request = LLMRequest(toolStream: { messages, _, _, _, onContent, _ in
            // Recap may advertise tools. The replay compares transcript answers
            // only, so it deliberately exports text and never runs a tool.
            await recorder.add(messages)
            onContent("Offline replay stub")
            return LLMClient.StreamResult(toolCalls: [], finishReason: "stop", reasoningCharacters: 0)
        })
        let controller = LLMController(
            request: request, storeIsInjected: true,
            sessionIDProvider: { nil },
            routeResolver: { _, imageCount, _ in
                XCTAssertEqual(imageCount, 0)
                return .success(ChatRouteConfiguration(
                    provider: LLMProviders.deepseek.config, reasoning: .fast, imageRoute: .none, imageCount: 0,
                    selection: ChatModelSelection(providerId: LLMProviders.deepseek.id, reasoning: .fast)
                ))
            },
            callTypeStore: .inMemory(callType), turnLogger: { _ in }, ambientScreenProvider: { nil }
        )
        defer { controller.cancel() }
        if arm == "ask", candidateAction == nil {
            controller.sendAskAnything(scenario.question)
        } else {
            let action = try XCTUnwrap(arm == "ask" ? candidateAction : "recap")
            controller.perform(actionID: action)
        }
        let deadline = ContinuousClock.now.advanced(by: .seconds(5))
        while !controller.lastTurnCompleted, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertTrue(controller.lastTurnCompleted, "\(scenario.id) \(arm): \(controller.lastError ?? "no completed turn")")
        let calls = await recorder.calls
        XCTAssertEqual(calls.count, 1, "Each arm should submit exactly one request")
        return try XCTUnwrap(calls.first)
    }
}
