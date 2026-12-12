import SwiftUI

/// "Fassungen vergleichen": two sides (a snapshot each, or the current
/// state), the files that differ between them and, for the chosen file, its
/// changed lines with what changed within them.
struct CompareSheet: View {
    let session: SeriesSession
    @Environment(\.dismiss) private var dismiss
    /// `nil` until the list was read.
    @State private var snapshots: [SnapshotInfo]?
    @State private var listProblem: String?
    @State private var pick: VersionPick?
    @State private var comparison: VersionComparison?
    @State private var compareProblem: String?
    @State private var file: String?
    @State private var lines: [VersionDiffLine] = []
    @State private var diffProblem: String?

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            Divider()
            HStack {
                Spacer()
                Button("Schließen") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
            .padding(12)
        }
        .frame(minWidth: 820, idealWidth: 960, minHeight: 520, idealHeight: 640)
        .task { await loadList() }
        .task(id: pick) { await compare() }
        .task(id: DiffRequest(pick: pick, file: file)) { await loadDiff() }
    }

    @ViewBuilder private var header: some View {
        HStack(spacing: 16) {
            Text("Fassungen vergleichen")
                .font(.headline)
            Spacer()
            if let snapshots, !snapshots.isEmpty, pick != nil {
                sidePicker("Ältere:", side: \.older, snapshots: snapshots)
                sidePicker("Neuere:", side: \.newer, snapshots: snapshots)
            }
        }
        .padding(12)
    }

    private func sidePicker(
        _ title: LocalizedStringKey, side: WritableKeyPath<VersionPick, VersionChoice>, snapshots: [SnapshotInfo]
    ) -> some View {
        Picker(title, selection: Binding(
            get: { pick?[keyPath: side] ?? .current },
            set: { pick?[keyPath: side] = $0 }
        )) {
            Text("Aktueller Stand").tag(VersionChoice.current)
            Divider()
            ForEach(snapshots, id: \.id) { snapshot in
                Text(session.title(of: snapshot)).tag(VersionChoice.snapshot(snapshot.id))
            }
        }
        .frame(maxWidth: 320)
    }

    @ViewBuilder private var content: some View {
        if let listProblem {
            notice(listProblem, isError: true)
        } else if let snapshots {
            if snapshots.isEmpty {
                notice(String(localized: "Noch keine Fassungen. Lege mit Ablage > Schnappschuss anlegen … eine an."), isError: false)
            } else if pick?.isComparable == false {
                notice(String(localized: "Wähle zwei verschiedene Seiten."), isError: false)
            } else if let compareProblem {
                notice(compareProblem, isError: true)
            } else if let comparison {
                HStack(spacing: 0) {
                    fileList(comparison)
                        .frame(width: 280)
                    Divider()
                    diffPane(comparison)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            } else {
                ProgressView()
            }
        } else {
            ProgressView()
        }
    }

    private func notice(_ text: String, isError: Bool) -> some View {
        Text(text)
            .foregroundStyle(isError ? Color.red : Color.secondary)
            .multilineTextAlignment(.center)
            .textSelection(.enabled)
            .padding(32)
    }

    private func fileList(_ comparison: VersionComparison) -> some View {
        VStack(spacing: 0) {
            List(selection: $file) {
                ForEach(comparison.changes, id: \.path) { change in
                    HStack(alignment: .firstTextBaseline) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(VersionText.fileName(ofPath: change.path))
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Text(VersionText.folder(ofPath: change.path))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.head)
                        }
                        Spacer(minLength: 8)
                        Text(change.kind.label)
                            .font(.caption)
                            .foregroundStyle(change.kind.color)
                    }
                    .tag(change.path)
                }
            }
            Divider()
            Text(unchangedText(comparison.unchanged))
                .font(.callout)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
        }
    }

    private func unchangedText(_ count: UInt64) -> String {
        count == 1
            ? String(localized: "1 Datei unverändert")
            : String(localized: "\(count) Dateien unverändert")
    }

    @ViewBuilder private func diffPane(_ comparison: VersionComparison) -> some View {
        if comparison.changes.isEmpty {
            notice(String(localized: "Die beiden Seiten sind gleich."), isError: false)
        } else if let diffProblem {
            notice(diffProblem, isError: true)
        } else if let file {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    Text(file)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                    ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                        DiffRow(line: line)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .background(.background)
        } else {
            notice(String(localized: "Datei in der Liste wählen."), isError: false)
        }
    }

    private func loadList() async {
        switch await session.snapshots() {
        case .success(let found):
            snapshots = found
            listProblem = nil
            let ids = found.map(\.id)
            pick = pick?.kept(snapshotIDs: ids) ?? VersionPick.initial(snapshotIDs: ids)
        case .failure(let failure):
            listProblem = failure.text
        }
    }

    private func compare() async {
        comparison = nil
        compareProblem = nil
        guard let pick, pick.isComparable else { return }
        let result = await session.compare(pick)
        guard !Task.isCancelled, pick == self.pick else { return }
        switch result {
        case .success(let found):
            comparison = found
            if file == nil || !found.changes.contains(where: { $0.path == file }) {
                file = found.changes.first?.path
            }
        case .failure(let failure):
            compareProblem = failure.text
        }
    }

    private func loadDiff() async {
        lines = []
        diffProblem = nil
        guard let pick, pick.isComparable, let file else { return }
        let result = await session.diff(pick, file: file)
        guard !Task.isCancelled, pick == self.pick, file == self.file else { return }
        switch result {
        case .success(let found): lines = found
        case .failure(let failure): diffProblem = failure.text
        }
    }
}

/// What the diff on the right shows; a new value reads it again.
private struct DiffRequest: Hashable {
    let pick: VersionPick?
    let file: String?
}

private extension VersionChangeKind {
    var label: String {
        switch self {
        case .changed: String(localized: "Geändert")
        case .added: String(localized: "Neu")
        case .removed: String(localized: "Entfernt")
        }
    }

    var color: Color {
        switch self {
        case .changed: .orange
        case .added: .green
        case .removed: .red
        }
    }
}

/// One line of the diff: unchanged lines plain, removed ones red with "−",
/// added ones green with "+", what changed within a line stronger; lines
/// left out as a note.
private struct DiffRow: View {
    let line: VersionDiffLine

    var body: some View {
        switch line {
        case .gap(let lines):
            Text(lines == 1
                ? String(localized: "… 1 Zeile unverändert …")
                : String(localized: "… \(lines) Zeilen unverändert …"))
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
        case .truncated:
            Text("Die Datei hat mehr Änderungen, als hier Platz haben. Der Vergleich endet an dieser Stelle.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
        case .lineEndingsOnly:
            Text("Die beiden Seiten unterscheiden sich nur in den Zeilenenden, der Text ist gleich.")
                .foregroundStyle(.secondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
        case .line(let kind, let parts):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: kind.sign)
                    .foregroundStyle(.secondary)
                    .frame(width: 12)
                    .accessibilityLabel(kind.spoken)
                Text(Self.text(parts, kind: kind))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 3)
            .background(kind.tint.opacity(0.12))
        }
    }

    private static func text(_ parts: [VersionLinePart], kind: VersionLineKind) -> AttributedString {
        var text = AttributedString()
        for part in parts {
            var piece = AttributedString(part.text)
            if part.emphasized {
                piece.backgroundColor = kind.tint.opacity(0.35)
            }
            text.append(piece)
        }
        return text
    }
}

private extension VersionLineKind {
    var sign: String {
        switch self {
        case .same: " "
        case .removed: "−"
        case .added: "+"
        }
    }

    var spoken: String {
        switch self {
        case .same: String(localized: "Unverändert")
        case .removed: String(localized: "Entfernt")
        case .added: String(localized: "Neu")
        }
    }

    var tint: Color {
        switch self {
        case .same: .clear
        case .removed: .red
        case .added: .green
        }
    }
}
