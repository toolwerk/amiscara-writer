import SwiftUI

/// View menu: the writing modes "Fokus" (Aus ⌃⌘0, Absatz ⌃⌘1, Satz ⌃⌘2)
/// and "Schreibmaschine" (⌃⌘T). They hold for all windows and are kept in
/// the user defaults (`WritingMode`); each editor pane follows the values.
struct WritingModeCommands: Commands {
    @AppStorage(WritingMode.focusKey) private var focusRaw = FocusMode.off.rawValue
    @AppStorage(WritingMode.typewriterKey) private var typewriter = false

    var body: some Commands {
        CommandGroup(after: .sidebar) {
            Menu("Fokus") {
                Toggle("Aus", isOn: focus(.off))
                    .keyboardShortcut("0", modifiers: [.control, .command])
                Toggle("Absatz", isOn: focus(.paragraph))
                    .keyboardShortcut("1", modifiers: [.control, .command])
                Toggle("Satz", isOn: focus(.sentence))
                    .keyboardShortcut("2", modifiers: [.control, .command])
            }
            Toggle("Schreibmaschine", isOn: $typewriter)
                .keyboardShortcut("t", modifiers: [.control, .command])
            Divider()
        }
    }

    /// The check mark of one level. Choosing the level again switches the
    /// focus off, so each shortcut also toggles.
    private func focus(_ mode: FocusMode) -> Binding<Bool> {
        Binding(
            get: { WritingMode(focusRaw: focusRaw, typewriter: typewriter).focus == mode },
            set: { on in focusRaw = (on ? mode : .off).rawValue }
        )
    }
}
