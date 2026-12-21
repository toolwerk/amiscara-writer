import Foundation

/// A queue that runs one piece of work at a time, in the order the work
/// arrives. The almanac puts saving the form and loading the folder in it,
/// so the file of an entry is never written and read at the same time, also
/// when several loads wait for each other.
///
/// Work in the queue must never call `run` itself: it would wait for its own end.
@MainActor
final class SerialWork {
    /// The end of the last work put in the queue.
    private var tail: Task<Void, Never>?

    /// Runs `work` once everything put in the queue before has ended and
    /// returns its result.
    func run<T: Sendable>(_ work: @escaping @MainActor () async -> T) async -> T {
        let previous = tail
        let task = Task { @MainActor () -> T in
            await previous?.value
            return await work()
        }
        tail = Task { @MainActor in _ = await task.value }
        return await task.value
    }
}
