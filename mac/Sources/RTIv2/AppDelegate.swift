import AppKit
import Carbon

/// A menubar app with no window of its own. Hex records the meeting; this app
/// imports finished meetings every ten minutes, answers questions from a
/// hotkey panel, and shows research progress during a group.
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem?
    let recall = RecallPanel()
    let research = ResearchWindow()
    private var hotkeys: [Hotkey] = []
    private var syncTimer: Timer?
    private let syncState = NSMenuItem(title: "Not synced yet", action: nil, keyEquivalent: "")

    func applicationDidFinishLaunching(_: Notification) {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.image = NSImage(systemSymbolName: "waveform", accessibilityDescription: "RTI")
        let menu = NSMenu()
        menu.addItem(withTitle: "Ask…  ⌃⌥Space", action: #selector(toggleRecall), keyEquivalent: "").target = self
        menu.addItem(withTitle: "Research view  ⌃⌥R", action: #selector(toggleResearch), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: "Sync meetings now", action: #selector(syncNow), keyEquivalent: "").target = self
        menu.addItem(syncState)
        menu.addItem(withTitle: "Open RTI folder", action: #selector(openRoot), keyEquivalent: "").target = self
        menu.addItem(withTitle: "Open log", action: #selector(openLog), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: "Quit", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        item.menu = menu
        statusItem = item

        let mods = controlKey | optionKey
        hotkeys.append(Hotkey(keyCode: kVK_Space, modifiers: mods, id: 1) { [weak self] in self?.toggleRecall() })
        hotkeys.append(Hotkey(keyCode: kVK_ANSI_R, modifiers: mods, id: 2) { [weak self] in self?.toggleResearch() })

        let keys = Hotkey.statuses.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }.joined(separator: " ")
        Engine.log("app start: root \(Engine.root), engine \(Engine.binary() ?? "missing"), hotkeys \(keys) (0 is ok)")
        syncNow()
        syncTimer = Timer.scheduledTimer(withTimeInterval: 600, repeats: true) { [weak self] _ in
            DispatchQueue.main.async { self?.syncNow() }
        }
        if let report = ProcessInfo.processInfo.environment["RTI_SMOKE"] {
            Smoke.run(app: self, report: report)
        }
    }

    @objc private func toggleRecall() {
        recall.toggle()
    }

    @objc private func toggleResearch() {
        research.toggle()
    }

    @objc private func syncNow() {
        syncState.title = "Syncing…"
        Engine.text(["sync"]) { [weak self] text in
            let first = text.split(separator: "\n").first.map(String.init) ?? text
            let time = DateFormatter.localizedString(from: Date(), dateStyle: .none, timeStyle: .short)
            self?.syncState.title = "\(time): \(first)"
            Engine.log("app sync: \(first)")
        }
    }

    @objc private func openRoot() {
        try? FileManager.default.createDirectory(atPath: Engine.root, withIntermediateDirectories: true)
        NSWorkspace.shared.open(URL(fileURLWithPath: Engine.root))
    }

    @objc private func openLog() {
        Engine.log("app log opened")
        NSWorkspace.shared.open(URL(fileURLWithPath: Engine.logFile))
    }
}
