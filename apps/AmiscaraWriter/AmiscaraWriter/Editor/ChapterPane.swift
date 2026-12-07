import SwiftUI

/// Right side of a series window: the chosen chapter in the editor surface,
/// read-only until the app saves (#22). The web view stays for the window;
/// a notice covers it without a chapter, if the file cannot be read or the
/// surface did not load.
struct ChapterPane: View {
    let session: SeriesSession
    @State private var editor = EditorController()

    var body: some View {
        ZStack {
            EditorWebView(controller: editor)
            notice
        }
        .onAppear {
            editor.onReady = Self.readyAction(for: editor, session: session)
        }
        .onChange(of: session.chapterRevision) {
            Self.sendText(to: editor, from: session)
        }
        .onChange(of: session.outlineRevision) {
            Self.sendSettings(to: editor, from: session)
        }
        .onChange(of: session.jumpRevision) {
            editor.select(cursor: session.cursor)
        }
    }

    @ViewBuilder private var notice: some View {
        switch (session.chapterState, editor.status) {
        case (.none, _):
            cover {
                Text("Kapitel in der Gliederung wählen")
                    .foregroundStyle(.secondary)
            }
        case (.failed(let reason), _):
            cover { message("Kapitel nicht lesbar", reason) }
        case (_, .failed(let reason)):
            cover { message("Editor-Fläche nicht geladen", reason) }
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

    private func message(_ title: LocalizedStringKey, _ reason: String) -> some View {
        VStack(spacing: 12) {
            Text(title)
                .font(.title2)
            Text(reason)
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
        }
    }

    /// Weak: the controller keeps the closure.
    private static func readyAction(for editor: EditorController, session: SeriesSession) -> () -> Void {
        { [weak editor] in
            guard let editor else { return }
            sendSettings(to: editor, from: session)
            sendText(to: editor, from: session)
        }
    }

    private static func sendSettings(to editor: EditorController, from session: SeriesSession) {
        editor.sendSettings(typography: session.typography, readOnly: true)
    }

    private static func sendText(to editor: EditorController, from session: SeriesSession) {
        if case .text(let text) = session.chapterState {
            editor.load(text: text, cursor: session.cursor)
        }
    }
}
