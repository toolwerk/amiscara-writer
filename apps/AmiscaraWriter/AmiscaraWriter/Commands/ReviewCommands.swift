import SwiftUI

/// View menu: "Fundliste ein- oder ausblenden" (⌃⌘L) for the list of
/// findings of the series in front, "Reihe prüfen" (⌃⌘P) runs the checks
/// and shows the list.
struct ReviewCommands: Commands {
    @FocusedValue(SeriesSession.self) private var session

    var body: some Commands {
        CommandGroup(after: .sidebar) {
            Button("Fundliste ein- oder ausblenden") {
                session?.review.isShown.toggle()
            }
            .keyboardShortcut("l", modifiers: [.control, .command])
            .disabled(session == nil)
            Button("Reihe prüfen") {
                guard let session else { return }
                session.review.isShown = true
                Task { await session.review.run() }
            }
            .keyboardShortcut("p", modifiers: [.control, .command])
            .disabled(session == nil || session?.review.isRunning == true || session?.review.isActing == true)
            Divider()
        }
    }
}
