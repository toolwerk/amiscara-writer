import Foundation

/// Rules of the series overview: the story time of a book as text, the
/// chapters last worked on, and how far a goal is reached as a bar.
/// Foundation only, so `scripts/app-logic-test.sh` tests them without the
/// app; `SeriesSession` and `SeriesOverviewView` use them.

/// `erzaehlzeit` of a book as text, in the words of `band.yml`.
enum StoryTimeText {
    /// "2026-05 bis 2026-06"; the same on both ends once, with only one end
    /// "ab 2026-05" or "bis 2026-06"; `nil` if nothing is written.
    static func span(start: String?, end: String?) -> String? {
        let start = filled(start)
        let end = filled(end)
        switch (start, end) {
        case (nil, nil): return nil
        case (let start?, nil): return String(localized: "ab \(start)")
        case (nil, let end?): return String(localized: "bis \(end)")
        case (let start?, let end?):
            return start == end ? start : String(localized: "\(start) bis \(end)")
        }
    }

    private static func filled(_ text: String?) -> String? {
        guard let trimmed = text?.trimmingCharacters(in: .whitespacesAndNewlines), !trimmed.isEmpty else {
            return nil
        }
        return trimmed
    }
}

/// The chapters last worked on, by the time their files were last changed.
enum RecentChapters {
    /// Rows of "Zuletzt bearbeitet".
    static let limit = 5

    /// A chapter and when its file was last changed; `nil` if nobody knows.
    struct Candidate: Equatable, Sendable {
        let chapter: ChapterRef
        let modified: Date?
    }

    /// The `limit` candidates changed last, newest first. Candidates without
    /// a time stay out; of two with the same time the earlier in
    /// `candidates` (the order of the outline) comes first.
    static func newest(_ candidates: [Candidate], limit: Int = RecentChapters.limit) -> [Candidate] {
        let dated = candidates.enumerated().compactMap { index, candidate in
            candidate.modified.map { (index: index, candidate: candidate, modified: $0) }
        }
        let sorted = dated.sorted {
            $0.modified != $1.modified ? $0.modified > $1.modified : $0.index < $1.index
        }
        return sorted.prefix(max(limit, 0)).map(\.candidate)
    }

    /// The chapter a book opens with from its card: the one changed last,
    /// without any time the first; `nil` for a book without chapters.
    static func entry(of chapters: [Candidate]) -> ChapterRef? {
        newest(chapters, limit: 1).first?.chapter ?? chapters.first?.chapter
    }

    /// The times of the outline with those of chapters saved in the window
    /// since: a save here is newer than what the outline read.
    static func time(of chapter: ChapterRef, outline: Date?, saved: [ChapterRef: Date]) -> Date? {
        guard let saved = saved[chapter] else { return outline }
        guard let outline else { return saved }
        return max(saved, outline)
    }

    /// The times of saves that still count after the outline was loaded
    /// again from `loadStart` on: a save before is in the times the outline
    /// read, only one since may be newer than them. So a time never stays
    /// with a file name that means another chapter by now.
    static func kept(_ saved: [ChapterRef: Date], afterLoadFrom loadStart: Date) -> [ChapterRef: Date] {
        saved.filter { $0.value >= loadStart }
    }

    /// The times of saves after files of the book `bookFolder` got the new
    /// names `names` (reordering): each time follows its chapter, so a file
    /// that takes the old name of another does not inherit its time.
    static func renamed(
        _ saved: [ChapterRef: Date], inBook bookFolder: String, _ names: [String: String]
    ) -> [ChapterRef: Date] {
        guard !names.isEmpty else { return saved }
        return Dictionary(
            saved.map { ($0.key.renamed(inBook: bookFolder, names), $0.value) },
            uniquingKeysWith: max)
    }
}

/// How long ago a chapter was changed, as far as the list tells it apart.
enum RecentDay: Equatable, Sendable {
    case today
    case yesterday
    case earlier

    /// A time after `now` (a clock that was wrong, a file from another
    /// machine) counts as today.
    static func kind(of date: Date, now: Date, calendar: Calendar = WritingDay.calendar) -> RecentDay {
        let today = calendar.startOfDay(for: now)
        if date >= today { return .today }
        guard let yesterday = calendar.date(byAdding: .day, value: -1, to: today) else { return .earlier }
        return date >= yesterday ? .yesterday : .earlier
    }
}

/// The filled share of a bar towards a goal.
enum OverviewProgress {
    /// From 0 to 1; `nil` without a goal or with the goal 0.
    static func share(words: Int, goal: UInt64?) -> Double? {
        guard let goal, goal > 0 else { return nil }
        return min(Double(max(words, 0)) / Double(goal), 1)
    }
}
