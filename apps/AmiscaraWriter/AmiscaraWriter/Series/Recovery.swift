import Foundation

/// Text of a chapter that could not be written to its file, kept on this
/// Mac until it is saved, put aside as a copy or discarded. After a crash
/// or a forced quit the window of the series offers it again, or the start
/// window if the series folder is gone (`OrphanedTexts`).
///
/// Foundation only, so `scripts/app-logic-test.sh` tests it without the app.
struct RecoveryEntry: Codable, Equatable, Sendable {
    /// The series folder, as `RecoveryStore.key` names it.
    let series: String
    let bookFolder: String
    let file: String
    let text: String
    let savedAt: Date
}

/// An entry found in the store, with the name of its file.
struct RecoveryFind: Equatable, Sendable, Identifiable {
    let name: String
    let entry: RecoveryEntry

    var id: String { name }
}

/// Keeps the entries in a folder under Application Support, one file per
/// chapter and window that wrote it (`run`), so a text found from an
/// earlier run is never replaced by a newer one of the same chapter.
/// Nothing of it lies in the series folder: that folder may be the reason
/// the text could not be saved.
final class RecoveryStore: Sendable {
    static let shared = RecoveryStore(folder: RecoveryStore.defaultFolder)

    /// `nil`: nothing is kept and nothing found.
    private let folder: URL?

    /// `~/Library/Application Support/AmiscaraWriter/wiederherstellung`.
    static var defaultFolder: URL? {
        // Next to the writing log.
        WritingLogStore.defaultFile?.deletingLastPathComponent()
            .appendingPathComponent("wiederherstellung", isDirectory: true)
    }

    init(folder: URL?) {
        self.folder = folder
    }

    /// The folder a path leads to, so a link to a series counts as the series.
    static func key(_ path: String) -> String {
        WritingLogStore.key(path)
    }

    /// A new name for the files one window writes.
    static func newRun() -> String {
        String(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(12)).lowercased()
    }

    /// Start of the file name of a chapter: a hash of series, book and
    /// file, so no path of the author shows in a file name.
    static func prefix(series: String, bookFolder: String, file: String) -> String {
        // FNV-1a, 64 bit.
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in "\(series)\n\(bookFolder)\n\(file)".utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        let hex = String(hash, radix: 16)
        return String(repeating: "0", count: 16 - hex.count) + hex
    }

    /// Whether `name` is the name of one folder or file, not a way elsewhere.
    static func isPlainName(_ name: String) -> Bool {
        !name.isEmpty && name != "." && name != ".." && !name.contains("/") && !name.contains("\0")
    }

    /// More than any chapter holds; larger files are not read.
    static let maxBytes = 32 * 1024 * 1024

    /// The content of the plain file at `url`, `nil` for a link, a folder
    /// or a file larger than `maxBytes`: what lies in the store is data
    /// from disk and is never followed elsewhere.
    static func plainFile(at url: URL) -> Data? {
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: url.path),
            attributes[.type] as? FileAttributeType == .typeRegular,
            let size = attributes[.size] as? NSNumber, size.intValue <= maxBytes
        else { return nil }
        return try? Data(contentsOf: url)
    }

    /// Whether the manuscript of the book `bookFolder` lies in the series
    /// at `seriesPath` itself: a plain name, and neither the book nor its
    /// folder `manuskript` a link that leads elsewhere. Folders that are
    /// not there lead nowhere.
    static func bookLiesInSeries(_ bookFolder: String, seriesPath: String) -> Bool {
        guard isPlainName(bookFolder) else { return false }
        let book = URL(fileURLWithPath: key(seriesPath), isDirectory: true)
            .appendingPathComponent("baende")
            .appendingPathComponent(bookFolder)
        // Each on its own: a path whose end is not there is not resolved.
        return [book, book.appendingPathComponent("manuskript")].allSatisfy {
            $0.resolvingSymlinksInPath().standardizedFileURL.path == $0.standardizedFileURL.path
        }
    }

    private static func fileName(_ entry: RecoveryEntry, run: String) -> String? {
        guard isPlainName(run), run.allSatisfy({ $0.isLetter || $0.isNumber }) else { return nil }
        return prefix(series: entry.series, bookFolder: entry.bookFolder, file: entry.file) + "-" + run + ".json"
    }

    /// Writes `entry` in place of an older one of the same chapter and `run`.
    /// `false` if it could not be written.
    @discardableResult
    func keep(_ entry: RecoveryEntry, run: String) -> Bool {
        guard let folder, let name = Self.fileName(entry, run: run) else { return false }
        do {
            // Only the author reads the text kept here.
            try FileManager.default.createDirectory(
                at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            // Also a folder that was there before, e.g. from a backup.
            try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path)
            let encoder = JSONEncoder()
            encoder.dateEncodingStrategy = .iso8601
            let target = folder.appendingPathComponent(name)
            try encoder.encode(entry).write(to: target, options: .atomic)
            try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: target.path)
            return true
        } catch {
            return false
        }
    }

    /// Removes what `run` kept for a chapter; nothing there is fine.
    func drop(series: String, bookFolder: String, file: String, run: String) {
        let entry = RecoveryEntry(series: series, bookFolder: bookFolder, file: file, text: "", savedAt: Date())
        guard let folder, let name = Self.fileName(entry, run: run) else { return }
        try? FileManager.default.removeItem(at: folder.appendingPathComponent(name))
    }

    /// Removes an entry found before; gone already is fine.
    func drop(_ find: RecoveryFind) {
        try? remove(find)
    }

    /// Like `drop(_:)`, for a step of the author that has to say why it failed.
    func remove(_ find: RecoveryFind) throws {
        guard let folder, Self.isPlainName(find.name) else { return }
        do {
            try FileManager.default.removeItem(at: folder.appendingPathComponent(find.name))
        } catch CocoaError.fileNoSuchFile {}
    }

    /// The entries of the series in the folder at `path`, oldest first.
    /// Files that are not understood, links and files larger than
    /// `maxBytes` are skipped and stay, and so are entries whose book or
    /// file is not a plain name: the file is data from disk and must not
    /// lead to a place outside the series.
    ///
    /// An entry also belongs to the series if its own path leads there by
    /// now: the folder was renamed only in upper and lower case, or a link
    /// lies in its old place.
    func entries(forSeriesAt path: String) -> [RecoveryFind] {
        let series = Self.key(path)
        return allEntries().filter { $0.entry.series == series || Self.key($0.entry.series) == series }
    }

    /// The entries whose series is gone, oldest first: no folder with a
    /// `reihe.yml` at their path, so no window can offer them. The series
    /// `openSeries` have a window that still keeps its copies itself.
    func orphans(openSeries: [String]) -> [RecoveryFind] {
        let open = Set(openSeries.map(Self.key))
        return allEntries().filter { find in
            let series = Self.key(find.entry.series)
            var isFolder: ObjCBool = false
            let hasFile = FileManager.default.fileExists(atPath: series + "/reihe.yml", isDirectory: &isFolder)
            return !open.contains(series) && !open.contains(find.entry.series)
                && (!hasFile || isFolder.boolValue)
        }
    }

    /// Every entry `entries(forSeriesAt:)` would take for its series, oldest first.
    private func allEntries() -> [RecoveryFind] {
        guard let folder,
            let names = try? FileManager.default.contentsOfDirectory(atPath: folder.path)
        else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        var found: [RecoveryFind] = []
        for name in names where name.hasSuffix(".json") {
            guard let data = Self.plainFile(at: folder.appendingPathComponent(name)),
                let entry = try? decoder.decode(RecoveryEntry.self, from: data),
                Self.isPlainName(entry.bookFolder), Self.isPlainName(entry.file),
                // A file under another name is not one of the store.
                name.hasPrefix(Self.prefix(series: entry.series, bookFolder: entry.bookFolder, file: entry.file) + "-")
            else { continue }
            found.append(RecoveryFind(name: name, entry: entry))
        }
        return found.sorted { ($0.entry.savedAt, $0.name) < ($1.entry.savedAt, $1.name) }
    }
}

/// When a text is kept for recovery and when the kept one goes.
enum RecoveryRule {
    /// Whether the text in the editor needs a copy on this Mac: saving
    /// stopped or failed, and the file does not hold the text. In all other
    /// phases the chapter saves itself within seconds.
    static func needsCopy(phase: ChapterSavePhase, text: String, fileText: String) -> Bool {
        switch phase {
        case .missing: true
        case .conflict, .failed: text != fileText
        case .clean, .dirty, .saving, .replacing: false
        }
    }

    /// Whether the copy of the open chapter is no longer needed: the file
    /// holds everything typed.
    static func isSettled(phase: ChapterSavePhase, hasUnsavedInput: Bool) -> Bool {
        phase == .clean && !hasUnsavedInput
    }

    /// Whether a save that went through leaves the copy of the open chapter
    /// without use: the file holds the saved text, which is newer than the
    /// copy, unless saving stopped again meanwhile.
    static func isSuperseded(phase: ChapterSavePhase) -> Bool {
        switch phase {
        case .clean, .dirty, .saving, .replacing: true
        case .conflict, .missing, .failed: false
        }
    }

    /// Whether an entry found at the start says nothing new: the chapter
    /// file holds the same text. `fileText` is `nil` if the file is not
    /// there or not readable; the entry is then all that is left.
    static func isObsolete(_ entry: RecoveryEntry, fileText: String?) -> Bool {
        guard let fileText else { return false }
        return normalized(fileText) == normalized(entry.text)
    }

    /// The name of the volume the folder at `path` lies on, if it is not
    /// connected right now; `nil` for a folder elsewhere.
    static func missingVolume(
        of path: String, exists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> String? {
        let parts = path.split(separator: "/", omittingEmptySubsequences: true)
        guard path.hasPrefix("/"), parts.count > 1, parts[0] == "Volumes", !exists("/Volumes/\(parts[1])")
        else { return nil }
        return String(parts[1])
    }

    /// The file name offered to save the text of `entry` elsewhere: not that
    /// of the chapter, so it is not replaced by mistake.
    static func suggestedName(for entry: RecoveryEntry) -> String {
        (entry.file as NSString).deletingPathExtension + "-notkopie.md"
    }

    /// Without byte order mark, as the editor holds a text.
    private static func normalized(_ text: String) -> String {
        text.hasPrefix("\u{feff}") ? String(text.dropFirst()) : text
    }
}

/// Which of the series open at the last quit can be opened again.
enum RestorePlan {
    /// `paths` in their order, split by `exists`; a path counts once.
    static func split(_ paths: [String], exists: (String) -> Bool) -> (open: [String], gone: [String]) {
        var open: [String] = []
        var gone: [String] = []
        for path in paths where !open.contains(path) && !gone.contains(path) {
            if exists(path) {
                open.append(path)
            } else {
                gone.append(path)
            }
        }
        return (open, gone)
    }
}
