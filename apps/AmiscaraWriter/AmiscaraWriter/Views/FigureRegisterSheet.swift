import SwiftUI

/// "Personenregister": every figure of the almanac by name, with its life
/// dates and, per book, the chapters that surely name it and how often. A
/// click on a chapter opens it. Which chapters count and the order of the
/// figures are decided in the core, the rules of the sheet are in
/// `FigureRegister.swift`.
struct FigureRegisterSheet: View {
    let session: SeriesSession
    @State private var state = LoadState.loading
    @State private var query = ""
    /// The figures the search keeps, under their letters; worked out once per
    /// load and search, not on every drawing of the sheet.
    @State private var sections: [(letter: String, items: [RegisterFigure])] = []
    /// Whether the open chapter could not be saved before the last load.
    @State private var chapterUnsaved = false

    private enum LoadState {
        case loading
        case failed(String)
        case loaded(FigureRegister)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Personenregister")
                    .font(.headline)
                Spacer()
                Button("Schließen") { session.showsFigureRegister = false }
                    .keyboardShortcut(.cancelAction)
            }
            if let loadError = session.loadError {
                // The series no longer loads; what the sheet showed is out of date.
                problem(loadError)
            } else {
                content
            }
            if chapterUnsaved {
                Text("Das offene Kapitel ist nicht gesichert. Das Register zeigt es, wie es in der Datei steht.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .onChange(of: query) {
            if case .loaded(let register) = state { sections = Self.sections(of: register, query: query) }
        }
        .padding(20)
        .frame(minWidth: 620, idealWidth: 820, minHeight: 440, idealHeight: 620)
        // Loads again whenever the outline was loaded again. While another
        // program builds the index of the mentions, the register comes at once
        // with the last state and loads again until the index is free.
        .task(id: session.outlineRevision) {
            var pending = await load(waiting: false)
            while pending, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled else { return }
                pending = await load(waiting: true)
            }
        }
    }

    /// Loads the register and shows it; returns whether its mentions are
    /// still pending. A load that a newer one replaced changes nothing and
    /// counts as done.
    private func load(waiting: Bool) async -> Bool {
        let (saved, result) = await session.loadFigureRegister(waiting: waiting)
        // A newer load is under way; its result counts.
        guard !Task.isCancelled else { return false }
        chapterUnsaved = !saved
        switch result {
        case .success(let register):
            state = .loaded(register)
            sections = Self.sections(of: register, query: query)
            return register.mentionsPending
        case .failure(let problem):
            state = .failed(problem.text)
            return false
        }
    }

    private static func sections(of register: FigureRegister, query: String) -> [(letter: String, items: [RegisterFigure])] {
        let shown = register.figures.filter { FigureRegisterFilter.matches(name: $0.name, query: query) }
        return FigureRegisterFilter.sections(shown, name: \.name)
    }

    @ViewBuilder private var content: some View {
        switch state {
        case .loading:
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed(let text):
            problem(text)
        case .loaded(let register):
            loaded(register)
        }
    }

    @ViewBuilder private func loaded(_ register: FigureRegister) -> some View {
        if register.figures.isEmpty {
            Text("Noch keine Figuren im Almanach.")
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            HStack {
                TextField("Name suchen", text: $query)
                    .textFieldStyle(.roundedBorder)
                    .frame(maxWidth: 260)
                Spacer()
                Text(
                    FigureRegisterText.summary(
                        figures: register.figures.count,
                        withMentions: register.figures.count(where: { $0.mentions > 0 }))
                )
                .foregroundStyle(.secondary)
            }
            if sections.isEmpty {
                Text("Keine Figur passt zur Suche.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 10) {
                        ForEach(sections, id: \.letter) { section in
                            Text(section.letter)
                                .font(.title3.bold())
                                .padding(.top, 6)
                            ForEach(section.items, id: \.id) { figure in
                                FigureRegisterRow(session: session, figure: figure)
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.trailing, 8)
                }
            }
            VStack(alignment: .leading, spacing: 4) {
                Text("Gezählt werden sichere Erwähnungen; Vorschläge zählen noch nicht.")
                if register.mentionsPending {
                    HStack(spacing: 6) {
                        ProgressView()
                            .controlSize(.small)
                        Text("Erwähnungen werden ergänzt …")
                    }
                }
                if !register.mentionProblem.isEmpty {
                    Text("Erwähnungen fehlen: \(register.mentionProblem)")
                        .textSelection(.enabled)
                }
            }
            .font(.callout)
            .foregroundStyle(.secondary)
        }
    }

    private func problem(_ text: String) -> some View {
        VStack(spacing: 8) {
            Text("Personenregister nicht geladen")
                .font(.title3)
            Text(text)
                .multilineTextAlignment(.center)
                .textSelection(.enabled)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// One figure: name, life dates and number of places, below one line per
/// book with its chapters.
private struct FigureRegisterRow: View {
    let session: SeriesSession
    let figure: RegisterFigure

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(figure.name)
                    .bold()
                    .lineLimit(2)
                    .truncationMode(.tail)
                    .help(figure.name)
                if !figure.life.isEmpty {
                    Text("(\(figure.life))")
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Text(FigureRegisterText.count(Int(figure.mentions)))
                    .foregroundStyle(.secondary)
            }
            ForEach(figure.books, id: \.folder) { book in
                let jumpable = session.jumpableChapters(inBook: book.folder)
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(FigureRegisterText.book(label: book.label, title: book.title) + ":")
                        .foregroundStyle(.secondary)
                        .frame(width: 180, alignment: .leading)
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .help(FigureRegisterText.book(label: book.label, title: book.title))
                    RegisterChapterFlow(spacing: 10) {
                        ForEach(book.chapters, id: \.file) { chapter in
                            chapterButton(book: book, chapter: chapter, canJump: jumpable.contains(chapter.file))
                        }
                    }
                }
                .padding(.leading, 16)
            }
        }
    }

    private func chapterButton(book: RegisterBook, chapter: RegisterChapter, canJump: Bool) -> some View {
        let ref = ChapterRef(bookFolder: book.folder, file: chapter.file)
        return Button(FigureRegisterText.chapter(name: chapter.name, mentions: Int(chapter.mentions))) {
            session.jumpFromFigureRegister(to: ref)
        }
        .buttonStyle(.link)
        .lineLimit(1)
        .truncationMode(.tail)
        .frame(maxWidth: 320, alignment: .leading)
        .disabled(!canJump)
        .help(chapter.name)
    }
}

/// Lays its views out in lines, left to right, and starts a new line where
/// the next one does not fit. Measures every view once per change of its
/// views, not once per pass.
private struct RegisterChapterFlow: Layout {
    var spacing: CGFloat

    func makeCache(subviews: Subviews) -> [CGSize] {
        subviews.map { $0.sizeThatFits(.unspecified) }
    }

    func updateCache(_ cache: inout [CGSize], subviews: Subviews) {
        cache = makeCache(subviews: subviews)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout [CGSize]) -> CGSize {
        let rows = rows(width: proposal.width ?? .infinity, sizes: cache)
        let height = rows.reduce(0) { $0 + $1.height } + spacing / 2 * CGFloat(max(rows.count - 1, 0))
        let used = rows.map(\.width).max() ?? 0
        return CGSize(width: proposal.width ?? used, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout [CGSize]) {
        var y = bounds.minY
        for row in rows(width: bounds.width, sizes: cache) {
            var x = bounds.minX
            for index in row.indexes {
                // A view wider than the line gets the line.
                let size = CGSize(width: min(cache[index].width, bounds.width), height: cache[index].height)
                subviews[index].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += row.height + spacing / 2
        }
    }

    private struct Row {
        var indexes: [Int] = []
        var width: CGFloat = 0
        var height: CGFloat = 0
    }

    private func rows(width: CGFloat, sizes: [CGSize]) -> [Row] {
        var rows: [Row] = []
        var row = Row()
        for (index, size) in sizes.enumerated() {
            let needed = row.indexes.isEmpty ? size.width : row.width + spacing + size.width
            if needed > width, !row.indexes.isEmpty {
                rows.append(row)
                row = Row()
            }
            row.width = row.indexes.isEmpty ? size.width : row.width + spacing + size.width
            row.height = max(row.height, size.height)
            row.indexes.append(index)
        }
        if !row.indexes.isEmpty { rows.append(row) }
        return rows
    }
}
