import SwiftUI

/// Left side of the almanac screen: the kind with the count of its entries,
/// "+" for a new entry, search and filter, and the entries that match, each
/// with its stage and a mark for gaps. Below, the messages of the core as
/// of the last load of the almanac.
struct AlmanacSidebar: View {
    let session: SeriesSession
    @Bindable var store: AlmanacStore
    @State private var showsNewEntry = false

    var body: some View {
        let visible = store.visibleItems
        // A refused choice changes nothing else the controls read.
        let _ = store.refusals
        VStack(spacing: 0) {
            header(shown: visible.count)
            Divider()
            list(visible)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            MessageFooter(messages: store.almanac?.messages ?? session.outline?.messages ?? [])
        }
        .sheet(isPresented: $showsNewEntry) {
            NewEntrySheet(store: store)
        }
    }

    private func header(shown: Int) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Picker("Typ", selection: kind) {
                    ForEach(store.forms, id: \.kind) { form in
                        Text(verbatim: "\(form.kind.pluralLabel) (\(store.entries(of: form.kind).count))")
                            .tag(form.kind)
                    }
                }
                .labelsHidden()
                Button {
                    showsNewEntry = true
                } label: {
                    Image(systemName: "plus")
                }
                .help("Neuer Eintrag")
                .accessibilityLabel("Neuer Eintrag")
                .disabled(store.almanac == nil)
            }
            TextField("Suchen", text: $store.query)
                .textFieldStyle(.roundedBorder)
            HStack {
                filterMenu
                Spacer()
                Text("\(shown) von \(store.items.count)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
    }

    @ViewBuilder private func list(_ visible: [AlmanacItem]) -> some View {
        if let loadError = store.loadError {
            VStack(spacing: 12) {
                Text("Almanach nicht geladen")
                    .font(.headline)
                Text(verbatim: loadError)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .textSelection(.enabled)
                Button("Erneut laden") {
                    Task { await store.refresh() }
                }
            }
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if store.almanac == nil {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if visible.isEmpty {
            notice(store.items.isEmpty ? Text("Noch keine Einträge dieses Typs.") : Text("Kein Eintrag passt zu Suche und Filter."))
        } else {
            List(selection: selectedID) {
                ForEach(visible, id: \.id) { item in
                    HStack {
                        Text(verbatim: item.name)
                            .lineLimit(1)
                            .truncationMode(.tail)
                        Spacer(minLength: 8)
                        if item.hasGaps {
                            Image(systemName: "circle.dotted")
                                .foregroundStyle(.secondary)
                                .help("Empfohlene Felder fehlen")
                                .accessibilityLabel("Lücke")
                        }
                        if let stage = item.stage {
                            Text(verbatim: stage)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                    .tag(item.id)
                }
            }
            .listStyle(.sidebar)
        }
    }

    private func notice(_ text: Text) -> some View {
        text
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var filterMenu: some View {
        let items = store.items
        let stages = AlmanacList.values(items, of: \.stage)
        let modules = AlmanacList.values(items, of: \.module)
        let categories = AlmanacList.values(items, of: \.category)
        return Menu {
            Picker("Stand", selection: $store.filter.stage) {
                Text("Jeder Stand").tag(AlmanacFilter.Stage.any)
                ForEach(stages, id: \.self) { Text(verbatim: $0).tag(AlmanacFilter.Stage.named($0)) }
                Text("Ohne Stand").tag(AlmanacFilter.Stage.none)
            }
            if !modules.isEmpty {
                Picker("Modul", selection: $store.filter.module) {
                    Text("Jedes Modul").tag(String?.none)
                    ForEach(modules, id: \.self) { Text(verbatim: $0).tag(String?.some($0)) }
                }
            }
            if !categories.isEmpty {
                Picker("Kategorie", selection: $store.filter.category) {
                    Text("Jede Kategorie").tag(String?.none)
                    ForEach(categories, id: \.self) { Text(verbatim: $0).tag(String?.some($0)) }
                }
            }
            Divider()
            Toggle("Nur mit Lücken", isOn: $store.filter.onlyGaps)
            Toggle("Nur „Typ prüfen“", isOn: $store.filter.onlyCheckKind)
            Divider()
            Button("Filter zurücksetzen") { store.filter = AlmanacFilter() }
                .disabled(!store.filter.isActive)
        } label: {
            Label(
                store.filter.isActive ? "Filter aktiv" : "Filter",
                systemImage: store.filter.isActive
                    ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
    }

    /// The kind shown; another one is taken only once the form is saved.
    private var kind: Binding<EntryType> {
        Binding(
            get: { store.kind },
            set: { new in Task { await store.choose(kind: new) } })
    }

    /// The chosen entry; another one is taken only once the form is saved.
    private var selectedID: Binding<String?> {
        Binding(
            get: { store.selection?.kind == store.kind ? store.selection?.id : nil },
            set: { new in Task { await store.choose(id: new) } })
    }
}

/// Asks for the name of a new entry of the shown kind and creates it as a
/// draft; what the core says against the name stays in the sheet.
private struct NewEntrySheet: View {
    let store: AlmanacStore
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var error: String?
    @State private var isCreating = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Neuer Eintrag: \(store.kind.label)")
                .font(.headline)
            TextField("Name", text: $name)
                .textFieldStyle(.roundedBorder)
                .onSubmit(create)
            Text("Writer legt die Datei im Ordner des Typs an, der Dateiname folgt aus dem Namen.")
                .font(.caption)
                .foregroundStyle(.secondary)
            if let error {
                Text(verbatim: error)
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
            }
            HStack {
                Spacer()
                Button("Abbrechen", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Anlegen", action: create)
                    .keyboardShortcut(.defaultAction)
                    .disabled(isCreating || name.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 380)
    }

    private func create() {
        guard !isCreating, !name.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        isCreating = true
        Task {
            error = await store.create(name: name)
            isCreating = false
            if error == nil { dismiss() }
        }
    }
}
