import Foundation

/// Rules of the almanac screen: which entries the list shows and what the
/// form has to write. Foundation only, so `scripts/app-logic-test.sh` tests
/// them without the app and without the core.

/// An entry as the list needs it.
struct AlmanacItem: Equatable, Sendable {
    /// File name without extension.
    let id: String
    let name: String
    var aliases: [String] = []
    /// `stand` as written in the file.
    var stage: String?
    var module: String?
    var category: String?
    /// Whether a recommended field has no value.
    var hasGaps = false
    /// `typ_pruefen`.
    var checkKind = false
}

/// What the list is narrowed to besides the search.
struct AlmanacFilter: Equatable, Sendable {
    enum Stage: Hashable, Sendable {
        case any
        /// Entries without `stand`.
        case none
        case named(String)
    }

    var stage: Stage = .any
    /// `nil`: every module.
    var module: String?
    /// `nil`: every category.
    var category: String?
    var onlyGaps = false
    var onlyCheckKind = false

    var isActive: Bool {
        self != AlmanacFilter()
    }

    func matches(_ item: AlmanacItem) -> Bool {
        switch stage {
        case .any: break
        case .none: if item.stage != nil { return false }
        case .named(let name): if item.stage != name { return false }
        }
        if let module, item.module != module { return false }
        if let category, item.category != category { return false }
        if onlyGaps && !item.hasGaps { return false }
        if onlyCheckKind && !item.checkKind { return false }
        return true
    }
}

enum AlmanacList {
    /// Without regard to case and accents, so "bar" finds "Bär".
    static func folded(_ text: String) -> String {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: nil)
    }

    /// Whether every word of `query` is part of the name, an alias or the
    /// file name of `item`. An empty query matches every entry.
    static func matches(_ item: AlmanacItem, query: String) -> Bool {
        let words = folded(query).split(whereSeparator: \.isWhitespace)
        guard !words.isEmpty else { return true }
        let texts = ([item.name, item.id] + item.aliases).map(folded)
        return words.allSatisfy { word in texts.contains { $0.contains(word) } }
    }

    /// The entries the list shows: those that match search and filter, by
    /// name without regard to case, entries of the same name by file name.
    static func visible(_ items: [AlmanacItem], query: String, filter: AlmanacFilter) -> [AlmanacItem] {
        items
            .filter { filter.matches($0) && matches($0, query: query) }
            .sorted { a, b in
                switch a.name.localizedStandardCompare(b.name) {
                case .orderedAscending: true
                case .orderedDescending: false
                case .orderedSame: a.id < b.id
                }
            }
    }

    /// The values of a field the filter offers: each once, sorted.
    static func values(_ items: [AlmanacItem], of field: (AlmanacItem) -> String?) -> [String] {
        Array(Set(items.compactMap(field))).sorted { $0.localizedStandardCompare($1) == .orderedAscending }
    }

    /// The filter with every value that no entry has any more taken back,
    /// so the list never stays empty behind a choice the menu no longer shows.
    static func kept(_ filter: AlmanacFilter, for items: [AlmanacItem]) -> AlmanacFilter {
        var kept = filter
        if let module = filter.module, !items.contains(where: { $0.module == module }) { kept.module = nil }
        if let category = filter.category, !items.contains(where: { $0.category == category }) {
            kept.category = nil
        }
        if case .named(let name) = filter.stage, !items.contains(where: { $0.stage == name }) {
            kept.stage = .any
        }
        return kept
    }
}

/// A place of the form: a field of the front matter, the text outside the
/// sections, or a named section.
enum EntrySlot: Hashable, Sendable {
    case field(String)
    case prose
    case section(String)
}

/// How the text of a field in the form becomes its value.
enum DraftKind: Equatable, Sendable {
    /// One text; blanks at its edges do not count.
    case text
    /// One item per line; blank lines do not count.
    case list
    /// "true" or nothing.
    case flag
}

/// The value of a field as the core takes it.
enum DraftValue: Equatable, Sendable {
    case text(String)
    case list([String])
    case flag(Bool)
    case empty
}

/// One thing the form has to write.
enum EntryChange: Equatable, Sendable {
    case field(key: String, value: DraftValue)
    case prose(String)
    case section(title: String, text: String)
}

/// What the form of an entry shows, as text per place. The form keeps two:
/// what the file holds and what the author typed.
struct EntryDraft: Equatable, Sendable {
    /// Text of a flag that is set.
    static let on = "true"

    /// The places in the order of the form.
    private(set) var slots: [EntrySlot] = []
    private var kinds: [String: DraftKind] = [:]
    private var texts: [EntrySlot: String] = [:]

    init() {}

    /// Adds a field with its value from the file.
    mutating func add(field key: String, kind: DraftKind, value: DraftValue) {
        let slot = EntrySlot.field(key)
        slots.append(slot)
        kinds[key] = kind
        texts[slot] = Self.text(of: value)
    }

    mutating func addProse(_ text: String) {
        slots.append(.prose)
        texts[.prose] = text
    }

    mutating func add(section title: String, text: String) {
        slots.append(.section(title))
        texts[.section(title)] = text
    }

    subscript(slot: EntrySlot) -> String {
        get { texts[slot] ?? "" }
        set { if texts[slot] != nil { texts[slot] = newValue } }
    }

    /// The text the form shows for a value: lists one item per line.
    static func text(of value: DraftValue) -> String {
        switch value {
        case .text(let text): text
        case .list(let items): items.joined(separator: "\n")
        case .flag(let set): set ? on : ""
        case .empty: ""
        }
    }

    /// `text` without the lines at its edges that hold only blanks.
    static func withoutBlankEdges(_ text: String) -> String {
        var lines = text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        let blank: (Substring) -> Bool = { $0.allSatisfy(\.isWhitespace) }
        while let first = lines.first, blank(first) { lines.removeFirst() }
        while let last = lines.last, blank(last) { lines.removeLast() }
        return lines.joined(separator: "\n")
    }

    /// The value of the field `key` as typed.
    func value(of key: String) -> DraftValue {
        let text = self[.field(key)]
        switch kinds[key] ?? .text {
        case .text:
            let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? .empty : .text(trimmed)
        case .list:
            let items = text.split(whereSeparator: \.isNewline)
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty }
            return items.isEmpty ? .empty : .list(items)
        case .flag:
            return text == Self.on ? .flag(true) : .empty
        }
    }

    /// What `slot` would write, `nil` if `other` holds the same there.
    private func change(at slot: EntrySlot, against other: EntryDraft) -> EntryChange? {
        switch slot {
        case .field(let key):
            let value = value(of: key)
            return value == other.value(of: key) ? nil : .field(key: key, value: value)
        case .prose:
            let text = Self.withoutBlankEdges(self[slot])
            return text == Self.withoutBlankEdges(other[slot]) ? nil : .prose(text)
        case .section(let title):
            let text = Self.withoutBlankEdges(self[slot])
            return text == Self.withoutBlankEdges(other[slot]) ? nil : .section(title: title, text: text)
        }
    }

    /// What has to be written so the file `baseline` came from holds this
    /// draft, in the order of the form. Blanks at the edges and blank lines
    /// of a list are no change.
    func changes(against baseline: EntryDraft) -> [EntryChange] {
        slots.compactMap { change(at: $0, against: baseline) }
    }

    func isDirty(against baseline: EntryDraft) -> Bool {
        !changes(against: baseline).isEmpty
    }

    /// The file now holds `new` instead of `old`: every place without open
    /// input takes the new text. A place the author changed keeps what was
    /// typed, and so does one that already holds the new value, so the text
    /// under the cursor never changes for blanks alone.
    mutating func rebase(from old: EntryDraft, onto new: EntryDraft) {
        for slot in slots {
            if change(at: slot, against: new) == nil { continue }
            if change(at: slot, against: old) == nil { texts[slot] = new[slot] }
        }
    }
}

enum AppearanceText {
    /// How an entry appears in a chapter or book, e.g. "Verweis in Zeile 16,
    /// Quelle" or "3 Verweise".
    static func detail(linkLines: [UInt64], source: Bool) -> String {
        var parts: [String] = []
        if linkLines.count == 1 {
            parts.append(String(localized: "Verweis in Zeile \(linkLines[0])"))
        } else if linkLines.count > 1 {
            parts.append(String(localized: "\(linkLines.count) Verweise"))
        }
        if source { parts.append(String(localized: "Quelle")) }
        return parts.joined(separator: ", ")
    }
}

/// Where a finding in an entry of the almanac lies: the entry its file is,
/// and the line of a section of the form it falls in.
enum EntryFindingPlace {
    /// The kind and file name of the entry whose file is `path` (relative to
    /// the series folder, with `/`), if it is `almanach/<folder>/<file>` with
    /// the folder of a kind; `nil` for every other file.
    static func entry<Kind>(path: String, folders: [(kind: Kind, folder: String)]) -> (kind: Kind, file: String)? {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "almanach", !parts[2].isEmpty,
              let form = folders.first(where: { $0.folder == parts[1] })
        else { return nil }
        return (form.kind, String(parts[2]))
    }

    /// The lines of `text` as the core counts them: each ends with `\n`,
    /// `\r\n` or `\r`; a break at the end starts no further line.
    static func lines(of text: String) -> [Range<String.Index>] {
        var lines: [Range<String.Index>] = []
        var start = text.startIndex
        var at = text.startIndex
        while at < text.endIndex {
            // "\r\n" is one Character in Swift.
            let character = text[at]
            if character == "\n" || character == "\r" || character == "\r\n" {
                lines.append(start..<at)
                start = text.index(after: at)
            }
            at = text.index(after: at)
        }
        if start < text.endIndex { lines.append(start..<text.endIndex) }
        return lines
    }

    /// The section the 1-based line `fileLine` of the file falls in and the
    /// 0-based index of that line in the text of the section. `sections`
    /// hold the 1-based line of the first line of each text in the file
    /// (`nil` for a section the file does not have). `nil` if the line lies
    /// outside every section text.
    static func section(
        fileLine: UInt64, sections: [(title: String, textLine: UInt64?, text: String)]
    ) -> (title: String, index: Int)? {
        for section in sections {
            guard let first = section.textLine, fileLine >= first else { continue }
            let index = fileLine - first
            if index < UInt64(lines(of: section.text).count) {
                return (section.title, Int(index))
            }
        }
        return nil
    }

    /// The range of the line `index` (0-based) in `text`, without its break.
    static func range(ofLine index: Int, in text: String) -> Range<String.Index>? {
        let lines = lines(of: text)
        return lines.indices.contains(index) ? lines[index] : nil
    }
}

/// Changes to the text of the section `Verlauf` from its table: one line is
/// replaced, removed or added, every other line and its break stay as they
/// are. Lines are counted as the core counts them
/// (`EntryFindingPlace.lines(of:)`).
enum HistoryText {
    /// Name of the section that holds the history.
    static let section = "Verlauf"

    /// What the field of a row the table cannot split writes.
    enum FreeLine: Equatable {
        /// The line with its list marker.
        case line(String)
        /// Why nothing is written, for the author.
        case refused(String)
    }

    /// The list line for `text`, typed in the field of a row the table
    /// cannot split: `- ` and the trimmed text. Refused if it is empty,
    /// holds a line break, or begins a comment or code block, which would
    /// hide the lines below it.
    static func freeLine(_ text: String) -> FreeLine {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty || trimmed.contains(where: \.isNewline) {
            return .refused(String(localized: "Die Zeile darf weder leer sein noch einen Zeilenumbruch enthalten."))
        }
        if ["<!--", "```", "~~~"].contains(where: { trimmed.hasPrefix($0) }) {
            return .refused(String(
                localized: "Die Zeile darf nicht mit <!--, ``` oder ~~~ beginnen; das geht im Text des Abschnitts."))
        }
        return .line("- " + trimmed)
    }

    /// Whether `text` holds a line with more than blanks that is no row of
    /// the table; `rows` are the 0-based lines of the rows.
    static func hasFreeText(_ text: String, rows: Set<Int>) -> Bool {
        EntryFindingPlace.lines(of: text).enumerated().contains { index, range in
            !rows.contains(index) && !text[range].allSatisfy(\.isWhitespace)
        }
    }

    /// The 0-based line of the line `appending(_:after:in:)` adds to `text`.
    static func appendedIndex(after: Int?, in text: String) -> Int {
        let count = EntryFindingPlace.lines(of: text).count
        if let after, after >= 0, after + 1 < count { return after + 1 }
        return count
    }

    /// `text` with the line `index` (0-based) replaced by `line`; `text`
    /// itself if there is no such line.
    static func replacing(line index: Int, with line: String, in text: String) -> String {
        guard let range = EntryFindingPlace.range(ofLine: index, in: text) else { return text }
        var new = text
        new.replaceSubrange(range, with: line)
        return new
    }

    /// `text` without the line `index` (0-based) and its break; `text`
    /// itself if there is no such line.
    static func removing(line index: Int, in text: String) -> String {
        let lines = EntryFindingPlace.lines(of: text)
        guard lines.indices.contains(index) else { return text }
        var new = text
        if index + 1 < lines.count {
            // The line and its break, up to the start of the next line.
            new.removeSubrange(lines[index].lowerBound..<lines[index + 1].lowerBound)
        } else if lines[index].upperBound < text.endIndex || index == 0 {
            // The last line with the break behind it.
            new.removeSubrange(lines[index].lowerBound..<text.endIndex)
        } else {
            // The last line goes with the break before it.
            new.removeSubrange(lines[index - 1].upperBound..<text.endIndex)
        }
        return new
    }

    /// `text` with `line` behind the line `after` (0-based), or at its end if
    /// `after` is `nil` or no line of it. The new line takes the break of the
    /// line before it.
    static func appending(_ line: String, after: Int?, in text: String) -> String {
        let lines = EntryFindingPlace.lines(of: text)
        if let after, lines.indices.contains(after), after + 1 < lines.count {
            let lineEnd = lines[after].upperBound
            let next = lines[after + 1].lowerBound
            let lineBreak = String(text[lineEnd..<next])
            var new = text
            new.insert(contentsOf: line + lineBreak, at: next)
            return new
        }
        // At the end of the text.
        guard let last = lines.last else { return text.isEmpty ? line : text + line }
        if last.upperBound < text.endIndex {
            // The text ends with a break.
            let lineBreak = String(text[last.upperBound...])
            return text + line + lineBreak
        }
        return text + "\n" + line
    }
}
