import Foundation

/// Text found on this Mac from an earlier run that could not be saved then
/// (`Recovery.swift`): the window offers it until the author puts it aside
/// as a copy or discards it. The work on disk runs in the background.
extension SeriesSession {
    /// The find the window shows now, the oldest.
    var recoveredNow: RecoveryFind? {
        recovered.first
    }

    /// Label of the chapter of `find`: as the outline names it, else its file.
    func chapterLabel(of find: RecoveryFind) -> String {
        chapter(ChapterRef(bookFolder: find.entry.bookFolder, file: find.entry.file))?.label ?? find.entry.file
    }

    /// Label of the book of `find`: as the outline names it, else its folder.
    func bookLabel(of find: RecoveryFind) -> String {
        book(folder: find.entry.bookFolder)?.label ?? find.entry.bookFolder
    }

    /// Reads what the store holds for this series, once per window, before
    /// the window keeps anything itself. Finds whose chapter file holds the
    /// same text go without a word.
    func loadRecovered() async {
        guard !recoveryLoaded else { return }
        recoveryLoaded = true
        let store = recoveryStore
        let path = path
        recovered = await Task.detached {
            store.entries(forSeriesAt: path).filter { find in
                // A book that leads out of the series is not read.
                guard RecoveryStore.bookLiesInSeries(find.entry.bookFolder, seriesPath: path) else { return true }
                let fileText = RecoveryStore.plainFile(at: Self.chapterFile(of: find, seriesPath: path))
                    .flatMap { String(data: $0, encoding: .utf8) }
                guard RecoveryRule.isObsolete(find.entry, fileText: fileText) else { return true }
                store.drop(find)
                return false
            }
        }.value
    }

    /// Puts the text of `find` as a copy to `werkstatt/konflikte` of its
    /// book; the chapter file stays as it is.
    func recoverAsCopy(_ find: RecoveryFind) async {
        guard !isRecovering else { return }
        isRecovering = true
        defer { isRecovering = false }
        recoveryError = nil
        let store = recoveryStore
        let path = path
        let chapterPath = Self.chapterFile(of: find, seriesPath: path).path
        // In line with the other work on the store, so quitting waits for it.
        let task = Task.detached { [previous = recoveryWork] in
            await previous?.value
            return Result { () throws -> String in
                // The book of a find is data from disk: never follow it out of the series.
                guard RecoveryStore.bookLiesInSeries(find.entry.bookFolder, seriesPath: path) else {
                    throw DocumentFailure.Write(
                        message: String(localized: "Der Ordner des Bandes führt aus der Reihe hinaus, Writer legt dort nichts ab."))
                }
                let copy = try writeConflictCopy(chapterPath: chapterPath, text: find.entry.text)
                store.drop(find)
                return copy
            }
        }
        recoveryWork = Task { _ = await task.value }
        let result = await task.value
        switch result {
        case .success(let copy):
            recovered.removeAll { $0.id == find.id }
            info = copyInfo(copy, of: String(localized: "Der wiedergefundene Text aus „\(bookLabel(of: find))“"))
        case .failure(let error):
            recoveryError = documentFailureText(error)
        }
    }

    /// Removes `find` for good.
    func discardRecovered(_ find: RecoveryFind) async {
        guard !isRecovering else { return }
        isRecovering = true
        defer { isRecovering = false }
        recoveryError = nil
        let store = recoveryStore
        let task = Task.detached { [previous = recoveryWork] in
            await previous?.value
            store.drop(find)
        }
        recoveryWork = task
        await task.value
        recovered.removeAll { $0.id == find.id }
    }

    /// The chapter file of `find`; its book and file are plain names
    /// (`RecoveryStore.entries`).
    private nonisolated static func chapterFile(of find: RecoveryFind, seriesPath: String) -> URL {
        URL(fileURLWithPath: seriesPath, isDirectory: true)
            .appending(components: "baende", find.entry.bookFolder, "manuskript", find.entry.file)
    }
}
