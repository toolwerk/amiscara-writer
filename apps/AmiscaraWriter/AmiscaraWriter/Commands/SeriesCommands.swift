import SwiftUI

/// File menu: "Reihe öffnen …" (⌘O), "Zuletzt geöffnet" with the folder
/// names and "Liste leeren", "Sichern" (⌘S) and "Neu laden" (⌘R),
/// "Reihenübersicht" (⌘0), "Schnappschuss anlegen …" (⇧⌘S), "Fassungen vergleichen …" and
/// "Dateien importieren …" (Markdown and CSV files into the almanac) and
/// "Exportieren …" (⇧⌘E, manuscript or e-book of a book, manuscript of the
/// chosen chapter) for the series in front. Edit menu: "Umordnen rückgängig" (⌥⌘Z) takes the newest
/// reordering of chapters or scenes in the outline back; ⌘Z stays with the
/// text in the editor. Menu "Darstellung": "Schreiben" (⌘1) and
/// "Almanach" (⌘2).
struct SeriesCommands: Commands {
    let library: SeriesLibrary
    @FocusedValue(SeriesSession.self) private var session
    @Environment(\.openWindow) private var openWindow

    /// One sheet at a time: not over the timeline, the course of the figures or the import.
    private func openVersions(_ sheet: VersionsSheet) {
        guard let session, !session.hasOpenSheet else { return }
        session.versionsSheet = sheet
    }

    /// Whether "Reihenübersicht" may close the chosen chapter now.
    @MainActor
    private static func mayShowOverview(_ session: SeriesSession) -> Bool {
        session.selection != nil && session.screen == .writing
            && !session.hasOpenSheet
    }

    var body: some Commands {
        // The menu exists before any window, so it opens the start window
        // of a start by an address or a folder
        // (SeriesLibrary.showStartWindowIfNoWindow). This runs at every
        // evaluation of the menu, and each time `didSet` in SeriesLibrary
        // asks StartWindowGate; only the gate keeps it at one start window
        // per run, so keep that rule when changing either.
        let _ = library.openStartWindowAction = { [openWindow] in openWindow(id: AmiscaraWriterApp.windowID) }
        // The chapter saves itself; "Sichern" sits with the other file commands.
        CommandGroup(replacing: .saveItem) {}
        CommandGroup(replacing: .newItem) {
            Button("Reihe öffnen …") { library.panelOpen() }
                .keyboardShortcut("o")
            Menu("Zuletzt geöffnet") {
                if library.recentSeries.isEmpty {
                    Button("Keine") {}
                        .disabled(true)
                } else {
                    ForEach(library.recentSeries, id: \.self) { path in
                        Button(URL(fileURLWithPath: path).lastPathComponent) {
                            library.open(path: path)
                        }
                    }
                    Divider()
                    Button("Liste leeren") { library.clearRecent() }
                }
            }
            Divider()
            Button("Sichern") {
                guard let session else { return }
                Task { await session.saveAll() }
            }
            .keyboardShortcut("s")
            .disabled(session == nil)
            Button("Neu laden") {
                guard let session else { return }
                Task { await session.reload() }
            }
            .keyboardShortcut("r")
            .disabled(session == nil)
            // The overview is part of the writing screen; behind the almanac
            // or a sheet the command would close the chapter unseen.
            Button("Reihenübersicht") {
                guard let session, Self.mayShowOverview(session) else { return }
                session.showOverview()
            }
            .keyboardShortcut("0")
            .disabled(session.map { !Self.mayShowOverview($0) } ?? true)
            Divider()
            Button("Schnappschuss anlegen …") { openVersions(.snapshot) }
                .keyboardShortcut("s", modifiers: [.command, .shift])
                .disabled(session?.outline == nil || session?.hasOpenSheet == true)
            Button("Fassungen vergleichen …") { openVersions(.compare) }
                .disabled(session?.outline == nil || session?.hasOpenSheet == true)
            Divider()
            Button("Dateien importieren …") {
                guard let session, !session.hasOpenSheet else { return }
                session.showsImport = true
            }
            .disabled(session?.outline == nil || session?.hasOpenSheet == true)
            Divider()
            Button("Exportieren …") {
                guard let session, session.outline != nil, !session.hasOpenSheet else { return }
                session.showsExport = true
            }
            .keyboardShortcut("e", modifiers: [.command, .shift])
            .disabled(session?.outline == nil || session?.hasOpenSheet == true)
        }
        CommandGroup(after: .undoRedo) {
            Button("Umordnen rückgängig") {
                guard let session else { return }
                Task { await session.undoReorder() }
            }
            .keyboardShortcut("z", modifiers: [.command, .option])
            .disabled(session?.canUndoReorder != true)
        }
        // The screens of the series in front, in the menu "Darstellung".
        CommandGroup(before: .sidebar) {
            Button("Schreiben") {
                guard let session else { return }
                Task { await session.show(.writing) }
            }
            .keyboardShortcut("1")
            .disabled(session == nil)
            Button("Almanach") {
                guard let session else { return }
                Task { await session.show(.almanac) }
            }
            .keyboardShortcut("2")
            .disabled(session == nil)
            Divider()
        }
    }
}
