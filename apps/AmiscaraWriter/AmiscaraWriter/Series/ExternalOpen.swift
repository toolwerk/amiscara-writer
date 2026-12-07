import Foundation

/// Rules for series folders that come from outside the app as an
/// `amiscara-writer://open?path=<folder>` address (another app, a link, the
/// `open` command). Foundation only, so `scripts/app-logic-test.sh` tests
/// them without the app.
///
/// - A known folder (in "Zuletzt geöffnet", open in this run or open at the
///   last quit) opens without asking, the author opened it before.
/// - Any other folder opens only after the author confirms it, and it is not
///   remembered: neither in "Zuletzt geöffnet" nor for the next start, until
///   the author opens it themselves (panel, list, Finder).
enum ExternalOpen {
    enum Decision: Equatable {
        /// Open without asking.
        case open
        /// Ask the author first; open only if they confirm.
        case confirm
    }

    /// The series folder of `amiscara-writer://open?path=<folder>`; `nil`
    /// for any other address. Further values are passed over: jumps to a
    /// place follow with #59.
    static func seriesPath(fromOpenURL url: URL) -> String? {
        guard let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              components.scheme?.lowercased() == "amiscara-writer",
              components.host?.lowercased() == "open",
              let path = components.queryItems?.first(where: { $0.name == "path" })?.value,
              !path.isEmpty
        else { return nil }
        return path
    }

    /// Tilde expanded, `.`, `..` and symbolic links resolved, no slash at the
    /// end, so `/tmp/x` and `/private/tmp/x` count as one folder.
    static func normalized(_ path: String) -> String {
        URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
            .standardizedFileURL.resolvingSymlinksInPath().path
    }

    /// The normalized `path` from an address and what to do with it, given
    /// the normalized folders the author opened before. A link or a detour
    /// to a known folder counts as that folder.
    static func decision(for path: String, known: [String]) -> (path: String, decision: Decision) {
        let path = normalized(path)
        return (path, known.contains(path) ? .open : .confirm)
    }

    /// Folders opened from an address that the author has not opened
    /// themselves; they stay out of the list for the next start.
    struct Unconfirmed: Equatable {
        private(set) var paths: Set<String> = []

        /// A folder opened from an address after the author confirmed it.
        mutating func openedFromAddress(_ path: String) {
            paths.insert(path)
        }

        /// The author opened the folder themselves; from now on it counts
        /// like any other.
        mutating func openedByAuthor(_ path: String) {
            paths.remove(path)
        }

        /// The open folders to keep for the next start, in their order.
        func toKeep(_ open: [String]) -> [String] {
            open.filter { !paths.contains($0) }
        }
    }
}
