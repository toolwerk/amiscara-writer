import Foundation

extension WritingLogFolder {
    /// The files in the series folder, through the core.
    static let core = WritingLogFolder(
        read: { path, device in
            let log = try readWritingLog(path: path, device: device)
            return Log(days: log.days.mapValues { Int(clamping: $0) }, lastBooking: log.lastBooking)
        },
        exists: { path, device in try hasWritingLog(path: path, device: device) },
        book: { path, device, booking, days in
            try bookWriting(path: path, device: device, booking: booking, days: days.mapValues { Int64(clamping: $0) })
        }
    )
}

extension WritingLogStore {
    static let shared = WritingLogStore(file: WritingLogStore.defaultFile, folder: .core)
}
