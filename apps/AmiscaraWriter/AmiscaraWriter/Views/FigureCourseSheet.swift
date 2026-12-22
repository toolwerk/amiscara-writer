import SwiftUI

/// "Figurenverlauf": for one figure a line through all books of the series
/// with its appearances as points and, under every book, what holds for the
/// figure there. A click on an appearance opens the chapter that tells it.
/// Where a figure appears and what holds is decided in the core, the rules
/// of the sheet are in `FigureCourse.swift`.
struct FigureCourseSheet: View {
    let session: SeriesSession
    @State private var state = LoadState.loading
    /// Id of the figure the author chose in the list; `nil` until they do.
    @State private var chosen: String?
    /// Whether the open chapter could not be saved before the last load.
    @State private var chapterUnsaved = false

    private enum LoadState {
        case loading
        case failed(String)
        case loaded(FigureCourses)
    }

    /// Id of the figure shown.
    private var shown: String? {
        if case .loaded(let courses) = state { return courses.course?.id }
        return nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Figurenverlauf")
                    .font(.headline)
                Spacer()
                Button("Schließen") { session.showsFigureCourse = false }
                    .keyboardShortcut(.cancelAction)
            }
            if let loadError = session.loadError {
                // The series no longer loads; what the sheet showed is out of date.
                problem(loadError)
            } else {
                content
            }
            if chapterUnsaved {
                Text("Das offene Kapitel ist nicht gesichert. Der Figurenverlauf zeigt es, wie es in der Datei steht.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(20)
        .frame(minWidth: 760, idealWidth: 1000, minHeight: 440, idealHeight: 560)
        // Loads again whenever the outline was loaded again or another figure
        // is chosen; only the figure shown is loaded.
        // While the index of the mentions is not current or another program
        // builds it, the course comes at once with what it holds and loads again.
        .task(id: FigureCourseRequest(revision: session.outlineRevision, figure: chosen)) {
            let figure = FigureCourseRequest.figure(chosen: chosen, shown: shown)
            await PendingMentions.reload(
                first: { await load(figure: figure, waiting: false) },
                waiting: { await load(figure: figure, waiting: true) })
        }
    }

    /// Loads the course of `figure` and shows it; returns whether its
    /// mentions are still pending. A load that a newer one replaced changes
    /// nothing and counts as done.
    private func load(figure: String?, waiting: Bool) async -> Bool {
        let (saved, result) = await session.loadFigureCourse(figure: figure, waiting: waiting)
        // A newer load is under way; its result counts.
        guard !Task.isCancelled else { return false }
        chapterUnsaved = !saved
        switch result {
        case .success(let courses):
            state = .loaded(courses)
            return courses.mentionsPending
        case .failure(let problem):
            state = .failed(problem.text)
            return false
        }
    }

    @ViewBuilder private var content: some View {
        switch state {
        case .loading:
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed(let text):
            problem(text)
        case .loaded(let courses):
            if let course = courses.course {
                HStack(alignment: .top, spacing: 12) {
                    // The list shows the figure the core loaded; a choice asks for another.
                    let selection = Binding<String?>(get: { course.id }, set: { if let id = $0 { chosen = id } })
                    List(courses.figures, id: \.id, selection: selection) { figure in
                        Text(figure.name)
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .foregroundStyle(figure.appearances > 0 ? .primary : .secondary)
                            .help(figure.name)
                    }
                    .frame(width: 220)
                    FigureCourseDetail(
                        session: session, course: course, mentionProblem: courses.mentionProblem,
                        mentionsPending: courses.mentionsPending)
                }
            } else {
                Text("Noch keine Figuren im Almanach.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private func problem(_ text: String) -> some View {
        VStack(spacing: 8) {
            Text("Figurenverlauf nicht geladen")
                .font(.title3)
            Text(text)
                .multilineTextAlignment(.center)
                .textSelection(.enabled)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// The line of one figure: its books next to each other, below them the
/// events that belong to no book.
private struct FigureCourseDetail: View {
    let session: SeriesSession
    let course: FigureCourse
    /// Why the chapters that only mention the figure are missing; empty if they are there.
    let mentionProblem: String
    /// Whether the chapters that only mention the figure are not up to date yet.
    let mentionsPending: Bool

    /// Width of one book on the line.
    private static let bookWidth: CGFloat = 250

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(course.name)
                .font(.title3)
            Text(
                FigureCourseText.summary(
                    inBooks: course.appearancesInBooks, elsewhere: course.elsewhere.count,
                    booksWith: course.books.count(where: { !$0.appearances.isEmpty }), books: course.books.count,
                    mentionedOnly: course.mentionedOnlyInBooks)
            )
            .foregroundStyle(.secondary)
            if course.books.isEmpty {
                Text("Die Reihe hat noch keine Bände.")
                    .foregroundStyle(.secondary)
            }
            ScrollView([.horizontal, .vertical]) {
                VStack(alignment: .leading, spacing: 16) {
                    // No spacing: the parts of the line join to one line.
                    HStack(alignment: .top, spacing: 0) {
                        ForEach(Array(course.books.enumerated()), id: \.offset) { _, book in
                            FigureCourseBookColumn(session: session, course: course, book: book)
                                .frame(width: Self.bookWidth, alignment: .topLeading)
                        }
                    }
                    if !course.elsewhere.isEmpty {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Ohne Band")
                                .font(.headline)
                            ForEach(Array(course.elsewhere.enumerated()), id: \.offset) { _, appearance in
                                FigureCourseAppearanceRow(session: session, appearance: appearance)
                            }
                        }
                        .padding(.horizontal, 8)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
            if mentionsPending {
                HStack(spacing: 6) {
                    ProgressView()
                        .controlSize(.small)
                    Text("Erwähnungen werden ergänzt …")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            if !mentionProblem.isEmpty {
                Text("Erwähnungen fehlen: \(mentionProblem)")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// One book: its part of the line with the points of the appearances, the
/// appearances by name and what holds for the figure.
private struct FigureCourseBookColumn: View {
    let session: SeriesSession
    let course: FigureCourse
    let book: CourseBook

    private static let pointSize: CGFloat = 10
    private static let lineHeight: CGFloat = 18

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            VStack(alignment: .leading, spacing: 2) {
                Text(book.label)
                    .font(.headline)
                Text(book.dateText.isEmpty ? " " : book.dateText)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .help(book.dateText)
            }
            .padding(.horizontal, 8)
            line
            VStack(alignment: .leading, spacing: 4) {
                if book.appearances.isEmpty {
                    Text("Kein Auftritt")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(Array(book.appearances.enumerated()), id: \.offset) { _, appearance in
                        FigureCourseAppearanceRow(session: session, appearance: appearance)
                    }
                }
                Divider()
                    .padding(.vertical, 2)
                states
            }
            .padding(.horizontal, 8)
        }
    }

    /// The part of the line of this book; fainter where the figure does not appear.
    private var line: some View {
        GeometryReader { geometry in
            let positions = FigureCourseLine.positions(count: book.appearances.count)
            ZStack(alignment: .topLeading) {
                Rectangle()
                    .fill(book.appearances.isEmpty ? AnyShapeStyle(.quaternary) : AnyShapeStyle(Color.accentColor.opacity(0.6)))
                    .frame(width: geometry.size.width, height: 2)
                    .offset(y: (Self.lineHeight - 2) / 2)
                // Where the book begins.
                Rectangle()
                    .fill(.separator)
                    .frame(width: 1, height: Self.lineHeight)
                ForEach(Array(positions.enumerated()), id: \.offset) { index, position in
                    FigureCoursePoint(appearance: book.appearances[index], size: Self.pointSize)
                        .offset(
                            x: position * geometry.size.width - Self.pointSize / 2,
                            y: (Self.lineHeight - Self.pointSize) / 2)
                }
            }
        }
        .frame(height: Self.lineHeight)
        .accessibilityHidden(true)
    }

    @ViewBuilder private var states: some View {
        if !book.stateKnown {
            Text("Kein Stand: Kalender oder Erzählzeit des Bandes nicht lesbar.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        } else {
            Text("Zu Beginn")
                .font(.caption)
                .foregroundStyle(.secondary)
            if book.states.isEmpty {
                Text("Keine Angabe")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            ForEach(Array(book.states.enumerated()), id: \.offset) { _, state in
                if let line = course.line(state.line) {
                    // The statement is spelt as in its first line.
                    let statement = course.line(state.named)?.statement ?? line.statement
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(verbatim: FigureCourseText.state(statement: statement, value: line.value, certain: state.certain))
                            .font(.callout)
                            .foregroundStyle(state.certain ? .primary : .secondary)
                            .fixedSize(horizontal: false, vertical: true)
                        if state.changed {
                            Text("Wechsel")
                                .font(.caption2)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(Color.accentColor.opacity(0.2), in: Capsule())
                        }
                    }
                    .help(FigureCourseText.origin(at: false, start: line.startText, source: line.source))
                }
            }
            if !book.within.isEmpty {
                Text("Im Band")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.top, 4)
                ForEach(Array(book.within.enumerated()), id: \.offset) { _, index in
                    if let line = course.line(index) {
                        Text(
                            verbatim: FigureCourseText.line(
                                at: line.kind == .at, start: line.startText, statement: line.statement, value: line.value)
                        )
                        .font(.callout)
                        .fixedSize(horizontal: false, vertical: true)
                        .help(FigureCourseText.origin(at: line.kind == .at, start: line.startText, source: line.source))
                    }
                }
            }
        }
    }
}

/// One appearance by name; a click opens the chapter that tells it.
private struct FigureCourseAppearanceRow: View {
    let session: SeriesSession
    let appearance: CourseAppearance

    var body: some View {
        let canJump = session.canJump(toChapter: appearance.chapter)
        Button {
            session.jumpFromFigureCourse(to: appearance.chapter)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                FigureCoursePoint(appearance: appearance, size: 7)
                Text(appearance.name)
                    .font(.callout)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .foregroundStyle(canJump && !appearance.mentionedOnly ? .primary : .secondary)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!canJump)
        .help(help)
        .accessibilityLabel(help)
    }

    private var help: String {
        let kind = appearance.kind == .event ? String(localized: "Ereignis") : String(localized: "Kapitel")
        let told = appearance.toldIn.isEmpty ? "" : String(localized: "erzählt in \(appearance.toldIn)")
        let text = TimelineText.help(
            name: "\(appearance.name) (\(kind))", date: appearance.dateText, toldIn: told,
            mentionedOnly: appearance.mentionedOnly)
        // Only an appearance whose sources name no chapter says so; one that cannot be opened right now does not.
        guard appearance.chapter == nil else { return text }
        return text + "\n" + String(localized: "Keine Quelle nennt ein Kapitel, kein Sprung möglich.")
    }
}

/// The point of an appearance: filled for a chapter or event the figure is
/// written down for, a dashed and paler ring for a chapter that only
/// mentions it. The same idea as the bars of the timeline; the dash is
/// finer, because a point is much smaller than a bar.
private struct FigureCoursePoint: View {
    let appearance: CourseAppearance
    let size: CGFloat

    var body: some View {
        let color = appearance.kind == .event ? Color.orange : Color.accentColor
        if appearance.mentionedOnly {
            Circle()
                .strokeBorder(color.opacity(0.6), style: StrokeStyle(lineWidth: 1.5, dash: [2, 1.5]))
                .frame(width: size, height: size)
        } else {
            Circle()
                .fill(color)
                .frame(width: size, height: size)
        }
    }
}
