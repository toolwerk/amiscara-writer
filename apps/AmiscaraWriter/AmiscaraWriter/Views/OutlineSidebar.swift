import SwiftUI
import UniformTypeIdentifiers

/// The outline of a series as a tree: on top "Übersicht", the way back to
/// the series overview, then the series, its books (open at
/// first), their chapters (a series without books and a book without
/// chapters say so) and the scenes of chapters with more than one
/// (closed at first), with stage and status in German. Chapters can be
/// dragged to another place in their book and scenes to another place in
/// their chapter or into another chapter, also of another book (dropped on
/// the row of a chapter, at its end); the context menu of a row moves it
/// one place up or down.
/// Below, the messages of the core (`MessageFooter`).
struct OutlineSidebar: View {
    @Bindable var session: SeriesSession
    let outline: SeriesOutline
    @State private var seriesExpanded = true
    @State private var collapsedBooks: Set<String> = []
    /// Chapters whose scenes are shown; not kept.
    @State private var expandedChapters: Set<ChapterRef> = []

    var body: some View {
        List(selection: $session.selection) {
            Button {
                session.showOverview()
            } label: {
                Label("Übersicht", systemImage: "square.grid.2x2")
                    .fontWeight(session.selection == nil ? .semibold : .regular)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Reihenübersicht zeigen")
            DisclosureGroup(isExpanded: $seriesExpanded) {
                if outline.books.isEmpty {
                    emptyRow("Noch keine Bände")
                        .help("Bände liegen als Ordner unter baende/.")
                }
                ForEach(outline.books, id: \.folder) { book in
                    DisclosureGroup(isExpanded: expanded(book.folder)) {
                        if book.chapters.isEmpty {
                            emptyRow("Noch kein Kapitel")
                                .help("Kapitel liegen als Markdown-Dateien im Ordner manuskript des Bandes.")
                        }
                        ForEach(Array(book.chapters.enumerated()), id: \.element.file) { index, chapter in
                            chapterRow(chapter, ref: ChapterRef(bookFolder: book.folder, file: chapter.file))
                                .moveDisabled(session.isReordering)
                                .contextMenu {
                                    moveButtons(at: index, count: book.chapters.count) { destination in
                                        await session.moveChapters(in: book.folder, from: [index], to: destination)
                                    }
                                }
                        }
                        .onMove { offsets, destination in
                            Task { await session.moveChapters(in: book.folder, from: Array(offsets), to: destination) }
                        }
                    } label: {
                        row(book.label, detail: book.status?.label)
                    }
                }
            } label: {
                Text(session.title)
                    .fontWeight(.semibold)
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            MessageFooter(messages: outline.messages)
        }
        // Open chapters stay open under their new file names.
        .onChange(of: session.renameRevision) {
            if let renames = session.chapterRenames {
                expandedChapters = renames.applied(to: expandedChapters)
            }
        }
    }

    @ViewBuilder private func chapterRow(_ chapter: ChapterOutline, ref: ChapterRef) -> some View {
        let tag = OutlineSelection(chapter: ref, scene: nil)
        if chapter.listsScenes {
            DisclosureGroup(isExpanded: expanded(ref)) {
                ForEach(Array(chapter.scenes.enumerated()), id: \.element.number) { index, scene in
                    row(scene.label, detail: nil)
                        .tag(OutlineSelection(chapter: ref, scene: scene.number))
                        .moveDisabled(session.isReordering)
                        .itemProvider {
                            guard !session.isReordering else { return nil }
                            let drag = SceneDrag(
                                series: session.path, chapter: ref, scene: scene.number, opening: scene.opening)
                            return Self.provider(for: drag)
                        }
                        .contextMenu {
                            moveButtons(at: index, count: chapter.scenes.count) { destination in
                                await session.moveScene(of: ref, from: [index], to: destination)
                            }
                        }
                }
                .onMove { offsets, destination in
                    Task { await session.moveScene(of: ref, from: Array(offsets), to: destination) }
                }
                // A scene of another chapter, dropped between these.
                .onInsert(of: [Self.sceneType]) { index, providers in
                    _ = receiveScene(providers) { drag in
                        Task { await session.moveScene(drag, to: ref, at: index) }
                    }
                }
            } label: {
                chapterLabel(chapter, ref: ref, tag: tag)
            }
        } else {
            chapterLabel(chapter, ref: ref, tag: tag)
        }
    }

    /// The row of a chapter; a scene of another chapter dropped on it goes
    /// to its end.
    private func chapterLabel(_ chapter: ChapterOutline, ref: ChapterRef, tag: OutlineSelection) -> some View {
        row(chapter.label, detail: chapter.stage?.label)
            .tag(tag)
            .onDrop(of: [Self.sceneType], isTargeted: nil) { providers in
                guard !session.isReordering else { return false }
                let end = chapter.scenes.count
                return receiveScene(providers) { drag in
                    Task { await session.moveScene(drag, to: ref, at: end) }
                }
            }
    }

    /// The type of a dragged scene.
    private static let sceneType = UTType(exportedAs: SceneDrag.typeIdentifier)

    /// What a scene row offers when it is dragged: the scene under its own
    /// type, only to this app, so no other program gets the text.
    private static func provider(for drag: SceneDrag) -> NSItemProvider {
        let data = Data(drag.text.utf8)
        let provider = NSItemProvider()
        provider.registerDataRepresentation(forTypeIdentifier: SceneDrag.typeIdentifier, visibility: .ownProcess) {
            done in
            done(data, nil)
            return nil
        }
        return provider
    }

    /// Reads a dragged scene from `providers` and hands it to `perform`;
    /// `false` if they carry none.
    private func receiveScene(
        _ providers: [NSItemProvider], perform: @escaping @MainActor @Sendable (SceneDrag) -> Void
    ) -> Bool {
        guard let provider = providers.first,
            provider.hasItemConformingToTypeIdentifier(SceneDrag.typeIdentifier)
        else { return false }
        _ = provider.loadDataRepresentation(forTypeIdentifier: SceneDrag.typeIdentifier) { data, _ in
            guard let data, let text = String(data: data, encoding: .utf8), let drag = SceneDrag(text: text)
            else { return }
            Task { @MainActor in perform(drag) }
        }
        return true
    }

    /// "Nach oben" and "Nach unten" for the row at `index` of `count`; `move`
    /// gets where the row is dropped.
    @ViewBuilder private func moveButtons(
        at index: Int, count: Int, move: @escaping @MainActor (Int) async -> Void
    ) -> some View {
        let up = OutlineReorder.destination(movingRowAt: index, up: true, count: count)
        let down = OutlineReorder.destination(movingRowAt: index, up: false, count: count)
        Button("Nach oben") {
            if let up { Task { await move(up) } }
        }
        .disabled(up == nil || session.isReordering)
        Button("Nach unten") {
            if let down { Task { await move(down) } }
        }
        .disabled(down == nil || session.isReordering)
    }

    private func expanded(_ chapter: ChapterRef) -> Binding<Bool> {
        Binding(
            get: { expandedChapters.contains(chapter) },
            set: { isExpanded in
                if isExpanded {
                    expandedChapters.insert(chapter)
                } else {
                    expandedChapters.remove(chapter)
                }
            })
    }

    private func expanded(_ folder: String) -> Binding<Bool> {
        Binding(
            get: { !collapsedBooks.contains(folder) },
            set: { isExpanded in
                if isExpanded {
                    collapsedBooks.remove(folder)
                } else {
                    collapsedBooks.insert(folder)
                }
            })
    }

    /// A row that says what is missing; it cannot be chosen.
    private func emptyRow(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .foregroundStyle(.secondary)
            .selectionDisabled()
    }

    private func row(_ label: String, detail: String?) -> some View {
        HStack {
            Text(label)
                .lineLimit(1)
                .truncationMode(.tail)
            Spacer(minLength: 8)
            if let detail {
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
    }
}

/// Below a sidebar: the count of errors and hints of the core; a click
/// shows them.
struct MessageFooter: View {
    let messages: [SeriesMessage]
    @State private var showsMessages = false

    private var errorCount: Int {
        messages.filter { $0.severity == .error }.count
    }

    private var hintCount: Int {
        messages.count - errorCount
    }

    private var summary: String {
        let errors = String(localized: "\(errorCount) Fehler")
        let hints = hintCount == 1
            ? String(localized: "1 Hinweis")
            : String(localized: "\(hintCount) Hinweise")
        return "\(errors), \(hints)"
    }

    var body: some View {
        VStack(spacing: 0) {
            Divider()
            Group {
                if messages.isEmpty {
                    Text("Keine Meldungen")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    Button {
                        showsMessages.toggle()
                    } label: {
                        HStack {
                            Text(summary)
                            Spacer()
                            Image(systemName: "chevron.right")
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .popover(isPresented: $showsMessages, arrowEdge: .trailing) {
                        MessageList(messages: messages)
                    }
                }
            }
            .font(.callout)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .background(.bar)
    }
}

/// The messages of the core: path, line and text, errors in red.
private struct MessageList: View {
    let messages: [SeriesMessage]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(Array(messages.enumerated()), id: \.offset) { _, message in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(place(of: message))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Text(message.text)
                            .foregroundStyle(message.severity == .error ? Color.red : Color.primary)
                            .textSelection(.enabled)
                    }
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(width: 420)
        .frame(maxHeight: 400)
    }

    private func place(of message: SeriesMessage) -> String {
        guard let line = message.line else { return message.path }
        return String(localized: "\(message.path), Zeile \(line)")
    }
}
