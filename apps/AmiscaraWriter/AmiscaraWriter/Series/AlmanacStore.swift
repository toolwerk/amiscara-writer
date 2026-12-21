import Foundation
import Observation

/// A finding of the checks in an entry, shown above its form.
struct EntryFindingMark: Equatable {
    let ref: EntryRef
    /// The file of the finding, relative to the series folder.
    let path: String
    /// 1-based line in the file of the entry when it was checked.
    let line: UInt64?
    /// Finds the line in the file as it is now.
    let anchor: LineAnchor?
    let message: String
    let excerpt: String?
}

/// The almanac of one series window: the entries from the core, what the
/// list shows of them, the chosen entry and the text of its form.
///
/// The form saves itself: `flush` writes what the author changed, one place
/// of the file at a time, when a field is left, before another entry, kind
/// or screen, with "Sichern", and before the window closes or the app quits.
/// If the core refuses a change or the file changed from outside, nothing
/// is written, the input stays in the form and `problem` says why.
///
/// Saving the form and loading the almanac run one after the other in one
/// queue, in the order they are asked for, so the file of the entry is never
/// written and read at the same time.
@MainActor
@Observable
final class AlmanacStore {
    let path: String
    /// The forms of the eight kinds, in the order of the core.
    let forms: [EntryForm]

    private(set) var almanac: Almanac?
    /// The text of the core if the last load failed.
    private(set) var loadError: String?
    private(set) var isLoading = false
    /// The kind whose entries the list shows.
    private(set) var kind: EntryType = .figure
    var query = ""
    var filter = AlmanacFilter()
    private(set) var selection: EntryRef?
    /// The form as typed; `nil` without an entry or while it loads.
    private(set) var draft: EntryDraft?
    /// Why the last save, load or choice did not work.
    private(set) var problem: String?
    /// Counts every choice of an entry, kind or screen that was refused because
    /// the form could not be saved. The views read it, so a control that
    /// already shows the refused choice goes back to what is chosen.
    private(set) var refusals = 0
    /// Counts every change written to the folder, so the window knows when
    /// its outline is older than the almanac.
    private(set) var writes = 0
    /// The finding the form shows above its fields; it goes with another entry.
    private(set) var findingMark: EntryFindingMark?
    /// Counts every finding shown, so the form marks its line once each time.
    private(set) var markRevision = 0
    /// The last `markRevision` the form dealt with; kept here, so a form
    /// built anew after a change of screen does not mark the line again.
    private(set) var handledMarkRevision = 0
    /// Per section of the form the 1-based line in the file of its first
    /// text line, as the file was last read.
    private var sectionLines: [String: UInt64] = [:]
    /// The 1-based line the shown finding has in the file as last read; `nil`
    /// if that is not certain, since the file changed after the check.
    private(set) var findingLine: UInt64?

    /// The form as the file holds it.
    @ObservationIgnored private var baseline: EntryDraft?
    @ObservationIgnored private var document: EntryDocument?
    /// The text of the file, as last read.
    @ObservationIgnored private var fileText: String?
    /// Set once the screen was shown: only then the almanac is loaded.
    @ObservationIgnored private var wanted = false
    /// Saving and loading, one at a time.
    @ObservationIgnored private let fileWork = SerialWork()
    @ObservationIgnored private var openRequest = 0
    /// The file last read for the form; still known when the entry is gone
    /// from the almanac.
    @ObservationIgnored private var openedFile: String?

    init(path: String) {
        self.path = path
        forms = entryForms()
    }

    // MARK: List

    func form(of kind: EntryType) -> EntryForm? {
        forms.first { $0.kind == kind }
    }

    func entries(of kind: EntryType) -> [AlmanacEntry] {
        almanac?.entries.filter { $0.kind == kind } ?? []
    }

    /// The entries of the chosen kind as the list rules need them.
    var items: [AlmanacItem] {
        entries(of: kind).map {
            AlmanacItem(
                id: $0.id, name: $0.name, aliases: $0.aliases, stage: $0.stage, module: $0.module,
                category: $0.category, hasGaps: !$0.gaps.isEmpty, checkKind: $0.checkKind)
        }
    }

    /// What the list shows: the entries of the kind that match search and filter.
    var visibleItems: [AlmanacItem] {
        AlmanacList.visible(items, query: query, filter: filter)
    }

    func entry(_ ref: EntryRef) -> AlmanacEntry? {
        almanac?.entries.first { $0.kind == ref.kind && $0.id == ref.id }
    }

    var selectedEntry: AlmanacEntry? {
        selection.flatMap(entry)
    }

    /// Path of the chosen entry in the series folder, for the head of the form.
    var selectedPath: String? {
        guard let entry = selectedEntry, let folder = form(of: entry.kind)?.folder else { return nil }
        return "almanach/\(folder)/\(entry.file)"
    }

    // MARK: Form

    /// Whether the form holds input the file does not.
    var hasUnsavedInput: Bool {
        guard let draft, let baseline else { return false }
        return draft.isDirty(against: baseline)
    }

    func text(_ slot: EntrySlot) -> String {
        draft?[slot] ?? ""
    }

    func setText(_ slot: EntrySlot, _ text: String) {
        draft?[slot] = text
    }

    /// Whether the recommended field `key` has no value in the form.
    func isGap(_ field: EntryFormField) -> Bool {
        field.need == .recommended && draft?.value(of: field.key) == .empty
    }

    /// Takes back what the author typed and the file does not hold.
    func discardInput() {
        draft = baseline
        problem = nil
        if document == nil, let selection, entry(selection) == nil {
            self.selection = nil
            draft = nil
            baseline = nil
        }
    }

    // MARK: Choosing

    /// The screen is shown: loads the almanac, the first time and again
    /// every time after, since chapters may have changed meanwhile.
    func shown() async {
        wanted = true
        await refresh()
    }

    /// Saves the form before another choice; counts the choice as refused
    /// if that does not work.
    private func savedForChoice() async -> Bool {
        if await flush() { return true }
        refusals += 1
        return false
    }

    /// Shows the entries of another kind, after saving the form.
    func choose(kind new: EntryType) async {
        guard new != kind, await savedForChoice() else { return }
        kind = new
        filter = AlmanacFilter()
        select(nil)
    }

    /// Chooses the entry `id` of the shown kind (or none), after saving the form.
    func choose(id: String?) async {
        let new = id.map { EntryRef(kind: kind, id: $0) }
        guard new != selection, await savedForChoice() else { return }
        select(new)
    }

    /// Shows the entry `ref` of any kind, after saving the form; search and
    /// filter go if they would hide it.
    func open(_ ref: EntryRef) async {
        guard ref != selection, entry(ref) != nil, await savedForChoice() else { return }
        show(ref)
    }

    /// Shows the entry of `mark` with the finding above its form, also if it
    /// is chosen already.
    func open(_ mark: EntryFindingMark) async {
        guard entry(mark.ref) != nil else { return }
        if mark.ref != selection {
            guard await savedForChoice() else { return }
        }
        findingMark = mark
        markRevision += 1
        locateFinding()
        if mark.ref != selection { show(mark.ref) }
    }

    /// Takes the finding away from the form.
    func closeFindingMark() {
        findingMark = nil
        locateFinding()
    }

    /// Looks up where the shown finding stands in the file as last read.
    private func locateFinding() {
        guard let anchor = shownFindingMark?.anchor, let fileText else {
            findingLine = nil
            return
        }
        findingLine = lineOfFinding(text: fileText, anchor: anchor)
    }

    /// The form dealt with the finding of `revision`: its line is marked, or
    /// it will not be.
    func handledMark(_ revision: Int) {
        handledMarkRevision = revision
    }

    /// The finding shown for the chosen entry.
    var shownFindingMark: EntryFindingMark? {
        guard let findingMark, findingMark.ref == selection else { return nil }
        return findingMark
    }

    /// Whether the form should say that the line of the shown finding is no longer
    /// certain; not while the file is still being read.
    var findingLineIsLost: Bool {
        shownFindingMark?.line != nil && findingLine == nil && draft != nil && !hasUnsavedInput
    }

    /// The section and 0-based line in its text where the shown finding lies;
    /// `nil` if it lies outside every section, or while the form holds input
    /// the file does not, since its lines may no longer be those of the file.
    var findingSectionLine: (title: String, index: Int)? {
        guard let mark = shownFindingMark, let line = findingLine, let draft, !hasUnsavedInput,
              let form = form(of: mark.ref.kind)
        else { return nil }
        let sections = form.sections.map { (title: $0, textLine: sectionLines[$0], text: draft[.section($0)]) }
        return EntryFindingPlace.section(fileLine: line, sections: sections)
    }

    private func show(_ ref: EntryRef) {
        if kind != ref.kind {
            kind = ref.kind
            filter = AlmanacFilter()
        }
        if !visibleItems.contains(where: { $0.id == ref.id }) {
            query = ""
            filter = AlmanacFilter()
        }
        select(ref)
    }

    /// Creates the entry `name` of the shown kind as a draft and chooses it.
    /// Returns the text of the core if that did not work.
    func create(name: String) async -> String? {
        guard await flush() else {
            return problem ?? String(localized: "Das Formular des offenen Eintrags ist noch nicht gesichert.")
        }
        let path = path
        let kind = kind
        let result = await Task.detached { Result { try EntryDocument.create(seriesPath: path, kind: kind, name: name) } }.value
        switch result {
        case .success(let document):
            writes += 1
            await reload(reopen: false)
            let ref = EntryRef(kind: kind, id: document.id())
            guard entry(ref) != nil else {
                // The file is there, but the almanac did not load it.
                return loadError ?? String(localized: "Der Eintrag ist angelegt, Writer konnte ihn aber nicht laden.")
            }
            show(ref)
            return nil
        case .failure(let error):
            return entryFailureText(error)
        }
    }

    /// Creates the entry `name` of `kind` as a draft from the writing screen,
    /// without choosing it and without saving the form, which it does not
    /// touch. Runs in the queue after the saves and loads asked for before;
    /// the almanac is loaded again if its screen was shown. Returns the new
    /// entry or the text of the core.
    func createDraft(kind: EntryType, name: String) async -> Result<EntryRef, EntryRefusal> {
        await fileWork.run { await self.createDraftNow(kind: kind, name: name) }
    }

    private func createDraftNow(kind: EntryType, name: String) async -> Result<EntryRef, EntryRefusal> {
        let path = path
        let result = await Task.detached {
            Result { try EntryDocument.create(seriesPath: path, kind: kind, name: name).id() }
        }.value
        switch result {
        case .success(let id):
            writes += 1
            if wanted { await reloadNow(reopen: false) }
            return .success(EntryRef(kind: kind, id: id))
        case .failure(let error):
            return .failure(EntryRefusal(text: entryFailureText(error)))
        }
    }

    /// Makes `new` the chosen entry and reads its file. The form must be saved before.
    private func select(_ new: EntryRef?) {
        openRequest += 1
        if findingMark?.ref != new { findingMark = nil }
        selection = new
        document = nil
        sectionLines = [:]
        fileText = nil
        locateFinding()
        draft = nil
        baseline = nil
        problem = nil
        guard let new else { return }
        let request = openRequest
        Task { await openDocument(of: new, request: request) }
    }

    /// Reads the file of `ref`; only the result for the latest choice counts.
    /// With a form already there (the file was read before), places without
    /// open input take what the file holds now.
    private func openDocument(of ref: EntryRef, request: Int) async {
        guard let entry = entry(ref), let form = form(of: ref.kind) else { return }
        let path = path
        let file = entry.file
        openedFile = file
        let result = await Task.detached { () -> Result<(EntryDocument, EntryContent?, String), Error> in
            Result {
                let document = try EntryDocument.open(seriesPath: path, kind: ref.kind, file: file)
                return (document, document.content(), document.text())
            }
        }.value
        guard request == openRequest else { return }
        switch result {
        case .success((let document, let content?, let text)):
            self.document = document
            take(content, text: text, form: form)
        case .success((_, nil, _)):
            document = nil
            problem = String(localized: "Die Datei ist kein lesbarer Eintrag mehr. Writer ändert sie nicht.")
        case .failure(let error):
            document = nil
            problem = entryFailureText(error)
        }
    }

    /// The file holds `content` now, read from `text`.
    private func take(_ content: EntryContent, text: String, form: EntryForm) {
        fileText = text
        locateFinding()
        sectionLines = Dictionary(
            content.sections.compactMap { section in section.textLine.map { (section.title, $0) } },
            uniquingKeysWith: { first, _ in first })
        take(Self.draft(of: content, form: form))
    }

    private func take(_ new: EntryDraft) {
        if var typed = draft, let old = baseline {
            typed.rebase(from: old, onto: new)
            draft = typed
        } else {
            draft = new
        }
        baseline = new
    }

    static func draft(of content: EntryContent, form: EntryForm) -> EntryDraft {
        var draft = EntryDraft()
        for field in form.fields {
            let kind: DraftKind = switch field.value {
            case .list, .references: .list
            case .flag: .flag
            case .text, .date, .reference, .choice: .text
            }
            let value: DraftValue = switch content.values.first(where: { $0.key == field.key })?.value {
            case .text(let value): .text(value)
            case .list(let items): .list(items)
            case .flag(let value): value ? .flag(true) : .empty
            case .empty, nil: .empty
            }
            draft.add(field: field.key, kind: kind, value: value)
        }
        draft.addProse(content.prose)
        for title in form.sections {
            draft.add(section: title, text: content.sections.first { $0.title == title }?.text ?? "")
        }
        return draft
    }

    // MARK: Saving

    /// Writes what the author changed in the form. `true` if the file holds
    /// everything typed.
    @discardableResult
    func flush() async -> Bool {
        await fileWork.run { await self.flushNow() }
    }

    private func flushNow() async -> Bool {
        guard hasUnsavedInput else {
            // What the core refused is typed back: nothing is left to say.
            if document != nil { problem = nil }
            return true
        }
        // Runs in the queue: no load reads the file while this writes it,
        // and loads from here go straight, not through the queue.
        if document == nil, selection != nil {
            // The file could not be read before; it may be back by now.
            await reloadNow(reopen: true)
        }
        guard let typed = draft, let old = baseline else { return true }
        let changes = typed.changes(against: old)
        guard !changes.isEmpty else { return true }
        guard let document, let ref = selection, let form = form(of: ref.kind) else {
            // The file could not be read; the input stays until it is discarded.
            if problem == nil {
                problem = String(localized: "Die Datei des Eintrags ist nicht geöffnet, die Eingabe lässt sich nicht sichern.")
            }
            return false
        }
        let request = openRequest
        let (failure, content, text) = await Task.detached { () -> (Error?, EntryContent?, String) in
            do {
                for change in changes {
                    switch change {
                    case .field(let key, let value):
                        let formValue: FormValue = switch value {
                        case .text(let text): .text(value: text)
                        case .list(let items): .list(items: items)
                        case .flag(let set): .flag(value: set)
                        case .empty: .empty
                        }
                        try document.setField(key: key, value: formValue)
                    case .prose(let text):
                        try document.setProse(prose: text)
                    case .section(let title, let text):
                        try document.setSection(title: title, text: text)
                    }
                }
                return (nil, document.content(), document.text())
            } catch {
                return (error, document.content(), document.text())
            }
        }.value
        // Counted even if the entry was chosen or read anew meanwhile: the
        // folder may have changed.
        writes += 1
        guard request == openRequest else { return false }
        // Also after a failure: the changes before it are in the file.
        if let content { take(content, text: text, form: form) }
        guard let failure else {
            problem = nil
            await reloadNow(reopen: false)
            return !hasUnsavedInput
        }
        if case EntryFailure.ChangedOnDisk = failure {
            // Read the version from outside; the input stays for another try.
            await reloadNow(reopen: true)
            if problem == nil {
                problem = String(
                    localized: "Die Datei wurde außerhalb geändert. Writer hat sie neu gelesen und nichts überschrieben; deine Eingabe steht noch im Formular und ist nicht gesichert.")
            }
        } else {
            // The changes before the refused one are in the file: show them.
            await reloadNow(reopen: false)
            problem = entryFailureText(failure)
        }
        return false
    }

    // MARK: Loading

    /// Loads the almanac again if the screen was shown, and without open
    /// input the file of the chosen entry. Called after "Neu laden" and when
    /// the app comes to the front.
    func refresh() async {
        guard wanted else { return }
        // Whether the file is read again is decided when the load starts:
        // input typed while it waited stays in the form.
        await fileWork.run { await self.reloadNow(reopen: !self.hasUnsavedInput) }
    }

    /// Loads the almanac in the queue, after the saves and loads asked for before.
    private func reload(reopen: Bool) async {
        await fileWork.run { await self.reloadNow(reopen: reopen) }
    }

    /// Loads the almanac in the background. With `reopen` the file of the
    /// chosen entry is read again too; places of the form with open input
    /// keep it. Only from work in the queue.
    private func reloadNow(reopen: Bool) async {
        isLoading = true
        defer { isLoading = false }
        let path = path
        let result = await Task.detached { Result { try loadAlmanac(path: path) } }.value
        switch result {
        case .success(let almanac):
            self.almanac = almanac
            loadError = nil
        case .failure(let error):
            almanac = nil
            loadError = seriesErrorText(error)
            return
        }
        filter = AlmanacList.kept(filter, for: items)
        guard let selection else { return }
        guard entry(selection) != nil else {
            if hasUnsavedInput {
                // Never drop input: it stays until it is discarded.
                document = nil
                problem = String(localized: "Den Eintrag gibt es nicht mehr. Die Eingabe im Formular lässt sich nicht sichern.")
                await sayWhyGone(selection)
            } else {
                select(nil)
            }
            return
        }
        if reopen {
            openRequest += 1
            problem = nil
            await openDocument(of: selection, request: openRequest)
        }
    }

    /// Names the reason if the core refuses the file of an entry that is gone from the
    /// almanac: it was deleted, or a link or a file with a second name lies in its place.
    private func sayWhyGone(_ ref: EntryRef) async {
        guard let file = openedFile else { return }
        let path = path
        let request = openRequest
        let refusal = await Task.detached { () -> String? in
            do {
                _ = try EntryDocument.open(seriesPath: path, kind: ref.kind, file: file)
                return nil
            } catch {
                return entryFailureText(error)
            }
        }.value
        guard let refusal, request == openRequest, hasUnsavedInput else { return }
        problem = String(localized: "\(refusal) Die Eingabe im Formular lässt sich nicht sichern.")
    }
}

/// Why the core refused an entry, as the German text for the author.
struct EntryRefusal: Error, Equatable {
    let text: String
}

/// The German text of the core for an `EntryFailure`; never the
/// `localizedDescription`, which shows the Swift case.
func entryFailureText(_ error: Error) -> String {
    switch error {
    case EntryFailure.InvalidName(let message),
         EntryFailure.UnusualFolder(let message),
         EntryFailure.Exists(let message),
         EntryFailure.TooLarge(let message),
         EntryFailure.ChangedOnDisk(let message),
         EntryFailure.Refused(let message),
         EntryFailure.Read(let message),
         EntryFailure.Write(let message):
        return message
    default:
        return String(localized: "Unerwarteter Fehler im Kern.")
    }
}
