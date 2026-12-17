import SwiftUI

/// "Fassungen vergleichen": two sides (a snapshot each, or the current
/// state), the files that differ between them and, for the chosen file, its
/// changed lines with what changed within them. A snapshot compared with the
/// current state can be restored from here, one file or all of it, and a
/// snapshot can be deleted; both ask first.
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
    /// What the author is asked to confirm.
    @State private var pendingRestore: RestoreRequest?
    @State private var pendingDelete: SnapshotInfo?
    /// A restore or a deletion runs.
    @State private var isBusy = false
    /// What the last restore or deletion did, or why it did not work.
    @State private var actionNote: String?
    @State private var actionFailed = false

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            Divider()
            if let actionNote {
                Text(actionNote)
                    .font(.callout)
                    .foregroundStyle(actionFailed ? Color.red : Color.secondary)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.top, 8)
            }
            footer
        }
        .frame(minWidth: 820, idealWidth: 960, minHeight: 520, idealHeight: 640)
        .task { await loadList() }
        .task(id: pick) { await compare() }
        .task(id: DiffRequest(pick: pick, file: file)) { await loadDiff() }
        .interactiveDismissDisabled(isBusy)
        .confirmationDialog(
            restoreQuestion,
            isPresented: Binding(get: { pendingRestore != nil }, set: { if !$0 { pendingRestore = nil } }),
            presenting: pendingRestore
        ) { request in
            Button("Wiederherstellen") { restore(request) }
            Button("Abbrechen", role: .cancel) {}
        } message: { _ in
            Text("Der aktuelle Stand wird vorher als Schnappschuss „Vor Wiederherstellung“ festgehalten. Dateien, die es in der Fassung nicht gibt, bleiben, wie sie sind.")
        }
        .confirmationDialog(
            deleteQuestion,
            isPresented: Binding(get: { pendingDelete != nil }, set: { if !$0 { pendingDelete = nil } }),
            presenting: pendingDelete
        ) { snapshot in
            Button("Löschen", role: .destructive) { delete(snapshot) }
            Button("Abbrechen", role: .cancel) {}
        } message: { _ in
            Text("Der Ordner der Fassung wird endgültig entfernt. Die Dateien der Reihe bleiben, wie sie sind.")
        }
    }

    /// The snapshot that can be restored from the comparison shown.
    private var restorable: SnapshotInfo? {
        guard let id = pick?.restorable else { return nil }
        return snapshots?.first { $0.id == id }
    }

    /// The chosen file, if the restorable snapshot holds it.
    private var restorableFile: String? {
        guard let pick, let file, let change = comparison?.changes.first(where: { $0.path == file }),
            pick.holds(change.kind.rule)
        else { return nil }
        return file
    }

    private var deletable: [SnapshotInfo] {
        (pick?.snapshotIDs ?? []).compactMap { id in snapshots?.first { $0.id == id } }
    }

    private var restoreQuestion: String {
        guard let request = pendingRestore else { return "" }
        let title = session.title(of: request.snapshot)
        if let file = request.file {
            return String(localized: "\(VersionText.fileName(ofPath: file)) aus „\(title)“ wiederherstellen?")
        }
        return String(localized: "Alle Dateien aus „\(title)“ wiederherstellen?")
    }

    private var deleteQuestion: String {
        guard let snapshot = pendingDelete else { return "" }
        return String(localized: "Fassung „\(session.title(of: snapshot))“ löschen?")
    }

    @ViewBuilder private var footer: some View {
        HStack {
            Menu("Fassung löschen") {
                ForEach(deletable, id: \.id) { snapshot in
                    Button(String(localized: "\(session.title(of: snapshot)) …")) { pendingDelete = snapshot }
                }
            }
            .fixedSize()
            .disabled(isBusy || deletable.isEmpty)
            Button("Datei wiederherstellen …") {
                if let snapshot = restorable, let file = restorableFile {
                    pendingRestore = RestoreRequest(snapshot: snapshot, file: file)
                }
            }
            .disabled(isBusy || restorable == nil || restorableFile == nil)
            Button("Alles wiederherstellen …") {
                if let snapshot = restorable {
                    pendingRestore = RestoreRequest(snapshot: snapshot, file: nil)
                }
            }
            .disabled(isBusy || restorable == nil || comparison == nil)
            .help("Wiederherstellen geht, wenn eine Fassung mit dem aktuellen Stand verglichen wird.")
            if isBusy { ProgressView().controlSize(.small) }
            Spacer()
            // Not while files are written back: with the sheet gone the
            // author could type into a chapter that is about to be replaced.
            Button("Schließen") { dismiss() }
                .keyboardShortcut(.cancelAction)
                .disabled(isBusy)
        }
        .padding(12)
    }

    private func restore(_ request: RestoreRequest) {
        isBusy = true
        actionNote = nil
        Task {
            let result = await session.restore(snapshot: request.snapshot, file: request.file)
            switch result {
            case .success(let text):
                actionNote = text
                actionFailed = false
            case .failure(let failure):
                actionNote = failure.text
                actionFailed = true
            }
            // Also after a failure: some files may be restored, and the
            // snapshot of the state before is new in the list.
            await loadList()
            await compare()
            await loadDiff()
            isBusy = false
        }
    }

    private func delete(_ snapshot: SnapshotInfo) {
        isBusy = true
        actionNote = nil
        Task {
            if let problem = await session.deleteSnapshot(id: snapshot.id) {
                actionNote = problem.text
                actionFailed = true
            } else {
                actionNote = String(localized: "Die Fassung „\(session.title(of: snapshot))“ ist gelöscht.")
                actionFailed = false
            }
            // A side that showed the snapshot falls back; the comparison follows the pick.
            await loadList()
            isBusy = false
        }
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

/// A restore the author is asked to confirm: one file of the snapshot, or
/// without `file` all of it.
private struct RestoreRequest {
    let snapshot: SnapshotInfo
    let file: String?
}

/// What the diff on the right shows; a new value reads it again.
private struct DiffRequest: Hashable {
    let pick: VersionPick?
    let file: String?
}

private extension VersionChangeKind {
    /// For the rules in `Versions.swift`, which do not know the core.
    var rule: VersionFileKind {
        switch self {
        case .changed: .changed
        case .added: .added
        case .removed: .removed
        }
    }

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
