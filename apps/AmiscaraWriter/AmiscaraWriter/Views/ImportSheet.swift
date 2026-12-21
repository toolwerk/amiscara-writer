import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// "Dateien importieren": turns Markdown and CSV files the author already
/// has into entries of the almanac, in three steps. First the files, then
/// what their sections, field names and columns become, then the preview
/// of the core with everything it would create, leave out or found said in
/// two ways. Only the last button writes, and only new files.
struct ImportSheet: View {
    let session: SeriesSession
    @Environment(\.dismiss) private var dismiss
    @State private var store: ImportStore
    @State private var tab: PreviewTab = .new
    @State private var shownEntry: String?

    private enum PreviewTab: Hashable {
        case new
        case existing
        case conflicts
        case skipped
        case links
    }

    init(session: SeriesSession) {
        self.session = session
        _store = State(initialValue: ImportStore(seriesPath: session.path))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Dateien importieren")
                    .font(.headline)
                Spacer()
                Text(stepTitle)
                    .foregroundStyle(.secondary)
            }
            Group {
                switch store.step {
                case .files: filesStep
                case .mapping: mappingStep
                case .preview: previewStep
                case .done: doneStep
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            if let problem = store.problem {
                Text(verbatim: problem)
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            buttons
        }
        .padding(20)
        .frame(minWidth: 720, idealWidth: 820, minHeight: 520, idealHeight: 620)
    }

    private var stepTitle: String {
        switch store.step {
        case .files: String(localized: "Schritt 1 von 3: Dateien")
        case .mapping: String(localized: "Schritt 2 von 3: Zuordnung")
        case .preview: String(localized: "Schritt 3 von 3: Vorschau")
        case .done: String(localized: "Fertig")
        }
    }

    // MARK: Step 1

    private var filesStep: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Writer liest Markdown-Dateien (Überschriften werden Einträge) und CSV-Dateien (Zeilen werden Einträge). Die Dateien werden nur gelesen. Im Almanach entstehen neue Einträge, vorhandene bleiben unverändert.")
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Button("Dateien hinzufügen …") { chooseFiles() }
                .disabled(store.isBusy || store.files.count >= store.maxFiles)
            if store.files.isEmpty {
                Text("Noch keine Datei gewählt.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    ForEach(store.files, id: \.path) { file in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: file.name)
                                Text(verbatim: ImportRules.detail(of: file))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("Entfernen") { store.remove(path: file.path) }
                                .disabled(store.isBusy)
                        }
                    }
                }
            }
        }
    }

    private func chooseFiles() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        // A link is shown to the core as it is; the core does not follow it.
        panel.resolvesAliases = false
        panel.allowedContentTypes = [
            UTType(filenameExtension: "md"), UTType(filenameExtension: "markdown"), .commaSeparatedText, .plainText,
        ].compactMap { $0 }
        panel.prompt = String(localized: "Hinzufügen")
        panel.message = String(localized: "Markdown- und CSV-Dateien wählen, aus denen Einträge werden sollen.")
        guard panel.runModal() == .OK else { return }
        let paths = panel.urls.map(\.path)
        Task { await store.add(paths: paths) }
    }

    // MARK: Step 2

    private var mappingStep: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 20) {
                ForEach(store.files, id: \.path) { file in
                    VStack(alignment: .leading, spacing: 8) {
                        Text(verbatim: file.name)
                            .font(.title3)
                        switch file.content {
                        case .markdown(let markdown): markdownMapping(file, markdown)
                        case .csv(let table): tableMapping(file, table)
                        }
                        if let problem = ImportRules.problem(of: file) {
                            Text(verbatim: problem)
                                .foregroundStyle(.orange)
                        }
                    }
                    Divider()
                }
            }
            .padding(.trailing, 12)
        }
        // While the core reads or plans, the mapping it works with stays as it is.
        .disabled(store.isBusy)
    }

    @ViewBuilder
    private func markdownMapping(_ file: ImportFile, _ markdown: ImportFile.Markdown) -> some View {
        let kinds = store.kinds(of: file)
        Picker(
            "Einträge sind Überschriften der Ebene",
            selection: Binding(
                get: { markdown.level },
                set: { level in Task { await store.setLevel(level, path: file.path) } })
        ) {
            ForEach(ImportRules.levels(headingCounts: markdown.headingCounts), id: \.self) { level in
                Text(verbatim: "\(level) (\(markdown.headingCounts[level - 1]))").tag(level)
            }
        }
        .fixedSize()
        .disabled(store.isBusy)
        if !markdown.groups.isEmpty {
            Text("Abschnitt und Typ seiner Einträge")
                .font(.subheadline.bold())
            ForEach(Array(markdown.groups.enumerated()), id: \.offset) { index, group in
                row(ImportRules.title(of: group)) {
                    Picker(
                        "Typ",
                        selection: Binding(
                            get: { group.kind },
                            set: { store.setKind($0, group: index, path: file.path) })
                    ) {
                        Text("nicht übernehmen").tag(String?.none)
                        Divider()
                        ForEach(store.kinds, id: \.id) { kind in
                            Text(verbatim: kind.label).tag(String?.some(kind.id))
                        }
                    }
                }
                if group.paragraphs > 0 {
                    Toggle(
                        "Absätze mit fettem Anfang als Einträge (\(group.paragraphs))",
                        isOn: Binding(
                            get: { group.asEntries },
                            set: { store.setParagraphs($0, group: index, path: file.path) }))
                    .help("Jeder fett gesetzte Name am Anfang eines Absatzes oder Listenpunkts wird ein eigener Eintrag mit Stand „entwurf“.")
                    .disabled(group.kind == nil || store.isBusy)
                    .padding(.leading, 16)
                }
                if group.labelled > 0 {
                    Toggle(
                        "Beschriftete Absätze als Einträge (bis zu \(group.labelled))",
                        isOn: Binding(
                            get: { group.labelledAsEntries },
                            set: { store.setLabelled($0, group: index, path: file.path) }))
                    .help("Jeder Absatz im Text eines Eintrags, der mit einer Beschriftung wie „**Name:**“ beginnt, wird ein eigener Eintrag mit Stand „entwurf“. Beschriftungen, denen unten ein Feld oder Abschnitt zugeordnet ist, bleiben beim Eintrag.")
                    .disabled(group.kind == nil || store.isBusy)
                    .padding(.leading, 16)
                }
                headingChoices(group, index: index, path: file.path)
            }
        }
        if !markdown.labels.isEmpty {
            Text("Feldname und sein Ziel")
                .font(.subheadline.bold())
                .padding(.top, 4)
            ForEach(Array(markdown.labels.enumerated()), id: \.offset) { index, label in
                row(ImportRules.title(of: label)) {
                    Picker(
                        "Ziel",
                        selection: Binding(
                            get: { label.choice },
                            set: { store.setChoice($0, label: index, path: file.path) })
                    ) {
                        ForEach(ImportRules.choices(for: label.part, kinds: kinds), id: \.self) { choice in
                            Text(verbatim: ImportRules.title(of: choice, part: label.part, kinds: kinds)).tag(choice)
                        }
                    }
                }
            }
        }
        if markdown.textBlocks > 0 {
            Text("\(markdown.textBlocks) Textblöcke stehen unter keiner Überschrift dieser Ebene und werden nicht übernommen.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    /// The headings of a section that give no entry: those that only gather other
    /// things, left out until taken, and the others, to leave one out.
    @ViewBuilder
    private func headingChoices(_ group: ImportGroupRow, index: Int, path: String) -> some View {
        let taken = { (heading: ImportHeadingRow) in
            Binding(
                get: { heading.taken },
                set: { store.setTaken($0, line: heading.line, group: index, path: path) })
        }
        let collections = group.headings.filter(\.collection)
        if !collections.isEmpty {
            Text("Sammelüberschriften werden nur mit Haken Einträge:")
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.leading, 16)
            ForEach(collections, id: \.line) { heading in
                Toggle(isOn: taken(heading)) {
                    Text("„\(heading.title)“ übernehmen")
                }
                .help("Unter dieser Überschrift stehen nur eine Liste oder Absätze mit fettem Anfang. Sie wird kein Eintrag, außer sie wird hier übernommen; ihre Absätze mit fettem Anfang können trotzdem Einträge werden.")
                .disabled(group.kind == nil || store.isBusy)
                .padding(.leading, 16)
            }
        }
        let others = group.headings.filter { !$0.collection }
        if !others.isEmpty {
            DisclosureGroup("Weitere Überschriften ausnehmen (\(others.count))") {
                ForEach(others, id: \.line) { heading in
                    Toggle(isOn: taken(heading)) {
                        Text(verbatim: heading.title)
                    }
                    .help("Ohne Haken wird die Überschrift kein Eintrag und steht in der Vorschau unter „Nicht übernommen“.")
                }
            }
            .disabled(group.kind == nil || store.isBusy)
            .padding(.leading, 16)
        }
    }

    @ViewBuilder
    private func tableMapping(_ file: ImportFile, _ table: ImportFile.Table) -> some View {
        let kinds = store.kinds(of: file)
        row(String(localized: "Typ aller Zeilen (\(table.rows))")) {
            Picker(
                "Typ",
                selection: Binding(
                    get: { table.kind },
                    set: { store.setTableKind($0, path: file.path) })
            ) {
                Text("wählen").tag(String?.none)
                Divider()
                ForEach(store.kinds, id: \.id) { kind in
                    Text(verbatim: kind.label).tag(String?.some(kind.id))
                }
            }
        }
        Text("Spalte und ihr Ziel")
            .font(.subheadline.bold())
            .padding(.top, 4)
        ForEach(Array(table.columns.enumerated()), id: \.offset) { index, column in
            row("\(column.header) (\(column.filled))") {
                Picker(
                    "Ziel",
                    selection: Binding(
                        get: { column.choice },
                        set: { store.setChoice($0, column: index, path: file.path) })
                ) {
                    ForEach(ImportRules.columnChoices(kinds: kinds), id: \.self) { choice in
                        Text(verbatim: ImportRules.title(of: choice, kinds: kinds)).tag(choice)
                    }
                }
            }
        }
    }

    /// A line of the mapping: what the file has on the left, its menu on the right.
    private func row(_ title: String, @ViewBuilder menu: () -> some View) -> some View {
        HStack {
            Text(verbatim: title)
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: .infinity, alignment: .leading)
            menu()
                .labelsHidden()
                .frame(width: 260, alignment: .leading)
        }
    }

    // MARK: Step 3

    @ViewBuilder private var previewStep: some View {
        if let preview = store.preview {
            let new = preview.entries.filter { !$0.exists }
            let existing = preview.entries.filter(\.exists)
            VStack(alignment: .leading, spacing: 8) {
                ForEach(Array(store.summaries.enumerated()), id: \.offset) { _, row in
                    Text(verbatim: ImportRules.summary(of: row))
                        .fixedSize(horizontal: false, vertical: true)
                }
                Picker("Ansicht", selection: $tab) {
                    Text("Neu (\(new.count))").tag(PreviewTab.new)
                    Text("Schon vorhanden (\(existing.count))").tag(PreviewTab.existing)
                    Text("Widersprüche (\(preview.conflictsTotal))").tag(PreviewTab.conflicts)
                    Text("Nicht übernommen (\(preview.skippedTotal))").tag(PreviewTab.skipped)
                    Text("Verweise ohne Ziel (\(preview.openLinksTotal))").tag(PreviewTab.links)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                switch tab {
                case .new: entryList(new, empty: String(localized: "Der Import legt keinen Eintrag an."))
                case .existing:
                    entryList(existing, empty: String(localized: "Keiner der Einträge steht schon im Almanach."))
                case .conflicts: conflictList
                case .skipped: skippedList
                case .links: openLinkList
                }
            }
        }
    }

    private func entryList(_ entries: [ImportEntry], empty: String) -> some View {
        HSplitView {
            List(selection: $shownEntry) {
                ForEach(entries, id: \.key) { entry in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: entry.name)
                            .lineLimit(1)
                        Text(verbatim: entry.kind.label + (entry.notes.isEmpty ? "" : " · " + String(localized: "mit Hinweis")))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .tag(entry.key)
                }
            }
            .frame(minWidth: 220, idealWidth: 260)
            .overlay {
                if entries.isEmpty {
                    Text(verbatim: empty)
                        .foregroundStyle(.secondary)
                        .padding()
                }
            }
            ScrollView {
                if let entry = entries.first(where: { $0.key == shownEntry }) {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(verbatim: "almanach/\(store.folder(of: entry.kind))/\(entry.id).md")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Text(verbatim: String(localized: "Aus: ") + entry.places.joined(separator: "; "))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        ForEach(entry.notes, id: \.self) { note in
                            Text(verbatim: note)
                                .foregroundStyle(.orange)
                        }
                        if entry.exists {
                            Text("Der Eintrag steht schon im Almanach und bleibt unverändert.")
                        } else {
                            let shown = ImportRules.shown(entry.text)
                            Text(verbatim: shown.text)
                                .font(.system(.body, design: .monospaced))
                            if shown.cut {
                                Text("Der Eintrag ist länger; gezeigt sind die ersten \(ImportRules.maxShownCharacters) Zeichen. Angelegt wird der ganze Text.")
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                } else {
                    Text("Einen Eintrag wählen, um ihn anzusehen.")
                        .foregroundStyle(.secondary)
                        .padding(12)
                }
            }
            .frame(minWidth: 320)
        }
    }

    private var conflictList: some View {
        let conflicts = store.conflicts
        return List {
            if let more = ImportRules.more(listed: conflicts.count, of: store.conflictsTotal) {
                Text(verbatim: more)
                    .foregroundStyle(.secondary)
            }
            if conflicts.isEmpty {
                Text("Keine zwei Stellen sagen über ein Feld Verschiedenes.")
                    .foregroundStyle(.secondary)
            }
            ForEach(Array(conflicts.enumerated()), id: \.offset) { _, conflict in
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: "\(conflict.kind) \(conflict.name), \(conflict.field)")
                        .font(.body.bold())
                    // Text of a source is shown as it is, never read as Markdown.
                    Text(verbatim: String(localized: "Bleibt: ") + conflict.keptValue)
                    Text(verbatim: conflict.keptPlace)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text(verbatim: String(localized: "Wird nicht übernommen: ") + conflict.otherValue)
                    Text(verbatim: conflict.otherPlace)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .textSelection(.enabled)
                .padding(.vertical, 2)
            }
        }
    }

    private var skippedList: some View {
        let skipped = store.skipped
        return List {
            if let more = ImportRules.more(listed: skipped.count, of: store.skippedTotal) {
                Text(verbatim: more)
                    .foregroundStyle(.secondary)
            }
            if skipped.isEmpty {
                Text("Alles aus den Dateien wird übernommen.")
                    .foregroundStyle(.secondary)
            }
            ForEach(Array(skipped.enumerated()), id: \.offset) { _, row in
                VStack(alignment: .leading, spacing: 2) {
                    if !row.what.isEmpty { Text(verbatim: row.what) }
                    Text(verbatim: row.reason)
                        .foregroundStyle(.secondary)
                    Text(verbatim: ImportRules.place(of: row))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .textSelection(.enabled)
            }
        }
    }

    private var openLinkList: some View {
        let links = store.openLinks
        return List {
            if let more = ImportRules.more(listed: links.count, of: store.openLinksTotal) {
                Text(verbatim: more)
                    .foregroundStyle(.secondary)
            }
            if links.isEmpty {
                Text("Alle Verweise der neuen Einträge führen zu einem Eintrag.")
                    .foregroundStyle(.secondary)
            }
            ForEach(Array(links.enumerated()), id: \.offset) { _, row in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "[[\(row.target)]]")
                    Text(verbatim: ImportRules.reason(of: row))
                        .foregroundStyle(.secondary)
                    Text(verbatim: ImportRules.place(of: row))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .textSelection(.enabled)
            }
        }
    }

    // MARK: Done

    @ViewBuilder private var doneStep: some View {
        if let result = store.result {
            VStack(alignment: .leading, spacing: 8) {
                if result.created.count == 1 {
                    Text("1 Eintrag angelegt.")
                } else {
                    Text("\(result.created.count) Einträge angelegt.")
                }
                if !result.skipped.isEmpty {
                    Text("\(result.skipped.count) nicht angelegt, weil inzwischen eine Datei dieses Namens da war.")
                }
                if let failure = result.failure {
                    Text("Der Import wurde abgebrochen. Was angelegt ist, ist vollständig; mit einem neuen Import geht es weiter.")
                    Text(verbatim: failure)
                        .foregroundStyle(.red)
                        .textSelection(.enabled)
                }
                Text("Die Einträge haben den Stand „importiert“ und stehen im Almanach.")
                    .foregroundStyle(.secondary)
            }
        }
    }

    // MARK: Buttons

    private var buttons: some View {
        HStack {
            if store.isBusy { ProgressView().controlSize(.small) }
            if store.step == .preview {
                Button("Bericht kopieren") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(store.report, forType: .string)
                }
            }
            Spacer()
            switch store.step {
            case .files:
                Button("Abbrechen", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Weiter") { store.show(.mapping) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(store.isBusy || store.files.isEmpty)
            case .mapping:
                Button("Zurück") { store.show(.files) }
                    .disabled(store.isBusy)
                Button("Abbrechen", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Vorschau") {
                    Task {
                        // What the form of the almanac still holds counts as written.
                        await session.almanac.flush()
                        await store.makePreview()
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(!store.canPreview)
            case .preview:
                Button("Zurück") { store.show(.mapping) }
                    .disabled(store.isBusy)
                Button("Abbrechen", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(store.isBusy)
                Button(ImportRules.applyTitle(new: store.newCount)) {
                    Task {
                        if await store.apply() { await session.reload() }
                    }
                }
                .disabled(store.isBusy || store.newCount == 0)
            case .done:
                Button("Schließen") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .interactiveDismissDisabled(store.isBusy)
    }
}

private extension ImportEntry {
    /// Names the entry within a preview.
    var key: String { "\(kind)/\(id)" }
}
