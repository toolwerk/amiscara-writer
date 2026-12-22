import Foundation
import Observation

/// The list of findings of one series window: runs the checks of the core
/// in the background and carries out what the author decides about a
/// finding. The rules of the list are in `FindingList.swift`.
///
/// A check reads the files, so the open chapter is saved first. "Gewollt"
/// is kept by the core in `pruefung/gewollt.yml` of the series, setting
/// aside only here, as long as the window is open.
@MainActor
@Observable
final class FindingsReview {
    enum Phase: Equatable {
        /// No check ran in this window yet.
        case never
        case running
        case done
        /// The series could not be checked; the reason for the author.
        case failed(String)
    }

    let path: String
    private(set) var phase: Phase = .never
    private(set) var list = FindingList()
    /// Why the intended findings could not be read; all count as open then.
    private(set) var note: String?
    /// Whether the entry open in the almanac could not be saved before the
    /// last check: its findings are those of the file, not of the form.
    private(set) var unsavedEntry = false
    /// Why the last decision was not carried out, or why the last click on
    /// a finding did not lead to its place.
    private(set) var actionError: String?
    /// Whether a decision that writes is under way.
    private(set) var isActing = false
    /// Counts every new list of findings: the editor marks their lines anew.
    private(set) var runRevision = 0
    /// Counts every decision about a finding: the editor keeps the places
    /// and hides or shows the lines.
    private(set) var decisionRevision = 0
    /// Whether the window shows the list.
    var isShown = false
    /// The part of the series the author chose for the next run; `scope` is
    /// what holds of it now. Kept only as long as the window is open.
    var chosenScope: RunScope = .series
    /// Every check of the core.
    let allChecks: [RunCheck]
    /// `RunCheck.id` of the checks chosen for the next run.
    var checks: Set<String>
    /// What the list shows the findings of, and when that run ended.
    private(set) var lastRun: (run: FindingRun, finished: Date)?
    /// The check whose findings are shown, `nil` for all.
    var origin: String?
    /// Whether intended findings and those set aside are shown too.
    var showsDone = false

    /// The window of the series: saves before a check and loads again after
    /// a proposal changed a file.
    @ObservationIgnored weak var session: SeriesSession?
    @ObservationIgnored private var runs = 0
    /// The chapters whose file changed since the run under way began to read.
    @ObservationIgnored private var changedDuringRun: Set<ChapterRef> = []
    /// Whether chapter files got new names since the run under way began to read.
    @ObservationIgnored private var renamedDuringRun = false
    /// What the latest run checks; its chapter follows new file names.
    @ObservationIgnored private var underway: FindingRun?

    init(path: String) {
        self.path = path
        allChecks = findingChecks().map { RunCheck(id: $0.id, label: $0.label) }
        checks = Set(allChecks.map(\.id))
    }

    var isRunning: Bool { phase == .running }

    /// Whether a run can start now.
    var canRun: Bool { !isRunning && !isActing && !checks.isEmpty }

    /// The part of the series the next run is about.
    var scope: RunScope {
        FindingRun.valid(
            chosenScope, bookFolders: session?.outline?.books.map(\.folder) ?? [],
            openChapter: session?.selection?.chapter)
    }

    /// The findings to show now.
    var visible: [FindingItem] {
        list.visible(origin: origin, showDone: showsDone)
    }

    /// Runs the chosen checks on the chosen part of the series. Only the
    /// result of the latest run counts; while a decision is written, no
    /// check starts.
    func run() async {
        guard !isActing, !checks.isEmpty else { return }
        await check(FindingRun(scope: scope, checks: checks))
    }

    private func check(_ wanted: FindingRun) async {
        underway = wanted
        runs += 1
        let run = runs
        phase = .running
        actionError = nil
        // The checks read the files; what is typed must be in them first.
        // An entry open in the form of the almanac as well.
        let entrySaved = await session?.almanac.flush() ?? true
        let saved = await session?.flush() ?? true
        // Overtaken while saving: `underway` and what changed belong to the newer run.
        guard run == runs else { return }
        changedDuringRun = []
        renamedDuringRun = false
        let current = underway ?? wanted
        let path = path
        let scope = FindingScope(current.scope)
        let checks = Array(current.checks)
        let result = await Task.detached {
            Result { try reviewSeriesRun(path: path, scope: scope, checks: checks) }
        }.value
        guard run == runs else { return }
        // Reordering renames files: a result read meanwhile may hold old or
        // new names, and the list is told the new ones only at its end.
        var reordered = renamedDuringRun
        while session?.isReordering == true {
            reordered = true
            try? await Task.sleep(for: .milliseconds(20))
        }
        guard run == runs else { return }
        if reordered || renamedDuringRun {
            await check(underway ?? current)
            return
        }
        switch result {
        case .success(let review):
            var stale = changedDuringRun
            // Not saved, or typed since: the lines of the file are not those of the editor.
            if !saved || session?.hasUnsavedInput == true, let shown = session?.shownChapter {
                stale.insert(shown)
            }
            list.replace(
                with: review.findings.enumerated().map { FindingItem(id: $0.offset, finding: $0.element) },
                stale: stale)
            note = review.note
            unsavedEntry = !entrySaved
            lastRun = (current, Date())
            if let origin, !list.origins.contains(origin) { self.origin = nil }
            phase = .done
        case .failure(let error):
            phase = .failed(seriesErrorText(error))
        }
        runRevision += 1
    }

    /// The file of `chapter` changed (saved here or taken from outside):
    /// the lines of its findings may have moved.
    func chapterChanged(_ chapter: ChapterRef) {
        changedDuringRun.insert(chapter)
        list.markStale(chapter)
    }

    /// Chapters got the new names `names` while their text stayed.
    func chaptersRenamed(_ names: ChapterNames) {
        list.renameChapters(names)
        chosenScope = chosenScope.renamed(names)
        underway = underway?.renamed(names)
        if let last = lastRun { lastRun = (last.run.renamed(names), last.finished) }
        changedDuringRun = Set(changedDuringRun.map { $0.renamed(names) })
        // A run under way read the old names: its findings would point at other files.
        if isRunning { renamedDuringRun = true }
    }

    /// Reordering the book in `bookFolder` failed half way: some of `files`
    /// may have new names. Their findings count as changed until the next check.
    func chaptersUncertain(inBook bookFolder: String, files: [String]) {
        for file in files {
            chapterChanged(ChapterRef(bookFolder: bookFolder, file: file))
        }
    }

    /// Carries out the proposal of `item`, then loads and repeats the last run.
    func accept(_ item: FindingItem) async {
        guard let proposal = item.proposal, !isActing else { return }
        isActing = true
        defer { isActing = false }
        let path = path
        let file = item.path
        let suggestion = FindingSuggestion(
            text: proposal.text, line: proposal.line, column: proposal.column, old: proposal.old, new: proposal.new)
        // A proposal about a chapter is written into its file: what is typed
        // there must be saved first, or the two would meet as a conflict.
        let done = await act(needsChapterSaved: item.chapter != nil) {
            try applyFindingSuggestion(path: path, file: file, suggestion: suggestion)
        }
        guard done else { return }
        // A finding shown above the form of this entry is dealt with.
        if session?.almanac.findingMark?.path == item.path { session?.almanac.closeFindingMark() }
        // The outline shows messages about the changed file.
        await session?.reload()
        // The run the finding came from, whatever is chosen by now.
        await check(lastRun?.run ?? FindingRun(scope: scope, checks: checks))
    }

    /// Remembers `item` as intended in the series folder, or forgets it.
    func setIntended(_ item: FindingItem, _ intended: Bool) async {
        guard !isActing, !isRunning else { return }
        isActing = true
        defer { isActing = false }
        let path = path
        let key = item.key
        let mark = FindingMark(kind: key.kind, path: key.path, message: key.message, place: key.place)
        let done = await act {
            try setFindingIntended(path: path, mark: mark, intended: intended)
        }
        guard done else { return }
        list.setIntended(key, intended)
        decisionRevision += 1
    }

    /// "Bestätigen" with the candidate `key` (`<kind>:<id>`) or "Verwerfen"
    /// (`nil`) on a finding of the check "Erwähnungen": remembers the
    /// decision in `pruefung/erwaehnungen.yml`, then finds the names in the
    /// editor again and repeats the last run.
    func decideMention(_ item: FindingItem, key: String?) async {
        guard let mention = item.mention, !mention.isOrphan, !isActing, !isRunning else { return }
        let entry = key.flatMap(SeriesSession.entryRef)
        if let key {
            guard mention.candidates.contains(where: { $0.key == key }), entry != nil else { return }
        }
        let place = MentionPlace(line: mention.line, word: mention.word, nr: mention.nr)
        let path = path
        let file = item.path
        // The finding is about the saved file: what is typed must be in it
        // first, then the core checks that the place is still there.
        await decided(item, needsChapterSaved: true) {
            try decideMentionCore(path: path, place: place, entry: entry, file: file)
        }
    }

    /// "Entfernen" on a decision that no longer finds its place, or taking
    /// back a decision: the place is a suggestion again.
    func forgetMention(_ item: FindingItem) async {
        guard let mention = item.mention, !isActing, !isRunning else { return }
        let place = MentionPlace(line: mention.line, word: mention.word, nr: mention.nr)
        let path = path
        await decided(item) { try forgetMentionCore(path: path, place: place) }
    }

    private func decided(
        _ item: FindingItem, needsChapterSaved: Bool = false, _ work: @escaping @Sendable () throws -> Void
    ) async {
        isActing = true
        let done = await act(needsChapterSaved: needsChapterSaved, work)
        isActing = false
        guard done else { return }
        session?.openNameScanner()
        await check(lastRun?.run ?? FindingRun(scope: scope, checks: checks))
    }

    /// A decision about a mention was made beside the editor: a shown run
    /// with the check "Erwähnungen" is repeated, so that the place leaves it.
    func mentionsDecided() {
        guard let run = lastRun?.run, run.checks.contains("erwaehnungen"), !isRunning, !isActing else { return }
        Task { await check(run) }
    }

    /// Says why a click on a finding did not lead to its place; `nil` once
    /// a click led there.
    func tell(_ text: String?) {
        actionError = text
    }

    /// Sets `item` aside as long as the window is open.
    func dismiss(_ item: FindingItem) {
        list.dismiss(item.key)
        decisionRevision += 1
    }

    /// Takes back setting `item` aside.
    func restore(_ item: FindingItem) {
        list.restore(item.key)
        decisionRevision += 1
    }

    /// Runs `work` in the background; `false` if it failed. The caller holds
    /// `isActing`, so one decision is written at a time.
    private func act(
        needsChapterSaved: Bool = false, _ work: @escaping @Sendable () throws -> Void
    ) async -> Bool {
        actionError = nil
        // A proposal changes a file; what is typed must be in the files first,
        // also an entry open in the form of the almanac, which the proposal may be about.
        guard await session?.almanac.flush() ?? true else {
            actionError = String(localized: "Der Eintrag im Almanach ist nicht gesichert. Kläre das erst dort, dann lässt sich der Fund entscheiden.")
            return false
        }
        let saved = await session?.flush() ?? true
        guard saved || !needsChapterSaved else {
            actionError = String(localized: "Das offene Kapitel ist nicht gesichert. Kläre das erst dort, dann lässt sich der Vorschlag annehmen.")
            return false
        }
        let result = await Task.detached { Result { try work() } }.value
        if case .failure(let error) = result {
            actionError = reviewFailureText(error)
            return false
        }
        return true
    }
}

extension FindingScope {
    init(_ scope: RunScope) {
        switch scope {
        case .series: self = .series
        case .book(let folder): self = .book(bookFolder: folder)
        case .chapter(let chapter): self = .chapter(bookFolder: chapter.bookFolder, file: chapter.file)
        }
    }
}

extension FindingItem {
    /// A finding of the core at place `id` of its list.
    init(id: Int, finding: ReviewFinding) {
        self.init(
            id: id,
            key: FindingKey(
                kind: finding.mark.kind, path: finding.mark.path, message: finding.mark.message,
                place: finding.mark.place),
            origin: finding.origin,
            path: finding.path,
            chapter: finding.chapter.map { ChapterRef(bookFolder: $0.bookFolder, file: $0.file) },
            line: finding.line,
            excerpt: finding.excerpt,
            message: finding.message,
            proposal: finding.suggestion.map {
                FindingProposal(text: $0.text, line: $0.line, column: $0.column, old: $0.old, new: $0.new)
            },
            intended: finding.intended,
            anchor: finding.anchor.map { FindingAnchor($0) },
            mention: finding.mention.map { mention in
                FindingMentionChoice(
                    line: mention.place.line, word: mention.place.word, nr: mention.place.nr,
                    candidates: mention.candidates.map {
                        MentionCandidateChoice(key: $0.entry.kind.nameKey + ":" + $0.entry.id, name: $0.name)
                    })
            })
    }
}

/// The German text of the core for a `ReviewFailure`; never the
/// `localizedDescription`, which shows the Swift case.
func reviewFailureText(_ error: Error) -> String {
    switch error {
    case ReviewFailure.Store(let message),
         ReviewFailure.Full(let message),
         ReviewFailure.Path(let message),
         ReviewFailure.Changed(let message),
         ReviewFailure.Suggestion(let message),
         ReviewFailure.Read(let message),
         ReviewFailure.Write(let message),
         ReviewFailure.Decisions(let message):
        return message
    default:
        return String(localized: "Unerwarteter Fehler im Kern.")
    }
}

/// The functions of the core, under names that do not clash with the
/// methods of `FindingsReview`.
private func decideMentionCore(path: String, place: MentionPlace, entry: EntryRef?, file: String) throws {
    try decideMention(path: path, place: place, entry: entry, file: file, saved: true)
}

private func forgetMentionCore(path: String, place: MentionPlace) throws {
    try forgetMention(path: path, place: place)
}
