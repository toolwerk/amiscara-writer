import SwiftUI

/// Right side of a series window: the chosen chapter in the editor surface.
/// The web view stays for the window; without a chapter the series overview
/// (`SeriesOverviewView`) covers it, a notice if the file cannot be read or
/// the surface did not load, each with a way to try again. A bar above the
/// editor shows a conflict, a missing file or a failed save with the
/// choices, and what the author should know after a choice; above it, text
/// found from an earlier run that could not be saved then
/// (`SeriesSession+Recovery.swift`). A bar below shows the statistics
/// (`StatsBar`).
struct ChapterPane: View {
    let session: SeriesSession
    @State private var editor = EditorController()
    // The writing modes hold for all windows; the menu changes them.
    @AppStorage(WritingMode.focusKey) private var focusRaw = FocusMode.off.rawValue
    @AppStorage(WritingMode.typewriterKey) private var typewriter = false
    /// The found text the author is asked about before it is discarded.
    @State private var discarding: RecoveryFind?

    var body: some View {
        ZStack {
            EditorWebView(controller: editor)
            notice
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        // Not a VStack: the bar must never take its height from the web view.
        .safeAreaInset(edge: .top, spacing: 0) { bar }
        .safeAreaInset(edge: .bottom, spacing: 0) { StatsBar(session: session) }
        .onAppear {
            session.attach(editor: editor)
            editor.onReady = Self.readyAction(for: editor, session: session)
        }
        .onChange(of: session.chapterRevision) {
            Self.sendText(session.textForReadySurface(), to: editor, from: session)
        }
        .onChange(of: session.outlineRevision) {
            Self.sendSettings(to: editor, from: session)
        }
        .onChange(of: session.isWritable) {
            editor.setReadOnly(!session.isWritable)
        }
        .onChange(of: session.jumpRevision) {
            editor.select(cursor: session.cursor)
        }
        .onChange(of: session.review.runRevision) {
            Self.sendFindings(to: editor, from: session, keepingPlaces: false)
        }
        .onChange(of: session.review.decisionRevision) {
            Self.sendFindings(to: editor, from: session, keepingPlaces: true)
        }
        .onChange(of: session.namesRevision) {
            guard let latest = session.names.latest else { return }
            editor.setNames(version: latest.version, names: latest.names)
        }
        .onChange(of: session.lineJumpRevision) {
            Self.selectPendingLine(in: editor, of: session)
        }
        .onChange(of: WritingMode(focusRaw: focusRaw, typewriter: typewriter)) { _, mode in
            editor.setWritingMode(mode)
        }
    }

    @ViewBuilder private var bar: some View {
        VStack(spacing: 0) {
            recoveryBar
            chapterBar
        }
    }

    @ViewBuilder private var recoveryBar: some View {
        if let find = session.recoveredNow {
            let count = session.recovered.count
            let date = find.entry.savedAt.formatted(date: .abbreviated, time: .shortened)
            let more = count > 1 ? " " + String(localized: "Fund 1 von \(count).") : ""
            ChoiceBar(
                symbol: "arrow.counterclockwise.circle.fill",
                title: "Ungesicherter Text gefunden: „\(session.chapterLabel(of: find))“",
                detail: Text("„\(session.bookLabel(of: find))“, \(date). Writer konnte ihn zuletzt nicht in die Kapiteldatei schreiben. Als Kopie kommt er nach werkstatt/konflikte des Bandes, die Kapiteldatei bleibt, wie sie ist.\(more)"),
                error: session.recoveryError, busy: session.isRecovering
            ) {
                Button("Als Kopie ablegen") { Task { await session.recoverAsCopy(find) } }
                Button("Verwerfen …") { discarding = find }
                // The copy failed, e.g. the book folder is gone: a way to
                // take the text elsewhere before discarding it.
                if session.recoveryError != nil {
                    Button("Text kopieren") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(find.entry.text, forType: .string)
                    }
                    .help("Den gefundenen Text in die Zwischenablage legen")
                }
            }
            .confirmationDialog(
                "Gefundenen Text verwerfen?",
                isPresented: Binding(get: { discarding != nil }, set: { if !$0 { discarding = nil } }),
                presenting: discarding
            ) { find in
                Button("Verwerfen", role: .destructive) { Task { await session.discardRecovered(find) } }
                Button("Abbrechen", role: .cancel) {}
            } message: { _ in
                Text("Der Text ist danach nicht mehr zu holen.")
            }
        }
    }

    @ViewBuilder private var chapterBar: some View {
        if case .text = session.chapterState {
            switch session.saving.phase {
            case .conflict:
                ChoiceBar(
                    symbol: "exclamationmark.triangle.fill",
                    title: "Konflikt in „\(session.openChapterLabel)“",
                    detail: Text("Die Datei wurde außerhalb geändert, während hier ungesicherter Text stand. Sichern ist angehalten, bis du wählst. Die andere Fassung wird vorher unter werkstatt/konflikte abgelegt."),
                    error: session.choiceError, busy: session.isChoosing
                ) {
                    Button("Meine Fassung behalten") { Task { await session.keepMine() } }
                    Button("Fassung von außen übernehmen") { Task { await session.takeTheirs() } }
                }
            case .missing:
                ChoiceBar(
                    symbol: "questionmark.folder.fill",
                    title: "Datei fehlt: „\(session.openChapterLabel)“",
                    detail: Text("Die Kapiteldatei ist nicht mehr da. Der Text bleibt hier, bis du wählst."),
                    error: session.choiceError, busy: session.isChoosing
                ) {
                    Button("Wieder anlegen") { Task { await session.recreate() } }
                    Button("Als Kopie ablegen und schließen") { Task { await session.copyAndClose() } }
                }
            case .failed(let reason):
                ChoiceBar(
                    symbol: "exclamationmark.circle.fill",
                    title: "Nicht gesichert: „\(session.openChapterLabel)“",
                    detail: Text(verbatim: reason),
                    error: nil, busy: false
                ) {
                    Button("Erneut versuchen") { Task { await session.retrySave() } }
                }
            default:
                infoBar
            }
        } else {
            infoBar
        }
    }

    @ViewBuilder private var infoBar: some View {
        if let info = session.info {
            HStack {
                Image(systemName: "info.circle")
                Text(info)
                    .textSelection(.enabled)
                Spacer()
                Button("OK") { session.info = nil }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(.bar)
        }
    }

    @ViewBuilder private var notice: some View {
        switch (session.chapterState, editor.status) {
        case (.none, _):
            if let outline = session.outline {
                SeriesOverviewView(session: session, outline: outline)
            } else {
                cover {
                    Text("Kapitel in der Gliederung wählen")
                        .foregroundStyle(.secondary)
                }
            }
        case (.failed(let reason), _):
            cover {
                message("Kapitel nicht lesbar", reason, retry: "Erneut versuchen") { session.retryChapter() }
            }
        case (_, .failed(let reason)):
            cover {
                message("Editor-Fläche nicht geladen", reason, retry: "Erneut laden") { editor.reloadSurface() }
            }
        case (.loading, _), (_, .loading):
            cover { ProgressView() }
        case (.text, .ready):
            EmptyView()
        }
    }

    private func cover(@ViewBuilder _ content: () -> some View) -> some View {
        content()
            .padding(32)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.background)
    }

    private func message(
        _ title: LocalizedStringKey, _ reason: String, retry: LocalizedStringKey, action: @escaping () -> Void
    ) -> some View {
        VStack(spacing: 12) {
            Text(title)
                .font(.title2)
            Text(reason)
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
            Button(retry, action: action)
        }
    }

    /// Weak: the controller keeps the closure.
    private static func readyAction(for editor: EditorController, session: SeriesSession) -> () -> Void {
        { [weak editor] in
            guard let editor else { return }
            sendSettings(to: editor, from: session)
            // Before the text, so that it appears in the chosen modes at once.
            editor.setWritingMode(WritingMode.stored(in: .standard))
            sendText(session.textForReadySurface(), to: editor, from: session)
        }
    }

    private static func sendSettings(to editor: EditorController, from session: SeriesSession) {
        editor.sendSettings(typography: session.typography, readOnly: !session.isWritable)
    }

    private static func sendText(_ text: String?, to editor: EditorController, from session: SeriesSession) {
        guard let text else { return }
        editor.load(text: text, cursor: session.cursor)
        editor.setReadOnly(!session.isWritable)
        // The marks of the text before are gone; the names come for version 0.
        session.scanNames(text: SeriesSession.surfaceText(text), version: 0, again: true)
        // The surface drops the marks with the text before.
        sendFindings(to: editor, from: session, keepingPlaces: false)
        selectPendingLine(in: editor, of: session)
    }

    /// Sends the findings of the chapter shown. The lines of the list are
    /// those of the file the check read: they place the marks only in a text
    /// loaded from that file (`keepingPlaces: false`, nothing for a chapter
    /// changed since). After a decision the surface keeps the places, which
    /// moved with the typing, and only hides or shows the lines.
    private static func sendFindings(
        to editor: EditorController, from session: SeriesSession, keepingPlaces: Bool
    ) {
        guard let chapter = session.shownChapter else { return }
        // Unsaved text (a surface that loaded again shows it) is not the file either.
        let lines = session.review.list.lines(
            for: chapter, keepingPlaces: keepingPlaces, unsavedInput: session.hasUnsavedInput)
        editor.setFindings(lines, keepingPlaces: keepingPlaces)
    }

    /// Puts the cursor in the line of the finding the author chose.
    private static func selectPendingLine(in editor: EditorController, of session: SeriesSession) {
        // Not ready: the line waits for the text the surface loads then.
        guard editor.status == .ready, let line = session.takePendingLine() else { return }
        editor.selectLine(line)
    }
}

/// A bar above the editor with a message and the choices for it.
private struct ChoiceBar<Buttons: View>: View {
    let symbol: String
    let title: LocalizedStringKey
    let detail: Text
    let error: String?
    let busy: Bool
    @ViewBuilder let buttons: () -> Buttons

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                Image(systemName: symbol)
                    .foregroundStyle(.orange)
                Text(title)
                    .font(.headline)
                    .lineLimit(1)
                Spacer()
                if busy { ProgressView().controlSize(.small) }
            }
            detail
                .foregroundStyle(.secondary)
                .lineLimit(4)
            HStack {
                buttons()
                    .disabled(busy)
            }
            if let error {
                Text(error)
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.bar)
    }
}
