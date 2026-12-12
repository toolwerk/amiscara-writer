import Foundation
import OSLog

/// Keeps the words written per day (`WritingLog`) for every series on this
/// Mac, in one file under Application Support. Nothing of it lies in the
/// series folder.
@MainActor
final class WritingLogStore {
    static let shared = WritingLogStore(file: WritingLogStore.defaultFile)

    private let file: URL?
    private var content: WritingLogFile
    private let log = Logger(subsystem: "net.staude.amiscara.writer", category: "stats")

    /// `~/Library/Application Support/AmiscaraWriter/schreibverlauf.json`.
    static var defaultFile: URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("AmiscaraWriter", isDirectory: true)
            .appendingPathComponent("schreibverlauf.json")
    }

    /// Without `file` the days only live as long as the app runs.
    init(file: URL?) {
        self.file = file
        content = WritingLogFile()
        guard let file, let data = try? Data(contentsOf: file) else { return }
        do {
            content = try JSONDecoder().decode(WritingLogFile.self, from: data)
        } catch {
            // Never write over a file that is not understood: it is put aside.
            let aside = file.deletingLastPathComponent().appendingPathComponent("schreibverlauf-unlesbar.json")
            try? FileManager.default.removeItem(at: aside)
            try? FileManager.default.moveItem(at: file, to: aside)
            log.error("Schreibverlauf nicht lesbar, beiseitegelegt: \(error.localizedDescription, privacy: .public)")
        }
    }

    /// The days of the series in the folder at `path`.
    func log(forSeriesAt path: String) -> WritingLog {
        content.series[Self.key(path)] ?? WritingLog()
    }

    /// Adds the balance of a save to `day` of the series and writes the file.
    /// Returns the days of the series after it.
    @discardableResult
    func add(_ delta: Int, on day: String, forSeriesAt path: String) -> WritingLog {
        let key = Self.key(path)
        var days = content.series[key] ?? WritingLog()
        days.add(delta, on: day)
        content.series[key] = days
        write()
        return days
    }

    /// The folder a path leads to, so a link to a series counts as the series.
    private static func key(_ path: String) -> String {
        URL(fileURLWithPath: path).resolvingSymlinksInPath().standardizedFileURL.path
    }

    private func write() {
        guard let file else { return }
        do {
            try FileManager.default.createDirectory(
                at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(content).write(to: file, options: .atomic)
        } catch {
            // The counts of this run stay in memory; the next save tries again.
            log.error("Schreibverlauf nicht gesichert: \(error.localizedDescription, privacy: .public)")
        }
    }
}
