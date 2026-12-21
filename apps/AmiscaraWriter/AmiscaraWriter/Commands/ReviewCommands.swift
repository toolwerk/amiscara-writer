import SwiftUI

/// View menu: "Fundliste ein- oder ausblenden" (⌃⌘L) for the list of
/// findings of the series in front, "Prüfen" (⌃⌘P) runs the
/// checks chosen there on the part of the series chosen there and shows the list.
struct ReviewCommands: Commands {
    @FocusedValue(SeriesSession.self) private var session

    var body: some Commands {
        CommandGroup(after: .sidebar) {
            Button("Fundliste ein- oder ausblenden") {
                session?.review.isShown.toggle()
            }
            .keyboardShortcut("l", modifiers: [.control, .command])
            .disabled(session == nil)
            Button("Prüfen") {
                guard let session else { return }
                session.review.isShown = true
                Task { await session.review.run() }
            }
            .keyboardShortcut("p", modifiers: [.control, .command])
            .disabled(session?.review.canRun != true)
            Divider()
        }
    }
}
