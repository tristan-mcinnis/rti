import Carbon

/// A system-wide shortcut through Carbon's RegisterEventHotKey, which fires
/// whichever app is in front. Carbon delivers the event on the main thread.
@MainActor
final class Hotkey {
    private static var handlers: [UInt32: @MainActor () -> Void] = [:]
    private static var installed = false
    /// RegisterEventHotKey's result per hotkey id (0 is noErr), for the smoke test.
    static var statuses: [UInt32: OSStatus] = [:]
    private var ref: EventHotKeyRef?

    init(keyCode: Int, modifiers: Int, id: UInt32, handler: @escaping @MainActor () -> Void) {
        Hotkey.handlers[id] = handler
        if !Hotkey.installed {
            var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
            InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
                var hotKeyID = EventHotKeyID()
                GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                                  nil, MemoryLayout<EventHotKeyID>.size, nil, &hotKeyID)
                let id = hotKeyID.id
                MainActor.assumeIsolated { Hotkey.handlers[id]?() }
                return noErr
            }, 1, &spec, nil, nil)
            Hotkey.installed = true
        }
        let hotKeyID = EventHotKeyID(signature: OSType(0x5254_4932), id: id) // "RTI2"
        Hotkey.statuses[id] = RegisterEventHotKey(UInt32(keyCode), UInt32(modifiers), hotKeyID, GetApplicationEventTarget(), 0, &ref)
    }
}
