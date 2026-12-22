import Foundation

/// A filled field of an entry on its card.
struct NameCardField: Equatable, Sendable {
    let label: String
    let value: String
}

/// A value of the history of an entry that holds at a date.
struct NameCardState: Equatable, Sendable {
    let statement: String
    let value: String
    /// `false` if the value may not hold yet or any more at that date.
    let certain: Bool
}

/// What the card of an entry shows at the date of a scene.
struct NameCardStand: Equatable, Sendable {
    /// The date as text, as `ScannedNames.dates` and the surface name it.
    let date: String
    /// The age of a figure as a whole line, e.g. "Alter 31" or "verstorben".
    let age: String?
    let states: [NameCardState]
}

/// What the card of an entry shows, beside the editor and on hover.
struct NameCard: Equatable, Sendable {
    /// `<kind>:<id>`, as the marks of the surface name the entry.
    let key: String
    let name: String
    /// Kind of the entry for the author, e.g. "Figur".
    let kind: String
    let draft: Bool
    let fields: [NameCardField]
    /// The start of the text of the entry.
    let summary: String?
    /// What it shows at each date at which it has a mark.
    var stands: [NameCardStand] = []
}

/// A place in the text that names entries, in UTF-16 units of the text it was found in.
struct NameMarkValue: Equatable, Sendable {
    let from: UInt64
    let to: UInt64
    /// Keys of the cards of the entries it may mean.
    let keys: [String]
    /// Exactly one entry is meant; if not, a suggestion.
    let certain: Bool
    /// The place as the decisions of the author know it (`token` of the
    /// core), of a suggestion and of a confirmed place.
    var place: String? = nil
    /// The author confirmed the entry for this place.
    var confirmed = false
    /// Index in `ScannedNames.dates`: the date of the scene it stands in;
    /// `nil` without a readable one.
    var date: Int? = nil
}

/// The key `<kind>:<id>` of an entry, as marks and cards name it.
enum NameKey {
    /// Kind and id of `key`; `nil` without a colon or with an empty part.
    static func split(_ key: String) -> (kind: String, id: String)? {
        guard let colon = key.firstIndex(of: ":") else { return nil }
        let kind = String(key[..<colon])
        let id = String(key[key.index(after: colon)...])
        guard !kind.isEmpty, !id.isEmpty else { return nil }
        return (kind, id)
    }
}

/// The kind a new name is offered as first; the surface names it so.
enum NewNameKind: String, Equatable, Sendable {
    case figure
    case place
}

/// A name in the text the almanac does not know yet, in UTF-16 units of the
/// text it was found in.
struct NewNameMark: Equatable, Sendable {
    let from: UInt64
    let to: UInt64
    /// The name as an entry would have it.
    let name: String
    let kind: NewNameKind
}

/// A new name the side offers to add to the almanac.
struct NewName: Equatable, Sendable {
    let name: String
    let kind: NewNameKind
}

/// The names found in one text of the editor.
struct ScannedNames: Equatable, Sendable {
    var marks: [NameMarkValue] = []
    var cards: [NameCard] = []
    /// The names the almanac does not know, by their start.
    var unknown: [NewNameMark] = []
    /// The readable dates of the scenes the marks stand in, as text.
    var dates: [String] = []
}

/// Which recognition of names counts and which cards the side shows.
///
/// The names are found in the background, in the text the surface reported
/// with its version; the surface moves the marks over what was typed since.
/// Only the latest request counts, and only in the chapter it was made for.
/// The side keeps the last cards under the cursor until the cursor comes to
/// another name or the chapter changes. At a new name it offers to add it as
/// a draft; one at a time, and once it is added, its card follows as soon as
/// a result has it. Each card shows its stand at the date of the scene of
/// the mark under the cursor, found by the text of the date, so that a new
/// result finds it again; without one, none.
struct NameMarks {
    /// Counts every request; a result of an older one is dropped.
    private(set) var generation = 0
    /// The chapter the latest request was made for.
    private(set) var chapter: String?
    /// The latest result that counted, with the version of its text.
    private(set) var latest: (version: Int, names: ScannedNames)?
    /// The cards the side shows, in the order of the mark.
    private(set) var shown: [NameCard] = []
    /// Whether the shown cards are those of a certain mark; if not, a suggestion.
    private(set) var shownCertain = true
    /// The place of the mark whose cards are shown, if the author can decide
    /// about it: a suggestion, or a place confirmed before.
    private(set) var shownPlace: String?
    /// Whether the shown mark is a place the author confirmed.
    private(set) var shownConfirmed = false
    /// A decision about the shown place is being written; no second starts.
    private(set) var deciding = false
    /// The date of the scene of the mark the cards are shown for, as text.
    private(set) var shownDate: String?
    /// The new name the side offers instead of cards, if the cursor came to one last.
    private(set) var shownNew: NewName?
    /// The name being added to the almanac; no second one starts meanwhile.
    private(set) var creating: String?
    /// What the side says about the last step with a new name: why it failed.
    private(set) var notice: String?
    /// The key of the entry just added: its card shows once a result has it.
    private var cardToShow: String?
    /// The name of the entry just added, as it was offered.
    private var cardName: String?
    /// Whether the name being added came from the chapter still open; else
    /// its card does not show up by itself in another one.
    private var createdHere = false
    /// The open chapter was let go to be opened again (reordering): the
    /// next request keeps the shown cards although its key is new.
    private var keepShown = false

    /// A new request for the text of `chapter`, a key of the open chapter
    /// file; returns its generation. In
    /// another chapter the cards of the one before go.
    mutating func request(chapter: String) -> Int {
        if chapter != self.chapter {
            self.chapter = chapter
            latest = nil
            if !keepShown {
                shown = []
                shownCertain = true
                forgetPlace()
                shownDate = nil
                shownNew = nil
                notice = nil
                cardToShow = nil
                createdHere = false
            }
        }
        keepShown = false
        generation += 1
        return generation
    }

    /// The result of the request `generation` for `chapter`, of the text with
    /// `version`. `true` if it counts and the surface should get it. Cards
    /// shown keep their place and take the new state of their entries.
    mutating func finish(generation: Int, chapter: String, version: Int, names: ScannedNames) -> Bool {
        guard generation == self.generation, chapter == self.chapter else { return false }
        latest = (version, names)
        let byKey = Dictionary(names.cards.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        shown = shown.map { byKey[$0.key] ?? $0 }
        // A place no longer found (its line changed) can no longer be decided.
        if let place = shownPlace, !names.marks.contains(where: { $0.place == place }) {
            forgetPlace()
        }
        if let key = cardToShow, let card = byKey[key] {
            shown = [card]
            shownCertain = true
            forgetPlace()
            shownDate = nil
            shownNew = nil
            cardToShow = nil
        }
        return true
    }

    /// The cursor came to a mark with `keys` in a scene with `date` (text):
    /// the side shows their cards at that date. Keys without a card leave
    /// what is shown.
    mutating func cursor(
        keys: [String], certain: Bool, place: String? = nil, confirmed: Bool = false, date: String? = nil
    ) {
        guard let names = latest?.names else { return }
        let byKey = Dictionary(names.cards.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        let cards = keys.compactMap { byKey[$0] }
        guard !cards.isEmpty else { return }
        shown = cards
        shownCertain = certain
        shownPlace = place
        shownConfirmed = confirmed && place != nil
        shownDate = date
        shownNew = nil
        notice = nil
        cardToShow = nil
    }

    /// The cursor came to the new name `name`: the side offers to add it
    /// instead of showing cards.
    mutating func cursorNew(name: String, kind: NewNameKind) {
        shownNew = NewName(name: name, kind: kind)
        shown = []
        shownCertain = true
        forgetPlace()
        shownDate = nil
        notice = nil
        cardToShow = nil
    }

    /// What `card` shows at the date of the mark under the cursor; `nil`
    /// without a date or without a stand there.
    func stand(of card: NameCard) -> NameCardStand? {
        guard let shownDate else { return nil }
        return card.stands.first { $0.date == shownDate }
    }

    /// A value of a stand as the card shows it: one that may not hold at
    /// the date with " (unsicher)".
    static func valueText(_ state: NameCardState) -> String {
        state.certain ? state.value : state.value + " (unsicher)"
    }

    /// Whether the new name offered was just added and its card has not come
    /// yet; until then the side does not offer to add it again.
    var awaitsCard: Bool {
        cardToShow != nil && shownNew != nil && cardName == shownNew?.name
    }

    /// Starts adding `name` to the almanac; `false` while another one is
    /// being added, then nothing starts.
    mutating func startCreating(_ name: String) -> Bool {
        guard creating == nil else { return false }
        creating = name
        // While reordering the chapter is let go but stays the one shown.
        createdHere = chapter != nil || keepShown
        notice = nil
        return true
    }

    /// Adding the name ended: with `error` the side says why it failed,
    /// else the card of the entry with `key` shows once a result has it. A
    /// failure keeps the card of a name added before. The card waited for
    /// goes when the cursor comes to another name or the chapter changes; a
    /// name added while another chapter opened shows no card there.
    mutating func finishCreating(error: String?, key: String?) {
        if error == nil, createdHere {
            cardToShow = key
            cardName = creating
        }
        creating = nil
        createdHere = false
        notice = error
    }

    /// The cards shown no longer belong to a place to decide about.
    private mutating func forgetPlace() {
        shownPlace = nil
        shownConfirmed = false
    }

    /// Starts writing a decision about the shown place; `false` without one
    /// or while another is written.
    mutating func startDeciding() -> Bool {
        guard shownPlace != nil, !deciding else { return false }
        deciding = true
        notice = nil
        return true
    }

    /// Writing the decision ended: with `error` the side says why it failed.
    /// Else the place is decided: the cards stay until the next result shows
    /// the place as it is now, but no longer offer to decide.
    mutating func finishDeciding(error: String?) {
        deciding = false
        notice = error
        if error == nil { forgetPlace() }
    }

    /// The new name offered is no longer new (it was ignored).
    mutating func forgetNew() {
        shownNew = nil
        notice = nil
    }

    /// The side says `text`, e.g. that there is no name to add.
    mutating func say(_ text: String?) {
        notice = text
    }

    /// No chapter is shown any more: nothing counts that was asked before.
    /// A name being added stays `creating` until it is added; the series
    /// gets it whatever chapter is open.
    mutating func close() {
        generation += 1
        chapter = nil
        latest = nil
        shown = []
        shownCertain = true
        forgetPlace()
        shownDate = nil
        shownNew = nil
        notice = nil
        cardToShow = nil
        createdHere = false
        keepShown = false
    }

    /// The open chapter is let go to be opened again, as while reordering:
    /// nothing asked before counts, but the side keeps its cards until the
    /// text of the chapter is asked for again.
    mutating func release() {
        generation += 1
        chapter = nil
        latest = nil
        keepShown = true
    }
}
