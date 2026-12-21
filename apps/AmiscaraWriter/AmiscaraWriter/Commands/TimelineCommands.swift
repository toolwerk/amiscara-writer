import SwiftUI

/// View menu: "Zeitstrahl" (⇧⌘T) opens the timeline of the series in front
/// as a sheet of its window, "Figurenverlauf" (⇧⌘L) the course of its
/// figures through the books, "Personenregister" (⇧⌘R) the register of its
/// figures with the chapters that name them.
struct TimelineCommands: Commands {
    @FocusedValue(SeriesSession.self) private var session

    var body: some Commands {
        CommandGroup(before: .sidebar) {
            Button("Zeitstrahl") {
                // One sheet at a time.
                guard let session, !session.hasOpenSheet else { return }
                session.showsTimeline = true
            }
                .keyboardShortcut("t", modifiers: [.command, .shift])
                .disabled(session?.outline == nil || session?.hasOpenSheet == true)
            Button("Figurenverlauf") {
                guard let session, !session.hasOpenSheet else { return }
                session.showsFigureCourse = true
            }
                .keyboardShortcut("l", modifiers: [.command, .shift])
                .disabled(session?.outline == nil || session?.hasOpenSheet == true)
            Button("Personenregister") {
                guard let session, !session.hasOpenSheet else { return }
                session.showsFigureRegister = true
            }
                .keyboardShortcut("r", modifiers: [.command, .shift])
                .disabled(session?.outline == nil || session?.hasOpenSheet == true)
            Divider()
        }
    }
}
