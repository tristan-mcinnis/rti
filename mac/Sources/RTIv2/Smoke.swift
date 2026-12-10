import AppKit

/// CI smoke test, only when `RTI_SMOKE` names a report file: asks
/// `RTI_SMOKE_QUESTION` in the recall panel, opens the research window, and
/// writes what it saw as JSON. The app keeps running so CI can screenshot it.
@MainActor
enum Smoke {
    static func run(app: AppDelegate, report: String) {
        let question = ProcessInfo.processInfo.environment["RTI_SMOKE_QUESTION"] ?? "how many cities"
        let started = Date()
        app.recall.ask(question)
        wait(until: started.addingTimeInterval(15)) {
            let text = app.recall.answerText
            return !text.isEmpty && text != "…"
        } then: {
            let answered = Date().timeIntervalSince(started)
            app.research.toggle()
            DispatchQueue.main.asyncAfter(deadline: .now() + 4) {
                let result: [String: Any] = [
                    "hotkeys": Hotkey.statuses.map { ["id": Int($0.key), "status": Int($0.value)] },
                    "recall_visible": app.recall.isVisible,
                    "question": question,
                    "answer": app.recall.answerText,
                    "detail": app.recall.detailText,
                    "answer_seconds": answered,
                    "research_visible": app.research.isVisible,
                    "research_text": app.research.text,
                ]
                if let data = try? JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys]) {
                    FileManager.default.createFile(atPath: report, contents: data)
                }
            }
        }
    }

    private static func wait(until deadline: Date, _ done: @escaping @MainActor () -> Bool,
                             then next: @escaping @MainActor () -> Void)
    {
        if done() || Date() > deadline {
            next()
            return
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) {
            wait(until: deadline, done, then: next)
        }
    }
}
