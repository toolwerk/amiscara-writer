import SwiftUI

/// View menu: "Zeitstrahl" (⇧⌘T) opens the timeline of the series in front
/// as a sheet of its window.
struct TimelineCommands: Commands {
    @FocusedValue(SeriesSession.self) private var session

    var body: some Commands {
        CommandGroup(before: .sidebar) {
            Button("Zeitstrahl") { session?.showsTimeline = true }
                .keyboardShortcut("t", modifiers: [.command, .shift])
                .disabled(session?.outline == nil || session?.versionsSheet != nil)
            Divider()
        }
    }
}
