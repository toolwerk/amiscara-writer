import SwiftUI

/// View menu: "Zeitstrahl" (⇧⌘T) opens the timeline of the series in front
/// as a sheet of its window.
struct TimelineCommands: Commands {
    @FocusedValue(SeriesSession.self) private var session

    var body: some Commands {
        CommandGroup(before: .sidebar) {
            Button("Zeitstrahl") {
                // One sheet at a time: not over a sheet for versions or the import.
                guard let session, session.versionsSheet == nil, !session.showsImport else { return }
                session.showsTimeline = true
            }
                .keyboardShortcut("t", modifiers: [.command, .shift])
                .disabled(session?.outline == nil || session?.versionsSheet != nil || session?.showsImport == true)
            Divider()
        }
    }
}
