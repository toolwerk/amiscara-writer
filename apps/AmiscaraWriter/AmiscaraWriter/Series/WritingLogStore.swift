import Foundation
import OSLog

/// Keeps the words written per day (`WritingLog`) for every series on this
/// Mac, in one file under Application Support. Nothing of it lies in the
/// series folder.
@MainActor
final class WritingLogStore {
    static let shared = WritingLogStore(file: WritingLogStore.defaultFile)

    /// `nil`: nothing is written, the days only live as long as the app runs.
    private let file: URL?
    private var content: WritingLogFile
    private let log = Logger(subsystem: "net.staude.amiscara.writer", category: "stats")

    /// `~/Library/Application Support/AmiscaraWriter/schreibverlauf.json`.
    nonisolated static var defaultFile: URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("AmiscaraWriter", isDirectory: true)
            .appendingPathComponent("schreibverlauf.json")
    }

    /// Without `file` the days only live as long as the app runs.
    init(file: URL?) {
        content = WritingLogFile()
        guard let file else {
            self.file = nil
            return
        }
        guard FileManager.default.fileExists(atPath: file.path) else {
            self.file = file
            return
        }
        do {
            let data = try Data(contentsOf: file)
            do {
                content = try JSONDecoder().decode(WritingLogFile.self, from: data)
                self.file = file
            } catch {
                // Never write over a file that is not understood: it is put
                // aside. If that fails, the file stays and nothing is written.
                let aside = file.deletingLastPathComponent().appendingPathComponent("schreibverlauf-unlesbar.json")
                try? FileManager.default.removeItem(at: aside)
                let moved = (try? FileManager.default.moveItem(at: file, to: aside)) != nil
                self.file = moved ? file : nil
                log.error("Schreibverlauf nicht lesbar, beiseitegelegt: \(moved), \(error.localizedDescription, privacy: .public)")
            }
        } catch {
            // There but not readable right now (rights, disk): a later write
            // would replace the days it holds, so this run writes nothing.
            self.file = nil
            log.error("Schreibverlauf nicht zu lesen, in diesem Lauf wird nichts gesichert: \(error.localizedDescription, privacy: .public)")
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
    /// The folder a path leads to, so a link to a series counts as the
    /// series; also the key of the copies for recovery (`Recovery.swift`).
    nonisolated static func key(_ path: String) -> String {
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
