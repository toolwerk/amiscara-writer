import SwiftUI

/// The series overview, shown while no chapter is chosen: the books as
/// cards with status, words (towards the word goal), story time and the
/// count of chapters, below them the chapters last worked on, beside them
/// how far the daily goal is reached today. A click on a card opens the
/// chapter of the book last worked on, a click on a row its chapter. The
/// rules are in `SeriesOverview.swift`.
struct SeriesOverviewView: View {
    let session: SeriesSession
    let outline: SeriesOutline

    var body: some View {
        ScrollView {
            // Beside each other if the window is wide enough, else the day on top;
            // the ideal width makes the switch independent of the texts.
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .top, spacing: 24) {
                    main
                        .frame(minWidth: 460, idealWidth: 460, maxWidth: .infinity, alignment: .topLeading)
                    today
                        .frame(width: 240, alignment: .topLeading)
                }
                VStack(alignment: .leading, spacing: 24) {
                    today
                    main
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.background)
    }

    @ViewBuilder private var main: some View {
        VStack(alignment: .leading, spacing: 24) {
            books
            recent
        }
    }

    @ViewBuilder private var books: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Bände")
                .font(.title2)
                .fontWeight(.semibold)
            if outline.books.isEmpty {
                Text("Diese Reihe hat noch keine Bände unter baende/.")
                    .foregroundStyle(.secondary)
            } else {
                LazyVGrid(
                    columns: [GridItem(.adaptive(minimum: 220), spacing: 12, alignment: .top)],
                    alignment: .leading, spacing: 12
                ) {
                    ForEach(outline.books, id: \.folder) { book in
                        BookCard(book: book, words: session.words(of: book)) {
                            if let chapter = session.entryChapter(of: book) { session.open(chapter) }
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder private var recent: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionTitle("Zuletzt bearbeitet")
            let rows = session.recentChapters
            if rows.isEmpty {
                Text("Noch kein Kapitel.")
                    .foregroundStyle(.secondary)
            } else {
                // Looked at again every minute, so "heute" turns into "gestern" after midnight.
                TimelineView(.everyMinute) { context in
                    VStack(spacing: 0) {
                        ForEach(rows) { row in
                            RecentRow(row: row, now: context.date) { session.open(row.chapter) }
                            Divider()
                        }
                    }
                }
                Text("Nach dem Änderungsdatum der Kapiteldateien, ohne das Umordnen auf diesem Mac.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    @ViewBuilder private var today: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionTitle("Heute")
            TimelineView(.everyMinute) { _ in
                DailyGoalCard(words: session.todayWords, goal: session.dailyGoal)
            }
        }
    }
}

/// Words as text of the overview.
enum OverviewText {
    /// "1 Wort", "41.300 Wörter".
    static func words(_ words: Int) -> String {
        words == 1 ? String(localized: "1 Wort") : String(localized: "\(words.formatted()) Wörter")
    }

    /// "55.143 von 90.000 Wörtern (61 %)"; without a goal as `words`.
    static func words(_ words: Int, goal: UInt64?) -> String {
        guard let goal, let percent = WritingGoal.percent(words: words, goal: goal) else {
            return Self.words(words)
        }
        return String(localized: "\(words.formatted()) von \(goal.formatted()) Wörtern (\(percent) %)")
    }

    /// "1 Kapitel", "12 Kapitel".
    static func chapters(_ count: Int) -> String {
        String(localized: "\(count) Kapitel")
    }

    /// "Erzählt 2026-05 bis 2026-06"; without story time that it is missing.
    static func storyTime(of book: BookOutline) -> String {
        guard let span = StoryTimeText.span(start: book.storyStart, end: book.storyEnd) else {
            return String(localized: "Erzählzeit nicht angegeben")
        }
        return String(localized: "Erzählt \(span)")
    }

    /// "heute 09:12", "gestern", else the date.
    static func when(_ date: Date, now: Date) -> String {
        switch RecentDay.kind(of: date, now: now) {
        case .today: String(localized: "heute \(date.formatted(date: .omitted, time: .shortened))")
        case .yesterday: String(localized: "gestern")
        case .earlier: date.formatted(date: .abbreviated, time: .omitted)
        }
    }
}

private struct SectionTitle: View {
    let title: LocalizedStringKey

    init(_ title: LocalizedStringKey) {
        self.title = title
    }

    var body: some View {
        Text(title)
            .font(.caption)
            .fontWeight(.semibold)
            .textCase(.uppercase)
            .foregroundStyle(.secondary)
    }
}

/// The frame of a card.
private struct CardFrame: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator))
            .contentShape(RoundedRectangle(cornerRadius: 10))
    }
}

/// One book: a click opens its chapter last worked on.
private struct BookCard: View {
    let book: BookOutline
    /// Its words as the files hold them now.
    let words: Int
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: 6) {
                Text(book.label)
                    .font(.headline)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                Text(OverviewText.storyTime(of: book))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                if let share = OverviewProgress.share(words: words, goal: book.wordGoal) {
                    ProgressView(value: share)
                        .accessibilityHidden(true)
                }
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    StatusChip(status: book.status)
                    Text(OverviewText.chapters(book.chapters.count))
                        .foregroundStyle(.secondary)
                }
                Text(OverviewText.words(words, goal: book.wordGoal))
                    .monospacedDigit()
                    .fixedSize(horizontal: false, vertical: true)
            }
            .modifier(CardFrame())
        }
        .buttonStyle(.plain)
        .disabled(book.chapters.isEmpty)
        .accessibilityElement(children: .combine)
        .help(book.chapters.isEmpty ? Text("Der Band hat noch kein Kapitel.") : Text("Zuletzt bearbeitetes Kapitel des Bandes öffnen"))
    }
}

/// `status` of a book; without one that it is missing.
private struct StatusChip: View {
    let status: BookStatus?

    var body: some View {
        Text(status?.label ?? String(localized: "ohne Status"))
            .font(.caption)
            .lineLimit(1)
            .padding(.horizontal, 8)
            .padding(.vertical, 2)
            .background(color.opacity(0.2), in: Capsule())
    }

    private var color: Color {
        switch status {
        case .finished: .green
        case .revision: .blue
        case .draft, .writing: .orange
        case .idea, .planning, .other, nil: .gray
        }
    }
}

/// One chapter last worked on: a click opens it.
private struct RecentRow: View {
    let row: SeriesSession.RecentChapter
    let now: Date
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                Text(verbatim: "\(row.bookLabel) · \(row.chapterLabel)")
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer(minLength: 8)
                Text(OverviewText.when(row.modified, now: now))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Text(OverviewText.words(row.words))
                    .monospacedDigit()
                    .lineLimit(1)
                    .frame(minWidth: 110, alignment: .trailing)
            }
            .padding(.vertical, 6)
            .padding(.horizontal, 4)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
    }
}

/// How far the daily goal is reached today.
private struct DailyGoalCard: View {
    let words: Int
    let goal: UInt64?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Tagesziel")
                .font(.headline)
            if let share = OverviewProgress.share(words: words, goal: goal) {
                ProgressView(value: share)
                    .accessibilityHidden(true)
                Text(OverviewText.words(words, goal: goal))
                    .monospacedDigit()
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                Text(OverviewText.words(words))
                    .monospacedDigit()
                Text("Kein Tagesziel gesetzt. Unter „Statistik“ lässt es sich setzen.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Text("Wörter, die heute beim Schreiben in Writer dazukamen oder wegfielen, auf allen Geräten.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .modifier(CardFrame())
        .accessibilityElement(children: .combine)
    }
}
