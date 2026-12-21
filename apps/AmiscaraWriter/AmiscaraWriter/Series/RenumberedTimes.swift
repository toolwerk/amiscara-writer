import Foundation
import OSLog

/// When chapters were worked on before they only got a new number.
///
/// Reordering writes the files of renumbered chapters anew, and they get a
/// new time, so a synchronization by time takes the number over. The overview
/// shows the time from before as long as the file has exactly the time the
/// reordering left. Foundation only, so `scripts/app-logic-test.sh` tests the
/// rules without the app.
struct RenumberedTimes: Equatable, Sendable {
    struct Times: Codable, Equatable, Sendable {
        /// When the chapter was last worked on.
        let worked: Date
        /// The time of the file since the reordering.
        let written: Date

        enum CodingKeys: String, CodingKey {
            case worked = "bearbeitet"
            case written = "umnummeriert"
        }
    }

    private(set) var chapters: [ChapterRef: Times] = [:]

    init(chapters: [ChapterRef: Times] = [:]) {
        self.chapters = chapters
    }

    /// Chapters got the new names `names`, all at once: their times follow.
    /// A time left at a name a chapter gets now belonged to another file.
    mutating func follow(_ names: ChapterNames) {
        guard !names.isEmpty else { return }
        var moved: [ChapterRef: Times] = [:]
        for (old, new) in names { moved[new] = chapters[old] }
        let taken = Set(names.keys).union(names.values)
        chapters = chapters.filter { !taken.contains($0.key) }.merging(moved) { $1 }
    }

    /// `chapter` was written anew for its number: `before` is the time its
    /// file had, `after` the one it has since. After an earlier reordering
    /// and nothing in between, the time from before that one stays.
    mutating func add(_ chapter: ChapterRef, before: Date, after: Date) {
        let earlier = chapters[chapter]
        let worked = earlier?.written == before ? earlier?.worked : nil
        chapters[chapter] = Times(worked: worked ?? before, written: after)
    }

    /// When `chapter` was last worked on, if its file last changed at `modified`.
    func shown(_ chapter: ChapterRef, modified: Date?) -> Date? {
        guard let modified, let times = chapters[chapter], times.written == modified else { return modified }
        return times.worked
    }

    /// Forgets the chapters whose files changed since; `modified` are the
    /// times of the files as just read. A file without a time says nothing.
    mutating func prune(_ modified: [ChapterRef: Date]) {
        chapters = chapters.filter { chapter, times in modified[chapter].map { $0 == times.written } ?? true }
    }
}

/// Keeps `RenumberedTimes` on this Mac, by the path of the series. What is
/// lost here only moves a chapter in a list, so nothing waits for it and no
/// error is shown.
@MainActor
final class RenumberedStore {
    static let shared = RenumberedStore(file: defaultFile)

    /// `~/Library/Application Support/AmiscaraWriter/umnummeriert.json`.
    nonisolated static var defaultFile: URL? {
        WritingLogStore.defaultFile?.deletingLastPathComponent().appendingPathComponent("umnummeriert.json")
    }

    private struct Entry: Codable {
        let book: String
        let file: String
        let times: RenumberedTimes.Times

        enum CodingKeys: String, CodingKey {
            case book = "band"
            case file = "datei"
            case times = "zeiten"
        }
    }

    private struct Content: Codable {
        var version = 1
        var series: [String: [Entry]] = [:]

        enum CodingKeys: String, CodingKey {
            case version
            case series = "reihen"
        }
    }

    /// `nil`: the times only live as long as the app runs.
    private let file: URL?
    private var series: [String: RenumberedTimes] = [:]
    private let log = Logger(subsystem: "net.staude.amiscara.writer", category: "reorder")

    /// A file that is missing or not understood counts as empty and is
    /// replaced by the next reordering.
    init(file: URL?) {
        self.file = file
        guard let file, let data = try? Data(contentsOf: file),
            let content = try? JSONDecoder().decode(Content.self, from: data), content.version == 1
        else { return }
        series = content.series.mapValues { entries in
            RenumberedTimes(chapters: Dictionary(
                entries.map { (ChapterRef(bookFolder: $0.book, file: $0.file), $0.times) },
                uniquingKeysWith: { first, _ in first }))
        }
    }

    func times(forSeriesAt path: String) -> RenumberedTimes {
        // Asked for every book drawn: without times, spare the look at the disk.
        series.isEmpty ? RenumberedTimes() : series[WritingLogStore.key(path)] ?? RenumberedTimes()
    }

    /// Changes the times of the series and writes them if they are others then.
    func change(forSeriesAt path: String, _ change: (inout RenumberedTimes) -> Void) {
        let before = times(forSeriesAt: path)
        var after = before
        change(&after)
        guard after != before else { return }
        series[WritingLogStore.key(path)] = after.chapters.isEmpty ? nil : after
        write()
    }

    private func write() {
        guard let file else { return }
        let content = Content(series: series.mapValues { times in
            times.chapters
                .map { Entry(book: $0.key.bookFolder, file: $0.key.file, times: $0.value) }
                .sorted { ($0.book, $0.file) < ($1.book, $1.file) }
        })
        do {
            try FileManager.default.createDirectory(
                at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(content).write(to: file, options: .atomic)
        } catch {
            log.error("Zeiten umnummerierter Kapitel nicht gesichert: \(error.localizedDescription, privacy: .public)")
        }
    }
}
