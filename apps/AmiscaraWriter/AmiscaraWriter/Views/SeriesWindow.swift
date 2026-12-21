import SwiftUI

/// The window of one series with its two screens, switched in the toolbar:
/// "Schreiben" with the outline on the left and the chosen chapter on the
/// right, "Almanach" with the list of entries on the left and the form of
/// the chosen one on the right. Beside either, the card of the name under
/// the cursor or the list of findings if the author shows them. The title is the title of the series, else the folder
/// name.
struct SeriesWindow: View {
    let library: SeriesLibrary
    @State private var session: SeriesSession
    @Environment(\.openWindow) private var openWindow

    /// The screen shown; the session changes it once the other one is saved.
    private var screen: Binding<SeriesScreen> {
        Binding(
            get: { session.screen },
            set: { new in Task { await session.show(new) } })
    }

    @ViewBuilder private var writing: some View {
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

    /// The column beside the text: the card of the name under the cursor or
    /// the list of findings, one at a time.
    @ViewBuilder private var inspector: some View {
        VStack(spacing: 0) {
            Picker("Seitenleiste", selection: $session.inspectorTab) {
                Text("Karteikarte").tag(InspectorTab.card)
                Text("Fundliste").tag(InspectorTab.findings)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding([.horizontal, .top], 12)
            switch session.inspectorTab {
            case .card: NameCardPanel(session: session)
            case .findings: FindingsPanel(session: session, review: session.review)
            }
        }
    }

    init(path: String, library: SeriesLibrary) {
        self.library = library
        _session = State(initialValue: SeriesSession(path: path))
    }

    var body: some View {
        // A refused change of the screen changes nothing else the switch reads.
        let _ = session.screenRefusals
        @Bindable var review = session.review
        NavigationSplitView {
            Group {
                if session.screen == .almanac {
                    AlmanacSidebar(session: session, store: session.almanac)
                } else if let outline = session.outline {
                    OutlineSidebar(session: session, outline: outline)
                } else {
                    Color.clear
                }
            }
            .navigationSplitViewColumnWidth(min: 240, ideal: 300)
        } detail: {
            // The chapter stays behind the almanac, so the editor keeps its
            // text and its place; it takes no input there (SeriesSession.isWritable).
            ZStack {
                writing
                    .opacity(session.screen == .writing ? 1 : 0)
                    .allowsHitTesting(session.screen == .writing)
                    .accessibilityHidden(session.screen != .writing)
                if session.screen == .almanac {
                    EntryFormPane(session: session, store: session.almanac)
                }
            }
        }
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Picker("Bildschirm", selection: screen) {
                    Text("Schreiben").tag(SeriesScreen.writing)
                    Text("Almanach").tag(SeriesScreen.almanac)
                }
                .pickerStyle(.segmented)
                .help("Zwischen Schreiben und Almanach wechseln")
            }
        }
        .inspector(isPresented: $review.isShown) {
            inspector
                .inspectorColumnWidth(min: 280, ideal: 340, max: 520)
        }
        .toolbar {
            ToolbarItem {
                Button {
                    session.toggleInspector(.card)
                } label: {
                    Label("Karteikarte", systemImage: "person.text.rectangle")
                }
                .help("Karteikarte des Namens unter dem Cursor ein- oder ausblenden")
            }
            ToolbarItem {
                Button {
                    session.toggleInspector(.findings)
                } label: {
                    Label("Fundliste", systemImage: "checklist")
                }
                .help("Fundliste ein- oder ausblenden")
            }
        }
        // A run shows its findings.
        .onChange(of: session.review.runRevision) { session.inspectorTab = .findings }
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
        .sheet(isPresented: $session.showsImport) {
            ImportSheet(session: session)
        }
        .sheet(isPresented: $session.showsFigureCourse) {
            FigureCourseSheet(session: session)
        }
        .sheet(isPresented: $session.showsFigureRegister) {
            FigureRegisterSheet(session: session)
        }
        .sheet(isPresented: $session.showsExport) {
            ExportSheet(session: session)
        }
        .focusedSceneValue(session)
        .task { await session.reload(loaded: library.takeLoaded(path: session.path)) }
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
                needsAsking: { [session] in session.hasOpenChapter || session.almanac.hasUnsavedInput },
                mayClose: { [session] in
                    guard await UnsavedEntries.settle([session], quitting: false) else { return false }
                    return await UnsavedChapters.settle({ await session.flush() ? [] : [session] }, quitting: false)
                }
            ))
    }
}
