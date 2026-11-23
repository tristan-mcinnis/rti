import AppKit

extension NSPasteboard {
    /// Clear the general pasteboard and set a single string. Every caller is
    /// a Copy the user clicked, so the copy is a normal one that clipboard
    /// history keeps (2026-11-23). It carries no transient or auto-generated
    /// marker: Quick Launch's clipboard history drops copies with either.
    /// Named `copyString` rather than `copy` to avoid colliding with
    /// NSObject's Obj-C `copy(_:)` selector.
    static func copyString(_ text: String) {
        writeString(text, to: .general)
    }

    /// Writes `text` as the pasteboard's only item.
    static func writeString(_ text: String, to pasteboard: NSPasteboard) {
        pasteboard.clearContents()
        pasteboard.declareTypes([.string], owner: nil)
        pasteboard.setString(text, forType: .string)
    }
}
