import RTICore
import XCTest

@MainActor
final class HexSpeechWindowerTests: XCTestCase {
    private let rate = 16_000

    private func silence(ms: Int) -> [Int16] { Array(repeating: 0, count: rate * ms / 1000) }
    private func speech(ms: Int) -> [Int16] {
        (0 ..< rate * ms / 1000).map { $0 % 2 == 0 ? 4_000 : -4_000 }
    }

    func test_closesWindowAfterPause_withPreRoll() {
        var windower = HexSpeechWindower()
        XCTAssertTrue(windower.append(silence(ms: 1_000)).isEmpty)
        XCTAssertTrue(windower.append(speech(ms: 800)).isEmpty)
        let closed = windower.append(silence(ms: 700))
        XCTAssertEqual(closed.count, 1)
        let window = closed[0]
        XCTAssertEqual(window.id, 0)
        XCTAssertEqual(window.startMs, 1_000 - 240)
        // Pre-roll + speech + the 600 ms of quiet that closed it.
        XCTAssertEqual(window.durationMs, 240 + 800 + 600)
    }

    func test_dropsClicksShorterThanMinimumSpeech() {
        var windower = HexSpeechWindower()
        _ = windower.append(speech(ms: 40))
        XCTAssertTrue(windower.append(silence(ms: 800)).isEmpty)
        XCTAssertNil(windower.flush())
    }

    func test_splitsLongSpeechAtMaxWindow() {
        var windower = HexSpeechWindower(maxWindowMs: 2_000)
        let closed = windower.append(speech(ms: 5_000))
        XCTAssertEqual(closed.count, 2)
        XCTAssertEqual(closed.map(\.id), [0, 1])
        XCTAssertEqual(closed[1].startMs, 2_000)
        XCTAssertEqual(windower.flush()?.id, 2)
    }

    func test_openWindowIsProvisionalAndSharesNextID() {
        var windower = HexSpeechWindower()
        _ = windower.append(speech(ms: 1_000))
        let open = windower.openWindow()
        XCTAssertEqual(open?.id, 0)
        XCTAssertEqual(windower.flush()?.id, 0)
        XCTAssertNil(windower.openWindow())
    }

    func test_tokensSpreadTimeAndKeepJoinedText() {
        let tokens = HexTranscriptTokens.timed("so the plan", startMs: 1_000, endMs: 1_900)
        XCTAssertEqual(tokens.map { $0.text }, ["so", " the", " plan"])
        XCTAssertEqual(tokens.first?.startMs, 1_000)
        XCTAssertEqual(tokens.last?.endMs, 1_900)
        XCTAssertEqual(tokens.map { $0.text }.joined(), "so the plan")
        XCTAssertEqual(HexTranscriptTokens.timed("今天的计划", startMs: 0, endMs: 500).count, 1)
    }

    func test_finalWordsEndWithBoundary_andFeedTheAggregator() {
        let window = HexSpeechWindow(id: 0, startSample: 16_000, samples: Array(repeating: 0, count: 16_000), sampleRate: rate)
        let words = HexTranscriptTokens.words("hello there", window: window, isFinal: true)
        XCTAssertEqual(words.last?.text, "<end>")
        XCTAssertTrue(words.allSatisfy(\.isFinal))

        let aggregator = TranscriptAggregator(channel: "system")
        let interim = HexTranscriptTokens.words("hello", window: window, isFinal: false)
        XCTAssertFalse(aggregator.process(interim))
        XCTAssertEqual(aggregator.interimSegments.first?.text, "hello")
        XCTAssertTrue(aggregator.process(words))
        XCTAssertEqual(aggregator.entries.first?.text, "hello there")
        XCTAssertEqual(aggregator.entries.first?.startMs, 1_000)
        XCTAssertTrue(aggregator.interimSegments.isEmpty)
    }

    func test_wavHeaderAndRoundTrip() {
        let samples: [Int16] = [0, 1, -1, 32_767, -32_768]
        let wav = HexWAV.encode(samples, sampleRate: rate)
        XCTAssertEqual(wav.count, 44 + samples.count * 2)
        XCTAssertEqual(String(decoding: wav.prefix(4), as: UTF8.self), "RIFF")
        XCTAssertEqual(HexWAV.samples(from: wav.dropFirst(44)), samples)
    }
}
