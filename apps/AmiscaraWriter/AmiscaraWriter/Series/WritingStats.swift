import Foundation

/// Rules of the statistics: the words written per day and session, the
/// goals and how far they are reached. Foundation only, so
/// `scripts/app-logic-test.sh` tests them without the app; `SeriesSession`
/// counts with them, `WritingLogStore` keeps the days.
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

    /// The sum of several logs, with every day: the days of one must not push
    /// out those of another.
    init(sumOf logs: [[String: Int]]) {
        for log in logs {
            days.merge(log) { Self.sum($0, $1) }
        }
    }

    /// Never traps or turns round on a file someone filled with huge numbers.
    private static func sum(_ a: Int, _ b: Int) -> Int {
        let (sum, overflow) = a.addingReportingOverflow(b)
        return overflow ? (a > 0 ? .max : .min) : sum
    }

    func words(on day: String) -> Int {
        days[day] ?? 0
    }

    /// Adds the balance of a save to `day`.
    mutating func add(_ delta: Int, on day: String) {
        guard delta != 0 else { return }
        days[day] = Self.sum(days[day] ?? 0, delta)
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

/// The file of `WritingLogStore`: what is not in the series folders yet, by
/// the path of the series. Version 1 kept the whole log in `reihen`; it reads
/// as days not yet in the folder, which is what they are. Version 2 had one
/// id for this Mac in all series (`geraet`), see `giveEachSeriesItsID`.
struct WritingLogFile: Codable, Equatable, Sendable {
    static let currentVersion = 3

    /// Days on their way into the series folder.
    struct Booking: Codable, Equatable, Sendable {
        /// Tells whether the folder knows it already.
        let id: String
        /// The id this Mac books it under. It stays as long as the folder has
        /// a file of it: under another one a booking already done would count twice.
        var device: String?
        let days: WritingLog

        enum CodingKeys: String, CodingKey {
            case id = "kennung"
            case device = "geraet"
            case days = "tage"
        }
    }

    var version = Self.currentVersion
    /// The random id of this Mac in each series, the name of its file in the
    /// folder there; none before the first booking. Never the same in two
    /// series: they would show that they come from one Mac.
    var devices: [String: String] = [:]
    /// The id of version 2, the same in all series.
    private var sharedDevice: String?
    var series: [String: WritingLog] = [:]
    var bookings: [String: Booking] = [:]

    enum CodingKeys: String, CodingKey {
        case version
        case devices = "geraete"
        case sharedDevice = "geraet"
        case series = "reihen"
        case bookings = "buchungen"
    }

    init() {}

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        version = try values.decode(Int.self, forKey: .version)
        devices = try values.decodeIfPresent([String: String].self, forKey: .devices) ?? [:]
        sharedDevice = try values.decodeIfPresent(String.self, forKey: .sharedDevice)
        series = try values.decode([String: WritingLog].self, forKey: .series)
        bookings = try values.decodeIfPresent([String: Booking].self, forKey: .bookings) ?? [:]
    }

    /// Brings the file to the current version. A booking on its way keeps the
    /// shared id, it may be in the folder already; after that nothing is
    /// written under it. The files that have it stay in the series
    /// folders and count as those of another device.
    mutating func giveEachSeriesItsID() {
        for (key, booking) in bookings where booking.device == nil {
            bookings[key]?.device = sharedDevice
        }
        sharedDevice = nil
        version = Self.currentVersion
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

/// Books what is written in one series window: the words of the open
/// chapter from save to save, the balance of the session, and the words of
/// every chapter read or saved since the outline was last loaded, so a book
/// counts them as their files hold them now.
struct WordBooking: Equatable, Sendable {
    /// The words written since the window opened; negative if more went than came.
    private(set) var session = 0
    private var tracker = ChapterWordTracker()
    /// Key of the open chapter.
    private var open: String?
    /// The version from outside on its way into the editor, until the surface answers.
    private var replacingWith: String?
    /// Words of chapters as their files hold them, newer than the outline.
    private var known: [String: Int] = [:]

    /// The words of the open chapter as its file holds them.
    var chapterWords: Int? { tracker.words }

    static func key(bookFolder: String, file: String) -> String {
        "\(bookFolder)/\(file)"
    }

    /// The chapter `key` was read with `words`, or a version from outside
    /// taken into the editor: nothing was written.
    mutating func loaded(chapter key: String?, words: Int) {
        open = key
        replacingWith = nil
        tracker.loaded(words: words)
        if let key { known[key] = words }
    }

    /// The app wrote the open chapter with `words`: returns what came or
    /// went since the state before, already added to the session.
    mutating func saved(words: Int) -> Int {
        let delta = tracker.saved(words: words)
        if let open { known[open] = words }
        session += delta
        return delta
    }

    /// The version from outside, `text`, goes into the editor. Its words
    /// only count as the state of the file once the surface shows it
    /// (`tookOutside`): input in between makes it a conflict, and keeping
    /// the own version then must count against the state before.
    mutating func replacing(with text: String) {
        replacingWith = text
    }

    /// The surface reported `text`: whether that is the version from
    /// outside it was to take. The caller then counts it with `loaded`.
    mutating func tookOutside(_ text: String) -> Bool {
        guard let outside = replacingWith else { return false }
        replacingWith = nil
        return outside == text
    }

    /// The chapter was closed. What is known of its words stays.
    mutating func closed() {
        tracker.closed()
        open = nil
        replacingWith = nil
    }

    /// The outline was loaded again and counts every file anew; only the
    /// open chapter keeps its count, the editor may be ahead of the outline.
    mutating func outlineLoaded() {
        known = [:]
        if let open, let words = tracker.words { known[open] = words }
    }

    /// The words of the book in `folder`: the sum of its chapters as the
    /// outline counted them, with the newer count of every chapter read or
    /// saved since.
    func bookWords(folder: String, chapters: [(file: String, words: UInt64)]) -> Int {
        chapters.reduce(0) { sum, chapter in
            let words = chapterWords(folder: folder, file: chapter.file, outline: chapter.words)
            return sum.addingReportingOverflow(words).partialValue
        }
    }

    /// The words of one chapter: as the outline counted them (`outline`),
    /// or the newer count if it was read or saved since. Never negative.
    func chapterWords(folder: String, file: String, outline: UInt64) -> Int {
        max(known[Self.key(bookFolder: folder, file: file)] ?? Int(clamping: outline), 0)
    }
}

/// Goals in words: the daily goal of a series and the word goal of a book.
enum WritingGoal {
    /// The largest goal the fields take.
    static let maximum: UInt64 = 100_000_000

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
}
