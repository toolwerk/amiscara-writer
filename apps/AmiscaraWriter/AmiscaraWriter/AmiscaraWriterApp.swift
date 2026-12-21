import SwiftUI

@main
struct AmiscaraWriterApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    /// Opened without value, it shows the start window.
    static let windowID = "series"

    var body: some Scene {
        // One window per series, its value is the path of the folder; the
        // window without value is the start window. Opening the same path
        // again brings its window to the front.
        WindowGroup("Amiscara Writer", id: Self.windowID, for: String.self) { $path in
            Group {
                if let path {
                    SeriesWindow(path: path, library: appDelegate.library)
                } else {
                    StartView(library: appDelegate.library)
                }
            }
            .frame(minWidth: 760, minHeight: 480)
        }
        // URLs go to AppDelegate.application(_:open:), not to a new empty window.
        .handlesExternalEvents(matching: [])
        // The open series come back through SeriesLibrary.restore.
        .restorationBehavior(.disabled)
        .windowResizability(.contentMinSize)
        .commands {
            SeriesCommands(library: appDelegate.library)
            WritingModeCommands()
            TimelineCommands()
            ReviewCommands()
            NameCommands()
        }
        // "Einstellungen …" (⌘,) in the app menu.
        Settings {
            SettingsView(library: appDelegate.library)
        }
    }
}
