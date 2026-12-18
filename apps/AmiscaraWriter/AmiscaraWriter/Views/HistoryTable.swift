import SwiftUI

extension EntryHistoryRow: Identifiable {
    public var id: UInt64 { index }
}

/// The section `Verlauf` of the form as a table: one row per list line with
/// date, statement, value and source, below it the fields of the chosen or
/// a new line. A change writes only that one line of the section text;
/// free text and lines the table cannot split stay as they are.
struct HistoryTable: View {
    let store: AlmanacStore
    /// The 0-based line in the section text of the chosen row.
    @Binding var selection: UInt64?

    /// What the fields below the table edit.
    private enum Target: Equatable {
        /// A row by its line and its text when it was chosen, so that a
        /// line that has moved or changed since is not written over.
        case row(UInt64, text: String)
        case new
    }

    @State private var target: Target?
    @State private var kind: EntryHistoryKind = .from
    @State private var start = ""
    @State private var end = ""
    @State private var statement = ""
    @State private var value = ""
    @State private var source = ""
    /// The whole line of a row the table cannot split.
    @State private var raw = ""
    @State private var problem: String?
    /// The rows of the last text read, so that the core reads the text once
    /// per change and not on every redraw.
    @State private var cache: (text: String, rows: [EntryHistoryRow]) = ("", [])

    private var slot: EntrySlot { .section(HistoryText.section) }
    private var text: String { store.text(slot) }
    /// Read once per text in `onChange(of: text)`, never while drawing.
    private var rows: [EntryHistoryRow] { cache.rows }

    var body: some View {
        let current = rows
        VStack(alignment: .leading, spacing: 8) {
            if current.isEmpty {
                Text("Noch keine Zeile im Verlauf.")
                    .foregroundStyle(.secondary)
            } else {
                table(current)
            }
            editor(current)
            if target != .new {
                Button("+ Zeile") { startNew() }
            }
        }
        .onChange(of: text, initial: true) { _, new in
            cache = (new, historyRows(text: new))
            // A chosen line that moved or changed is chosen no more, so it
            // can be chosen again and is not written over.
            if case .row(let index, let line) = target,
               !cache.rows.contains(where: { $0.index == index && $0.text == line }) {
                target = nil
                selection = nil
            }
        }
        .onChange(of: selection, initial: true) { _, new in
            let text = text
            take(new, from: cache.text == text ? cache.rows : historyRows(text: text))
        }
    }

    private func table(_ rows: [EntryHistoryRow]) -> some View {
        Table(rows, selection: $selection) {
            TableColumn("Datum") { row in
                if let parts = row.parts {
                    Text(verbatim: Self.date(of: parts))
                } else {
                    Label("nicht lesbar", systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                        .help(row.reason ?? "")
                }
            }
            TableColumn("Aussage") { row in
                Text(verbatim: row.parts?.statement ?? row.text)
                    .help(row.parts == nil ? (row.reason ?? "") : "")
            }
            TableColumn("Wert") { row in
                Text(verbatim: row.parts?.value ?? "")
            }
            TableColumn("Quelle") { row in
                Text(verbatim: row.parts?.source ?? "")
            }
        }
        .frame(height: min(CGFloat(rows.count) * 24 + 32, 280))
        .accessibilityLabel(Text("Verlauf"))
    }

    /// The date column, e.g. "ab um März 1488 bis 1490".
    static func date(of parts: EntryHistoryParts) -> String {
        let word = parts.kind == .from ? "ab" : "am"
        if let end = parts.end { return "\(word) \(parts.start) bis \(end)" }
        return "\(word) \(parts.start)"
    }

    @ViewBuilder private func editor(_ rows: [EntryHistoryRow]) -> some View {
        if let target {
            let row: EntryHistoryRow? = if case .row(let index, let text) = target {
                rows.first { $0.index == index && $0.text == text }
            } else { nil }
            VStack(alignment: .leading, spacing: 6) {
                Text(target == .new ? "Neue Zeile" : "Gewählte Zeile")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                if target != .new, row == nil {
                    Text("Die Zeile hat sich inzwischen geändert. Wähle sie in der Tabelle neu.")
                        .font(.caption)
                        .foregroundStyle(.orange)
                } else if let row, row.parts == nil {
                    TextField("Zeile", text: $raw)
                        .textFieldStyle(.roundedBorder)
                    if let reason = row.reason {
                        Text(verbatim: reason)
                            .font(.caption)
                            .foregroundStyle(.orange)
                    }
                } else {
                    partFields
                }
                if let problem {
                    Text(verbatim: problem)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
                HStack {
                    if target == .new {
                        Button("Hinzufügen") { add(after: rows.last?.index) }
                        Button("Abbrechen") { self.target = nil; problem = nil }
                    } else if let row {
                        Button("Übernehmen") { apply(row) }
                        Button("Entfernen") { remove(row) }
                    }
                }
            }
            .padding(10)
            .background(.quaternary.opacity(0.4), in: RoundedRectangle(cornerRadius: 6))
        }
    }

    private var partFields: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 8, verticalSpacing: 6) {
            GridRow {
                Picker("Art", selection: $kind) {
                    Text(verbatim: "ab").tag(EntryHistoryKind.from)
                    Text(verbatim: "am").tag(EntryHistoryKind.at)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                .help("ab: gilt von diesem Datum an; am: Angabe zu einem Zeitpunkt")
                TextField("Datum", text: $start)
                    .textFieldStyle(.roundedBorder)
                TextField("bis", text: $end)
                    .textFieldStyle(.roundedBorder)
                    .disabled(kind == .at)
            }
            GridRow {
                TextField("Aussage", text: $statement)
                    .textFieldStyle(.roundedBorder)
                TextField("Wert", text: $value)
                    .textFieldStyle(.roundedBorder)
                TextField("Quelle", text: $source)
                    .textFieldStyle(.roundedBorder)
            }
        }
    }

    /// Fills the fields with the row at line `index`, or closes them.
    private func take(_ index: UInt64?, from rows: [EntryHistoryRow]) {
        problem = nil
        guard let index, let row = rows.first(where: { $0.index == index }) else {
            if case .row = target { target = nil }
            return
        }
        target = .row(index, text: row.text)
        raw = row.text
        let parts = row.parts
        kind = parts?.kind ?? .from
        start = parts?.start ?? ""
        end = parts?.end ?? ""
        statement = parts?.statement ?? ""
        value = parts?.value ?? ""
        source = parts?.source ?? ""
    }

    private func startNew() {
        selection = nil
        problem = nil
        target = .new
        kind = .from
        (start, end, statement, value, source, raw) = ("", "", "", "", "", "")
    }

    /// The line of the fields, or `nil` with the reason in `problem`.
    private func line() -> String? {
        do {
            let line = try historyLine(parts: EntryHistoryParts(
                kind: kind, start: start, end: kind == .at ? nil : end,
                statement: statement, value: value, source: source))
            problem = nil
            return line
        } catch HistoryLineFailure.Refused(let message) {
            problem = message
        } catch {
            problem = error.localizedDescription
        }
        return nil
    }

    private func apply(_ row: EntryHistoryRow) {
        let new: String
        if row.parts == nil {
            switch HistoryText.freeLine(raw) {
            case .line(let line): new = line
            case .refused(let reason):
                problem = reason
                return
            }
        } else {
            guard let line = line() else { return }
            new = line
        }
        write(HistoryText.replacing(line: Int(row.index), with: new, in: text))
        take(row.index, from: historyRows(text: text))
    }

    private func remove(_ row: EntryHistoryRow) {
        write(HistoryText.removing(line: Int(row.index), in: text))
        selection = nil
        target = nil
    }

    private func add(after: UInt64?) {
        guard let line = line() else { return }
        let base = text
        let index = HistoryText.appendedIndex(after: after.map { Int($0) }, in: base)
        let new = HistoryText.appending(line, after: after.map { Int($0) }, in: base)
        // At the end of a section that ends in an open comment or code block,
        // or behind the last line the table reads, the line would be hidden.
        guard historyRows(text: new).contains(where: { $0.index == UInt64(index) }) else {
            problem = String(localized:
                "Die Zeile käme in einen Kommentar oder Codeblock am Ende des Abschnitts oder hinter die letzte Zeile, die Writer liest. Ergänze sie im Text des Abschnitts.")
            return
        }
        write(new)
        target = nil
        selection = UInt64(index)
    }

    private func write(_ new: String) {
        store.setText(slot, new)
        Task { await store.flush() }
    }
}
