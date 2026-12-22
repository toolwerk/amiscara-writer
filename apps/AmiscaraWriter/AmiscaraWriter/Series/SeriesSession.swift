import Foundation
import Observation
import OSLog

/// The text of the chosen chapter.
enum ChapterState: Equatable {
    /// No chapter chosen.
    case none
    case loading
    case text(String)
    /// The file cannot be read; the reason for the author.
    case failed(String)
}

/// What a series window shows.
enum SeriesScreen: Hashable, Sendable {
    /// Outline and editor.
    case writing
    /// List and form of the almanac.
    case almanac
}

/// The state of one series window: the outline from the core, the message
/// if the folder no longer loads, the chosen chapter, its file and how far
/// its saving is (`ChapterSaving.swift`), and the statistics: the words of
/// the open chapter and its book, and those written in this session (since
/// the window opened) and today (`WritingStats.swift`), and what the series
/// overview shows while no chapter is chosen (`SeriesOverview.swift`), and
/// the copies of text that could not be saved (`Recovery.swift`).
///
/// The chapter saves itself after a pause in typing, before another chapter
/// or "Neu laden", and when the window closes, the app quits or goes to the
/// back. Changes of the file from outside come from a watcher and from a
/// check when the app comes to the front.
@MainActor
@Observable
final class SeriesSession {
    let path: String
    /// The almanac of the series, loaded once its screen is shown.
    let almanac: AlmanacStore
    /// The screen the window shows; changed with `show(_:)`.
    private(set) var screen: SeriesScreen = .writing
    /// Counts every change of the screen that was refused because the other
    /// one could not be saved; the window reads it, so its switch goes back.
    private(set) var screenRefusals = 0
    /// `almanac.writes` at the last load of the outline.
    @ObservationIgnored private var almanacWritesSeen = 0
    private(set) var outline: SeriesOutline?
    /// The text of the core if the last load failed.
    private(set) var loadError: String?
    private(set) var isLoading = false
    var selection: OutlineSelection? {
        didSet {
            guard !applyingSelection else { return }
            // The outline may still show file names from before the reordering.
            guard !isReordering else {
                setSelection(oldValue)
                return
            }
            switch OutlineSelection.change(from: oldValue, to: selection) {
            case .none: break
            case .load: switchChapter()
            case .jump: jumpRevision += 1
            }
        }
    }
    private(set) var chapterState: ChapterState = .none
    /// Counts every text read into `chapterState`, also the same text again.
    private(set) var chapterRevision = 0
    /// Counts every change of the scene within the chapter already shown.
    private(set) var jumpRevision = 0
    /// Counts every successful `reload`.
    private(set) var outlineRevision = 0
    /// Saving of the open chapter.
    private(set) var saving = ChapterSaveState() {
        didSet {
            guard saving.phase != oldValue.phase else { return }
            log.debug("Sichern: \(String(describing: oldValue.phase), privacy: .public) -> \(String(describing: self.saving.phase), privacy: .public), Editor \(self.saving.editorVersion), gesichert \(String(describing: self.saving.savedVersion), privacy: .public)")
        }
    }
    @ObservationIgnored private let log = Logger(subsystem: "net.staude.amiscara.writer", category: "saving")
    /// What the author should know after a choice, e.g. where a copy lies.
    var info: String?
    /// The sheet of the window for snapshots or the comparison, if one is open.
    var versionsSheet: VersionsSheet?
    /// Whether the sheet with the timeline is open (`SeriesSession+Timeline.swift`).
    var showsTimeline = false
    /// Whether the sheet that imports files into the almanac is open.
    var showsImport = false
    /// Whether the sheet with the course of the figures is open
    /// (`SeriesSession+FigureCourse.swift`).
    var showsFigureCourse = false
    /// Whether the sheet with the register of the figures is open
    /// (`SeriesSession+FigureRegister.swift`).
    var showsFigureRegister = false
    /// Whether the sheet that exports a book or a chapter is open
    /// (`SeriesSession+Export.swift`).
    var showsExport = false
    /// Whether a sheet of the window is open; only one at a time.
    var hasOpenSheet: Bool {
        versionsSheet != nil || showsTimeline || showsFigureCourse || showsFigureRegister || showsImport
            || showsExport
    }
    /// The reason the last choice in a conflict or about a missing file failed.
    private(set) var choiceError: String?
    /// Whether a choice in a conflict or about a missing file runs.
    private(set) var isChoosing = false
    /// While another chapter loads, nobody types; counts the switches under way,
    /// so one that is overtaken does not unlock the editor for a newer one.
    private var switchesUnderWay = 0
    var isSwitching: Bool { switchesUnderWay > 0 }

    @ObservationIgnored private var chapterRequest = 0
    @ObservationIgnored private var applyingSelection = false
    /// Whether a chapter is shown, for the window: it keeps the editor then,
    /// even if the outline no longer loads.
    var showsChapter: Bool {
        if case .text = chapterState { return true }
        return false
    }

    /// The chapter whose file is open, as chosen then.
    @ObservationIgnored private var openSelection: OutlineSelection?
    @ObservationIgnored private var document: ChapterDocument?
    @ObservationIgnored private weak var editor: EditorController?
    @ObservationIgnored private var autosave: Task<Void, Never>?
    @ObservationIgnored private var runningSave: Task<Bool, Never>?
    /// The flush under way; a second one waits for it.
    @ObservationIgnored private var runningFlush: Task<Bool, Never>?
    @ObservationIgnored private var firstUnsaved: Date?

    /// The list of findings of the series.
    let review: FindingsReview
    /// What the column beside the text shows when it is shown (`review.isShown`).
    var inspectorTab: InspectorTab = .findings

    /// The names of the almanac in the open chapter (`SeriesSession+Names.swift`).
    var names = NameMarks()
    /// Counts every result of names the surface should get.
    var namesRevision = 0
    /// Knows the names of the almanac; `nil` until read or if it failed.
    @ObservationIgnored var nameScanner: NameScanner?
    /// Counts every reading of the names; only the latest counts.
    @ObservationIgnored var nameScannerRequest = 0
    /// The scan under way.
    @ObservationIgnored var nameTask: Task<Void, Never>?
    /// The text last asked for, with the open file it belongs to (`nameDocument`) and its version.
    @ObservationIgnored var lastNameInput: (document: Int, version: Int, text: String)?
    /// The places of the marks of the latest result by their token, to
    /// write a decision about the place under the cursor.
    @ObservationIgnored var namePlaces: [String: MentionPlace] = [:]
    /// Counts every chapter file opened or closed: the names belong to one
    /// open file, also if reordering renames it.
    @ObservationIgnored var nameDocument = 0
    /// The open chapter is let go to be opened again while reordering: its
    /// card stays beside the text.
    @ObservationIgnored var keepNameCard = false
    /// Counts every question for the name at the cursor; only the answer to
    /// the latest counts, with the kind it is to be added as.
    @ObservationIgnored var nameQuestions = 0
    @ObservationIgnored var nameQuestion: (request: Int, kind: EntryType)?
    /// A line to put the cursor in once its chapter is shown (a finding).
    @ObservationIgnored private var pendingLine: (chapter: ChapterRef, line: UInt64)?
    /// Counts every wish for a line of the chapter already shown.
    private(set) var lineJumpRevision = 0

    /// The words of this window: session, open chapter and books (`WordBooking`).
    private var booking = WordBooking()
    /// The words written in this window since it opened; negative if more went than came.
    var sessionWords: Int { booking.session }
    /// The words written in this series per day, on all devices.
    private(set) var writingLog: WritingLog
    /// The words of the open chapter as its file holds them.
    var chapterWords: Int? { booking.chapterWords }
    /// The reason the last change of a goal failed.
    private(set) var goalError: String?
    /// Whether a goal is being written.
    private(set) var isSettingGoal = false
    @ObservationIgnored private let logStore: WritingLogStore
    /// When the app last saved a chapter in this window, as far as the
    /// outline may not know it: a save during a load is newer than the time
    /// the outline read and stays, older ones go (`RecentChapters.kept`).
    private var savedAt: [ChapterRef: Date] = [:]

    /// When renumbered chapters were worked on (`RenumberedTimes.swift`).
    @ObservationIgnored let renumberedStore: RenumberedStore

    /// Where text that cannot be saved is kept on this Mac (`Recovery.swift`).
    @ObservationIgnored let recoveryStore: RecoveryStore
    /// Names the files this window writes there.
    @ObservationIgnored private let recoveryRun = RecoveryStore.newRun()
    /// The chapter this window keeps a copy of there, until it is saved.
    @ObservationIgnored private var keptRecoveryFor: ChapterRef?
    /// What this window last asked of the store; the next waits for it, so
    /// a copy is never removed before it is written. Quitting waits for it
    /// (`SeriesLibrary.finishRecoveryWork`).
    @ObservationIgnored var recoveryWork: Task<Void, Never>?
    /// The unsaved text was put to `werkstatt/konflikte` before closing or
    /// quitting; until the author types again, nothing new is kept.
    @ObservationIgnored private var rescued = false
    /// Text found there from earlier runs, oldest first, until the author
    /// puts it aside or discards it (`SeriesSession+Recovery.swift`).
    var recovered: [RecoveryFind] = []
    /// Why the last step with a found text failed.
    var recoveryError: String?
    /// Whether a step with a found text runs.
    var isRecovering = false
    @ObservationIgnored var recoveryLoaded = false

    init(
        path: String, logStore: WritingLogStore = .shared, recoveryStore: RecoveryStore = .shared,
        renumberedStore: RenumberedStore = .shared
    ) {
        self.path = path
        self.renumberedStore = renumberedStore
        self.logStore = logStore
        self.recoveryStore = recoveryStore
        writingLog = logStore.log(forSeriesAt: path)
        almanac = AlmanacStore(path: path)
        review = FindingsReview(path: path)
        review.session = self
    }

    // MARK: Screen

    /// Changes the screen, each only once the other one is saved: a chapter
    /// with a conflict keeps the writing screen, where its choices are shown,
    /// and a form that cannot be saved keeps the almanac. The open chapter
    /// stays loaded behind the almanac.
    func show(_ new: SeriesScreen) async {
        guard new != screen else { return }
        switch new {
        case .almanac:
            guard await flush() else {
                screenRefusals += 1
                return
            }
            screen = .almanac
            await almanac.shown()
        case .writing:
            guard await almanac.flush() else {
                screenRefusals += 1
                return
            }
            screen = .writing
            // Entries changed in the form: messages and outline are older.
            if almanac.writes != almanacWritesSeen { await reload() }
        }
    }

    /// Opens `chapter` in the writing screen, e.g. from an appearance of an entry.
    func showChapter(_ chapter: ChapterRef) async {
        await show(.writing)
        guard screen == .writing, self.chapter(chapter) != nil else { return }
        if selection?.chapter != chapter {
            selection = OutlineSelection(chapter: chapter, scene: nil)
        }
    }

    /// Saves the form of the almanac and the open chapter, for "Sichern".
    func saveAll() async {
        await almanac.flush()
        await flush()
    }

    /// Name of the series folder, the title until the outline is there.
    var folderName: String {
        URL(fileURLWithPath: path).lastPathComponent
    }

    /// Typography rules of the series, all off without an outline.
    var typography: SeriesTypography {
        outline?.typography ?? SeriesTypography(quotes: .off, dash: .off)
    }

    var title: String {
        if let title = outline?.title, !title.isEmpty { return title }
        return folderName
    }

    /// Whether the author may type in the editor now.
    var isWritable: Bool {
        // Behind the almanac the editor takes no input.
        document != nil && !isSwitching && !isChoosing && !isReordering && saving.isWritable
            && screen == .writing
    }

    /// Whether a chapter is open; closing and quitting then always ask the
    /// surface for its text first, whatever the state says.
    var hasOpenChapter: Bool {
        document != nil
    }

    /// Whether closing or quitting has to save or ask first.
    var needsAttention: Bool {
        document != nil && saving.needsAttention
    }

    /// The chapter whose file is open; `needsAttention` speaks of it. During
    /// a switch it is still the chapter before, not the new `selection`.
    var openChapter: ChapterRef? {
        openSelection?.chapter
    }

    /// Label of the open chapter for messages.
    var openChapterLabel: String {
        guard let ref = openSelection?.chapter else { return "" }
        return chapter(ref)?.label ?? ref.file
    }

    // MARK: Editor

    /// Connects the editor surface of the window; its messages come here.
    func attach(editor: EditorController) {
        self.editor = editor
        editor.onChanged = { [weak self] version in self?.editorChanged(version: version) }
        editor.onText = { [weak self] text in self?.editorText(text) }
        editor.onCursorNames = { [weak self] keys, certain, place, confirmed, date in
            self?.cursorNames(keys: keys, certain: certain, place: place, confirmed: confirmed, date: date)
        }
        editor.onCursorNew = { [weak self] name, kind in self?.cursorNew(name: name, kind: kind) }
        editor.onNameAtCursor = { [weak self] request, name in self?.nameAtCursor(request: request, name: name) }
    }

    /// Asks the surface for the name at the cursor (`SeriesSession+Names.swift`).
    func askEditorForName(request: Int) {
        editor?.askName(request: request)
    }

    /// The surface is ready (again): the text it should show. After it lost
    /// its page, that is the text it last reported, kept as unsaved if the
    /// file does not hold it.
    func textForReadySurface() -> String? {
        guard case .text(let loaded) = chapterState else { return nil }
        let shown = saving.latestText?.text ?? loaded
        perform(saving.surfaceReloaded(text: shown, unsaved: shown != document?.text()))
        return shown
    }

    private func editorChanged(version: Int) {
        // Late messages about a chapter already closed or not yet shown.
        guard document != nil, case .text = chapterState else { return }
        if !saving.hasUnsavedInput { firstUnsaved = Date() }
        rescued = false
        perform(saving.changed(version: version))
    }

    private func editorText(_ text: EditorText) {
        guard document != nil, case .text = chapterState else { return }
        log.debug("Text der Fläche, Version \(text.version)")
        // The editor took the version from outside: its words are the new
        // state, written by nobody here. Not before, or input that turns the
        // replacement into a conflict would count the difference as written.
        // Whatever the phase is by now: a second change from outside may
        // have come before this answer.
        if booking.tookOutside(text.text) {
            countLoaded(text.text)
            chapterChangedSinceReview()
        }
        perform(saving.text(text))
        scanNames(text: text.text, version: text.version)
    }

    private func perform(_ action: ChapterSaveAction) {
        switch action {
        case .none:
            break
        case .showConflict, .showMissing:
            // The pane shows the phase. Saving stops until the author
            // chooses: until then the text is kept on this Mac.
            Task { await keepCurrentRecovery() }
        case .scheduleSave:
            scheduleSave()
        case .replaceFromDisk:
            Task { await replaceFromDisk() }
        }
        if RecoveryRule.isSettled(phase: saving.phase, hasUnsavedInput: saving.hasUnsavedInput) {
            dropRecovery()
        }
    }

    private func scheduleSave() {
        autosave?.cancel()
        let elapsed = firstUnsaved.map { Date().timeIntervalSince($0) } ?? 0
        let delay = SaveTiming.delay(sinceFirstUnsaved: elapsed)
        autosave = Task { [weak self] in
            try? await Task.sleep(for: .seconds(delay))
            guard !Task.isCancelled, let self else { return }
            // Not cancelled by the flush it starts.
            self.autosave = nil
            _ = await self.flush()
        }
    }

    /// The text in the editor now: asks the surface and waits for its
    /// answer, at most two seconds, else the last text it sent. Waiting for
    /// the answer itself matters: arriving later, it would pass for the
    /// answer to a `replace` that follows.
    private func currentText() async -> EditorText? {
        guard let editor, editor.status == .ready else { return saving.latestText }
        var answered = false
        editor.requestText { answered = true }
        let deadline = Date().addingTimeInterval(2)
        while !answered, Date() < deadline {
            try? await Task.sleep(for: .milliseconds(10))
        }
        return saving.latestText
    }

    // MARK: Saving

    /// Saves the open chapter now. `true` if the file holds everything typed.
    @discardableResult
    func flush() async -> Bool {
        guard document != nil else { return true }
        autosave?.cancel()
        autosave = nil
        while let running = runningFlush { _ = await running.value }
        let task = Task { [weak self] () -> Bool in
            guard let self else { return false }
            return await self.flushNow()
        }
        runningFlush = task
        let saved = await task.value
        runningFlush = nil
        return saved
    }

    private func flushNow() async -> Bool {
        guard document != nil else { return true }
        if let runningSave { _ = await runningSave.value }
        guard saving.maySave else { return !saving.needsAttention }
        // Always ask the surface: a `changed` still on its way arrives before
        // the answer (editor/README.md, Ablauf 5).
        let current = await currentText()
        guard saving.maySave else { return !saving.needsAttention }
        guard saving.hasUnsavedInput else { return true }
        guard let text = current else { return false }
        return await save(text)
    }

    private func save(_ text: EditorText) async -> Bool {
        guard let document, saving.startSave() else { return false }
        let generation = saving.surfaceGeneration
        let task = Task { [weak self] () -> Bool in
            let result = await Task.detached {
                Result { try document.save(text: text.text, overwrite: false) }
            }.value
            guard let self else { return false }
            return self.finishSave(result, of: text, generation: generation, in: document)
        }
        runningSave = task
        let saved = await task.value
        runningSave = nil
        return saved
    }

    private func finishSave(
        _ result: Result<Void, Error>, of text: EditorText, generation: Int, in saved: ChapterDocument
    ) -> Bool {
        guard saved === document else { return false }
        switch result {
        case .success:
            countSaved(text.text)
            perform(saving.saved(version: text.version, generation: generation))
            if !saving.hasUnsavedInput { firstUnsaved = nil }
            // The file now holds more than the copy kept before, even if the
            // author typed on meanwhile: the copy goes.
            if RecoveryRule.isSuperseded(phase: saving.phase) { dropRecovery() }
            return !saving.hasUnsavedInput
        case .failure(DocumentFailure.ChangedOnDisk):
            perform(saving.saveRefused())
            return false
        case .failure(let error):
            perform(saving.saveFailed(documentFailureText(error)))
            // The editor may hold more than the text of this save: what was
            // typed while it ran. Only if it cannot be asked, this text.
            Task { await keepCurrentRecovery(orElse: text.text) }
            return false
        }
    }

    // MARK: Recovery

    /// Keeps `text` of the open chapter on this Mac if its file cannot take
    /// it now (`RecoveryRule.needsCopy`), in place of what this window kept
    /// for the chapter before.
    private func keepRecovery(_ text: String) {
        guard !rescued, let document, let chapter = openSelection?.chapter,
            RecoveryRule.needsCopy(phase: saving.phase, text: text, fileText: document.text())
        else { return }
        // Under another name after a renaming: the old copy goes first.
        if keptRecoveryFor != chapter { dropRecovery() }
        keptRecoveryFor = chapter
        let entry = RecoveryEntry(
            series: RecoveryStore.key(path), bookFolder: chapter.bookFolder, file: chapter.file,
            text: text, savedAt: Date())
        let store = recoveryStore
        let run = recoveryRun
        let log = self.log
        recoveryWork = Task.detached { [previous = recoveryWork] in
            await previous?.value
            if !store.keep(entry, run: run) {
                log.error("Notkopie nicht geschrieben")
            }
        }
    }

    /// Keeps the text the editor holds now, see `keepRecovery`; `fallback`
    /// if the editor cannot be asked.
    private func keepCurrentRecovery(orElse fallback: String? = nil) async {
        guard let document else { return }
        let text = await currentText()?.text ?? editorTextFallback()?.text ?? fallback
        guard document === self.document, let text else { return }
        keepRecovery(text)
    }

    /// Removes the copy this window keeps: the text is in the file, or the
    /// author put it elsewhere.
    private func dropRecovery() {
        guard let chapter = keptRecoveryFor else { return }
        keptRecoveryFor = nil
        let store = recoveryStore
        let run = recoveryRun
        let series = RecoveryStore.key(path)
        recoveryWork = Task.detached { [previous = recoveryWork] in
            await previous?.value
            store.drop(series: series, bookFolder: chapter.bookFolder, file: chapter.file, run: run)
        }
    }

    // MARK: Changes from outside

    private func diskChanged(_ change: DiskChangeKind, in changed: ChapterDocument) {
        guard changed === document else { return }
        log.debug("Datei von außen: \(String(describing: change), privacy: .public)")
        perform(saving.disk(change == .removed ? .removed : .modified))
    }

    /// Compares the file with the known state, e.g. when the app comes to the front.
    func checkDisk() async {
        guard let document, saving.phase != .saving, saving.phase != .replacing else { return }
        let result = await Task.detached { Result { try document.checkDisk() } }.value
        guard document === self.document else { return }
        switch result {
        case .success(nil): perform(saving.diskUnchanged())
        case .success(.modified): perform(saving.disk(.modified))
        case .success(.removed): perform(saving.disk(.removed))
        // Present but unreadable right now: the watcher reports what follows.
        case .failure: break
        }
    }

    /// Takes the version from outside into the editor as one undoable step.
    private func replaceFromDisk() async {
        guard let document, let editor else { return }
        // Without an answer from the surface nothing is replaced; the file
        // stays unknown to the document, so a later save is refused as a conflict.
        guard let before = await currentText() else { return }
        guard before.version == saving.editorVersion else {
            if saving.phase == .clean && !saving.hasUnsavedInput { return }
            perform(saving.disk(.modified))
            return
        }
        let read = await Task.detached { Result { try document.reload() } }.value
        guard document === self.document else { return }
        if case .failure(let error) = read {
            // Gone meanwhile, or no longer readable: never write over it.
            if case DocumentFailure.Read = error, !FileManager.default.fileExists(atPath: document.path()) {
                perform(saving.disk(.removed))
            }
            // Else perhaps half written by a sync service: the watcher reports
            // the finished version. The document still knows the old state, so
            // a save until then is refused as a conflict.
            log.debug("Fassung von außen nicht lesbar: \(documentFailureText(error), privacy: .private)")
            return
        }
        let theirs = document.text()
        guard saving.startReplace(with: theirs) else {
            // Typed meanwhile: a conflict the pane shows, without an action.
            Task { await keepCurrentRecovery() }
            return
        }
        booking.replacing(with: theirs)
        if theirs == before.text {
            saving.replaceNotNeeded()
            countLoaded(theirs)
            return
        }
        log.debug("Ersetzen ab Version \(before.version)")
        editor.replace(text: theirs, version: before.version)
    }

    // MARK: Choices

    /// Conflict: keeps the text in the editor, the version from outside goes
    /// to `werkstatt/konflikte`.
    func keepMine() async {
        await choose { document, text in
            let copy = try document.keepMine(text: text.text)
            return { session in
                session.countSaved(text.text)
                session.perform(session.saving.resolved(version: text.version))
                session.info = copyInfo(copy, of: String(localized: "Die Fassung von außen"))
            }
        }
    }

    /// Conflict: takes the version from outside, the text in the editor goes
    /// to `werkstatt/konflikte`.
    func takeTheirs() async {
        await choose { document, text in
            let copy = try document.takeTheirs(text: text.text)
            let theirs = document.text()
            return { session in
                session.chapterChangedSinceReview()
                session.show(theirs)
                session.info = copyInfo(copy, of: String(localized: "Deine Fassung"))
            }
        }
    }

    /// Missing file: writes the text in the editor to it again.
    func recreate() async {
        guard let document else { return }
        let listener = listener(for: document)
        await choose { document, text in
            try document.recreate(text: text.text, listener: listener)
            return { session in
                session.countSaved(text.text)
                session.perform(session.saving.resolved(version: text.version))
            }
        }
    }

    /// Missing file: puts the text in the editor to `werkstatt/konflikte`
    /// and closes the chapter.
    func copyAndClose() async {
        await choose { document, text in
            let copy = try document.writeConflictCopy(text: text.text)
            return { session in
                session.closeChapter()
                session.info = copyInfo(copy, of: String(localized: "Der Text des Kapitels"))
            }
        }
    }

    /// Saving failed: tries again now.
    func retrySave() async {
        await flush()
    }

    /// What a choice does on the main actor once its work on disk worked.
    typealias Choice = @MainActor @Sendable (SeriesSession) -> Void

    /// Runs a choice in the background with the text of the editor; what it
    /// returns runs on the main actor if it worked.
    private func choose(
        _ work: @escaping @Sendable (ChapterDocument, EditorText) throws -> Choice
    ) async {
        guard let document, !isChoosing else { return }
        isChoosing = true
        defer { isChoosing = false }
        choiceError = nil
        info = nil
        guard let text = await currentText() ?? editorTextFallback() else {
            choiceError = String(localized: "Der Text im Editor ist nicht zu lesen.")
            return
        }
        let result = await Task.detached { Result { try work(document, text) } }.value
        guard document === self.document else { return }
        switch result {
        case .success(let apply):
            apply(self)
            // A version that arrived during the choice must not hide behind
            // the clean state the choice left: look at the file once more.
            await checkDisk()
        case .failure(DocumentFailure.ChangedOnDisk):
            // The file changed once more (or is back): look at it again. A
            // missing file back unchanged needs no choice any more.
            await checkDisk()
            if saving.phase == .conflict || saving.phase == .missing {
                choiceError = String(localized: "Die Datei hat sich inzwischen noch einmal geändert. Bitte erneut wählen.")
            }
        case .failure(let error):
            choiceError = documentFailureText(error)
        }
    }

    /// Without any `text` message yet the editor holds the loaded text.
    private func editorTextFallback() -> EditorText? {
        if let latest = saving.latestText { return latest }
        guard saving.editorVersion == 0, case .text(let text) = chapterState else { return nil }
        return EditorText(version: 0, text: text)
    }

    /// Puts the text of the editor (if any is unsaved) as a copy to
    /// `werkstatt/konflikte` before the app quits without saving.
    /// Returns why the copy failed, `nil` if it worked or was not needed.
    func rescueUnsaved() async -> String? {
        guard let document, needsAttention else { return nil }
        guard let text = await currentText() ?? editorTextFallback() else {
            return String(localized: "Der Text im Editor ist nicht zu lesen.")
        }
        guard text.text != document.text() || saving.phase == .missing else {
            await settleRecovery()
            return nil
        }
        let result = await Task.detached { Result { try document.writeConflictCopy(text: text.text) } }.value
        // Without a copy in the series the one on this Mac stays for the next start.
        if case .failure(let error) = result { return documentFailureText(error) }
        rescued = true
        await settleRecovery()
        return nil
    }

    /// Removes the copy this window keeps and waits until it is gone, before
    /// the app quits.
    private func settleRecovery() async {
        dropRecovery()
        await finishRecoveryWork()
    }

    /// Waits until the store has done what this window asked of it; before
    /// the app quits, so no copy of text saved meanwhile is left behind.
    func finishRecoveryWork() async {
        await recoveryWork?.value
    }

    // MARK: Loading

    /// Loads the folder again in the background, after saving the open
    /// chapter. The chosen chapter stays only if it still exists; its file
    /// is then compared with what the editor knows. With `loaded` (a new
    /// window, see `SeriesHandover`) the folder is not read once more.
    func reload(
        whileReordering: Bool = false, loaded: SeriesHandover<SeriesOutline>.Loaded? = nil
    ) async {
        // A reordering loads the folder itself once the files are in place.
        guard !isLoading, whileReordering || !isReordering else { return }
        isLoading = true
        defer { isLoading = false }
        let saved = await flush()
        await almanac.flush()
        almanacWritesSeen = almanac.writes
        let path = path
        let loadStart = loaded?.started ?? Date()
        let result: Result<SeriesOutline, Error>
        if let loaded {
            result = .success(loaded.series)
        } else {
            result = await Task.detached { Result(catching: { try loadSeries(path: path) }) }.value
        }
        await almanac.refresh()
        if case .success = result { await loadRecovered() }
        switch result {
        case .success(let outline):
            self.outline = outline
            booking.outlineLoaded()
            savedAt = RecentChapters.kept(savedAt, afterLoadFrom: loadStart)
            loadError = nil
            outlineRevision += 1
            // The almanac may have changed: its names are read anew.
            openNameScanner()
            settleWritingLog()
            guard let selection else { return }
            if chapter(selection.chapter) == nil {
                // Never drop unsaved text: the chapter stays until it is saved or copied.
                if saved && !needsAttention { closeChapter() }
                return
            }
            if selection.scene != nil {
                let numbers = chapter(selection.chapter)?.scenes.map(\.number) ?? []
                let kept = OutlineSelection.keptScene(selection.scene, among: numbers)
                if kept != selection.scene {
                    var changed = selection
                    changed.scene = kept
                    setSelection(changed)
                }
            }
            if document == nil {
                loadChapter()
            } else {
                await checkDisk()
            }
        case .failure(let error):
            outline = nil
            loadError = seriesErrorText(error)
            if needsAttention {
                // The window keeps showing the chapter, so its text and choices stay.
                info = loadError
            } else {
                closeChapter()
            }
        }
    }

    /// The scene already chosen was chosen once more: the cursor goes back to
    /// its start.
    func jumpAgain() {
        jumpRevision += 1
    }

    /// Sets the choice without its side effects.
    private func setSelection(_ new: OutlineSelection?) {
        applyingSelection = true
        selection = new
        applyingSelection = false
    }

    /// Another chapter (or none) was chosen: saves the open one first. If
    /// that fails, the choice goes back and the open chapter stays.
    private func switchChapter() {
        chapterRequest += 1
        let request = chapterRequest
        guard document != nil else {
            loadChapter()
            return
        }
        Task {
            switchesUnderWay += 1
            editor?.setReadOnly(true)
            let saved = await flush()
            switchesUnderWay -= 1
            log.debug("Kapitelwechsel: gesichert \(saved), neueste Wahl \(request == self.chapterRequest)")
            guard request == chapterRequest else { return }
            if saved {
                loadChapter()
            } else {
                editor?.setReadOnly(!isWritable)
                setSelection(openSelection)
                pendingLine = nil
            }
        }
    }

    /// Opens the chosen chapter in the background; only the result for the
    /// latest choice counts. The open one must be saved before.
    private func loadChapter() {
        // Never close a chapter with unsaved text or an open choice; a switch
        // saves before, so this only catches input in a gap.
        if document != nil, !saving.mayCloseDocument {
            setSelection(openSelection)
            pendingLine = nil
            editor?.setReadOnly(!isWritable)
            return
        }
        chapterRequest += 1
        let request = chapterRequest
        // Only the chapter let go while reordering keeps its card.
        if selection?.chapter != openSelection?.chapter { keepNameCard = false }
        closeDocument()
        keepNameCard = false
        guard let selection else {
            // No chapter is open any more: the bar below shows no book.
            openSelection = nil
            chapterState = .none
            return
        }
        chapterState = .loading
        let file = Self.chapterFile(seriesPath: path, chapter: selection.chapter)
        Task {
            let result = await Task.detached { Result { try ChapterDocument.open(path: file.path) } }.value
            guard request == chapterRequest else { return }
            switch result {
            case .success(let document):
                self.document = document
                openSelection = self.selection
                do {
                    try document.watch(listener: listener(for: document))
                } catch {
                    // Still usable; the check on coming to the front remains.
                    info = documentFailureText(error)
                }
                show(document.text())
            case .failure(let error):
                // No text to put the cursor in; a later choice of the chapter is no jump.
                pendingLine = nil
                chapterState = .failed(documentFailureText(error))
            }
        }
    }

    /// The file of `chapter` in the series at `seriesPath`.
    nonisolated static func chapterFile(seriesPath: String, chapter: ChapterRef) -> URL {
        URL(fileURLWithPath: seriesPath, isDirectory: true)
            .appending(components: "baende", chapter.bookFolder, "manuskript", chapter.file)
    }

    /// The chosen chapter could not be read: tries again.
    func retryChapter() {
        guard case .failed = chapterState else { return }
        loadChapter()
    }

    /// Shows `text` of the open file in the editor, from version 0.
    private func show(_ text: String) {
        saving = ChapterSaveState()
        firstUnsaved = nil
        rescued = false
        // After a choice for the version from outside the own text lies in
        // werkstatt/konflikte.
        dropRecovery()
        countLoaded(text)
        chapterState = .text(text)
        chapterRevision += 1
    }

    private func closeChapter() {
        chapterRequest += 1
        // Only closed once nothing is unsaved or the text was put aside.
        dropRecovery()
        closeDocument()
        openSelection = nil
        setSelection(nil)
        chapterState = .none
    }

    private func closeDocument() {
        autosave?.cancel()
        document?.stopWatching()
        document = nil
        saving = ChapterSaveState()
        choiceError = nil
        firstUnsaved = nil
        // A copy still kept stays on this Mac: the window closes without
        // the text being saved or put aside.
        keptRecoveryFor = nil
        booking.closed()
        closeNames()
    }

    /// Ends watching when the window closes.
    func close() {
        closeDocument()
    }

    private func listener(for document: ChapterDocument) -> ChapterDiskListener {
        ChapterDiskListener { [weak self, weak document] change in
            Task { @MainActor in
                guard let self, let document else { return }
                self.diskChanged(change, in: document)
            }
        }
    }

    // MARK: Findings

    /// The chapter whose text the editor shows.
    var shownChapter: ChapterRef? {
        guard case .text = chapterState else { return nil }
        return openSelection?.chapter
    }

    /// Shows `chapter` in the writing screen with the cursor in `line`
    /// (1-based, of a finding). A chapter the outline no longer has stays
    /// closed, and so does everything if the almanac cannot be left.
    func show(chapter: ChapterRef, line: UInt64?) async {
        await show(.writing)
        guard screen == .writing else { return }
        guard self.chapter(chapter) != nil else {
            info = String(localized: "Das Kapitel steht nicht mehr in der Gliederung. Bitte neu prüfen.")
            return
        }
        pendingLine = line.map { (chapter, $0) }
        if shownChapter == chapter {
            lineJumpRevision += 1
        } else if selection?.chapter == chapter {
            // Chosen already: its text is on the way (the chapter before is
            // still being saved, or the file is being read), or it cannot be read.
            if !isSwitching, chapterState != .loading { pendingLine = nil }
        } else {
            selection = OutlineSelection(chapter: chapter, scene: nil)
            // The choice was refused, e.g. while chapters are reordered.
            if selection?.chapter != chapter { pendingLine = nil }
        }
    }

    /// Kind and file name of the entry whose file is `path` (of a finding),
    /// `nil` for a file that is no entry of the almanac.
    private func entryTarget(_ path: String) -> (kind: EntryType, file: String)? {
        EntryFindingPlace.entry(path: path, folders: almanac.forms.map { (kind: $0.kind, folder: $0.folder) })
    }

    /// Whether `path` (of a finding) is the file of an entry of the almanac.
    func isEntryFile(_ path: String) -> Bool {
        entryTarget(path) != nil
    }

    /// The entry whose file is `path`, if the almanac is loaded and has it.
    func entry(atPath path: String) -> AlmanacEntry? {
        guard let target = entryTarget(path) else { return nil }
        return almanac.almanac?.entries.first { $0.kind == target.kind && $0.file == target.file }
    }

    /// Shows the entry whose file is `path` in the almanac screen, with the
    /// finding above its form and its line marked. An entry the almanac no
    /// longer has stays closed, and so does everything if the open chapter
    /// cannot be left.
    func show(
        entryAt path: String, line: UInt64?, anchor: FindingAnchor?, message: String, excerpt: String?
    ) async {
        await show(.almanac)
        guard screen == .almanac else { return }
        if entry(atPath: path) == nil {
            // The screen was open already: the entry may be newer than its list.
            await almanac.refresh()
        }
        guard let entry = entry(atPath: path) else {
            review.tell(String(localized: "Der Eintrag steht nicht mehr im Almanach. Bitte neu prüfen."))
            return
        }
        review.tell(nil)
        let ref = EntryRef(kind: entry.kind, id: entry.id)
        await almanac.open(
            EntryFindingMark(ref: ref, path: path, line: line, anchor: anchor?.core, message: message, excerpt: excerpt))
    }

    /// Whether the editor holds text the file does not have yet.
    var hasUnsavedInput: Bool {
        document != nil && saving.hasUnsavedInput
    }

    /// The file of the open chapter is no longer the one the last check
    /// read: its lines may have moved.
    private func chapterChangedSinceReview() {
        guard let chapter = openSelection?.chapter else { return }
        review.chapterChanged(chapter)
    }

    /// The line wished for the chapter shown now; asked once.
    func takePendingLine() -> UInt64? {
        guard let pending = pendingLine else { return nil }
        pendingLine = nil
        return pending.chapter == shownChapter ? pending.line : nil
    }

    // MARK: Statistics

    /// The file holds `text` now, read or taken from outside: nothing was written.
    private func countLoaded(_ text: String) {
        let key = openSelection.map { WordBooking.key(bookFolder: $0.chapter.bookFolder, file: $0.chapter.file) }
        booking.loaded(chapter: key, words: Int(clamping: manuscriptWordCount(text: text)))
    }

    /// The app wrote `text` to the file: what came or went since the state
    /// before counts for the session and the day.
    private func countSaved(_ text: String) {
        chapterChangedSinceReview()
        let delta = booking.saved(words: Int(clamping: manuscriptWordCount(text: text)))
        if let chapter = openSelection?.chapter { savedAt[chapter] = Date() }
        guard delta != 0 else { return }
        writingLog = logStore.add(delta, on: WritingDay.key(for: Date()), forSeriesAt: path)
        settleWritingLog()
    }

    /// Brings the words of this Mac into the series folder and takes over
    /// what other devices wrote there.
    func settleWritingLog() {
        let settled = logStore.settle(forSeriesAt: path)
        Task { [weak self] in
            await settled.value
            guard let self else { return }
            let now = self.logStore.log(forSeriesAt: self.path)
            if now != self.writingLog { self.writingLog = now }
        }
    }

    /// The words written today.
    var todayWords: Int {
        writingLog.words(on: WritingDay.key(for: Date()))
    }

    /// `tagesziel_woerter` of the series.
    var dailyGoal: UInt64? {
        outline?.dailyWordGoal
    }

    /// The book of the open chapter.
    var openBook: BookOutline? {
        guard let ref = openSelection?.chapter else { return nil }
        return book(folder: ref.bookFolder)
    }

    /// The words of `book`, with every chapter read or saved since the
    /// outline was loaded as its file holds it now.
    func words(of book: BookOutline) -> Int {
        booking.bookWords(folder: book.folder, chapters: book.chapters.map { ($0.file, $0.words) })
    }

    // MARK: Overview

    /// One row of "Zuletzt bearbeitet".
    struct RecentChapter: Identifiable, Equatable {
        let chapter: ChapterRef
        let bookLabel: String
        let chapterLabel: String
        let modified: Date
        let words: Int
        var id: ChapterRef { chapter }
    }

    /// The chapters of the series last worked on, newest first.
    var recentChapters: [RecentChapter] {
        guard let outline else { return [] }
        let candidates = outline.books.flatMap { candidates(of: $0) }
        return RecentChapters.newest(candidates).compactMap { candidate in
            guard let book = book(folder: candidate.chapter.bookFolder),
                let chapter = chapter(candidate.chapter), let modified = candidate.modified
            else { return nil }
            return RecentChapter(
                chapter: candidate.chapter, bookLabel: book.label, chapterLabel: chapter.label,
                modified: modified,
                words: booking.chapterWords(folder: book.folder, file: chapter.file, outline: chapter.words))
        }
    }

    /// The chapter the card of `book` opens: the one last worked on, else the first.
    func entryChapter(of book: BookOutline) -> ChapterRef? {
        RecentChapters.entry(of: candidates(of: book))
    }

    private func candidates(of book: BookOutline) -> [RecentChapters.Candidate] {
        let renumbered = renumberedStore.times(forSeriesAt: path)
        return book.chapters.map { chapter in
            let ref = ChapterRef(bookFolder: book.folder, file: chapter.file)
            let worked = renumbered.shown(ref, modified: chapter.modified)
            return RecentChapters.Candidate(
                chapter: ref,
                modified: RecentChapters.time(of: ref, outline: worked, saved: savedAt))
        }
    }

    /// Opens `chapter` at its start, like a click in the outline.
    func open(_ chapter: ChapterRef) {
        selection = OutlineSelection(chapter: chapter, scene: nil)
    }

    /// Back to the series overview: no chapter chosen. The open chapter is
    /// saved first, as before any other chapter; if that fails, it stays.
    func showOverview() {
        selection = nil
    }

    /// Writes the daily goal to `reihe.yml`; `nil` removes it.
    func setDailyGoal(_ goal: UInt64?) async {
        let path = path
        await setGoal { try setDailyWordGoal(seriesPath: path, goal: goal) }
    }

    /// Writes the word goal of the book in `folder` to its `band.yml`; `nil` removes it.
    func setBookGoal(_ goal: UInt64?, folder: String) async {
        let path = path
        await setGoal { try setBookWordGoal(seriesPath: path, bookFolder: folder, goal: goal) }
    }

    /// Loads the folder again after a file of the series was changed by
    /// Writer outside the editor (a goal, a setting in `reihe.yml`).
    func reloadAfterChange() async {
        // A load under way may have read the file before the change was written.
        while isLoading || isReordering {
            try? await Task.sleep(for: .milliseconds(20))
        }
        await reload()
    }

    private func setGoal(_ write: @escaping @Sendable () throws -> Void) async {
        guard !isSettingGoal else { return }
        isSettingGoal = true
        defer { isSettingGoal = false }
        goalError = nil
        let result = await Task.detached { Result { try write() } }.value
        switch result {
        case .success:
            await reloadAfterChange()
        case .failure(let error):
            goalError = goalFailureText(error)
        }
    }

    // MARK: Reordering

    /// Whether chapters or scenes are being reordered (`SeriesSession+Reorder.swift`).
    private(set) var isReordering = false
    /// The steps of reordering that can be taken back.
    private(set) var reorderHistory = ReorderHistory()
    /// Which rows of the outline are open; kept here, so a change of the
    /// screen keeps them.
    var outlineExpansion = OutlineExpansion()

    /// Marks a reordering as running; `false` if something else runs that
    /// reads or writes the files of the series.
    func beginReorder() -> Bool {
        guard !isReordering, !isLoading, !isSwitching, !isChoosing, !isSettingGoal,
            chapterState != .loading
        else { return false }
        isReordering = true
        // At once, not with the next update of the view: what is typed from
        // here on would not be in the text saved before the files change.
        editor?.setReadOnly(true)
        return true
    }

    func endReorder() {
        isReordering = false
        editor?.setReadOnly(!isWritable)
    }

    /// Closes the file of the open chapter if it lies in the book
    /// `bookFolder`, before its files are renamed. The chapter stays chosen
    /// and shown; `reload` opens its file again. Only after a save.
    func releaseOpenChapter(inBook bookFolder: String) {
        guard document != nil, openSelection?.chapter.bookFolder == bookFolder else { return }
        chapterRequest += 1
        keepNameCard = true
        closeDocument()
    }

    /// Files of the book `bookFolder` got the new names `names`: the choice
    /// and the steps kept follow. With `previousOrder` (the order before, in
    /// the new names) the change is kept as a step to take back, with the
    /// sources `left` it could not change.
    func chaptersRenamed(
        inBook bookFolder: String, _ names: [String: String], previousOrder: [String]?, left: [SourceLeft]
    ) {
        reorderHistory.renamed(inBook: bookFolder, names)
        if let previousOrder {
            reorderHistory.push(.chapters(bookFolder: bookFolder, previousOrder: previousOrder, left: left))
        }
        follow(OutlineReorder.names(inBook: bookFolder, names))
    }

    /// A chapter went into another book: the choice follows. `step` takes it
    /// back; `names` are the new names in both books.
    ///
    /// The steps before keep their names, see `ReorderHistory.renamed`.
    func chapterMoved(_ names: ChapterNames, step: ChapterMoveStep) {
        reorderHistory.push(.chapterMove(step))
        follow(names)
    }

    /// The move of a chapter into another book was taken back.
    func chapterMoveUndone(_ step: ChapterMoveStep) {
        follow(step.namesBack)
    }

    /// Chapters got the new names `names`: what the window keeps about them
    /// follows.
    private func follow(_ names: ChapterNames) {
        guard !names.isEmpty else { return }
        review.chaptersRenamed(names)
        savedAt = RecentChapters.renamed(savedAt, names)
        outlineExpansion.renamed(names)
        openSelection = openSelection?.renamed(names)
        if let selection { setSelection(selection.renamed(names)) }
    }

    /// Scene `from` of `chapter` went to place `to`: a chosen scene stays
    /// the same scene. With `textAfter` the move is kept as a step to take back.
    func sceneMoved(in chapter: ChapterRef, from: UInt32, to: UInt32, textAfter: String?) {
        if let textAfter {
            reorderHistory.push(.scene(chapter: chapter, from: from, to: to, textAfter: textAfter))
        }
        // The file was written anew: the lines of its findings moved.
        review.chapterChanged(chapter)
        openSelection = openSelection?.afterSceneMove(in: chapter, from: from, to: to)
        if let selection { setSelection(selection.afterSceneMove(in: chapter, from: from, to: to)) }
    }

    /// Scene `scene` of `source` went to place `place` of `target`; `changes`
    /// take it back.
    func sceneTransferred(
        from source: ChapterRef, scene: UInt32, to target: ChapterRef, at place: UInt32, changes: [TextChange]
    ) {
        reorderHistory.push(.sceneTransfer(from: source, scene: scene, to: target, place: place, changes: changes))
        // Both files were written anew: the lines of their findings moved.
        review.chapterChanged(source)
        review.chapterChanged(target)
        openSelection = openSelection?.afterSceneTransfer(from: source, scene: scene, to: target, at: place)
        if let selection {
            setSelection(selection.afterSceneTransfer(from: source, scene: scene, to: target, at: place))
        }
    }

    /// The move of scene `scene` of `source` to place `place` of `target` was
    /// taken back.
    func sceneTransferUndone(from source: ChapterRef, scene: UInt32, to target: ChapterRef, at place: UInt32) {
        review.chapterChanged(source)
        review.chapterChanged(target)
        // The way back is the same move the other way round.
        openSelection = openSelection?.afterSceneTransfer(from: target, scene: place, to: source, at: scene)
        if let selection {
            setSelection(selection.afterSceneTransfer(from: target, scene: place, to: source, at: scene))
        }
    }

    /// Forgets the newest step of reordering.
    func dropLastReorderStep() {
        reorderHistory.dropLast()
    }

    /// Forgets the newest step of reordering, as it can never be taken back,
    /// and those that only made sense after it.
    func dropLostReorderStep() {
        reorderHistory.dropLost()
    }

    // MARK: Outline

    /// Where the editor puts the cursor: at the start of the chosen scene as
    /// the outline knows it, without a scene at the start of the text.
    var cursor: UInt64 {
        guard let selection, let number = selection.scene,
            let scene = scene(number, of: selection.chapter)
        else { return 0 }
        // Counted in the text without byte order mark, as `ChapterDocument` reads it.
        return scene.cursor
    }

    func scene(_ number: UInt32, of ref: ChapterRef) -> SceneOutline? {
        chapter(ref)?.scenes.first { $0.number == number }
    }

    func book(folder: String) -> BookOutline? {
        outline?.books.first { $0.folder == folder }
    }

    func chapter(_ ref: ChapterRef) -> ChapterOutline? {
        book(folder: ref.bookFolder)?.chapters.first { $0.file == ref.file }
    }
}

/// Hands changes of the file from the watcher thread on.
final class ChapterDiskListener: DiskListener {
    private let onChange: @Sendable (DiskChangeKind) -> Void

    init(_ onChange: @escaping @Sendable (DiskChangeKind) -> Void) {
        self.onChange = onChange
    }

    func changed(change: DiskChangeKind) {
        onChange(change)
    }
}

/// "<wer> liegt jetzt unter werkstatt/konflikte/<name>."
func copyInfo(_ path: String, of whose: String) -> String {
    let name = URL(fileURLWithPath: path).lastPathComponent
    return String(localized: "\(whose) liegt jetzt unter werkstatt/konflikte/\(name).")
}

/// The German text of the core for a `DocumentFailure`; never the
/// `localizedDescription`, which shows the Swift case.
func documentFailureText(_ error: Error) -> String {
    switch error {
    case DocumentFailure.ChangedOnDisk(let message),
         DocumentFailure.Read(let message),
         DocumentFailure.Write(let message),
         DocumentFailure.NotText(let message),
         DocumentFailure.Unencodable(let message),
         DocumentFailure.Watch(let message):
        return message
    default:
        return String(localized: "Unerwarteter Fehler im Kern.")
    }
}

/// The German text of the core for a `GoalFailure`.
func goalFailureText(_ error: Error) -> String {
    switch error {
    case GoalFailure.NoBook(let message),
         GoalFailure.Read(let message),
         GoalFailure.Refused(let message),
         GoalFailure.ChangedOnDisk(let message),
         GoalFailure.Write(let message):
        return message
    default:
        return String(localized: "Unerwarteter Fehler im Kern.")
    }
}
