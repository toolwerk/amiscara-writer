import AppKit
import Observation

/// The series of the app: opens series folders, one window each, and keeps
/// "Zuletzt geöffnet" (`recentSeries`, newest first, at most 10) and the
/// series open at the last quit (`openSeries`) in the user defaults, so the
/// next start opens them again (`restore`).
///
/// A folder opens only if the core loads it; otherwise an alert shows the
/// text of the core and nothing is remembered. The new window gets the
/// series loaded for that check (`SeriesHandover`).
@MainActor
@Observable
final class SeriesLibrary {
    static let maxRecent = 10
    private static let recentKey = "recentSeries"
    private static let openKey = "openSeries"

    /// Paths of series folders, newest first.
    private(set) var recentSeries: [String]
    /// Paths with an open window in this run, in the order they opened.
    private(set) var openSeries: [String] = []
    /// Series open at the last quit whose folder is gone, for the start
    /// window, until the author has seen them.
    private(set) var missingAtRestore: [String] = []

    /// Unsaved text of series whose folder is gone, for the start window.
    let orphaned: OrphanedTexts

    /// Opens the window of a series; set by the first window that appears.
    /// Paths that arrive before (an `amiscara-writer://` URL or a folder at
    /// launch) wait, see `showStartWindowIfNoWindow`.
    var openWindowAction: ((String) -> Void)? {
        didSet { flushPending() }
    }

    /// Opens the start window; set by the menu (`SeriesCommands`), which
    /// exists from launch on, also when no window does. Set again at every
    /// evaluation of the menu; `StartWindowGate` keeps that from opening
    /// more than one start window.
    @ObservationIgnored var openStartWindowAction: (() -> Void)? {
        didSet { showWantedStartWindow() }
    }

    /// Set by `AppDelegate.applicationShouldTerminate`: windows closing
    /// while the app quits stay in `openSeries` for the next start.
    var isTerminating = false

    @ObservationIgnored private let defaults: UserDefaults
    /// The series open at the last quit, until `restore` opens them.
    @ObservationIgnored private var toRestore: [String]
    @ObservationIgnored private var restored = false
    @ObservationIgnored private var pending: [String] = []
    @ObservationIgnored private var startWindowGate = StartWindowGate()
    /// Folders opened from an address without the author opening them.
    @ObservationIgnored private var unconfirmed = ExternalOpen.Unconfirmed()
    /// Series loaded to check their folder, until their new window takes them.
    @ObservationIgnored private var handover = SeriesHandover<SeriesOutline>()
    /// The sessions of the open windows, held weakly.
    @ObservationIgnored private var sessions: [WeakSession] = []

    init(defaults: UserDefaults = .standard, recoveryStore: RecoveryStore = .shared) {
        self.defaults = defaults
        orphaned = OrphanedTexts(store: recoveryStore)
        recentSeries = defaults.stringArray(forKey: Self.recentKey) ?? []
        toRestore = defaults.stringArray(forKey: Self.openKey) ?? []
    }

    /// Loads the series folder at `path` in the background and opens its
    /// window, or brings an open one to the front.
    func open(path: String) {
        open(path: path, remember: true)
    }

    /// Opens the folder of an `amiscara-writer://` address (`ExternalOpen`):
    /// a known folder right away, any other only after the author confirms
    /// it, and then without remembering it.
    func openFromAddress(path rawPath: String) {
        let known = recentSeries + openSeries + toRestore
        let (path, decision) = ExternalOpen.decision(for: rawPath, known: known)
        switch decision {
        case .open:
            open(path: path, remember: false)
        case .confirm:
            guard Self.confirmFromAddress(path) else { return }
            unconfirmed.openedFromAddress(path)
            open(path: path, remember: false)
        }
    }

    /// Asks for a series folder and opens it.
    func panelOpen() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = String(localized: "Öffnen")
        panel.message = String(localized: "Ordner einer Reihe wählen, darin liegt die reihe.yml.")
        guard panel.runModal() == .OK, let url = panel.url else { return }
        open(path: url.path)
    }

    /// Opens the series open at the last quit, once per start, unless the
    /// author switched that off in the settings (`SettingsRules.restoreKey`);
    /// after a crash these are the series open then. Paths without a folder
    /// leave both lists, and the start window names them (`missingAtRestore`).
    func restore() {
        guard !restored else { return }
        restored = true
        let paths = SettingsRules.toRestore(toRestore, in: defaults)
        // With the switch off the list of the last quit stays until a window opens.
        let (found, gone) = RestorePlan.split(paths, exists: Self.isFolder)
        toRestore = []
        for path in found {
            open(path: path, remember: false)
        }
        guard !gone.isEmpty else { return }
        missingAtRestore = gone
        recentSeries.removeAll { gone.contains($0) }
        defaults.set(recentSeries, forKey: Self.recentKey)
        gone.forEach(forgetOpen)
    }

    /// The author has seen the series that are gone.
    func dismissMissing() {
        missingAtRestore = []
    }

    /// Takes `path` out of the series to open at the next start.
    private func forgetOpen(_ path: String) {
        let stillOpen = (defaults.stringArray(forKey: Self.openKey) ?? []).filter { $0 != path }
        defaults.set(stillOpen, forKey: Self.openKey)
    }

    func clearRecent() {
        recentSeries = []
        defaults.set(recentSeries, forKey: Self.recentKey)
    }

    /// Takes one folder off "Zuletzt geöffnet"; the folder itself stays.
    func forgetRecent(_ path: String) {
        recentSeries.removeAll { $0 == path }
        defaults.set(recentSeries, forKey: Self.recentKey)
    }

    /// Loads the folder of the open series at `path` again, after a setting
    /// in its `reihe.yml` changed.
    func reloadSeries(path: String) async {
        for session in liveSessions where session.path == path {
            await session.reloadAfterChange()
        }
    }

    func windowOpened(path: String) {
        guard !openSeries.contains(path) else { return }
        openSeries.append(path)
        saveOpen()
    }

    /// A window shows `session`; quitting and going to the back save it.
    func register(_ session: SeriesSession) {
        sessions.removeAll { $0.session == nil || $0.session === session }
        sessions.append(WeakSession(session: session))
    }

    func unregister(_ session: SeriesSession) {
        sessions.removeAll { $0.session == nil || $0.session === session }
        // A closed window may still be writing or removing a copy for
        // recovery; quitting waits for it too.
        if let work = session.recoveryWork { closedRecoveryWork.append(work) }
    }

    /// Work on the copies for recovery of windows already closed.
    private var closedRecoveryWork: [Task<Void, Never>] = []

    private var liveSessions: [SeriesSession] {
        sessions.compactMap(\.session)
    }

    /// Whether any window has a chapter open.
    var hasOpenChapter: Bool {
        liveSessions.contains(where: \.hasOpenChapter)
    }

    /// Saves every open chapter; returns the sessions that could not.
    func flushAll() async -> [SeriesSession] {
        var failed: [SeriesSession] = []
        for session in liveSessions where !(await session.flush()) {
            failed.append(session)
        }
        return failed
    }

    /// Waits until every window, open or closed in this run, has finished
    /// its work on the copies for recovery (`SeriesSession.finishRecoveryWork`),
    /// the start window too, and a few seconds at most for the words written to
    /// get into the series folders.
    func finishRecoveryWork() async {
        for work in closedRecoveryWork {
            await work.value
        }
        closedRecoveryWork = []
        for session in liveSessions {
            await session.finishRecoveryWork()
        }
        await orphaned.finish()
        await WritingLogStore.shared.finish()
    }

    /// Compares every open chapter with its file.
    func checkDiskAll() async {
        for session in liveSessions {
            await session.checkDisk()
            await session.almanac.refresh()
            // Another device may have written since; not while the folder does not load.
            if session.outline != nil { session.settleWritingLog() }
        }
    }

    /// Whether any window holds input in the form of an entry that is not saved.
    var hasUnsavedEntry: Bool {
        liveSessions.contains { $0.almanac.hasUnsavedInput }
    }

    /// Saves the forms of the almanac; returns the sessions whose form could not.
    func flushEntries() async -> [SeriesSession] {
        var failed: [SeriesSession] = []
        for session in liveSessions where !(await session.almanac.flush()) {
            failed.append(session)
        }
        return failed
    }

    func windowClosed(path: String) {
        guard !isTerminating else { return }
        openSeries.removeAll { $0 == path }
        saveOpen()
    }

    /// Every way in ends here, so the path is normalized here
    /// (`ExternalOpen.normalized`), one window per folder.
    private func open(path rawPath: String, remember: Bool) {
        let path = ExternalOpen.normalized(rawPath)
        Task {
            let started = Date()
            let result = await Task.detached { Result(catching: { try loadSeries(path: path) }) }.value
            switch result {
            case .success(let outline):
                // An open window only comes to the front and keeps what it shows.
                if !self.openSeries.contains(path) {
                    self.handover.keep(.init(series: outline, started: started, finished: Date()), for: path)
                }
                if remember { self.remember(path) }
                self.showWindow(path)
            case .failure(let error):
                // Without remember (restore at launch, open from an address)
                // a folder that no longer loads is not tried again at the
                // next start, unless its window is still open.
                if !remember && !self.openSeries.contains(path) { self.forgetOpen(path) }
                Self.showError(error)
            }
        }
    }

    /// The series just loaded for the new window of `path`, once; `nil` if
    /// the window has to load it itself.
    func takeLoaded(path: String) -> SeriesHandover<SeriesOutline>.Loaded? {
        handover.take(path)
    }

    private func remember(_ path: String) {
        unconfirmed.openedByAuthor(path)
        saveOpen()
        recentSeries.removeAll { $0 == path }
        recentSeries.insert(path, at: 0)
        if recentSeries.count > Self.maxRecent {
            recentSeries.removeLast(recentSeries.count - Self.maxRecent)
        }
        defaults.set(recentSeries, forKey: Self.recentKey)
    }

    private func showWindow(_ path: String) {
        if let openWindowAction {
            openWindowAction(path)
        } else {
            pending.append(path)
        }
    }

    /// A start by an `amiscara-writer://` URL or a folder (Finder, Dock)
    /// shows no window of its own. If no window has appeared yet in this
    /// run, the start window opens as at a normal start: it restores the
    /// series of the last quit, opens the waiting paths and closes itself
    /// once a series window is open. At most one start window from here per
    /// run, even if the system hands over the paths of one launch in more
    /// than one call.
    /// The rules are in `StartWindowGate`.
    func showStartWindowIfNoWindow() {
        startWindowGate.want(hasWindow: openWindowAction != nil)
        showWantedStartWindow()
    }

    private func showWantedStartWindow() {
        guard startWindowGate.take(hasWindow: openWindowAction != nil, canOpen: openStartWindowAction != nil),
              let openStartWindowAction
        else { return }
        // Not during the update of the menu or the launch that set it.
        Task { @MainActor in
            // A window that appeared meanwhile takes the waiting paths.
            guard self.openWindowAction == nil else { return }
            openStartWindowAction()
        }
    }

    private func flushPending() {
        guard let openWindowAction, !pending.isEmpty else { return }
        let paths = pending
        pending = []
        paths.forEach(openWindowAction)
    }

    private func saveOpen() {
        defaults.set(unconfirmed.toKeep(openSeries), forKey: Self.openKey)
    }

    private static func isFolder(_ path: String) -> Bool {
        var isDirectory: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory) && isDirectory.boolValue
    }

    /// Asks whether to open a folder that came from an address. "Abbrechen"
    /// is the default button, so Return does not open it.
    private static func confirmFromAddress(_ path: String) -> Bool {
        NSApp.activate()
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = String(localized: "Reihe aus einer Adresse öffnen?")
        alert.informativeText = String(
            localized: "Eine Adresse von außen will diesen Ordner öffnen:\n\(path)\n\nÖffne ihn nur, wenn du ihm vertraust. Er wird nicht unter \"Zuletzt geöffnet\" gemerkt.")
        let openButton = alert.addButton(withTitle: String(localized: "Öffnen"))
        let cancelButton = alert.addButton(withTitle: String(localized: "Abbrechen"))
        openButton.keyEquivalent = ""
        cancelButton.keyEquivalent = "\r"
        return alert.runModal() == .alertFirstButtonReturn
    }

    static func showError(_ error: Error) {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = String(localized: "Reihe nicht geöffnet")
        alert.informativeText = seriesErrorText(error)
        alert.runModal()
    }
}

private struct WeakSession {
    weak var session: SeriesSession?
}

/// Asks what to do with chapters that could not be saved before the window
/// closes or the app quits. A last try to save runs before.
@MainActor
enum UnsavedChapters {
    enum Answer {
        case retry
        /// Close or quit anyway; the unsaved text went to werkstatt/konflikte where possible.
        case discard
        case cancel
    }

    /// Saves `sessions` until they are saved or the author decides;
    /// `true` if closing or quitting may go on.
    static func settle(_ sessions: () async -> [SeriesSession], quitting: Bool) async -> Bool {
        while true {
            let failed = await sessions()
            if failed.isEmpty { return true }
            switch ask(failed, quitting: quitting) {
            case .retry:
                continue
            case .discard:
                var problems: [String] = []
                for session in failed {
                    if let problem = await session.rescueUnsaved() {
                        problems.append("„\(session.openChapterLabel)“: \(problem)")
                    }
                }
                if problems.isEmpty || confirmWithoutCopy(problems, quitting: quitting) { return true }
                continue
            case .cancel:
                return false
            }
        }
    }

    /// The copy failed too: the text would be gone. Asks once more.
    private static func confirmWithoutCopy(_ problems: [String], quitting: Bool) -> Bool {
        NSApp.activate()
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = String(localized: "Auch keine Kopie möglich")
        alert.informativeText = String(
            localized: "\(problems.joined(separator: "\n"))\n\nOhne Sichern geht der ungesicherte Text verloren.")
        alert.addButton(withTitle: String(localized: "Zurück"))
        alert.addButton(withTitle: quitting
            ? String(localized: "Trotzdem beenden") : String(localized: "Trotzdem schließen"))
        return alert.runModal() == .alertSecondButtonReturn
    }

    private static func ask(_ failed: [SeriesSession], quitting: Bool) -> Answer {
        NSApp.activate()
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = String(localized: "Nicht gesichert")
        let chapters = failed.map { "„\($0.openChapterLabel)“ (\($0.title))" }.joined(separator: "\n")
        alert.informativeText = String(
            localized: "Diese Kapitel sind nicht gesichert:\n\(chapters)\n\nOhne Sichern legt Writer den Text, soweit möglich, als Kopie unter werkstatt/konflikte des Bandes ab.")
        alert.addButton(withTitle: String(localized: "Erneut versuchen"))
        alert.addButton(withTitle: quitting
            ? String(localized: "Ohne Sichern beenden") : String(localized: "Ohne Sichern schließen"))
        let cancel = alert.addButton(withTitle: String(localized: "Abbrechen"))
        cancel.keyEquivalent = "\u{1b}"
        switch alert.runModal() {
        case .alertFirstButtonReturn: return .retry
        case .alertSecondButtonReturn: return .discard
        default: return .cancel
        }
    }
}

/// Asks what to do with input in the form of an entry that could not be
/// saved before the window closes or the app quits.
@MainActor
enum UnsavedEntries {
    /// Saves the forms of `sessions`; for each that cannot be saved the
    /// author decides. `true` if closing or quitting may go on.
    static func settle(_ sessions: [SeriesSession], quitting: Bool) async -> Bool {
        for session in sessions where !(await session.almanac.flush()) {
            guard discard(session, quitting: quitting) else { return false }
            session.almanac.discardInput()
        }
        return true
    }

    private static func discard(_ session: SeriesSession, quitting: Bool) -> Bool {
        NSApp.activate()
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = String(localized: "Eintrag nicht gesichert")
        let name = session.almanac.selectedEntry?.name ?? ""
        let reason = session.almanac.problem ?? String(localized: "Das Formular ließ sich nicht sichern.")
        alert.informativeText = String(
            localized: "„\(name)“ (\(session.title)): \(reason)\n\nOhne Sichern geht die Eingabe im Formular verloren.")
        let back = alert.addButton(withTitle: String(localized: "Zurück"))
        back.keyEquivalent = "\r"
        let go = alert.addButton(withTitle: quitting
            ? String(localized: "Ohne Sichern beenden") : String(localized: "Ohne Sichern schließen"))
        go.keyEquivalent = ""
        return alert.runModal() == .alertSecondButtonReturn
    }
}
