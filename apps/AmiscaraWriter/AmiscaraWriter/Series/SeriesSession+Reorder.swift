import Foundation

/// Reordering in the outline of the window: chapters within their book or
/// into another one,
/// scenes within their chapter or into another one, and taking the steps
/// back. The rules are in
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
        if case .done(let left) = await orderChapters(order, in: bookFolder) {
            info = withSourcesLeft(
                left, String(localized: "Kapitel verschoben. Zurück über Bearbeiten > Umordnen rückgängig."))
        }
    }

    /// Puts the dragged chapter `drag` into the book `bookFolder` before its
    /// chapter at `destination` (up to their number), as the outline reports a
    /// drop; `nil`, dropped on the row of the book, for the end.
    func moveChapter(_ drag: ChapterDrag, toBook bookFolder: String, at destination: Int?) async {
        guard OutlineReorder.takes(
            drag, series: path, sourceLabel: chapter(drag.chapter)?.label, intoBook: bookFolder)
        else { return }
        await moveChapter(drag.chapter, toBook: bookFolder, at: destination)
    }

    /// Puts the chapter `source` into the book `bookFolder` before its chapter
    /// at `destination`, `nil` for the end: the core puts it behind the last
    /// chapter with a number in its file name.
    func moveChapter(_ source: ChapterRef, toBook bookFolder: String, at destination: Int? = nil) async {
        guard let sourceFiles = book(folder: source.bookFolder)?.chapters.map(\.file),
            let target = book(folder: bookFolder), source.bookFolder != bookFolder
        else { return }
        // The chapters as the outline shows them: if the book has others by
        // now, the place would be another one, and the core refuses.
        let seen = target.chapters.map(\.file)
        guard sourceFiles.contains(source.file), destination.map((0...seen.count).contains) ?? true else { return }
        guard await startReorder(writesAlmanac: true) else { return }
        defer { endReorder() }
        releaseOpenChapter(inBook: source.bookFolder)
        releaseOpenChapter(inBook: bookFolder)
        let path = path
        let result = await Task.detached {
            Result {
                try AmiscaraWriter.moveChapter(
                    seriesPath: path, fromBook: source.bookFolder, file: source.file, toBook: bookFolder,
                    seen: seen, at: destination.map(UInt32.init))
            }
        }.value
        switch result {
        case .success(let done):
            let step = ChapterMoveStep(done)
            chapterMoved(step.names, step: step)
            keepTimes(step.names, done.renumbered.map(ChapterRenumbering.init))
            await reloadAfterReorder()
            forgetOldTimes()
            info = withSourcesLeft(
                done.sourcesKept.map(SourceLeft.init),
                String(localized: "Kapitel in „\(target.label)“ verschoben. Zurück über Bearbeiten > Umordnen rückgängig."))
        case .failure(let error):
            let failure = reorderFailure(error)
            // Some files may have new names already: the findings no longer know which.
            review.chaptersUncertain(inBook: source.bookFolder, files: sourceFiles)
            review.chaptersUncertain(inBook: bookFolder, files: seen)
            await reloadAfterReorder()
            info = failure.text
        }
    }

    /// Takes the move `step` of a chapter into another book back.
    private func takeBack(_ step: ChapterMoveStep) async -> ReorderOutcome {
        guard await startReorder(writesAlmanac: true) else { return .notStarted }
        defer { endReorder() }
        releaseOpenChapter(inBook: step.from.bookFolder)
        releaseOpenChapter(inBook: step.to.bookFolder)
        let path = path
        let result = await Task.detached { Result { try step.undo(path) } }.value
        switch result {
        case .success(let undone):
            chapterMoveUndone(step)
            keepTimes(step.namesBack, undone.renumbered)
            await reloadAfterReorder()
            forgetOldTimes()
            return .done(left: undone.left)
        case .failure(let error):
            let failure = reorderFailure(error)
            for folder in [step.from.bookFolder, step.to.bookFolder] {
                review.chaptersUncertain(inBook: folder, files: book(folder: folder)?.chapters.map(\.file) ?? [])
            }
            await reloadAfterReorder()
            info = failure.text
            return .failed(text: failure.text, final: failure.final)
        }
    }

    /// `text`, followed by the entries whose sources the author has to put
    /// right.
    private func withSourcesLeft(_ left: [SourceLeft], _ text: String) -> String {
        guard let names = SourceLeft.names(left) else { return text }
        return String(localized: "\(text) Quellen im Almanach nicht angepasst, bitte prüfen: \(names).")
    }

    /// Puts the scene at `offsets` of the chapter before the one at
    /// `destination`, as the outline reports a move.
    func moveScene(of chapter: ChapterRef, from offsets: [Int], to destination: Int) async {
        guard let scenes = self.chapter(chapter)?.scenes,
            let move = OutlineReorder.sceneMove(from: offsets, to: destination, count: scenes.count)
        else { return }
        // The scenes as the outline shows them: if the file has others by
        // now, the numbers would mean other scenes, and the core refuses.
        let seen = SceneCheck.openings(scenes.map(\.opening))
        if case .done = await applySceneMove(in: chapter, from: move.from, to: move.to, expected: seen) {
            info = String(localized: "Szene verschoben. Zurück über Bearbeiten > Umordnen rückgängig.")
        }
    }

    /// Puts the scene `drag` into the chapter `target` before its scene at
    /// `destination` (up to the number of its scenes: at the end), as the
    /// outline reports a drop.
    func moveScene(_ drag: SceneDrag, to target: ChapterRef, at destination: Int) async {
        let source = drag.chapter
        guard let scenes = chapter(source)?.scenes, let targetScenes = chapter(target)?.scenes,
            let move = OutlineReorder.sceneTransfer(
                drag, series: path, sourceOpenings: scenes.map(\.opening), to: target, at: destination,
                targetCount: targetScenes.count)
        else { return }
        // The scenes of both chapters as the outline shows them: if a file
        // has others by now, the core refuses.
        let from = ScenePlace(
            bookFolder: source.bookFolder, file: source.file, scene: move.from, openings: scenes.map(\.opening))
        let to = ScenePlace(
            bookFolder: target.bookFolder, file: target.file, scene: move.to, openings: targetScenes.map(\.opening))
        guard let place = await transferScene(from: from, of: source, to: to, of: target) else { return }
        // Once the files are written, the choice follows the scene into its
        // new chapter.
        selection = OutlineSelection(chapter: target, scene: place)
    }

    /// Moves the scene `from` of `source` to the place `to` of `target`.
    /// Returns that place, `nil` if nothing was moved.
    private func transferScene(from: ScenePlace, of source: ChapterRef, to: ScenePlace, of target: ChapterRef)
        async -> UInt32?
    {
        guard await startReorder() else { return nil }
        defer { endReorder() }
        let path = path
        let result = await Task.detached {
            Result { try moveSceneTo(seriesPath: path, from: from, to: to) }
        }.value
        switch result {
        case .success(let steps):
            let changes = steps.map {
                TextChange(
                    chapter: ChapterRef(bookFolder: $0.bookFolder, file: $0.file), before: $0.before, after: $0.after)
            }
            sceneTransferred(from: source, scene: from.scene, to: target, at: to.scene, changes: changes)
            await reloadAfterReorder()
            info = String(localized: "Szene verschoben. Zurück über Bearbeiten > Umordnen rückgängig.")
            return to.scene
        case .failure(let error):
            let failure = reorderFailure(error)
            await reloadAfterReorder()
            info = failure.text
            return nil
        }
    }

    /// Takes the newest step of reordering back.
    func undoReorder() async {
        guard let step = reorderHistory.last else { return }
        let outcome: ReorderOutcome
        switch step {
        case .chapters(let bookFolder, let previousOrder, let left):
            outcome = await orderChapters(previousOrder, in: bookFolder, takingBack: left)
        case .scene(let chapter, let from, let to, let textAfter):
            outcome = await applySceneMove(in: chapter, from: to, to: from, expected: .text(textAfter))
        case .sceneTransfer(let source, let scene, let target, let place, let changes):
            let back = selection?.followingBack(from: target, place: place, to: source, scene: scene)
            outcome = await takeBack(changes, from: source, scene: scene, to: target, at: place)
            // The choice follows the scene back, as it followed it there.
            if case .done = outcome, let back {
                selection = back
            }
        case .chapterMove(let move):
            outcome = await takeBack(move)
        }
        switch outcome {
        case .done(let left):
            dropLastReorderStep()
            info = withSourcesLeft(left, String(localized: "Umordnen zurückgenommen."))
        case .notStarted:
            break
        case .failed(let text, let final):
            // A step the files no longer allow would block the ones before
            // it; so would one whose book or chapter the outline, loaded
            // again since, no longer has.
            if final || isGone(step) {
                let steps = reorderHistory.steps.count
                dropLostReorderStep()
                info = steps - reorderHistory.steps.count > 1
                    ? String(localized: "\(text) Dieser Schritt und ältere in beiden Bänden lassen sich nicht mehr zurücknehmen.")
                    : String(localized: "\(text) Dieser Schritt lässt sich nicht mehr zurücknehmen.")
            }
        }
    }

    /// Whether the outline is loaded and no longer has what `step` changed.
    private func isGone(_ step: ReorderStep) -> Bool {
        guard outline != nil else { return false }
        switch step {
        case .chapters(let bookFolder, let previousOrder, _):
            // Also a book that lost its chapters, e.g. with its folder `manuskript`.
            guard let files = book(folder: bookFolder)?.chapters.map(\.file) else { return true }
            return !previousOrder.isEmpty && Set(files).isDisjoint(with: previousOrder)
        case .chapterMove(let move): return chapter(move.to) == nil || book(folder: move.from.bookFolder) == nil
        case .scene, .sceneTransfer: return step.chapters.contains { self.chapter($0) == nil }
        }
    }

    private enum ReorderOutcome {
        /// `left` are the sources that no longer name their chapter.
        case done(left: [SourceLeft])
        /// Not tried: busy, or the open chapter is not saved. `info` says why.
        case notStarted
        /// The core refused or failed, `info` shows `text`; `final` if trying
        /// again cannot help.
        case failed(text: String, final: Bool)
    }

    /// Saves the open chapter, for a step that writes the almanac first its
    /// form, and marks the reordering as running. `false` if something else
    /// runs or one of them cannot be saved.
    private func startReorder(writesAlmanac: Bool = false) async -> Bool {
        guard beginReorder() else {
            info = String(localized: "Gerade wird noch geladen oder gesichert. Bitte gleich noch einmal versuchen.")
            return false
        }
        info = nil
        if writesAlmanac, !(await almanac.flush()) {
            endReorder()
            let reason = almanac.problem ?? String(localized: "Das Formular ließ sich nicht sichern.")
            info = String(localized: "Der offene Eintrag im Almanach ist nicht gesichert, Writer ordnet deshalb nicht um. \(reason)")
            return false
        }
        if await flush(), !needsAttention { return true }
        endReorder()
        info = String(localized: "Das offene Kapitel ist nicht gesichert. Sichere es oder wähle in der Leiste über dem Editor, dann lässt sich umordnen.")
        return false
    }

    /// Puts the chapters of the book into `order`; `takingBack` are the
    /// sources the step left that this takes back, `nil` for a new step.
    private func orderChapters(
        _ order: [String], in bookFolder: String, takingBack: [SourceLeft]? = nil
    ) async -> ReorderOutcome {
        let undoing = takingBack != nil
        guard let before = book(folder: bookFolder)?.chapters.map(\.file) else {
            guard undoing else { return .notStarted }
            // The outline no longer has the book: the step can never be taken back.
            let text = String(localized: "Der Band ist nicht mehr in der Gliederung.")
            info = text
            return .failed(text: text, final: outline != nil)
        }
        guard await startReorder(writesAlmanac: true) else { return .notStarted }
        defer { endReorder() }
        // A file renamed under the open chapter would look removed: its
        // file is closed first and opened again by the loading below.
        releaseOpenChapter(inBook: bookFolder)
        let path = path
        let result = await Task.detached {
            Result {
                guard let takingBack else {
                    return try reorderChapters(seriesPath: path, bookFolder: bookFolder, order: order)
                }
                let kept = takingBack.map {
                    KeptSource(path: $0.path, name: $0.name, index: $0.index, source: $0.source)
                }
                return try reorderChaptersBack(seriesPath: path, bookFolder: bookFolder, order: order, kept: kept)
            }
        }.value
        switch result {
        case .success(let done):
            let left = done.sourcesKept.map(SourceLeft.init)
            let names = Dictionary(done.renames.map { ($0.from, $0.to) }, uniquingKeysWith: { first, _ in first })
            chaptersRenamed(
                inBook: bookFolder, names,
                previousOrder: undoing ? nil : OutlineReorder.orderBefore(before, renamed: names), left: left)
            keepTimes(
                OutlineReorder.names(inBook: bookFolder, names), done.renumbered.map(ChapterRenumbering.init))
            // Loads the almanac again too, so its form shows the new sources.
            await reloadAfterReorder()
            forgetOldTimes()
            return .done(left: left)
        case .failure(let error):
            let failure = reorderFailure(error)
            // Some files may have new names already: the findings no longer know which.
            review.chaptersUncertain(inBook: bookFolder, files: before)
            await reloadAfterReorder()
            info = failure.text
            return .failed(text: failure.text, final: failure.final)
        }
    }

    /// What the file of a chapter must hold for a scene to move in it.
    private enum SceneCheck: Sendable {
        /// The first words of its scenes, for a move from the outline.
        case openings([String])
        /// Exactly the text a move left, to take that move back.
        case text(String)
    }

    private func applySceneMove(
        in chapter: ChapterRef, from: UInt32, to: UInt32, expected: SceneCheck
    ) async -> ReorderOutcome {
        guard await startReorder() else { return .notStarted }
        defer { endReorder() }
        let path = path
        let result = await Task.detached {
            Result {
                switch expected {
                case .openings(let openings):
                    try AmiscaraWriter.moveScene(
                        seriesPath: path, bookFolder: chapter.bookFolder, file: chapter.file,
                        from: from, to: to, openings: openings)
                case .text(let text):
                    try moveSceneBack(
                        seriesPath: path, bookFolder: chapter.bookFolder, file: chapter.file,
                        from: from, to: to, expectedText: text)
                }
            }
        }.value
        let undoing = if case .text = expected { true } else { false }
        switch result {
        case .success(let text):
            sceneMoved(in: chapter, from: from, to: to, textAfter: undoing ? nil : text)
            // The open chapter takes the text as a change from outside, one
            // step for the editor to undo.
            await reloadAfterReorder()
            return .done(left: [])
        case .failure(let error):
            let failure = reorderFailure(error)
            await reloadAfterReorder()
            info = failure.text
            return .failed(text: failure.text, final: failure.final)
        }
    }

    /// Writes the texts before `changes` again, the last change first, if
    /// every file still holds its text after.
    private func takeBack(
        _ changes: [TextChange], from source: ChapterRef, scene: UInt32, to target: ChapterRef, at place: UInt32
    ) async
        -> ReorderOutcome
    {
        guard await startReorder() else { return .notStarted }
        defer { endReorder() }
        let steps = changes.map {
            TextStep(bookFolder: $0.chapter.bookFolder, file: $0.chapter.file, before: $0.before, after: $0.after)
        }
        let path = path
        let result = await Task.detached {
            Result { try undoTextSteps(seriesPath: path, steps: steps) }
        }.value
        switch result {
        case .success:
            sceneTransferUndone(from: source, scene: scene, to: target, at: place)
            await reloadAfterReorder()
            return .done(left: [])
        case .failure(let error):
            let failure = reorderFailure(error)
            await reloadAfterReorder()
            info = failure.text
            return .failed(text: failure.text, final: failure.final)
        }
    }

    /// Reordering is no work on a chapter: the overview goes on showing when
    /// the `renumbered` were worked on before. `names` are the new names of
    /// the step.
    private func keepTimes(_ names: ChapterNames, _ renumbered: [ChapterRenumbering]) {
        renumberedStore.change(forSeriesAt: path) { times in
            times.follow(names)
            for told in renumbered { times.add(told.chapter, before: told.before, after: told.after) }
        }
    }

    /// Drops the times of chapters changed since they were renumbered, by
    /// the outline just loaded.
    private func forgetOldTimes() {
        guard let outline else { return }
        var modified: [ChapterRef: Date] = [:]
        for book in outline.books {
            for chapter in book.chapters {
                modified[ChapterRef(bookFolder: book.folder, file: chapter.file)] = chapter.modified
            }
        }
        renumberedStore.change(forSeriesAt: path) { $0.prune(modified) }
    }

    /// Loads the outline again; a load under way may have read the files
    /// before they changed.
    private func reloadAfterReorder() async {
        while isLoading {
            try? await Task.sleep(for: .milliseconds(20))
        }
        await reload(whileReordering: true)
    }
}

extension SourceLeft {
    init(_ kept: KeptSource) {
        self.init(path: kept.path, name: kept.name, index: kept.index, source: kept.source)
    }
}

extension ChapterRenumbering {
    init(_ told: RenumberedChapter) {
        self.init(
            chapter: ChapterRef(bookFolder: told.bookFolder, file: told.file), before: told.before, after: told.after)
    }
}

extension ChapterMoveStep {
    /// The step for the move `done` of the core.
    init(_ done: ChapterMove) {
        let from = ChapterRef(bookFolder: done.fromBook, file: done.fromFile)
        let to = ChapterRef(bookFolder: done.toBook, file: done.toFile)
        var names: ChapterNames = [from: to]
        for (folder, renames) in [(done.fromBook, done.fromRenames), (done.toBook, done.toRenames)] {
            for rename in renames {
                names[ChapterRef(bookFolder: folder, file: rename.from)] =
                    ChapterRef(bookFolder: folder, file: rename.to)
            }
        }
        self.init(from: from, to: to, names: names) { path in
            let undone = try undoMoveChapter(seriesPath: path, done: done)
            return (undone.sourcesKept.map(SourceLeft.init), undone.renumbered.map(ChapterRenumbering.init))
        }
    }
}

/// The German text of the core for a `ReorderFailure`, and whether trying
/// the same step again can never help.
func reorderFailure(_ error: Error) -> (text: String, final: Bool) {
    switch error {
    // Final is what the files themselves rule out: another text or other
    // chapters than the step left. A drive that is away, a name in the way
    // or a file without rights may be put right, the step is kept for that.
    case ReorderFailure.ChangedOnDisk(let message),
         ReorderFailure.Partial(let message):
        return (message, true)
    case ReorderFailure.Refused(let message),
         ReorderFailure.Read(let message),
         ReorderFailure.Write(let message):
        return (message, false)
    default:
        return (String(localized: "Unerwarteter Fehler im Kern."), false)
    }
}
