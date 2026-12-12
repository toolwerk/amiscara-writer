import SwiftUI

/// The window of one series: outline on the left, the chosen chapter on
/// the right, beside it the list of findings if the author shows it. The
/// title is the title of the series, else the folder name.
struct SeriesWindow: View {
    let library: SeriesLibrary
    @State private var session: SeriesSession
    @Environment(\.openWindow) private var openWindow

    init(path: String, library: SeriesLibrary) {
        self.library = library
        _session = State(initialValue: SeriesSession(path: path))
    }

    var body: some View {
        @Bindable var review = session.review
        NavigationSplitView {
            if let outline = session.outline {
                OutlineSidebar(session: session, outline: outline)
                    .navigationSplitViewColumnWidth(min: 240, ideal: 300)
            } else {
                Color.clear
                    .navigationSplitViewColumnWidth(min: 240, ideal: 300)
            }
        } detail: {
            if let loadError = session.loadError, !session.showsChapter {
                VStack(spacing: 12) {
                    Text("Reihe nicht geladen")
                        .font(.title2)
                    Text(loadError)
                        .multilineTextAlignment(.center)
                        .textSelection(.enabled)
                    Button("Erneut laden") {
                        Task { await session.reload() }
                    }
                }
                .padding(32)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if session.outline == nil, !session.showsChapter {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ChapterPane(session: session)
            }
        }
        .inspector(isPresented: $review.isShown) {
            FindingsPanel(session: session, review: session.review)
                .inspectorColumnWidth(min: 280, ideal: 340, max: 520)
        }
        .toolbar {
            ToolbarItem {
                Button {
                    review.isShown.toggle()
                } label: {
                    Label("Fundliste", systemImage: "checklist")
                }
                .help("Fundliste ein- oder ausblenden")
            }
        }
        .navigationTitle(session.title)
        .sheet(item: $session.versionsSheet) { sheet in
            switch sheet {
            case .snapshot: SnapshotSheet(session: session)
            case .compare: CompareSheet(session: session)
            }
        }
        .sheet(isPresented: $session.showsTimeline) {
            TimelineSheet(session: session)
        }
        .focusedSceneValue(session)
        .task { await session.reload() }
        .onAppear {
            library.openWindowAction = { openWindow(value: $0) }
            library.windowOpened(path: session.path)
            library.register(session)
        }
        // Not onDisappear: that also fires for a tab moving to the back.
        .background(
            WindowCloseObserver(
                onClose: { [library, session] in
                    library.windowClosed(path: session.path)
                    library.unregister(session)
                    session.close()
                },
                needsAsking: { [session] in session.hasOpenChapter },
                mayClose: { [session] in
                    await UnsavedChapters.settle({ await session.flush() ? [] : [session] }, quitting: false)
                }
            ))
    }
}
