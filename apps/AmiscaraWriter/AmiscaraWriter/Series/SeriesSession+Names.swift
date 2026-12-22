import Foundation
import OSLog

/// What the column beside the text shows.
enum InspectorTab: Hashable, Sendable {
    /// The card of the name under the cursor (`NameCardPanel`).
    case card
    /// The list of findings (`FindingsPanel`).
    case findings
}

extension EntryType {
    /// The kind in the key `<kind>:<id>` of a mark of the editor surface.
    var nameKey: String {
        switch self {
        case .figure: "figure"
        case .place: "place"
        case .item: "item"
        case .group: "group"
        case .term: "term"
        case .event: "event"
        case .rule: "rule"
        case .thread: "thread"
        }
    }
}

private let namesLog = Logger(subsystem: "net.staude.amiscara.writer", category: "names")

/// The names of the almanac in the open chapter: the core finds them in the
/// background in the text the surface reported (`NameScanner`), the surface
/// marks them and moves the marks over what was typed since, and the side
/// shows the card of the name under the cursor. The rules of which result
/// counts are in `NameMarks.swift`.
extension SeriesSession {
    /// Reads the names of the almanac anew in the background, without
    /// waiting, then finds them again in the text shown. Until then the
    /// marks of the almanac before stay; without any, there are none yet.
    func openNameScanner() {
        nameScannerRequest += 1
        let request = nameScannerRequest
        let path = path
        Task {
            let result = await Task.detached { Result { try NameScanner.open(path: path) } }.value
            guard request == nameScannerRequest else { return }
            switch result {
            case .success(let scanner):
                nameScanner = scanner
                guard let input = lastNameInput else { return }
                scanNames(text: input.text, version: input.version, again: true)
            case .failure(let error):
                namesLog.error("Namen nicht geladen: \(seriesErrorText(error), privacy: .public)")
                nameScanner = nil
                // No marks rather than those of an almanac that no longer loads.
                guard let input = lastNameInput else { return }
                let chapter = String(input.document)
                let generation = names.request(chapter: chapter)
                if names.finish(generation: generation, chapter: chapter, version: input.version, names: ScannedNames()) {
                    namesRevision += 1
                }
            }
        }
    }

    /// Finds the names in `text`, the text of the surface with `version`, in
    /// the background; the surface gets them with `namesRevision`. A text
    /// already asked for is not scanned again unless `again` (a new load of
    /// the surface, a new almanac).
    func scanNames(text: String, version: Int, again: Bool = false) {
        guard shownChapter != nil else { return }
        if !again, let last = lastNameInput, last.document == nameDocument, last.version == version, last.text == text {
            return
        }
        lastNameInput = (nameDocument, version, text)
        // For the date of each scene: its own, else the chapter in the text, else the book.
        let chapterPath = shownChapter?.path
        // Not the file name: reordering renames the open file, and the cards stay.
        let key = String(nameDocument)
        let generation = names.request(chapter: key)
        nameTask?.cancel()
        // The scanner comes later; it scans the latest text then.
        guard let scanner = nameScanner else { return }
        nameTask = Task {
            let found = await Task.detached { scanner.scan(text: text, chapter: chapterPath) }.value
            guard !Task.isCancelled else { return }
            if names.finish(generation: generation, chapter: key, version: version, names: Self.scanned(found)) {
                namePlaces = Self.places(found)
                namesRevision += 1
            }
        }
    }

    /// The text `load` gives the surface as the surface holds it: with `\n`
    /// as the only line end, so that places count the same.
    nonisolated static func surfaceText(_ text: String) -> String {
        text.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
    }

    /// The cursor came to a name with the entries `keys`; `place` is the
    /// token of a suggestion or of a place the author confirmed, `date` the
    /// date of its scene (text, `nil` without a readable one).
    func cursorNames(
        keys: [String], certain: Bool, place: String? = nil, confirmed: Bool = false, date: String? = nil
    ) {
        names.cursor(keys: keys, certain: certain, place: place, confirmed: confirmed, date: date)
    }

    /// "Gemeint" or "Keiner gemeint" on the card: remembers in
    /// `pruefung/erwaehnungen.yml` that the place under the cursor means the
    /// entry with `key` (`<kind>:<id>`), or none with `nil`, then finds the
    /// names again. The index takes it with its next update.
    func decideName(key: String?) {
        guard let place = shownNamePlace() else { return }
        let entry = key.flatMap(Self.entryRef)
        guard key == nil || entry != nil else { return }
        writeNameDecision { path, file in
            try decideMention(path: path, place: place, entry: entry, file: file, saved: false)
        }
    }

    /// "Entscheidung zurücknehmen": the confirmed place under the cursor is
    /// a suggestion again.
    func forgetNameDecision() {
        guard let place = shownNamePlace() else { return }
        writeNameDecision { path, _ in try forgetMention(path: path, place: place) }
    }

    /// The place of the card shown; `nil` with a word on the side if it
    /// changed since, e.g. by typing in its line.
    private func shownNamePlace() -> MentionPlace? {
        guard let token = names.shownPlace else { return nil }
        guard let place = namePlaces[token] else {
            names.say(String(localized: "Die Stelle hat sich geändert. Den Cursor noch einmal auf den Namen setzen."))
            return nil
        }
        return place
    }

    private func writeNameDecision(_ work: @escaping @Sendable (String, String) throws -> Void) {
        guard names.startDeciding() else { return }
        let path = path
        let file = shownChapter.map { "baende/\($0.bookFolder)/manuskript/\($0.file)" } ?? ""
        Task {
            let result = await Task.detached { Result { try work(path, file) } }.value
            switch result {
            case .success:
                names.finishDeciding(error: nil)
                openNameScanner()
                review.mentionsDecided()
            case .failure(let error):
                names.finishDeciding(error: reviewFailureText(error))
            }
        }
    }

    /// The entry of a key `<kind>:<id>` of a mark.
    nonisolated static func entryRef(_ key: String) -> EntryRef? {
        guard let (kindKey, id) = NameKey.split(key) else { return nil }
        let kinds: [EntryType] = [.figure, .place, .item, .group, .term, .event, .rule, .thread]
        guard let kind = kinds.first(where: { $0.nameKey == kindKey }) else { return nil }
        return EntryRef(kind: kind, id: id)
    }

    /// The cursor came to a new name, the almanac does not know it.
    func cursorNew(name: String, kind: NewNameKind) {
        names.cursorNew(name: name, kind: kind)
    }

    /// "Als Figur (Ort) im Almanach anlegen": asks the surface for the
    /// selection or the new name at the cursor and adds it as `kind`.
    func askNameAndCreate(kind: EntryType) {
        guard hasOpenChapter, screen == .writing else { return }
        nameQuestions += 1
        nameQuestion = (nameQuestions, kind)
        askEditorForName(request: nameQuestions)
    }

    /// The answer of the surface to the question `request`.
    func nameAtCursor(request: Int, name: String?) {
        guard let question = nameQuestion, question.request == request else { return }
        nameQuestion = nil
        guard let name else {
            showNameCard()
            names.say(String(localized: "Text auswählen oder Cursor in einen neuen Namen setzen"))
            return
        }
        createName(name, kind: question.kind)
    }

    /// Adds `name` as a draft of `kind` to the almanac, without opening it,
    /// and finds the names in the text again: then it is a known name and the
    /// side shows its card. One at a time; a failure stays on the side.
    func createName(_ name: String, kind: EntryType) {
        showNameCard()
        guard names.startCreating(name) else { return }
        Task {
            switch await almanac.createDraft(kind: kind, name: name) {
            case .success(let ref):
                names.finishCreating(error: nil, key: Self.key(ref))
                openNameScanner()
            case .failure(let refusal):
                names.finishCreating(error: refusal.text, key: nil)
            }
        }
    }

    /// "Ignorieren": puts the single word `word` in the ignored names of the
    /// series (`erwaehnungen.ignoriert` in `reihe.yml`), so that it is never
    /// offered as a new name; as a mention of an entry it still counts. Then
    /// loads the series again.
    func ignoreName(_ word: String) {
        let path = path
        Task {
            let result = await Task.detached {
                Result { try addSeriesIgnoredName(seriesPath: path, word: word) }
            }.value
            switch result {
            case .success:
                names.forgetNew()
                await reloadAfterChange()
            case .failure(let error):
                names.say(settingFailureText(error))
            }
        }
    }

    /// Shows the card beside the text.
    private func showNameCard() {
        inspectorTab = .card
        review.isShown = true
    }

    /// Shows the column beside the text with `tab`, or hides it if it shows
    /// `tab` already.
    func toggleInspector(_ tab: InspectorTab) {
        if review.isShown && inspectorTab == tab {
            review.isShown = false
        } else {
            inspectorTab = tab
            review.isShown = true
        }
    }

    /// The open chapter file is closed (another one follows, or none): marks
    /// and cards go, results asked for it no longer count.
    func closeNames() {
        nameDocument += 1
        nameTask?.cancel()
        nameTask = nil
        lastNameInput = nil
        namePlaces = [:]
        if keepNameCard { names.release() } else { names.close() }
    }

    private nonisolated static func key(_ entry: EntryRef) -> String {
        entry.kind.nameKey + ":" + entry.id
    }

    private static func token(_ place: MentionPlace) -> String {
        "\(place.line):\(place.nr):\(place.word)"
    }

    private static func places(_ found: RecognizedNames) -> [String: MentionPlace] {
        var places: [String: MentionPlace] = [:]
        for mark in found.marks {
            if let place = mark.place { places[token(place)] = place }
        }
        return places
    }

    private static func scanned(_ found: RecognizedNames) -> ScannedNames {
        let dates = found.dates
        let date = { (index: UInt32?) -> Int? in index.map(Int.init).flatMap { dates.indices.contains($0) ? $0 : nil } }
        return ScannedNames(
            marks: found.marks.map {
                NameMarkValue(
                    from: $0.from, to: $0.to, keys: $0.entries.map(key), certain: $0.certain,
                    place: $0.place.map(token), confirmed: $0.confirmed, date: date($0.date))
            },
            cards: found.cards.map { card in
                NameCard(
                    key: key(card.entry), name: card.name, kind: card.entry.kind.label,
                    draft: card.stage == "entwurf",
                    fields: card.fields.map { NameCardField(label: $0.label, value: $0.value) },
                    summary: card.summary,
                    stands: card.stands.compactMap { stand in
                        date(stand.date).map { index in
                            NameCardStand(
                                date: dates[index], age: stand.age,
                                states: stand.states.map {
                                    NameCardState(statement: $0.statement, value: $0.value, certain: $0.certain)
                                })
                        }
                    })
            },
            unknown: found.unknown.map {
                NewNameMark(from: $0.from, to: $0.to, name: $0.name, kind: $0.kind == .place ? .place : .figure)
            },
            dates: dates)
    }
}
