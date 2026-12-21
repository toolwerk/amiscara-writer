import Foundation
import Observation

/// Unsaved text kept on this Mac (`Recovery.swift`) whose series folder is
/// gone: no window of the series can offer it, so the start window does,
/// until the author saves it somewhere or discards it. Nothing goes without
/// one of the two. No AppKit, so `scripts/app-logic-test.sh` tests it
/// without the app.
@MainActor
@Observable
final class OrphanedTexts {
    /// The finds to show, oldest first.
    private(set) var finds: [RecoveryFind] = []
    /// Whether the store was read once; until then the start window waits.
    private(set) var isLoaded = false
    /// Why the last step with a find failed, by the id of the find.
    private(set) var problems: [String: String] = [:]
    /// The finds a step runs for.
    private(set) var busy: Set<String> = []

    @ObservationIgnored private let store: RecoveryStore
    /// Finds the author put off in this run.
    @ObservationIgnored private var postponed: Set<String> = []
    @ObservationIgnored private var loads = 0
    /// The last step on the store; each waits for the one before, quitting for the last.
    @ObservationIgnored private var work: Task<Void, Never>?

    init(store: RecoveryStore = .shared) {
        self.store = store
    }

    /// Reads the store in the background. The windows of `openSeries` keep
    /// their own copies there, those are not shown.
    func load(openSeries: [String]) async {
        loads += 1
        let request = loads
        let store = store
        let found = await Task.detached { store.orphans(openSeries: openSeries) }.value
        // Only the newest load counts.
        guard request == loads else { return }
        finds = found.filter { !postponed.contains($0.id) }
        isLoaded = true
    }

    /// Writes the text of `find` to `url`, in place of a file there (the
    /// panel asked before), and only then removes the copy on this Mac.
    func save(_ find: RecoveryFind, to url: URL) async {
        await step(find) { store in
            do {
                try Data(find.entry.text.utf8).write(to: url, options: .atomic)
            } catch {
                return String(localized: "Der Text wurde nicht gesichert: \(error.localizedDescription)")
            }
            do {
                try store.remove(find)
            } catch {
                return String(localized: "Der Text ist gesichert, die Notkopie auf diesem Mac ließ sich aber nicht löschen: \(error.localizedDescription)")
            }
            return nil
        }
    }

    /// Removes `find` for good.
    func discard(_ find: RecoveryFind) async {
        await step(find) { store in
            do {
                try store.remove(find)
                return nil
            } catch {
                return String(localized: "Der Text wurde nicht verworfen: \(error.localizedDescription)")
            }
        }
    }

    /// Hides the finds shown until the next start; they stay on this Mac.
    func postpone() {
        // Not one a step runs for: if it fails, the author has to see it.
        let hidden = finds.filter { !busy.contains($0.id) }.map(\.id)
        postponed.formUnion(hidden)
        finds.removeAll { hidden.contains($0.id) }
    }

    /// Waits until the steps asked for are done, before the app quits.
    func finish() async {
        await work?.value
    }

    /// Runs `change`, which returns why it failed; the find goes only without a reason.
    private func step(
        _ find: RecoveryFind, _ change: @escaping @Sendable (RecoveryStore) -> String?
    ) async {
        guard busy.insert(find.id).inserted else { return }
        problems[find.id] = nil
        let store = store
        let task = Task.detached { [previous = work] in
            await previous?.value
            return change(store)
        }
        work = Task { _ = await task.value }
        let problem = await task.value
        busy.remove(find.id)
        if let problem {
            problems[find.id] = problem
            return
        }
        finds.removeAll { $0.id == find.id }
        // A load that read the store before the copy went must not bring it back.
        postponed.insert(find.id)
    }
}
