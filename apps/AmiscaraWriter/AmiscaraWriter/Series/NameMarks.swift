import Foundation

/// A filled field of an entry on its card.
struct NameCardField: Equatable, Sendable {
    let label: String
    let value: String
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
}

/// A place in the text that names entries, in UTF-16 units of the text it was found in.
struct NameMarkValue: Equatable, Sendable {
    let from: UInt64
    let to: UInt64
    /// Keys of the cards of the entries it may mean.
    let keys: [String]
    /// Exactly one entry is meant; if not, a suggestion.
    let certain: Bool
}

/// The names found in one text of the editor.
struct ScannedNames: Equatable, Sendable {
    var marks: [NameMarkValue] = []
    var cards: [NameCard] = []
}

/// Which recognition of names counts and which cards the side shows.
///
/// The names are found in the background, in the text the surface reported
/// with its version; the surface moves the marks over what was typed since.
/// Only the latest request counts, and only in the chapter it was made for.
/// The side keeps the last cards under the cursor until the cursor comes to
/// another name or the chapter changes.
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
        return true
    }

    /// The cursor came to a mark with `keys`: the side shows their cards.
    /// Keys without a card leave what is shown.
    mutating func cursor(keys: [String], certain: Bool) {
        guard let names = latest?.names else { return }
        let byKey = Dictionary(names.cards.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        let cards = keys.compactMap { byKey[$0] }
        guard !cards.isEmpty else { return }
        shown = cards
        shownCertain = certain
    }

    /// No chapter is shown any more: nothing counts that was asked before.
    mutating func close() {
        generation += 1
        chapter = nil
        latest = nil
        shown = []
        shownCertain = true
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
