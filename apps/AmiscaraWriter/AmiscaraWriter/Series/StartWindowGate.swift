/// When the app opens the start window itself: a start by an
/// `amiscara-writer://` address or a folder (Finder, Dock) shows no window
/// of its own. No Foundation or AppKit, so `scripts/app-logic-test.sh` tests
/// it without the app.
///
/// - Only while no window has appeared in this run.
/// - At most once per run, even if the system hands over the paths of one
///   launch in more than one call, or the menu that can open it is
///   evaluated again and again.
/// - If the menu that opens it is not there yet, the wish waits for it.
struct StartWindowGate: Equatable {
    private(set) var wanted = false
    private(set) var requested = false

    /// Paths arrived from outside; `hasWindow` is true once a window has
    /// appeared in this run.
    mutating func want(hasWindow: Bool) {
        guard !hasWindow, !requested else { return }
        wanted = true
    }

    /// Whether to open the start window now; true at most once per run.
    /// `canOpen` is false while the menu that opens it is not there yet.
    mutating func take(hasWindow: Bool, canOpen: Bool) -> Bool {
        guard wanted, !hasWindow, canOpen else { return false }
        wanted = false
        requested = true
        return true
    }
}
