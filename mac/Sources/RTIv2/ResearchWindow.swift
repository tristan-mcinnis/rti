import AppKit

/// Research view: elapsed time, where the group is in the guide, what has
/// been answered and how thinly, what to go back to, show-of-hands counts and
/// the most repeated words, refreshed from `rti live` every 15 seconds while
/// the window is open.
@MainActor
final class ResearchWindow: NSObject, NSWindowDelegate {
    private let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 560, height: 640),
                                  styleMask: [.titled, .closable, .resizable, .miniaturizable],
                                  backing: .buffered, defer: false)
    private let textView = NSTextView()
    private var timer: Timer?

    override init() {
        super.init()
        window.title = "Research"
        window.isReleasedWhenClosed = false
        window.delegate = self
        textView.isEditable = false
        textView.font = .monospacedSystemFont(ofSize: 13, weight: .regular)
        textView.textContainerInset = NSSize(width: 12, height: 12)
        textView.autoresizingMask = [.width]
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.documentView = textView
        window.contentView = scroll
        window.center()
    }

    var isVisible: Bool {
        window.isVisible
    }

    var text: String {
        textView.string
    }

    func toggle() {
        if window.isVisible {
            window.close()
            return
        }
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        refresh()
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 15, repeats: true) { [weak self] _ in
            DispatchQueue.main.async { self?.refresh() }
        }
    }

    func windowWillClose(_: Notification) {
        timer?.invalidate()
        timer = nil
    }

    private func refresh() {
        Engine.text(["live"]) { [weak self] text in
            self?.textView.string = text
        }
    }
}
