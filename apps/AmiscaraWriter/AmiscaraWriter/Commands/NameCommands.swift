import SwiftUI

/// Edit menu: "Als Figur im Almanach anlegen" (⌃⌘N) and "Als Ort im Almanach
/// anlegen" (⌃⌥⌘N) add the selection or the new name at the cursor of the
/// series in front as a draft; the almanac screen stays closed. Off without
/// an open chapter.
struct NameCommands: Commands {
    @FocusedValue(SeriesSession.self) private var session

    var body: some Commands {
        CommandGroup(after: .pasteboard) {
            Divider()
            Button("Als Figur im Almanach anlegen") {
                session?.askNameAndCreate(kind: .figure)
            }
            .keyboardShortcut("n", modifiers: [.control, .command])
            .disabled(!canCreate)
            Button("Als Ort im Almanach anlegen") {
                session?.askNameAndCreate(kind: .place)
            }
            .keyboardShortcut("n", modifiers: [.control, .option, .command])
            .disabled(!canCreate)
        }
    }

    private var canCreate: Bool {
        session?.hasOpenChapter == true && session?.screen == .writing
    }
}
