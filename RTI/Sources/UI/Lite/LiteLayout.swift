import HouseDesign
import SwiftUI

/// Which pane is active in RTI Lite's right side panel.
enum LiteSideTab: String, CaseIterable, Identifiable {
    case chat = "Chat"
    case help = "Live help"

    var id: String { rawValue }
}

/// RTI Lite's few fixed measures, in house tokens.
enum LiteLayout {
    /// The side-by-side panel holding Chat and Live help beside the transcript.
    /// Steady width across both tabs so switching never jumps the transcript.
    static let sidePanelWidth = LiveRailLayout.width + House.Spacing.xxxxl
    /// Room the composer may use for its palette and add-context panes:
    /// half the chat window's height.
    static let askBarRoom = House.Layout.chatHeight / 2
    /// Whether the Lite side panel shows beside the transcript (⌃⌘0).
    static let railVisibleKey = "rti.lite.railVisible"
}

private struct RTILiteKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// True inside the Lite workspace: views drop what Lite leaves out.
    var rtiLite: Bool {
        get { self[RTILiteKey.self] }
        set { self[RTILiteKey.self] = newValue }
    }
}
