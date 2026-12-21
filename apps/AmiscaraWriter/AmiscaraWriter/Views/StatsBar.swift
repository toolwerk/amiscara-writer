import SwiftUI

/// The bar below the editor: the words of the open chapter and its book
/// (with the word goal), those written in this session and today (with the
/// daily goal). "Statistik" opens the goals and the history of the last days.
struct StatsBar: View {
    let session: SeriesSession
    @State private var showsPanel = false

    var body: some View {
        VStack(spacing: 0) {
            Divider()
            HStack(spacing: 6) {
                // Looked at again every minute, so "Heute" starts anew after midnight.
                TimelineView(.everyMinute) { _ in
                    Text(summary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
                Spacer(minLength: 8)
                Button("Statistik") { showsPanel.toggle() }
                    .buttonStyle(.plain)
                    .popover(isPresented: $showsPanel, arrowEdge: .top) {
                        StatsPanel(session: session)
                    }
            }
            .font(.callout)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .background(.bar)
    }

    /// "Kapitel 2.345 · Band 45.678 von 90.000 (51 %) · Sitzung +312 · Heute 520 von 1.000"
    private var summary: String {
        var parts: [String] = []
        if let words = session.chapterWords {
            parts.append(String(localized: "Kapitel \(words.formatted())"))
        }
        if let book = session.openBook {
            parts.append(String(localized: "Band \(StatsText.count(session.words(of: book), goal: book.wordGoal))"))
        }
        parts.append(String(localized: "Sitzung \(StatsText.signed(session.sessionWords))"))
        parts.append(String(localized: "Heute \(StatsText.count(session.todayWords, goal: session.dailyGoal))"))
        return parts.joined(separator: " · ")
    }
}

/// Numbers of the statistics as text, in the format of the Mac.
enum StatsText {
    /// "45.678", with a goal "45.678 von 90.000 (51 %)".
    static func count(_ words: Int, goal: UInt64?) -> String {
        guard let goal, let percent = WritingGoal.percent(words: words, goal: goal) else {
            return words.formatted()
        }
        return String(localized: "\(words.formatted()) von \(goal.formatted()) (\(percent) %)")
    }

    /// "+312", "-12" or "0".
    static func signed(_ words: Int) -> String {
        words > 0 ? "+\(words.formatted())" : words.formatted()
    }
}

/// Goals and history: the daily goal of the series, the word goal of a
/// book and the words written on each of the last days.
private struct StatsPanel: View {
    let session: SeriesSession
    @State private var dailyText = ""
    @State private var bookText = ""
    @State private var bookFolder: String?
    /// What the fields were last filled with; a field the author changed
    /// since keeps its text when the outline loads again.
    @State private var filledDaily = ""
    @State private var filledBook = ""

    private static let historyDays = 14

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            goals
            Divider()
            history
        }
        .padding(16)
        .frame(width: 380)
        .onAppear {
            bookFolder = session.openBook?.folder ?? session.outline?.books.first?.folder
            fillDaily(always: true)
            fillBook(always: true)
        }
        .onChange(of: session.outlineRevision) {
            fillDaily(always: false)
            fillBook(always: false)
        }
        .onChange(of: bookFolder) { fillBook(always: true) }
    }

    private var book: BookOutline? {
        bookFolder.flatMap { session.book(folder: $0) }
    }

    /// Shows the goals of the outline in the fields; without `always` only
    /// in a field that still holds what it was filled with, or the goal itself.
    private func fillDaily(always: Bool) {
        let goal = session.dailyGoal
        guard always || dailyText == filledDaily || WritingGoal.parse(dailyText) == Self.input(goal) else { return }
        dailyText = goal.map { String($0) } ?? ""
        filledDaily = dailyText
    }

    private func fillBook(always: Bool) {
        let goal = book?.wordGoal
        guard always || bookText == filledBook || WritingGoal.parse(bookText) == Self.input(goal) else { return }
        bookText = goal.map { String($0) } ?? ""
        filledBook = bookText
    }

    private static func input(_ goal: UInt64?) -> WritingGoal.Input {
        goal.map { .goal($0) } ?? .none
    }

    @ViewBuilder private var goals: some View {
        Text("Ziele")
            .font(.headline)
        if session.outline == nil {
            Text("Die Reihe ist nicht geladen, Ziele lassen sich gerade nicht ändern.")
                .foregroundStyle(.secondary)
        } else {
            GoalField(
                label: Text("Tagesziel"), text: $dailyText,
                current: session.dailyGoal, busy: session.isSettingGoal
            ) { goal in
                Task { await session.setDailyGoal(goal) }
            }
            if let books = session.outline?.books, !books.isEmpty {
                Picker("Band", selection: $bookFolder) {
                    ForEach(books, id: \.folder) { book in
                        Text(book.label).tag(Optional(book.folder))
                    }
                }
                if let book {
                    GoalField(
                        label: Text("Ziel-Umfang"), text: $bookText,
                        current: book.wordGoal, busy: session.isSettingGoal
                    ) { goal in
                        Task { await session.setBookGoal(goal, folder: book.folder) }
                    }
                    Text("Der Band hat \(StatsText.count(session.words(of: book), goal: book.wordGoal)) Wörter.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            Text("Leer heißt kein Ziel. Das Tagesziel steht in der reihe.yml, der Ziel-Umfang in der band.yml des Bandes.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if let error = session.goalError {
                Text(error)
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    @ViewBuilder private var history: some View {
        let days = session.writingLog.recent(Self.historyDays, until: Date())
        let goal = session.dailyGoal.flatMap { $0 > 0 ? $0 : nil }
        // The longest bar is the best day, or the goal if no day reached it.
        let scale = max(days.map(\.words).max() ?? 0, Int(clamping: goal ?? 0), 1)
        Text("Verlauf der letzten \(Self.historyDays) Tage")
            .font(.headline)
        Text("Wörter, die beim Schreiben in Writer dazukamen oder wegfielen, auf allen Geräten. Sie stehen im Reihenordner unter „schreibverlauf“.")
            .font(.caption)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 4) {
            ForEach(days, id: \.date) { day in
                GridRow {
                    Text(day.date.formatted(.dateTime.weekday(.abbreviated).day().month(.twoDigits)))
                        .monospacedDigit()
                    DayBar(
                        share: Double(max(day.words, 0)) / Double(scale),
                        reached: goal.map { day.words >= Int(clamping: $0) } ?? false)
                    Text(day.words.formatted())
                        .monospacedDigit()
                        .gridColumnAlignment(.trailing)
                }
                .accessibilityElement(children: .combine)
            }
        }
        .font(.callout)
    }
}

/// A goal in words with its field: Return or "Setzen" writes it.
private struct GoalField: View {
    let label: Text
    @Binding var text: String
    let current: UInt64?
    let busy: Bool
    let set: (UInt64?) -> Void

    private var input: WritingGoal.Input {
        WritingGoal.parse(text)
    }

    /// The goal to write; `nil` if the field holds the goal already or no number.
    private var change: UInt64?? {
        switch input {
        case .invalid: return nil
        case .none: return current == nil ? nil : .some(nil)
        case .goal(let goal): return current == goal ? nil : .some(goal)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                label
                    .frame(width: 96, alignment: .leading)
                TextField(text: $text, prompt: Text("kein Ziel")) { label }
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                    .multilineTextAlignment(.trailing)
                    .onSubmit(apply)
                Text("Wörter")
                    .foregroundStyle(.secondary)
                Button("Setzen", action: apply)
                    .disabled(busy || change == nil)
            }
            if input == .invalid {
                Text("Eine ganze Zahl ab 0, höchstens \(WritingGoal.maximum.formatted()).")
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
    }

    private func apply() {
        guard !busy, let change else { return }
        set(change)
    }
}

/// The bar of one day in the history.
private struct DayBar: View {
    /// From 0 to 1.
    let share: Double
    let reached: Bool

    var body: some View {
        GeometryReader { proxy in
            RoundedRectangle(cornerRadius: 2)
                .fill(reached ? Color.accentColor : Color.secondary.opacity(0.5))
                .frame(width: max(proxy.size.width * min(max(share, 0), 1), share > 0 ? 2 : 0))
        }
        .frame(height: 8)
        .frame(maxWidth: .infinity)
    }
}
