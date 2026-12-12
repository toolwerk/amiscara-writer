import Foundation

/// Rules of the statistics: the words written per day and session, the
/// goals and how far they are reached. Foundation only, so
/// `scripts/app-logic-test.sh` tests them without the app; `SeriesSession`
/// counts with them, `WritingLogStore` keeps the days on this Mac.
///
/// "Written" is the balance of the words of the manuscript text between two
/// saves of a chapter in the app: new words add, deleted ones take away. A
/// version from outside counts for nobody.

/// The calendar days of the statistics, as keys `JJJJ-MM-TT` in local time.
enum WritingDay {
    /// Gregorian in the time zone of the Mac, whatever calendar the author uses.
    static var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        return calendar
    }

    static func key(for date: Date, calendar: Calendar = WritingDay.calendar) -> String {
        let parts = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }

    /// The last `count` days up to the day of `date`, newest first.
    static func recent(_ count: Int, until date: Date, calendar: Calendar = WritingDay.calendar) -> [Date] {
        let start = calendar.startOfDay(for: date)
        return (0..<max(count, 0)).compactMap { calendar.date(byAdding: .day, value: -$0, to: start) }
    }
}

/// The words written in one series, day by day.
struct WritingLog: Codable, Equatable, Sendable {
    /// Days kept per series; older ones go when a new day comes.
    static let keptDays = 400

    /// Balance of the words per day, key as `WritingDay.key`.
    private(set) var days: [String: Int] = [:]

    init(days: [String: Int] = [:]) {
        self.days = days
        trim()
    }

    func words(on day: String) -> Int {
        days[day] ?? 0
    }

    /// Adds the balance of a save to `day`.
    mutating func add(_ delta: Int, on day: String) {
        guard delta != 0 else { return }
        // Never trap on a file someone filled with huge numbers.
        days[day] = (days[day] ?? 0).addingReportingOverflow(delta).partialValue
        trim()
    }

    private mutating func trim() {
        guard days.count > Self.keptDays else { return }
        for day in days.keys.sorted().dropLast(Self.keptDays) {
            days[day] = nil
        }
    }
}

/// One row of the history.
struct DayWords: Equatable, Sendable {
    let date: Date
    let words: Int
}

extension WritingLog {
    /// The last `count` days up to `date`, newest first; days without writing have 0.
    func recent(_ count: Int, until date: Date, calendar: Calendar = WritingDay.calendar) -> [DayWords] {
        WritingDay.recent(count, until: date, calendar: calendar).map {
            DayWords(date: $0, words: words(on: WritingDay.key(for: $0, calendar: calendar)))
        }
    }
}

/// The file of `WritingLogStore`: the log of every series by its folder.
struct WritingLogFile: Codable, Equatable, Sendable {
    var version = 1
    var series: [String: WritingLog] = [:]

    enum CodingKeys: String, CodingKey {
        case version
        case series = "reihen"
    }
}

/// Follows the words of the open chapter from save to save.
struct ChapterWordTracker: Equatable, Sendable {
    /// The words of the chapter as the file holds them; `nil` without a chapter.
    private(set) var words: Int?

    /// A chapter was read, or a version from outside taken: nothing written.
    mutating func loaded(words: Int) {
        self.words = words
    }

    /// The chapter was saved with `words`: returns what was written since
    /// the state before, negative if words went.
    mutating func saved(words: Int) -> Int {
        let delta = words - (self.words ?? words)
        self.words = words
        return delta
    }

    mutating func closed() {
        words = nil
    }
}

/// Goals in words: the daily goal of a series and the word goal of a book.
enum WritingGoal {
    /// The largest goal the fields take.
    static let maximum: UInt64 = 100_000_000

    /// How far `words` reach `goal`, from 0 to 1; `nil` without a goal (also 0).
    static func progress(words: Int, goal: UInt64?) -> Double? {
        guard let goal, goal > 0 else { return nil }
        return min(max(Double(words), 0) / Double(goal), 1)
    }

    /// Whole percent of `goal`, rounded down and not capped, so 100 only
    /// shows when the goal is reached; `nil` without a goal.
    static func percent(words: Int, goal: UInt64?) -> Int? {
        guard let goal, goal > 0 else { return nil }
        // A huge count from a damaged file must not trap in the conversion.
        let percent = (Double(max(words, 0)) / Double(goal) * 100).rounded(.down)
        return Int(exactly: percent) ?? Int.max
    }

    /// What the author typed into a goal field.
    enum Input: Equatable {
        /// Empty: no goal.
        case none
        case goal(UInt64)
        /// No whole number from 0 to `maximum`.
        case invalid
    }

    /// Reads a goal field: digits, with blanks, `.` or `'` between groups of
    /// thousands (`90.000`).
    static func parse(_ text: String) -> Input {
        let separators: Set<Character> = [" ", "\u{a0}", "\u{202f}", ".", "'", "’"]
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return .none }
        guard let first = trimmed.first, let last = trimmed.last,
            !separators.contains(first), !separators.contains(last)
        else { return .invalid }
        let digits = trimmed.filter { !separators.contains($0) }
        guard digits.allSatisfy({ $0.isASCII && $0.isNumber }),
            let value = UInt64(digits), value <= maximum
        else { return .invalid }
        return .goal(value)
    }

    /// The words of a book: the sum of its chapters as the outline counted
    /// them, with the count of the open chapter in place of its own.
    static func bookWords(chapters: [(file: String, words: UInt64)], open: (file: String, words: Int)?) -> Int {
        chapters.reduce(0) { sum, chapter in
            if let open, open.file == chapter.file { return sum + max(open.words, 0) }
            return sum + Int(clamping: chapter.words)
        }
    }
}
