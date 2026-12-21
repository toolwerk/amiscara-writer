import Foundation

/// Rules of the import sheet: what a section, a field name or a column can
/// be mapped to, when the sheet may go on, and the texts of its preview.
/// Foundation only, so `scripts/app-logic-test.sh` tests them without the
/// app and without the core.

/// A kind of entry as the sheet offers it.
struct ImportKind: Equatable, Sendable {
    /// Folder of the kind, such as "figuren".
    let id: String
    /// Name for one entry, such as "Figur".
    let label: String
    /// The fields a line of a source can fill, in the order of the form.
    var fields: [ImportField] = []
    /// The sections a source can fill.
    var sections: [String] = []
}

struct ImportField: Equatable, Sendable {
    let key: String
    let label: String
}

/// Where a named value of a Markdown file goes.
enum ImportChoice: Hashable, Sendable {
    /// It stays where it is: a line in the prose, a part of a heading in the name.
    case prose
    case field(String)
    case section(String)
}

/// Where a column of a CSV file goes.
enum ImportColumnChoice: Hashable, Sendable {
    case skip
    case name
    case field(String)
    case section(String)
    case prose
}

enum ImportLabelKind: Hashable, Sendable {
    case line
    case headingDash
    case headingBrackets
}

struct ImportGroupRow: Equatable, Sendable {
    let title: String
    let entries: Int
    /// `ImportKind.id`; `nil` leaves the entries of the section out.
    var kind: String?
    /// Names that begin a paragraph or list item in bold in the section.
    var paragraphs = 0
    /// Whether those paragraphs become entries of their own, as drafts.
    var asEntries = false
    /// Paragraphs with a label `**Name:**` in the text of its entries.
    var labelled = 0
    /// Whether those become entries of their own, but for labels with a target.
    var labelledAsEntries = false
    /// The headings of its entries, in the order of the file.
    var headings: [ImportHeadingRow] = []
}

/// A heading of the entry level and whether it gives an entry.
struct ImportHeadingRow: Equatable, Sendable {
    /// 1-based line in the file; the mapping names it by it.
    let line: Int
    let title: String
    /// Whether it only gathers other things, such as a list of additions.
    let collection: Bool
    /// Whether it gives an entry; a heading that gathers does not until the author takes it.
    var taken: Bool
}

struct ImportLabelRow: Equatable, Sendable {
    let part: ImportLabelKind
    /// Name of the field line; empty for the parts of a heading.
    let label: String
    let count: Int
    var choice: ImportChoice = .prose
}

struct ImportColumnRow: Equatable, Sendable {
    let header: String
    let filled: Int
    var choice: ImportColumnChoice = .skip
}

/// A file of the import with its mapping as chosen in the sheet.
struct ImportFile: Equatable, Sendable {
    enum Content: Equatable, Sendable {
        case markdown(Markdown)
        case csv(Table)
    }

    struct Markdown: Equatable, Sendable {
        /// The level whose headings are entries.
        var level: Int
        /// Number of headings of the levels 1 to 6.
        var headingCounts: [Int]
        var groups: [ImportGroupRow]
        var labels: [ImportLabelRow]
        var textBlocks: Int
    }

    struct Table: Equatable, Sendable {
        /// `ImportKind.id` of every row.
        var kind: String?
        var columns: [ImportColumnRow]
        var rows: Int
    }

    let path: String
    /// File name with extension.
    let name: String
    /// Stands for the file as the core read it.
    let fingerprint: String
    var content: Content
}

/// The numbers of one source in the preview.
struct ImportSummaryRow: Equatable, Sendable {
    let file: String
    var entries = 0
    var new = 0
    var merged = 0
    var existing = 0
    var notImported = 0
    var leftOut = 0
    var textBlocks = 0
    var addsNothing = false
}

struct ImportConflictRow: Equatable, Sendable {
    let kind: String
    let name: String
    let field: String
    let keptValue: String
    let keptPlace: String
    let otherValue: String
    let otherPlace: String
}

struct ImportSkippedRow: Equatable, Sendable {
    let file: String
    let line: Int?
    let what: String
    let reason: String
}

/// A wiki-link of a new entry that leads to no entry.
struct ImportOpenLinkRow: Equatable, Sendable {
    let file: String
    let line: Int
    let entry: String
    let target: String
    let ambiguous: Bool
}

enum ImportStep: Int, Sendable {
    case files
    case mapping
    case preview
    case done
}

enum ImportRules {
    // MARK: Files

    /// File name of `path` as a message shows it: on one line, without
    /// characters that are not seen or change the direction of the text.
    static func fileName(_ path: String) -> String {
        let name = path.split(separator: "/").last.map(String.init) ?? path
        let hidden: Set<Unicode.GeneralCategory> = [.control, .format, .lineSeparator, .paragraphSeparator]
        return String(String.UnicodeScalarView(name.unicodeScalars.map { hidden.contains($0.properties.generalCategory) ? " " : $0 }))
    }

    /// The paths of `added` the sheet takes: none twice, none it has, and no
    /// more than `limit` together. `refused` counts those beyond the limit. `sameName` are
    /// the names of files left out because a file of the same name (in any
    /// case) is chosen: the preview names a source by its file name.
    static func accepted(_ added: [String], having: [String], limit: Int) -> (taken: [String], refused: Int, sameName: [String]) {
        var seen = Set(having)
        var names = Set(having.map { fileName($0).lowercased() })
        var taken: [String] = []
        var refused = 0
        var sameName: [String] = []
        for path in added where seen.insert(path).inserted {
            if names.contains(fileName(path).lowercased()) {
                sameName.append(fileName(path))
            } else if having.count + taken.count < limit {
                names.insert(fileName(path).lowercased())
                taken.append(path)
            } else {
                refused += 1
            }
        }
        return (taken, refused, sameName)
    }

    /// What the list of files says about a file.
    static func detail(of file: ImportFile) -> String {
        switch file.content {
        case .markdown(let markdown):
            let entries = markdown.groups.reduce(0) { $0 + $1.entries }
            return String(localized: "Markdown, \(entries) Überschriften der Ebene \(markdown.level)")
        case .csv(let table):
            return String(localized: "CSV, \(table.rows) Zeilen, \(table.columns.count) Spalten")
        }
    }

    /// The levels a Markdown file has headings of, for the choice of the entry level.
    static func levels(headingCounts: [Int]) -> [Int] {
        headingCounts.enumerated().filter { $0.element > 0 }.map { $0.offset + 1 }
    }

    // MARK: Choices

    /// The kinds the entries of `file` get, each once, in the order of `kinds`.
    /// Without any kind chosen yet, all of them: so what the core suggests
    /// for field names and columns stays until the author chooses a kind.
    static func kinds(of file: ImportFile, among kinds: [ImportKind]) -> [ImportKind] {
        let chosen: Set<String>
        switch file.content {
        case .markdown(let markdown): chosen = Set(markdown.groups.compactMap(\.kind))
        case .csv(let table): chosen = Set([table.kind].compactMap { $0 })
        }
        return chosen.isEmpty ? kinds : kinds.filter { chosen.contains($0.id) }
    }

    /// The fields of `kinds`, each key once, in the order they come.
    static func fields(of kinds: [ImportKind]) -> [ImportField] {
        var seen = Set<String>()
        return kinds.flatMap(\.fields).filter { seen.insert($0.key).inserted }
    }

    static func sections(of kinds: [ImportKind]) -> [String] {
        var seen = Set<String>()
        return kinds.flatMap(\.sections).filter { seen.insert($0).inserted }
    }

    /// What a field line or a part of a heading can go to. A part of a
    /// heading is one short value: it goes to a field or stays in the name.
    static func choices(for part: ImportLabelKind, kinds: [ImportKind]) -> [ImportChoice] {
        var choices: [ImportChoice] = [.prose]
        choices += fields(of: kinds).map { .field($0.key) }
        if part == .line { choices += sections(of: kinds).map { .section($0) } }
        return choices
    }

    static func columnChoices(kinds: [ImportKind]) -> [ImportColumnChoice] {
        var choices: [ImportColumnChoice] = [.skip, .name]
        choices += fields(of: kinds).map { .field($0.key) }
        choices += sections(of: kinds).map { .section($0) }
        choices.append(.prose)
        return choices
    }

    /// `file` with every choice taken back that its kinds no longer offer,
    /// so no menu shows a choice it does not list.
    static func settled(_ file: ImportFile, kinds all: [ImportKind]) -> ImportFile {
        var file = file
        let kinds = kinds(of: file, among: all)
        switch file.content {
        case .markdown(var markdown):
            // Without a kind a section gives no entries, its paragraphs neither.
            for index in markdown.groups.indices where markdown.groups[index].kind == nil {
                markdown.groups[index].asEntries = false
                markdown.groups[index].labelledAsEntries = false
            }
            for index in markdown.labels.indices {
                let offered = choices(for: markdown.labels[index].part, kinds: kinds)
                if !offered.contains(markdown.labels[index].choice) { markdown.labels[index].choice = .prose }
            }
            file.content = .markdown(markdown)
        case .csv(var table):
            let offered = columnChoices(kinds: kinds)
            for index in table.columns.indices where !offered.contains(table.columns[index].choice) {
                table.columns[index].choice = .skip
            }
            file.content = .csv(table)
        }
        return file
    }

    /// The lines of the headings that give no entry, in the order of the file.
    static func leftOut(of markdown: ImportFile.Markdown) -> [Int] {
        markdown.groups.flatMap { group in group.headings.filter { !$0.taken }.map(\.line) }
    }

    /// Whether the heading at `line` of the section `group` gives an entry.
    static func setTaken(_ taken: Bool, line: Int, group: Int, in markdown: inout ImportFile.Markdown) {
        guard markdown.groups.indices.contains(group),
              let index = markdown.groups[group].headings.firstIndex(where: { $0.line == line }) else { return }
        markdown.groups[group].headings[index].taken = taken
    }

    /// Sets the choice of the column `index`. Only one column is the name:
    /// the one that was it before is left out then.
    static func setColumn(_ index: Int, to choice: ImportColumnChoice, in table: inout ImportFile.Table) {
        guard table.columns.indices.contains(index) else { return }
        if choice == .name {
            for other in table.columns.indices where table.columns[other].choice == .name {
                table.columns[other].choice = .skip
            }
        }
        table.columns[index].choice = choice
    }

    static func title(of choice: ImportChoice, part: ImportLabelKind, kinds: [ImportKind]) -> String {
        switch choice {
        case .prose:
            return part == .line ? String(localized: "Freitext") : String(localized: "bleibt im Namen")
        case .field(let key):
            let label = fields(of: kinds).first { $0.key == key }?.label ?? key
            return String(localized: "Feld \(label)")
        case .section(let title):
            return String(localized: "Abschnitt \(title)")
        }
    }

    static func title(of choice: ImportColumnChoice, kinds: [ImportKind]) -> String {
        switch choice {
        case .skip: return String(localized: "nicht übernehmen")
        case .name: return String(localized: "Name")
        case .prose: return String(localized: "Freitext")
        case .field(let key): return title(of: ImportChoice.field(key), part: .line, kinds: kinds)
        case .section(let title): return String(localized: "Abschnitt \(title)")
        }
    }

    static func title(of label: ImportLabelRow) -> String {
        switch label.part {
        case .line: return "\(label.label) (\(label.count))"
        case .headingDash: return String(localized: "Überschrift: Zusatz nach dem Strich (\(label.count))")
        case .headingBrackets: return String(localized: "Überschrift: Klammer am Ende (\(label.count))")
        }
    }

    static func title(of group: ImportGroupRow) -> String {
        let title = group.title.isEmpty ? String(localized: "ohne Abschnitt") : group.title
        return "\(title) (\(group.entries))"
    }

    // MARK: Going on

    /// What keeps `file` from the preview, `nil` if nothing does.
    static func problem(of file: ImportFile) -> String? {
        switch file.content {
        case .markdown(let markdown):
            if markdown.groups.isEmpty {
                return String(localized: "Auf dieser Ebene hat die Datei keine Überschriften.")
            }
            if markdown.groups.allSatisfy({ $0.kind == nil }) {
                return String(localized: "Kein Abschnitt hat einen Typ, aus der Datei entstünde kein Eintrag.")
            }
            if !markdown.groups.contains(where: { $0.kind != nil && ($0.entries > 0 || ($0.asEntries && $0.paragraphs > 0)) }) {
                return String(localized: "Die Abschnitte mit Typ haben keine Überschriften dieser Ebene, aus der Datei entstünde kein Eintrag.")
            }
            return nil
        case .csv(let table):
            if table.kind == nil { return String(localized: "Für die Tabelle ist noch kein Typ gewählt.") }
            if !table.columns.contains(where: { $0.choice == .name }) {
                return String(localized: "Eine Spalte muss der Name des Eintrags sein.")
            }
            return nil
        }
    }

    static func canPreview(_ files: [ImportFile]) -> Bool {
        !files.isEmpty && files.allSatisfy { problem(of: $0) == nil }
    }

    // MARK: Preview

    private static func entries(_ count: Int) -> String {
        count == 1 ? String(localized: "1 Eintrag") : String(localized: "\(count) Einträge")
    }

    /// One line per source: what it holds and what becomes of it.
    static func summary(of row: ImportSummaryRow) -> String {
        var parts: [String] = []
        if row.entries == 0 {
            parts.append(String(localized: "keine Einträge"))
        } else if row.addsNothing {
            parts.append(String(localized: "\(entries(row.entries)), nichts Neues: alles steht schon in den Quellen davor oder im Almanach"))
        } else {
            parts.append(entries(row.entries))
            if row.new > 0 { parts.append(String(localized: "\(row.new) neu")) }
            if row.merged > 0 { parts.append(String(localized: "\(row.merged) ergänzen Einträge aus den Quellen davor")) }
            if row.existing > 0 { parts.append(String(localized: "\(row.existing) schon im Almanach")) }
        }
        let out = row.notImported + row.leftOut
        if out > 0 { parts.append(String(localized: "\(out) nicht übernommen")) }
        if row.textBlocks == 1 {
            parts.append(String(localized: "1 Textblock ohne Eintrag"))
        } else if row.textBlocks > 1 {
            parts.append(String(localized: "\(row.textBlocks) Textblöcke ohne Eintrag"))
        }
        return "\(row.file): " + parts.joined(separator: ", ")
    }

    static func place(of row: ImportSkippedRow) -> String {
        guard let line = row.line else { return row.file }
        return String(localized: "\(row.file), Zeile \(line)")
    }

    static func place(of row: ImportOpenLinkRow) -> String {
        String(localized: "\(row.file), Zeile \(row.line)")
    }

    /// Why a link of a new entry leads nowhere, with the entry that holds it.
    static func reason(of row: ImportOpenLinkRow) -> String {
        row.ambiguous
            ? String(localized: "in \(row.entry) · passt zu mehreren Einträgen")
            : String(localized: "in \(row.entry) · führt zu keinem Eintrag")
    }

    /// Most characters of an entry the preview shows.
    static let maxShownCharacters = 20_000

    /// The text of an entry as the preview shows it, and whether it was cut:
    /// a very long one would keep the sheet busy drawing it.
    static func shown(_ text: String) -> (text: String, cut: Bool) {
        guard text.count > maxShownCharacters else { return (text, false) }
        return (String(text.prefix(maxShownCharacters)), true)
    }

    /// The label of the button that starts the import.
    static func applyTitle(new: Int) -> String {
        new == 1 ? String(localized: "1 Eintrag anlegen") : String(localized: "\(new) Einträge anlegen")
    }

    /// Says that a list shows only its first rows, `nil` if it shows all.
    static func more(listed: Int, of total: Int) -> String? {
        total > listed ? String(localized: "Gezeigt sind die ersten \(listed) von \(total).") : nil
    }

    /// What the preview says, as text for the clipboard.
    static func report(
        summaries: [ImportSummaryRow], new: [String], existing: [String], conflicts: [ImportConflictRow],
        conflictsTotal: Int, skipped: [ImportSkippedRow], skippedTotal: Int,
        openLinks: [ImportOpenLinkRow] = [], openLinksTotal: Int = 0
    ) -> String {
        var lines: [String] = [String(localized: "Import in den Almanach"), ""]
        lines += summaries.map(summary)
        func block(_ title: String, _ items: [String], total: Int? = nil) {
            guard !items.isEmpty else { return }
            lines += ["", "\(title) (\(total ?? items.count))"]
            lines += items.map { "- \($0)" }
            if let more = more(listed: items.count, of: total ?? items.count) { lines.append(more) }
        }
        block(String(localized: "Neu"), new)
        block(String(localized: "Schon vorhanden, bleibt unverändert"), existing)
        block(
            String(localized: "Widersprüche"),
            conflicts.map {
                String(
                    localized:
                        "\($0.kind) \($0.name), \($0.field): bleibt „\($0.keptValue)“ (\($0.keptPlace)), nicht übernommen „\($0.otherValue)“ (\($0.otherPlace))"
                )
            }, total: conflictsTotal)
        block(
            String(localized: "Nicht übernommen"),
            skipped.map { row in
                let what = row.what.isEmpty ? "" : "\(row.what): "
                return "\(place(of: row)): \(what)\(row.reason)"
            }, total: skippedTotal)
        block(
            String(localized: "Verweise ohne Ziel"),
            openLinks.map { "\(place(of: $0)): [[\($0.target)]] \(reason(of: $0))" }, total: openLinksTotal)
        return lines.joined(separator: "\n") + "\n"
    }
}
