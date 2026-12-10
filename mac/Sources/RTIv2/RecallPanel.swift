import AppKit

/// The recall panel: type a question, Return, read the answer. A fact or a
/// lookup comes back from the engine in milliseconds; a passage answer shows
/// the best line at once and is replaced by one model sentence when it lands.
@MainActor
final class RecallPanel: NSObject, NSTextFieldDelegate {
    private let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 620, height: 150),
                                styleMask: [.titled, .closable, .fullSizeContentView],
                                backing: .buffered, defer: false)
    private let input = NSTextField()
    private let answer = NSTextField(wrappingLabelWithString: "")
    private let detail = NSTextField(wrappingLabelWithString: "")
    private var asked = 0

    override init() {
        super.init()
        panel.title = "Ask"
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false

        input.placeholderString = "Ask about a project: how many cities in this study?"
        input.font = .systemFont(ofSize: 20)
        input.isBordered = false
        input.focusRingType = .none
        input.drawsBackground = false
        input.delegate = self
        input.target = self
        input.action = #selector(submit)

        answer.font = .systemFont(ofSize: 16)
        answer.isSelectable = true
        detail.font = .systemFont(ofSize: 11)
        detail.textColor = .secondaryLabelColor
        detail.isSelectable = true

        let stack = NSStackView(views: [input, answer, detail])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 10
        stack.edgeInsets = NSEdgeInsets(top: 28, left: 20, bottom: 16, right: 20)
        stack.translatesAutoresizingMaskIntoConstraints = false
        let content = NSView()
        content.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            stack.topAnchor.constraint(equalTo: content.topAnchor),
            stack.bottomAnchor.constraint(lessThanOrEqualTo: content.bottomAnchor),
            input.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -40),
            answer.widthAnchor.constraint(equalTo: input.widthAnchor),
            detail.widthAnchor.constraint(equalTo: input.widthAnchor),
        ])
        panel.contentView = content
    }

    /// Esc closes the panel.
    func control(_: NSControl, textView _: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(NSResponder.cancelOperation(_:)) {
            panel.orderOut(nil)
            return true
        }
        return false
    }

    var isVisible: Bool {
        panel.isVisible
    }

    var answerText: String {
        answer.stringValue
    }

    var detailText: String {
        detail.stringValue
    }

    /// Opens the panel and asks, as typing the question and Return would.
    func ask(_ question: String) {
        if !panel.isVisible {
            toggle()
        }
        input.stringValue = question
        submit()
    }

    func toggle() {
        if panel.isVisible {
            panel.orderOut(nil)
            return
        }
        panel.center()
        panel.setFrameOrigin(NSPoint(x: panel.frame.origin.x, y: panel.frame.origin.y + 120))
        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(input)
        input.currentEditor()?.selectAll(nil)
    }

    @objc private func submit() {
        let question = input.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !question.isEmpty else { return }
        asked += 1
        let turn = asked
        let started = Date()
        answer.stringValue = "…"
        detail.stringValue = ""
        Engine.ask(question, llm: false) { [weak self] result in
            guard let self, turn == asked else { return }
            switch result {
            case let .failure(error):
                answer.stringValue = error.localizedDescription
            case let .success(a):
                show(a, started: started)
                if a.kind == "passage" {
                    refine(question, turn: turn, started: started)
                }
            }
        }
    }

    private func refine(_ question: String, turn: Int, started: Date) {
        Engine.ask(question, llm: true) { [weak self] result in
            guard let self, turn == asked, case let .success(a) = result else { return }
            show(a, started: started)
        }
    }

    private func show(_ a: Engine.Answer, started: Date) {
        answer.stringValue = a.answer
        let elapsed = Int(Date().timeIntervalSince(started) * 1000)
        var parts = ["\(a.kind) · \(elapsed) ms"]
        if let project = a.project {
            parts.append(project)
        }
        parts += a.sources.prefix(3)
        detail.stringValue = parts.joined(separator: "  ·  ")
    }
}
