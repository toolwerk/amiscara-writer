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
