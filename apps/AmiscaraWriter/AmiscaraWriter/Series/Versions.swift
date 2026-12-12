import Foundation

/// Rules of snapshots and of comparing versions: what a snapshot can hold
/// for the choice in the outline, how a name is taken, which two sides the
/// comparison starts with. Foundation only, so `scripts/app-logic-test.sh`
/// tests them without the app; `SeriesSession+Versions.swift` carries them out.

/// What a snapshot holds.
enum VersionScope: Hashable, Sendable {
    /// The whole series.
    case series
    /// The book with this folder under `baende/`.
    case book(String)
    case chapter(ChapterRef)
}

/// A snapshot the author is about to make.
enum SnapshotDraft {
    /// Names the sheet offers; any other name is fine too.
    static let suggestedNames = ["Rohfassung", "Probelese", "Lektorat"]
    /// A longer name is refused by the core.
    static let maxNameLength = 80

    /// What a snapshot can hold for the choice in the outline, the
    /// narrowest first: the chosen chapter, its book, the series. Without a
    /// chosen chapter only the series.
    static func scopes(for selection: OutlineSelection?) -> [VersionScope] {
        guard let chapter = selection?.chapter else { return [.series] }
        return [.chapter(chapter), .book(chapter.bookFolder), .series]
    }

    /// The name as typed, ready for the core: without blanks around it,
    /// `nil` if nothing is left (a plain snapshot).
    static func name(_ typed: String) -> String? {
        let name = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        return name.isEmpty ? nil : name
    }

    /// Whether the core takes the name as typed.
    static func isValid(name typed: String) -> Bool {
        guard let name = name(typed) else { return true }
        // As the core counts and checks: Unicode scalars, control characters (Cc) only.
        return name.unicodeScalars.count <= maxNameLength
            && !name.unicodeScalars.contains { $0.properties.generalCategory == .control }
    }
}

/// One side of a comparison.
enum VersionChoice: Hashable, Sendable {
    /// The files of the series as they are now.
    case current
    /// The snapshot with this id.
    case snapshot(String)
}

/// The two sides chosen in the comparison.
struct VersionPick: Hashable, Sendable {
    var older: VersionChoice
    var newer: VersionChoice

    /// The sides the comparison starts with: the newest snapshot against
    /// the current state. `ids` are the snapshots, the newest first; `nil`
    /// without any.
    static func initial(snapshotIDs ids: [String]) -> VersionPick? {
        guard let newest = ids.first else { return nil }
        return VersionPick(older: .snapshot(newest), newer: .current)
    }

    /// Whether the two sides can be compared: not the same one twice.
    var isComparable: Bool {
        older != newer
    }

    /// The pick after the list of snapshots was read again: a side whose
    /// snapshot is gone falls back to the start, `nil` without snapshots.
    func kept(snapshotIDs ids: [String]) -> VersionPick? {
        guard let start = VersionPick.initial(snapshotIDs: ids) else { return nil }
        func there(_ choice: VersionChoice) -> Bool {
            if case .snapshot(let id) = choice { return ids.contains(id) }
            return true
        }
        return VersionPick(
            older: there(older) ? older : start.older,
            newer: there(newer) ? newer : start.newer)
    }
}

/// How a file of a comparison differs, as the core says it.
enum VersionFileKind: Hashable, Sendable {
    /// On both sides, with different content.
    case changed
    /// Only on the newer side.
    case added
    /// Only on the older side.
    case removed
}

extension VersionPick {
    /// The sides that are snapshots, the older first, each once: what
    /// "Fassung löschen" offers.
    var snapshotIDs: [String] {
        var ids: [String] = []
        for case .snapshot(let id) in [older, newer] where !ids.contains(id) {
            ids.append(id)
        }
        return ids
    }

    /// The snapshot that can be restored from this comparison: only when it
    /// is compared with the current state, so the author sees exactly what
    /// restoring changes.
    var restorable: String? {
        switch (older, newer) {
        case (.snapshot(let id), .current), (.current, .snapshot(let id)): id
        default: nil
        }
    }

    /// Whether the restorable snapshot holds a file that differs as `kind`
    /// says, so the file alone can be restored. A file only on the side of
    /// the current state is not in the snapshot.
    func holds(_ kind: VersionFileKind) -> Bool {
        guard restorable != nil else { return false }
        switch kind {
        case .changed: return true
        case .removed: return older != .current
        case .added: return newer != .current
        }
    }
}

/// What restoring writes: one file, or every file of a snapshot.
enum RestoreTarget: Hashable, Sendable {
    /// The file with this path in the series folder, parts joined with `/`.
    case file(String)
    /// Every file of a snapshot with this scope.
    case scope(VersionScope)

    /// The path of a chapter file in the series folder, as the core names it.
    static func path(of chapter: ChapterRef) -> String {
        "baende/\(chapter.bookFolder)/manuskript/\(chapter.file)"
    }

    /// Whether restoring may write the file of `chapter`.
    func touches(_ chapter: ChapterRef) -> Bool {
        switch self {
        case .file(let path): path == RestoreTarget.path(of: chapter)
        case .scope(.series): true
        case .scope(.book(let folder)): folder == chapter.bookFolder
        case .scope(.chapter(let ref)): ref == chapter
        }
    }
}

/// Whether restoring has to wait for the open chapter.
enum RestoreGate {
    /// `true` if restoring `target` would write over the open chapter while
    /// it has unsaved text or an open decision (`needsAttention`). Without a
    /// known open chapter nobody can tell, so it is refused then too.
    static func refuses(open: ChapterRef?, needsAttention: Bool, target: RestoreTarget) -> Bool {
        guard needsAttention else { return false }
        guard let open else { return true }
        return target.touches(open)
    }
}

/// Texts of the comparison that need no outline.
enum VersionText {
    /// "<Name> · <Datum> · <Umfang>"; without a name `plain` stands for it.
    static func title(name: String?, plain: String, created: String, scope: String) -> String {
        "\(name ?? plain) · \(created) · \(scope)"
    }

    /// The file name of a path with `/`, for the list of files.
    static func fileName(ofPath path: String) -> String {
        path.split(separator: "/").last.map(String.init) ?? path
    }

    /// The folders of a path with `/`, for the second line in the list;
    /// empty for a file directly in the series folder.
    static func folder(ofPath path: String) -> String {
        path.split(separator: "/").dropLast().joined(separator: "/")
    }
}
