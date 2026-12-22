import Foundation

/// Loading a sheet with the mentions of the index (timeline, course,
/// register) while they are pending: the index is not current, as on the
/// first opening or after a change of the almanac or of a decision, or
/// another program builds it. The sheet comes at once with what the index
/// holds and loads again, waiting for the index, until the mentions are
/// complete or the sheet goes away.
@MainActor
enum PendingMentions {
    /// Calls `first`, which does not wait for the index; while a load says
    /// its mentions are still pending, calls `waiting`, with a pause of a
    /// second between two waiting loads. Stops when the task is cancelled.
    static func reload(first: () async -> Bool, waiting: () async -> Bool) async {
        guard await first(), !Task.isCancelled else { return }
        while await waiting() {
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled else { return }
        }
    }
}
