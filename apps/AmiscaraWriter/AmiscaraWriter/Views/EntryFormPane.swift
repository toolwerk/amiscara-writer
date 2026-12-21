import SwiftUI

/// Right side of the almanac screen: the form of the chosen entry with the
/// fields and sections of its kind, its relations and its appearances.
///
/// The form saves itself when a field is left or Return is pressed; a bar
/// above it says why a save did not work, with the input kept in the form.
/// A finding opened from the list stands above the fields, and its line is
/// selected in its section.
struct EntryFormPane: View {
    let session: SeriesSession
    let store: AlmanacStore
    @FocusState private var focus: EntrySlot?
    /// The selection in each text of several lines, for the entry it was set in.
    @State private var selections: (ref: EntryRef?, places: [EntrySlot: TextSelection]) = (nil, [:])
    /// The chosen row of the history table, for the entry it was chosen in.
    @State private var historyRow: (ref: EntryRef?, index: UInt64?) = (nil, nil)
    /// Whether the text of the section `Verlauf` is open below its table,
    /// for the entry it was set in; `nil` there: open if it holds free text.
    @State private var historyTextOpen: (ref: EntryRef?, open: Bool?) = (nil, nil)

    var body: some View {
        Group {
            if let entry = store.selectedEntry, let form = store.form(of: entry.kind) {
                if store.draft != nil {
                    content(entry, form: form)
                } else if store.problem == nil {
                    ProgressView()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    Color.clear
                }
            } else if store.draft != nil, let kind = store.selection?.kind, let form = store.form(of: kind) {
                // The entry is gone from the folder; the input stays until discarded.
                fields(form)
            } else {
                Text(store.loadError == nil ? "Wähle links einen Eintrag." : "Almanach nicht geladen.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .safeAreaInset(edge: .top, spacing: 0) { problemBar }
        .background(.background)
        .onChange(of: focus) { old, _ in
            // A field was left: write what changed.
            if old != nil { save() }
        }
    }

    private func save() {
        Task { await store.flush() }
    }

    private func content(_ entry: AlmanacEntry, form: EntryForm) -> some View {
        ScrollViewReader { proxy in
            ScrollView {
                formContent(entry, form: form)
            }
            .onChange(of: markTarget, initial: true) { _, target in
                markLine(target, proxy: proxy)
            }
        }
    }

    /// What the line of a finding needs to be selected: which finding, and
    /// where it lies once the form is there.
    private struct MarkTarget: Equatable {
        let revision: Int
        /// Whether the form of the entry of the finding is there.
        let ready: Bool
        let title: String?
        let index: Int?
    }

    private var markTarget: MarkTarget {
        let line = store.findingSectionLine
        return MarkTarget(
            revision: store.markRevision, ready: store.shownFindingMark != nil && store.draft != nil,
            title: line?.title, index: line?.index)
    }

    /// Selects the line of a new finding in its section, once per finding:
    /// a finding outside every section, or one that came while the form held
    /// unsaved input, selects nothing, also not after a later save.
    private func markLine(_ target: MarkTarget, proxy: ScrollViewProxy) {
        guard target.ready, target.revision != store.handledMarkRevision else { return }
        store.handledMark(target.revision)
        guard let title = target.title, let index = target.index else { return }
        let slot = EntrySlot.section(title)
        if title == HistoryText.section {
            if historyRows(text: store.text(slot)).contains(where: { $0.index == UInt64(index) }) {
                // A line of the table: chosen there.
                historyRow = (store.selection, UInt64(index))
                withAnimation { proxy.scrollTo(slot, anchor: .center) }
                return
            }
            // Free text: the text below the table opens and the line is selected there.
            historyTextOpen = (store.selection, true)
        }
        guard let range = EntryFindingPlace.range(ofLine: index, in: store.text(slot)) else { return }
        selections = (store.selection, [slot: TextSelection(range: range)])
        focus = slot
        withAnimation { proxy.scrollTo(slot, anchor: .center) }
    }

    private func formContent(_ entry: AlmanacEntry, form: EntryForm) -> some View {
        VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    Text(verbatim: entry.name)
                        .font(.title2)
                        .textSelection(.enabled)
                    Spacer()
                    Text(verbatim: entry.kind.label)
                        .foregroundStyle(.secondary)
                }
                if let path = store.selectedPath {
                    Text(verbatim: path)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
            }
            if let mark = store.shownFindingMark {
                findingNotice(mark)
            }
            fieldGrid(form)
            texts(form)
            relations(entry)
            appearances(entry)
        }
        .padding(20)
        .frame(maxWidth: 720, alignment: .leading)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// The finding opened from the list: line, section, message and excerpt.
    private func findingNotice(_ mark: EntryFindingMark) -> some View {
        let section = store.findingSectionLine?.title
        let title: String = switch (store.findingLine, section) {
        case (let line?, let section?): String(localized: "Fund in Zeile \(line) (\(section)):")
        case (let line?, nil): String(localized: "Fund in Zeile \(line):")
        case (nil, _): String(localized: "Fund:")
        }
        return HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: title)
                    .font(.callout.weight(.medium))
                Text(verbatim: mark.message)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                if let excerpt = mark.excerpt, !excerpt.isEmpty {
                    Text(verbatim: "„\(excerpt)“")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                }
                if mark.line != nil, store.hasUnsavedInput {
                    Text("Die Eingabe im Formular ist noch nicht gesichert, darum ist keine Zeile markiert.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else if mark.line != nil, store.findingLine == nil, store.draft != nil {
                    Text("Der Eintrag hat sich seit der Prüfung geändert, die Zeile ist nicht mehr eindeutig. Bitte neu prüfen.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Button {
                store.closeFindingMark()
            } label: {
                Image(systemName: "xmark.circle.fill")
            }
            .buttonStyle(.borderless)
            .foregroundStyle(.secondary)
            .help("Hinweis schließen")
            .accessibilityLabel(Text("Hinweis schließen"))
        }
        .padding(10)
        .background(.orange.opacity(0.08), in: RoundedRectangle(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(.orange.opacity(0.4)))
    }

    /// Only the fields and texts, for input whose entry is gone.
    private func fields(_ form: EntryForm) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                fieldGrid(form)
                texts(form)
            }
            .padding(20)
            .frame(maxWidth: 720, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func fieldGrid(_ form: EntryForm) -> some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 8) {
            ForEach(form.fields, id: \.key) { field in
                GridRow {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: field.label)
                        if store.isGap(field) {
                            Text("Lücke")
                                .font(.caption)
                                .foregroundStyle(.orange)
                                .help("Empfohlenes Feld ohne Wert")
                        }
                    }
                    .gridColumnAlignment(.leading)
                    control(for: field)
                }
            }
        }
    }

    @ViewBuilder private func control(for field: EntryFormField) -> some View {
        let slot = EntrySlot.field(field.key)
        switch field.value {
        case .text, .date, .reference:
            TextField(field.label, text: text(slot))
                .labelsHidden()
                .textFieldStyle(.roundedBorder)
                .focused($focus, equals: slot)
                .onSubmit(save)
        case .list, .references:
            VStack(alignment: .leading, spacing: 2) {
                editor(slot, label: field.label, height: 54)
                Text("Ein Wert je Zeile")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        case .choice:
            Picker(field.label, selection: choice(slot)) {
                Text("Keine Angabe").tag("")
                ForEach(field.choices, id: \.self) { Text(verbatim: $0).tag($0) }
                // A value of the file outside the choices stays visible.
                let current = store.text(slot)
                if !current.isEmpty, !field.choices.contains(current) {
                    Text(verbatim: current).tag(current)
                }
            }
            .labelsHidden()
            .fixedSize()
        case .flag:
            Toggle(field.label, isOn: flag(slot))
                .labelsHidden()
        }
    }

    private func texts(_ form: EntryForm) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            labeled("Freitext") { editor(.prose, label: String(localized: "Freitext"), height: 160) }
            ForEach(form.sections, id: \.self) { title in
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: title)
                        .font(.headline)
                    if title == HistoryText.section {
                        history(title)
                    } else {
                        editor(.section(title), label: title, height: 110)
                    }
                }
                .id(EntrySlot.section(title))
            }
        }
    }

    /// The section `Verlauf`: its table, and below it the whole text of the
    /// section, open from the start if it holds free text.
    private func history(_ title: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HistoryTable(store: store, selection: historyRowBinding)
                .id(store.selection)
            DisclosureGroup("Text des Abschnitts", isExpanded: historyTextOpenBinding(title)) {
                editor(.section(title), label: title, height: 110)
                    .padding(.top, 4)
            }
        }
        .task(id: store.selection) {
            // Decided once per entry, so the text does not close while the
            // author types in it.
            if historyTextOpen.ref != store.selection {
                historyTextOpen = (store.selection, Self.hasFreeText(store.text(.section(title))))
            }
        }
    }

    private static func hasFreeText(_ text: String) -> Bool {
        HistoryText.hasFreeText(text, rows: Set(historyRows(text: text).map { Int($0.index) }))
    }

    private var historyRowBinding: Binding<UInt64?> {
        Binding(
            get: { historyRow.ref == store.selection ? historyRow.index : nil },
            set: { historyRow = (store.selection, $0) })
    }

    private func historyTextOpenBinding(_ title: String) -> Binding<Bool> {
        Binding(
            get: {
                // Until the task below has decided, closed: the rows are not read while drawing.
                historyTextOpen.ref == store.selection ? historyTextOpen.open ?? false : false
            },
            set: { historyTextOpen = (store.selection, $0) })
    }

    private func labeled(_ title: LocalizedStringKey, @ViewBuilder content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.headline)
            content()
        }
    }

    /// A text of several lines with a fixed height; longer text scrolls in it.
    private func editor(_ slot: EntrySlot, label: String, height: CGFloat) -> some View {
        TextEditor(text: text(slot), selection: selection(slot))
            .font(.body)
            .focused($focus, equals: slot)
            .frame(height: height)
            .padding(4)
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(.separator))
            .accessibilityLabel(Text(verbatim: label))
    }

    @ViewBuilder private func relations(_ entry: AlmanacEntry) -> some View {
        let outgoing = entry.relations.filter { $0.direction == .outgoing }
        let incoming = entry.relations.filter { $0.direction == .incoming }
        labeled("Beziehungen") {
            if entry.relations.isEmpty {
                Text("Keine Verweise von oder zu diesem Eintrag.")
                    .foregroundStyle(.secondary)
            } else {
                relationGroup("Verweist auf", outgoing)
                relationGroup("Wird genannt von", incoming)
            }
        }
    }

    @ViewBuilder private func relationGroup(_ title: LocalizedStringKey, _ relations: [EntryRelation]) -> some View {
        if !relations.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                ForEach(Array(relations.enumerated()), id: \.offset) { _, relation in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        if let target = relation.target {
                            Button {
                                Task { await store.open(target) }
                            } label: {
                                Text(verbatim: relation.name)
                            }
                            .buttonStyle(.link)
                            Text(verbatim: "\(target.kind.label), \(relation.detail)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        } else {
                            Text(verbatim: relation.name)
                            Text("\(relation.detail), kein Eintrag")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private func appearances(_ entry: AlmanacEntry) -> some View {
        labeled("Auftritte") {
            if entry.appearances.isEmpty {
                Text("Kein Kapitel verweist auf diesen Eintrag, und keine Quelle nennt einen Band.")
                    .foregroundStyle(.secondary)
            } else {
                ForEach(Array(entry.appearances.enumerated()), id: \.offset) { _, appearance in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        let book = session.book(folder: appearance.book)?.label ?? appearance.book
                        if let file = appearance.chapter {
                            let ref = ChapterRef(bookFolder: appearance.book, file: file)
                            Button {
                                Task { await session.showChapter(ref) }
                            } label: {
                                Text(verbatim: "\(book), \(session.chapter(ref)?.label ?? file)")
                            }
                            .buttonStyle(.link)
                        } else {
                            Text(verbatim: book)
                        }
                        Text(verbatim: AppearanceText.detail(linkLines: appearance.linkLines, source: appearance.source))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
    }

    @ViewBuilder private var problemBar: some View {
        if let problem = store.problem {
            VStack(spacing: 0) {
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.yellow)
                    Text(verbatim: problem)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if store.hasUnsavedInput {
                        Button("Erneut sichern", action: save)
                        Button("Eingabe verwerfen") { store.discardInput() }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                Divider()
            }
            .background(.bar)
        }
    }

    private func text(_ slot: EntrySlot) -> Binding<String> {
        Binding(
            get: { store.text(slot) },
            set: { store.setText(slot, $0) })
    }

    private func selection(_ slot: EntrySlot) -> Binding<TextSelection?> {
        Binding(
            get: {
                // Places in the texts of another entry are none in these.
                guard selections.ref == store.selection, let selection = selections.places[slot] else { return nil }
                // A place kept from a text that has since become shorter, e.g.
                // after a proposal was accepted, is no place in it any more.
                if case .selection(let range) = selection.indices, range.upperBound > store.text(slot).endIndex {
                    return nil
                }
                return selection
            },
            set: { new in
                if selections.ref != store.selection { selections = (store.selection, [:]) }
                selections.places[slot] = new
            })
    }

    /// A choice is written at once.
    private func choice(_ slot: EntrySlot) -> Binding<String> {
        Binding(
            get: { store.text(slot) },
            set: {
                store.setText(slot, $0)
                save()
            })
    }

    /// A flag is written at once.
    private func flag(_ slot: EntrySlot) -> Binding<Bool> {
        Binding(
            get: { store.text(slot) == EntryDraft.on },
            set: {
                store.setText(slot, $0 ? EntryDraft.on : "")
                save()
            })
    }
}
