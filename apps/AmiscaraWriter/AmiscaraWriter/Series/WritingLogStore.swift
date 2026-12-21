import Foundation
import OSLog

/// The writing log in the series folder (`schreibverlauf/`, one file for
/// each device). The rules are in the core (`writing_log`); here it is a set
/// of functions, so `scripts/app-logic-test.sh` tests the store without it.
struct WritingLogFolder: Sendable {
    struct Log: Equatable, Sendable {
        /// The words per day, all devices together.
        var days: [String: Int] = [:]
        /// The id of the last booking in the file of this Mac.
        var lastBooking: String?
    }

    /// Path of the series and id of this Mac there. Throws if the folder is not
    /// there or not readable right now.
    let read: @Sendable (String, String) throws -> Log
    /// Whether the folder has a file of this id. Throws if that is not known
    /// right now.
    let exists: @Sendable (String, String) throws -> Bool
    /// Adds days to the file of this Mac: path, id of this Mac, id of the
    /// booking, words per day. The same booking twice in a row counts once.
    let book: @Sendable (String, String, String, [String: Int]) throws -> Void
}

/// Counts the words written per day (`WritingLog`) and brings them into the
/// folder of the series. The file on this Mac holds only what is not there
/// yet, by the path of the series:
///
/// 1. A save adds to the open days (`add`), at once on this Mac.
/// 2. `settle` puts the open days into a booking with an id of its own, on
///    this Mac first, then books it into the file of this Mac in the series
///    folder, then removes it here.
///
/// If a step fails or the app ends in between, the words are still here and
/// the next `settle` goes on. A booking already done is known by its id and
/// does not count again. The log of earlier versions, kept only on this Mac,
/// has the form of open days and goes the same way.
@MainActor
final class WritingLogStore {
    /// `nil`: nothing is written, the days only live as long as the app runs.
    private let file: URL?
    /// `nil`: nothing goes into the series folder.
    private let folder: WritingLogFolder?
    private var content: WritingLogFile
    /// The log in the series folder as last read, by series.
    private var known: [String: WritingLogFolder.Log] = [:]
    /// The last `settle` of each series; the next waits for it.
    private var work: [String: Task<Void, Never>] = [:]
    /// How many of them are not done.
    private var running = 0
    private let log = Logger(subsystem: "net.staude.amiscara.writer", category: "stats")

    /// `~/Library/Application Support/AmiscaraWriter/schreibverlauf.json`.
    nonisolated static var defaultFile: URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("AmiscaraWriter", isDirectory: true)
            .appendingPathComponent("schreibverlauf.json")
    }

    /// Without `file` the days only live as long as the app runs, without
    /// `folder` they stay on this Mac.
    init(file: URL?, folder: WritingLogFolder? = nil) {
        content = WritingLogFile()
        self.folder = folder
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
        if content.version < WritingLogFile.currentVersion, content.version >= 2 || keepCopy(of: file) {
            content.giveEachSeriesItsID()
        }
    }

    /// Keeps the log of earlier versions beside the file before the first
    /// day leaves it; the copy is never replaced or removed. `false` if there
    /// is none: then nothing goes into a series folder in this run.
    private func keepCopy(of file: URL) -> Bool {
        let copy = file.deletingLastPathComponent().appendingPathComponent("schreibverlauf-vor-uebernahme.json")
        if FileManager.default.fileExists(atPath: copy.path) { return true }
        do {
            try FileManager.default.copyItem(at: file, to: copy)
            return true
        } catch {
            log.error("Bisheriger Schreibverlauf nicht kopiert, er bleibt auf dem Mac: \(error.localizedDescription, privacy: .public)")
            return false
        }
    }

    /// The days of the series in the folder at `path`, all devices together,
    /// as far as they are known: before the first `settle` only those that
    /// are not in the folder yet.
    func log(forSeriesAt path: String) -> WritingLog {
        let key = Self.key(path)
        let inFolder = known[key] ?? WritingLogFolder.Log()
        var logs = [inFolder.days]
        if let booking = content.bookings[key], booking.id != inFolder.lastBooking {
            logs.append(booking.days.days)
        }
        if let open = content.series[key] { logs.append(open.days) }
        return WritingLog(sumOf: logs)
    }

    /// Adds the balance of a save to `day` of the series and writes the file
    /// on this Mac. Returns the days of the series after it.
    @discardableResult
    func add(_ delta: Int, on day: String, forSeriesAt path: String) -> WritingLog {
        let key = Self.key(path)
        var days = content.series[key] ?? WritingLog()
        days.add(delta, on: day)
        content.series[key] = days
        write()
        return log(forSeriesAt: path)
    }

    /// Brings the words of the series in the folder at `path` into it and
    /// reads what the other devices wrote; afterwards `log(forSeriesAt:)`
    /// knows both. Runs in the background, one after the other.
    @discardableResult
    func settle(forSeriesAt path: String) -> Task<Void, Never> {
        let key = Self.key(path)
        running += 1
        let task = Task { [previous = work[key]] in
            await previous?.value
            await self.settleNow(path: path, key: key)
            self.running -= 1
        }
        work[key] = task
        return task
    }

    /// Waits until every `settle` asked for is done, before the app quits,
    /// but not longer than `limit`: the folder may lie on a volume that does
    /// not answer, and this Mac holds the words until they are in the folder.
    func finish(within limit: Duration = .seconds(5)) async {
        let end = ContinuousClock.now + limit
        while running > 0, ContinuousClock.now < end {
            try? await Task.sleep(for: .milliseconds(10))
        }
    }

    private func settleNow(path: String, key: String) async {
        guard let folder else { return }
        while true {
            await dropForeignID(path: path, key: key, folder: folder)
            let booking = nextBooking(key: key)
            let device = booking?.device ?? content.devices[key] ?? ""
            let (failure, inFolder) = await Task.detached { () -> (Error?, WritingLogFolder.Log?) in
                var failure: Error?
                if let booking {
                    do {
                        try folder.book(path, device, booking.id, booking.days.days)
                    } catch {
                        failure = error
                    }
                }
                return (failure, try? folder.read(path, device))
            }.value
            // Both at once, so the words never count twice or not at all in between.
            // A folder that cannot be read says nothing: what was known stays.
            if let inFolder {
                known[key] = inFolder
            } else if let booking, failure == nil, known[key]?.lastBooking != booking.id {
                let before = known[key]?.days ?? [:]
                known[key] = .init(
                    days: WritingLog(sumOf: [before, booking.days.days]).days, lastBooking: booking.id)
            }
            guard booking != nil else { return }
            if let failure {
                // The words stay here; the next save, opening or return to the app tries again.
                log.error("Schreibverlauf nicht in die Reihe geschrieben: \(String(describing: failure), privacy: .private)")
                return
            }
            content.bookings[key] = nil
            write()
            if content.series[key] == nil { return }
        }
    }

    /// Forgets the id of the series before days go into its folder if no file
    /// there has it: the folder was emptied, or another series lies at the
    /// path by now, which must not get the id of the first. A booking on its
    /// way loses it too: without the file it is not in the folder, so it
    /// cannot count twice under a new one.
    private func dropForeignID(path: String, key: String, folder: WritingLogFolder) async {
        let booking = content.bookings[key]
        guard booking != nil || content.series[key] != nil,
              let device = booking?.device ?? content.devices[key] else { return }
        let exists = await Task.detached { try? folder.exists(path, device) }.value
        guard exists == false else { return }
        content.bookings[key]?.device = nil
        if content.devices[key] == device { content.devices[key] = nil }
    }

    /// The booking to bring into the folder: the one under way, or the open
    /// days under a new id once this Mac holds it. `nil`: nothing to book, or
    /// it cannot be kept here first and so might count twice.
    private func nextBooking(key: String) -> WritingLogFile.Booking? {
        guard file != nil, content.version >= WritingLogFile.currentVersion else { return nil }
        let before = content
        if let waiting = content.bookings[key] {
            if waiting.device != nil { return waiting }
            // Without an id (`dropForeignID`, or taken out by hand) it gets one, kept first
            // too. Its own id is new as well: the first series may hold the old one.
            let booking = WritingLogFile.Booking(
                id: Self.newID(), device: deviceID(key: key), days: waiting.days)
            content.bookings[key] = booking
            guard write() else {
                content = before
                return nil
            }
            return booking
        }
        guard let open = content.series[key] else { return nil }
        content.series[key] = nil
        if !open.days.values.contains(where: { $0 != 0 }) {
            write()
            return nil
        }
        let booking = WritingLogFile.Booking(id: Self.newID(), device: deviceID(key: key), days: open)
        content.bookings[key] = booking
        guard write() else {
            content = before
            return nil
        }
        return booking
    }

    /// The id of this Mac in the series, a new one if it has none yet.
    private func deviceID(key: String) -> String {
        if let id = content.devices[key] { return id }
        let id = Self.newID()
        content.devices[key] = id
        return id
    }

    /// A random id for this Mac in a series or a booking: 32 characters `0-9a-f`.
    private static func newID() -> String {
        UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
    }

    /// The folder a path leads to, so a link to a series counts as the
    /// series; also the key of the copies for recovery (`Recovery.swift`).
    nonisolated static func key(_ path: String) -> String {
        URL(fileURLWithPath: path).resolvingSymlinksInPath().standardizedFileURL.path
    }

    /// Whether this Mac holds `content` now.
    @discardableResult
    private func write() -> Bool {
        guard let file else { return false }
        do {
            try FileManager.default.createDirectory(
                at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(content).write(to: file, options: .atomic)
            return true
        } catch {
            // The counts of this run stay in memory; the next save tries again.
            log.error("Schreibverlauf nicht gesichert: \(error.localizedDescription, privacy: .public)")
            return false
        }
    }
}
