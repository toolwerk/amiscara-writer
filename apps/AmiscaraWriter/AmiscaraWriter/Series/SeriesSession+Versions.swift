import Foundation

/// The sheets of a series window for versions.
enum VersionsSheet: String, Identifiable {
    /// "Schnappschuss anlegen".
    case snapshot
    /// "Fassungen vergleichen".
    case compare

    var id: String { rawValue }
}

/// Why a step with versions did not work; the text for the author.
struct VersionProblem: Error, Equatable {
    let text: String
}

/// Snapshots, named versions and their comparison for the series of the
/// window. The rules are in `Versions.swift` and in the core; the work on
/// disk runs in the background.
extension SeriesSession {
    /// What a snapshot can hold now, for the choice in the outline.
    var snapshotScopes: [VersionScope] {
        SnapshotDraft.scopes(for: selection)
    }

    /// "Kapitel „…“", "Band „…“" or "Ganze Reihe".
    func label(of scope: VersionScope) -> String {
        switch scope {
        case .series:
            String(localized: "Ganze Reihe")
        case .book(let folder):
            String(localized: "Band „\(book(folder: folder)?.label ?? folder)“")
        case .chapter(let ref):
            String(localized: "Kapitel „\(chapter(ref)?.label ?? ref.file)“")
        }
    }

    /// The title of a snapshot in the comparison: name, date and scope.
    func title(of snapshot: SnapshotInfo) -> String {
        VersionText.title(
            name: snapshot.name, plain: String(localized: "Schnappschuss"),
            created: snapshot.created, scope: label(of: VersionScope(snapshot.scope)))
    }

    /// Saves the form of the almanac and the open chapter, so that the files
    /// hold what the window shows.
    private func saveFirst() async -> VersionProblem? {
        guard await almanac.flush() else {
            return VersionProblem(text: almanac.problem ?? String(localized: "Das Formular ließ sich nicht sichern."))
        }
        if await flush() { return nil }
        return VersionProblem(text: String(localized: "Das offene Kapitel ist nicht gesichert. Sichere es oder wähle in der Leiste über dem Editor, dann geht es weiter."))
    }

    /// Makes a snapshot of `scope` with the name as typed, after saving the
    /// open chapter. Says in the bar above the editor where it lies.
    func createSnapshot(scope: VersionScope, name typed: String) async -> Result<SnapshotInfo, VersionProblem> {
        if let problem = await saveFirst() { return .failure(problem) }
        let path = path
        let name = SnapshotDraft.name(typed)
        let result = await Task.detached {
            Result { try AmiscaraWriter.createSnapshot(seriesPath: path, scope: scope.core, name: name) }
        }.value
        switch result {
        case .success(let snapshot):
            info = String(localized: "Die Fassung liegt jetzt unter fassungen/\(snapshot.id).")
            return .success(snapshot)
        case .failure(let error):
            return .failure(VersionProblem(text: versionFailureText(error)))
        }
    }

    /// The snapshots of the series, the newest first.
    func snapshots() async -> Result<[SnapshotInfo], VersionProblem> {
        let path = path
        let result = await Task.detached { Result { try listSnapshots(seriesPath: path) } }.value
        return result.mapError { VersionProblem(text: versionFailureText($0)) }
    }

    /// Which files differ between the two sides, after saving the open chapter.
    func compare(_ pick: VersionPick) async -> Result<VersionComparison, VersionProblem> {
        if let problem = await saveFirst() { return .failure(problem) }
        let path = path
        let result = await Task.detached {
            Result { try compareVersions(seriesPath: path, older: pick.older.core, newer: pick.newer.core) }
        }.value
        return result.mapError { VersionProblem(text: versionFailureText($0)) }
    }

    /// How one file differs between the two sides.
    func diff(_ pick: VersionPick, file: String) async -> Result<[VersionDiffLine], VersionProblem> {
        let path = path
        let result = await Task.detached {
            Result { try diffVersionFile(seriesPath: path, older: pick.older.core, newer: pick.newer.core, path: file) }
        }.value
        return result.mapError { VersionProblem(text: versionFailureText($0)) }
    }
}

extension VersionScope {
    init(_ scope: SnapshotScope) {
        switch scope {
        case .series: self = .series
        case .book(let book): self = .book(book)
        case .chapter(let book, let file): self = .chapter(ChapterRef(bookFolder: book, file: file))
        }
    }

    var core: SnapshotScope {
        switch self {
        case .series: .series
        case .book(let book): .book(book: book)
        case .chapter(let ref): .chapter(book: ref.bookFolder, file: ref.file)
        }
    }
}

extension VersionChoice {
    var core: VersionSide {
        switch self {
        case .current: .current
        case .snapshot(let id): .snapshot(id: id)
        }
    }
}

/// The German text of the core for a `VersionFailure`; never the
/// `localizedDescription`, which shows the Swift case.
func versionFailureText(_ error: Error) -> String {
    switch error {
    case VersionFailure.Invalid(let message),
         VersionFailure.Missing(let message),
         VersionFailure.Read(let message),
         VersionFailure.Write(let message):
        return message
    default:
        return String(localized: "Unerwarteter Fehler im Kern.")
    }
}
