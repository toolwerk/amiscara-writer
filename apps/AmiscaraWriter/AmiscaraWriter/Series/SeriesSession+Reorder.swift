import Foundation

/// Reordering in the outline of the window: chapters within their book,
/// scenes within their chapter, and taking the steps back. The rules are in
/// `OutlineReorder.swift`, the work on the files in the core; it runs in
/// the background, after the open chapter was saved.
extension SeriesSession {
    /// Whether a step of reordering can be taken back.
    var canUndoReorder: Bool {
        !reorderHistory.isEmpty && !isReordering
    }

    /// Puts the chapters at `offsets` of the book before the one at
    /// `destination`, as the outline reports a move.
    func moveChapters(in bookFolder: String, from offsets: [Int], to destination: Int) async {
        guard let files = book(folder: bookFolder)?.chapters.map(\.file) else { return }
        let order = OutlineReorder.moved(files, from: offsets, to: destination)
        guard order != files else { return }
        if case .done = await orderChapters(order, in: bookFolder, undoing: false) {
            info = String(localized: "Kapitel verschoben. Zurück über Bearbeiten > Umordnen rückgängig.")
        }
    }

    /// Puts the scene at `offsets` of the chapter before the one at
    /// `destination`, as the outline reports a move.
    func moveScene(of chapter: ChapterRef, from offsets: [Int], to destination: Int) async {
        guard let count = self.chapter(chapter)?.scenes.count,
            let move = OutlineReorder.sceneMove(from: offsets, to: destination, count: count)
        else { return }
        if case .done = await applySceneMove(in: chapter, from: move.from, to: move.to, expected: nil, undoing: false) {
            info = String(localized: "Szene verschoben. Zurück über Bearbeiten > Umordnen rückgängig.")
        }
    }

    /// Takes the newest step of reordering back.
    func undoReorder() async {
        guard let step = reorderHistory.last else { return }
        let outcome: ReorderOutcome
        switch step {
        case .chapters(let bookFolder, let previousOrder):
            outcome = await orderChapters(previousOrder, in: bookFolder, undoing: true)
        case .scene(let chapter, let from, let to, let textAfter):
            outcome = await applySceneMove(in: chapter, from: to, to: from, expected: textAfter, undoing: true)
        }
        switch outcome {
        case .done:
            dropLastReorderStep()
            info = String(localized: "Umordnen zurückgenommen.")
        case .notStarted:
            break
        case .failed(let text, let final):
            // A step the files no longer allow would block the ones before it.
            if final {
                dropLastReorderStep()
                info = String(localized: "\(text) Dieser Schritt lässt sich nicht mehr zurücknehmen.")
            }
        }
    }

    private enum ReorderOutcome {
        case done
        /// Not tried: busy, or the open chapter is not saved. `info` says why.
        case notStarted
        /// The core refused or failed, `info` shows `text`; `final` if trying
        /// again cannot help.
        case failed(text: String, final: Bool)
    }

    /// Saves the open chapter and marks the reordering as running. `false`
    /// if something else runs or the chapter cannot be saved.
    private func startReorder() async -> Bool {
        guard beginReorder() else { return false }
        info = nil
        if await flush(), !needsAttention { return true }
        endReorder()
        info = String(localized: "Das offene Kapitel ist nicht gesichert. Sichere es oder wähle in der Leiste über dem Editor, dann lässt sich umordnen.")
        return false
    }

    private func orderChapters(_ order: [String], in bookFolder: String, undoing: Bool) async -> ReorderOutcome {
        guard let before = book(folder: bookFolder)?.chapters.map(\.file) else { return .notStarted }
        guard await startReorder() else { return .notStarted }
        defer { endReorder() }
        // A file renamed under the open chapter would look removed: its
        // file is closed first and opened again by the loading below.
        releaseOpenChapter(inBook: bookFolder)
        let path = path
        let result = await Task.detached {
            Result { try reorderChapters(seriesPath: path, bookFolder: bookFolder, order: order) }
        }.value
        switch result {
        case .success(let renamed):
            let names = Dictionary(renamed.map { ($0.from, $0.to) }, uniquingKeysWith: { first, _ in first })
            chaptersRenamed(inBook: bookFolder, names, previousOrder: undoing ? nil : before.map { names[$0] ?? $0 })
            await reloadAfterReorder()
            return .done
        case .failure(let error):
            let failure = reorderFailure(error)
            await reloadAfterReorder()
            info = failure.text
            return .failed(text: failure.text, final: failure.final)
        }
    }

    private func applySceneMove(
        in chapter: ChapterRef, from: UInt32, to: UInt32, expected: String?, undoing: Bool
    ) async -> ReorderOutcome {
        guard await startReorder() else { return .notStarted }
        defer { endReorder() }
        let path = path
        let result = await Task.detached {
            Result {
                try AmiscaraWriter.moveScene(
                    seriesPath: path, bookFolder: chapter.bookFolder, file: chapter.file,
                    from: from, to: to, expectedText: expected)
            }
        }.value
        switch result {
        case .success(let text):
            sceneMoved(in: chapter, from: from, to: to, textAfter: undoing ? nil : text)
            // The open chapter takes the text as a change from outside, one
            // step for the editor to undo.
            await reloadAfterReorder()
            return .done
        case .failure(let error):
            let failure = reorderFailure(error)
            await reloadAfterReorder()
            info = failure.text
            return .failed(text: failure.text, final: failure.final)
        }
    }

    /// Loads the outline again; a load under way may have read the files
    /// before they changed.
    private func reloadAfterReorder() async {
        while isLoading {
            try? await Task.sleep(for: .milliseconds(20))
        }
        await reload()
    }
}

/// The German text of the core for a `ReorderFailure`, and whether trying
/// the same step again cannot help.
func reorderFailure(_ error: Error) -> (text: String, final: Bool) {
    switch error {
    case ReorderFailure.Refused(let message),
         ReorderFailure.ChangedOnDisk(let message),
         ReorderFailure.Partial(let message):
        return (message, true)
    case ReorderFailure.Read(let message),
         ReorderFailure.Write(let message):
        return (message, false)
    default:
        return (String(localized: "Unerwarteter Fehler im Kern."), false)
    }
}
