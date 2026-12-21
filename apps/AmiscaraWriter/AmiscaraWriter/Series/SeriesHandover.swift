import Foundation

/// Hands a series loaded to check its folder on to the window that opens for
/// it, so opening loads it only once. Foundation only, so
/// `scripts/app-logic-test.sh` tests it without the app.
///
/// - Each load is handed out once; later the window loads the folder itself.
/// - A load older than `maxAge` is not handed out: the window took long to
///   appear (e.g. behind an alert about another series), and the files may
///   have changed since.
struct SeriesHandover<Series> {
    struct Loaded {
        let series: Series
        /// When the load began; files saved after that may be newer.
        let started: Date
        let finished: Date
    }

    /// The oldest load handed out, in seconds since it finished.
    static var maxAge: TimeInterval { 5 }

    private var loads: [String: Loaded] = [:]

    /// Keeps `loaded` for the window of the folder `path`, in place of an earlier one.
    mutating func keep(_ loaded: Loaded, for path: String) {
        loads[path] = loaded
    }

    /// The load kept for `path`, if it is still fresh; gone afterwards either way.
    mutating func take(_ path: String, now: Date = Date()) -> Loaded? {
        guard let loaded = loads.removeValue(forKey: path) else { return nil }
        let age = now.timeIntervalSince(loaded.finished)
        // Negative after the clock was set back: the age is unknown.
        return (0...Self.maxAge).contains(age) ? loaded : nil
    }
}
