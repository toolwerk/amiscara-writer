import Foundation
import Observation

/// The import sheet of one series window: the chosen files with their
/// mapping, the preview of the core and what the import did. The rules are
/// in `ImportRules.swift` and in the core; reading, planning and writing
/// run in the background.
@MainActor
@Observable
final class ImportStore {
    let seriesPath: String
    /// The kinds with what a source can fill of their forms, as the core says.
    let kinds: [ImportKind]
    /// Most files of one import, as the core says.
    let maxFiles: Int
    private(set) var step: ImportStep = .files
    private(set) var files: [ImportFile] = []
    private(set) var preview: ImportPreview?
    private(set) var result: ImportResult?
    /// Why the last step did not work.
    private(set) var problem: String?
    private(set) var isBusy = false

    @ObservationIgnored private let types: [String: EntryType]

    init(seriesPath: String) {
        self.seriesPath = seriesPath
        let targets = importTargets()
        maxFiles = Int(targets.maxSources)
        types = Dictionary(uniqueKeysWithValues: targets.kinds.map { ($0.folder, $0.kind) })
        kinds = targets.kinds.map { kind in
            ImportKind(
                id: kind.folder, label: kind.kind.label,
                fields: kind.fields.map { ImportField(key: $0.key, label: $0.label) },
                sections: kind.sections)
        }
    }

    func kinds(of file: ImportFile) -> [ImportKind] {
        ImportRules.kinds(of: file, among: kinds)
    }

    var canPreview: Bool { !isBusy && ImportRules.canPreview(files) }

    /// Number of entries the import would create.
    var newCount: Int { preview?.entries.filter { !$0.exists }.count ?? 0 }

    // MARK: Files

    /// Reads the files at `paths` and adds them with the mapping the core suggests.
    func add(paths: [String]) async {
        guard !isBusy else { return }
        let accepted = ImportRules.accepted(paths, having: files.map(\.path), limit: maxFiles)
        let taken = accepted.taken
        var problems: [String] = []
        if accepted.refused > 0 {
            problems.append(String(localized: "Ein Import nimmt höchstens \(maxFiles) Dateien auf einmal."))
        }
        for name in accepted.sameName {
            problems.append(
                String(localized: "Eine Datei namens „\(name)“ ist schon gewählt. Zwei Dateien gleichen Namens lassen sich in der Vorschau nicht unterscheiden."))
        }
        isBusy = true
        defer { isBusy = false }
        for path in taken {
            switch await inspect(path: path, level: nil) {
            case .success(let file): files.append(file)
            case .failure(let failure): problems.append(failure.text)
            }
        }
        problem = problems.isEmpty ? nil : problems.joined(separator: "\n")
    }

    func remove(path: String) {
        guard !isBusy else { return }
        files.removeAll { $0.path == path }
        problem = nil
    }

    /// Reads the Markdown file at `path` again with the headings of `level` as entries.
    func setLevel(_ level: Int, path: String) async {
        guard !isBusy else { return }
        isBusy = true
        defer { isBusy = false }
        switch await inspect(path: path, level: level) {
        case .success(let file):
            if let index = files.firstIndex(where: { $0.path == path }) { files[index] = file }
            problem = nil
        case .failure(let failure):
            problem = failure.text
        }
    }

    // MARK: Mapping

    func setKind(_ kind: String?, group: Int, path: String) {
        change(path) { file in
            guard case .markdown(var markdown) = file.content, markdown.groups.indices.contains(group) else { return }
            markdown.groups[group].kind = kind
            file.content = .markdown(markdown)
        }
    }

    /// Whether the paragraphs with a bold start of a section are entries of their own.
    func setParagraphs(_ asEntries: Bool, group: Int, path: String) {
        change(path) { file in
            guard case .markdown(var markdown) = file.content, markdown.groups.indices.contains(group) else { return }
            markdown.groups[group].asEntries = asEntries
            file.content = .markdown(markdown)
        }
    }

    /// Whether the paragraphs with a label in the entries of a section are entries of their own.
    func setLabelled(_ asEntries: Bool, group: Int, path: String) {
        change(path) { file in
            guard case .markdown(var markdown) = file.content, markdown.groups.indices.contains(group) else { return }
            markdown.groups[group].labelledAsEntries = asEntries
            file.content = .markdown(markdown)
        }
    }

    /// Whether the heading at `line` of a section gives an entry.
    func setTaken(_ taken: Bool, line: Int, group: Int, path: String) {
        change(path) { file in
            guard case .markdown(var markdown) = file.content else { return }
            ImportRules.setTaken(taken, line: line, group: group, in: &markdown)
            file.content = .markdown(markdown)
        }
    }

    func setChoice(_ choice: ImportChoice, label: Int, path: String) {
        change(path) { file in
            guard case .markdown(var markdown) = file.content, markdown.labels.indices.contains(label) else { return }
            markdown.labels[label].choice = choice
            file.content = .markdown(markdown)
        }
    }

    func setTableKind(_ kind: String?, path: String) {
        change(path) { file in
            guard case .csv(var table) = file.content else { return }
            table.kind = kind
            file.content = .csv(table)
        }
    }

    func setChoice(_ choice: ImportColumnChoice, column: Int, path: String) {
        change(path) { file in
            guard case .csv(var table) = file.content else { return }
            ImportRules.setColumn(column, to: choice, in: &table)
            file.content = .csv(table)
        }
    }

    private func change(_ path: String, _ body: (inout ImportFile) -> Void) {
        // The core may be planning with the mapping as it is.
        guard !isBusy, let index = files.firstIndex(where: { $0.path == path }) else { return }
        var file = files[index]
        body(&file)
        files[index] = ImportRules.settled(file, kinds: kinds)
    }

    // MARK: Steps

    func show(_ step: ImportStep) {
        guard !isBusy, step != .preview, step != .done else { return }
        self.step = step
        problem = nil
    }

    /// Asks the core what the import would create and shows it.
    func makePreview() async {
        guard canPreview else { return }
        isBusy = true
        defer { isBusy = false }
        let (path, sources) = (seriesPath, sources)
        let planned = await Task.detached { Result { try importPlan(seriesPath: path, sources: sources) } }.value
        switch planned {
        case .success(let preview):
            self.preview = preview
            problem = nil
            step = .preview
        case .failure(let error):
            problem = Self.text(of: error)
        }
    }

    /// Creates the entries of the preview. Returns whether the folder changed.
    func apply() async -> Bool {
        guard !isBusy, step == .preview, let preview else { return false }
        isBusy = true
        defer { isBusy = false }
        let (path, sources, fingerprint) = (seriesPath, sources, preview.fingerprint)
        let applied = await Task.detached {
            Result { try importApply(seriesPath: path, sources: sources, fingerprint: fingerprint) }
        }.value
        switch applied {
        case .success(let result):
            self.result = result
            problem = nil
            step = .done
            return !result.created.isEmpty
        case .failure(let error):
            // Nothing was written; the preview is no longer what would happen.
            problem = Self.text(of: error)
            self.preview = nil
            step = .mapping
            return false
        }
    }

    // MARK: Core

    private struct Failure: Error {
        let text: String
    }

    private static func text(of error: Error) -> String {
        switch error {
        case ImportFailure.Source(let message), ImportFailure.Changed(let message),
            ImportFailure.Mapping(let message), ImportFailure.Limit(let message),
            ImportFailure.Series(let message):
            return message
        default:
            return String(localized: "Unerwarteter Fehler im Kern.")
        }
    }

    private func inspect(path: String, level: Int?) async -> Result<ImportFile, Failure> {
        let wanted = level.flatMap { UInt8(exactly: $0) }
        let read = await Task.detached { Result { try importInspect(path: path, entryLevel: wanted) } }.value
        switch read {
        case .success(let outline):
            return .success(ImportRules.settled(file(path: path, outline: outline), kinds: kinds))
        case .failure(let error):
            return .failure(Failure(text: Self.text(of: error)))
        }
    }

    private func id(of type: EntryType?) -> String? {
        guard let type else { return nil }
        return types.first { $0.value == type }?.key
    }

    /// `outline` with the mapping the core suggests, as the sheet shows it.
    private func file(path: String, outline: ImportOutline) -> ImportFile {
        let suggestion = outline.suggestion
        let leftOut = Set(suggestion.leftOut)
        let content: ImportFile.Content
        switch outline.content {
        case .markdown(let headingCounts, let entryLevel, let groups, let labels, let textBlocks):
            content = .markdown(
                ImportFile.Markdown(
                    level: Int(entryLevel), headingCounts: headingCounts.map(Int.init),
                    groups: groups.enumerated().map { index, group in
                        ImportGroupRow(
                            title: group.title, entries: Int(group.entries),
                            kind: suggestion.groups.indices.contains(index) ? id(of: suggestion.groups[index]) : nil,
                            paragraphs: Int(group.paragraphs),
                            asEntries: suggestion.paragraphs.indices.contains(index) && suggestion.paragraphs[index],
                            labelled: Int(group.labelled),
                            labelledAsEntries: suggestion.labelled.indices.contains(index) && suggestion.labelled[index],
                            headings: group.headings.map { heading in
                                ImportHeadingRow(
                                    line: Int(heading.line), title: heading.title, collection: heading.collection,
                                    taken: !leftOut.contains(heading.line))
                            })
                    },
                    labels: labels.map { label in
                        let part = Self.part(label.part)
                        let mapped = suggestion.labels.first { $0.part == label.part && $0.label == label.label }
                        return ImportLabelRow(
                            part: part, label: label.label, count: Int(label.count),
                            choice: mapped.map { Self.choice($0.target) } ?? .prose)
                    },
                    textBlocks: Int(textBlocks)))
        case .csv(_, let columns, let rows):
            content = .csv(
                ImportFile.Table(
                    kind: id(of: suggestion.csvKind),
                    columns: columns.enumerated().map { index, column in
                        ImportColumnRow(
                            header: column.header, filled: Int(column.filled),
                            choice: suggestion.columns.indices.contains(index)
                                ? Self.choice(suggestion.columns[index]) : .skip)
                    },
                    rows: Int(rows)))
        }
        return ImportFile(path: path, name: outline.file, fingerprint: suggestion.fingerprint, content: content)
    }

    /// The files with their mapping as the core takes them.
    private var sources: [ImportSource] {
        files.map { file in
            var mapping = ImportMapping(
                fingerprint: file.fingerprint, entryLevel: 0, groups: [], paragraphs: [], labelled: [], labels: [],
                leftOut: [], csvKind: nil, columns: [])
            switch file.content {
            case .markdown(let markdown):
                mapping.entryLevel = UInt8(clamping: markdown.level)
                mapping.groups = markdown.groups.map { group in group.kind.flatMap { types[$0] } }
                mapping.paragraphs = markdown.groups.map(\.asEntries)
                mapping.labelled = markdown.groups.map(\.labelledAsEntries)
                mapping.leftOut = ImportRules.leftOut(of: markdown).map { UInt64($0) }
                mapping.labels = markdown.labels.filter { $0.choice != .prose }.map { label in
                    ImportLabelMapping(part: Self.part(label.part), label: label.label, target: Self.target(label.choice))
                }
            case .csv(let table):
                mapping.csvKind = table.kind.flatMap { types[$0] }
                mapping.columns = table.columns.map { Self.target($0.choice) }
            }
            return ImportSource(path: file.path, mapping: mapping)
        }
    }

    private static func part(_ part: ImportLabelPart) -> ImportLabelKind {
        switch part {
        case .line: .line
        case .headingDash: .headingDash
        case .headingBrackets: .headingBrackets
        }
    }

    private static func part(_ part: ImportLabelKind) -> ImportLabelPart {
        switch part {
        case .line: .line
        case .headingDash: .headingDash
        case .headingBrackets: .headingBrackets
        }
    }

    private static func choice(_ target: ImportTarget) -> ImportChoice {
        switch target {
        case .prose: .prose
        case .field(let key): .field(key)
        case .section(let title): .section(title)
        }
    }

    private static func target(_ choice: ImportChoice) -> ImportTarget {
        switch choice {
        case .prose: .prose
        case .field(let key): .field(key: key)
        case .section(let title): .section(title: title)
        }
    }

    private static func choice(_ target: ImportColumnTarget) -> ImportColumnChoice {
        switch target {
        case .skip: .skip
        case .name: .name
        case .field(let key): .field(key)
        case .section(let title): .section(title)
        case .prose: .prose
        }
    }

    private static func target(_ choice: ImportColumnChoice) -> ImportColumnTarget {
        switch choice {
        case .skip: .skip
        case .name: .name
        case .field(let key): .field(key: key)
        case .section(let title): .section(title: title)
        case .prose: .prose
        }
    }

    // MARK: Preview

    /// Folder of `kind` under `almanach/`.
    func folder(of kind: EntryType) -> String { id(of: kind) ?? "" }

    var summaries: [ImportSummaryRow] {
        (preview?.sources ?? []).map {
            ImportSummaryRow(
                file: $0.file, entries: Int($0.entries), new: Int($0.newEntries), merged: Int($0.merged),
                existing: Int($0.existing), notImported: Int($0.notImported), leftOut: Int($0.leftOut),
                textBlocks: Int($0.textBlocks), addsNothing: $0.addsNothing)
        }
    }

    var conflicts: [ImportConflictRow] {
        (preview?.conflicts ?? []).map {
            ImportConflictRow(
                kind: $0.kind.label, name: $0.name, field: $0.field, keptValue: $0.keptValue,
                keptPlace: $0.keptPlace, otherValue: $0.otherValue, otherPlace: $0.otherPlace)
        }
    }

    var skipped: [ImportSkippedRow] {
        (preview?.skipped ?? []).map {
            ImportSkippedRow(file: $0.file, line: $0.line.map(Int.init), what: $0.what, reason: $0.reason)
        }
    }

    var openLinks: [ImportOpenLinkRow] {
        (preview?.openLinks ?? []).map {
            ImportOpenLinkRow(
                file: $0.file, line: Int($0.line), entry: $0.entry, target: $0.target, ambiguous: $0.ambiguous)
        }
    }

    var openLinksTotal: Int { Int(preview?.openLinksTotal ?? 0) }
    var conflictsTotal: Int { Int(preview?.conflictsTotal ?? 0) }
    var skippedTotal: Int { Int(preview?.skippedTotal ?? 0) }

    /// The preview as text for the clipboard.
    var report: String {
        let entries = preview?.entries ?? []
        let named: (ImportEntry) -> String = { "\($0.kind.label) \($0.name)" }
        return ImportRules.report(
            summaries: summaries, new: entries.filter { !$0.exists }.map(named),
            existing: entries.filter(\.exists).map(named), conflicts: conflicts, conflictsTotal: conflictsTotal,
            skipped: skipped, skippedTotal: skippedTotal, openLinks: openLinks, openLinksTotal: openLinksTotal)
    }
}
