import SwiftUI

/// Right side of the almanac screen: the form of the chosen entry with the
/// fields and sections of its kind, its relations and its appearances.
///
/// The form saves itself when a field is left or Return is pressed; a bar
/// above it says why a save did not work, with the input kept in the form.
struct EntryFormPane: View {
    let session: SeriesSession
    let store: AlmanacStore
    @FocusState private var focus: EntrySlot?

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
        ScrollView {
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
                fieldGrid(form)
                texts(form)
                relations(entry)
                appearances(entry)
            }
            .padding(20)
            .frame(maxWidth: 720, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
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
                    editor(.section(title), label: title, height: 110)
                }
            }
        }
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
        TextEditor(text: text(slot))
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
