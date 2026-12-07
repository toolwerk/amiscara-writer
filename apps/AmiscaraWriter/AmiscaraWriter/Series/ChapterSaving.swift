import Foundation

/// Rules of saving the chapter in the editor and of changes to its file from
/// outside. Foundation only, so `scripts/app-logic-test.sh` tests them without
/// the app; `SeriesSession` carries out the actions.
///
/// Versions are those of the editor surface (`editor/README.md`): 0 after
/// `load`, plus 1 for each change.

/// A change of the chapter file from outside.
enum DiskEvent: Equatable, Sendable {
    case modified
    case removed
}

/// The whole text of the editor at a version, from its `text` message.
struct EditorText: Equatable, Sendable {
    let version: Int
    let text: String
}

/// Where saving of the open chapter stands.
enum ChapterSavePhase: Equatable, Sendable {
    /// The editor holds what the file holds.
    case clean
    /// Input not yet saved; a save is due.
    case dirty
    /// A save is running.
    case saving
    /// A version from outside is going into the editor.
    case replacing
    /// Both the file and the editor changed. Saving stops until the author chooses.
    case conflict
    /// The file is gone. Saving stops, the text stays in the editor.
    case missing
    /// The last save failed with this text; the next input or flush tries again.
    case failed(String)
}

/// What `SeriesSession` has to do after an event.
enum ChapterSaveAction: Equatable, Sendable {
    case none
    /// Save after the pause in typing.
    case scheduleSave
    /// Take the version from outside into the editor (`replace`).
    case replaceFromDisk
    /// Show the choice between the two versions.
    case showConflict
    /// Show that the file is missing.
    case showMissing
}

struct ChapterSaveState: Equatable, Sendable {
    /// The version of the editor that the file holds; `nil` if the editor
    /// holds text the file does not (after the surface lost its page).
    private(set) var savedVersion: Int? = 0
    /// The latest version the editor reported with `changed`.
    private(set) var editorVersion = 0
    /// The latest `text` message.
    private(set) var latestText: EditorText?
    private(set) var phase: ChapterSavePhase = .clean
    /// The text sent with `replace`, until the editor answers.
    private(set) var pendingReplace: String?
    /// Counts the times the surface loaded its page again; a save started
    /// before counts its versions on the old page.
    private(set) var surfaceGeneration = 0

    /// A freshly loaded chapter. `unsaved`: the text loaded is not the one in
    /// the file (the surface reloaded with the last known text).
    init(unsaved: Bool = false) {
        if unsaved {
            savedVersion = nil
            phase = .dirty
        }
    }

    /// The editor holds input the file does not.
    var hasUnsavedInput: Bool {
        savedVersion != editorVersion
    }

    /// Whether the author may type: not while one of the two versions waits
    /// for a decision, and not while a version from outside goes in.
    var isWritable: Bool {
        switch phase {
        case .conflict, .missing, .replacing: false
        case .clean, .dirty, .saving, .failed: true
        }
    }

    /// Whether saving may run at all.
    var maySave: Bool {
        switch phase {
        case .conflict, .missing, .replacing, .saving: false
        case .clean, .dirty, .failed: true
        }
    }

    /// Whether closing or quitting has to save or ask first.
    var needsAttention: Bool {
        hasUnsavedInput || phase != .clean
    }

    /// Whether the open chapter may be closed without losing anything: no
    /// unsaved input, no open decision, no save under way.
    var mayCloseDocument: Bool {
        !needsAttention
    }

    /// `changed` from the editor.
    mutating func changed(version: Int) -> ChapterSaveAction {
        editorVersion = version
        switch phase {
        case .clean:
            phase = .dirty
            return .scheduleSave
        case .dirty, .failed:
            return .scheduleSave
        case .saving:
            // `saved` schedules the next one.
            return .none
        case .replacing, .conflict, .missing:
            // Read-only then; input that slipped through waits for the decision.
            return .none
        }
    }

    /// `text` from the editor.
    mutating func text(_ text: EditorText) -> ChapterSaveAction {
        latestText = text
        guard phase == .replacing, let expected = pendingReplace else { return .none }
        pendingReplace = nil
        if text.text == expected {
            // The editor now holds what the file holds.
            savedVersion = text.version
            editorVersion = max(editorVersion, text.version)
            phase = hasUnsavedInput ? .dirty : .clean
            return hasUnsavedInput ? .scheduleSave : .none
        }
        // Typed in between: the editor kept its text, the file has another.
        phase = .conflict
        return .showConflict
    }

    /// Before a save of `text` starts; `false` if none may run now.
    mutating func startSave() -> Bool {
        guard maySave else { return false }
        phase = .saving
        return true
    }

    /// The save of `version` (counted on the page of `generation`) worked.
    mutating func saved(version: Int, generation: Int) -> ChapterSaveAction {
        // The page was loaded again meanwhile: its versions start anew, the
        // old one says nothing about them. Its text is unsaved until saved again.
        guard generation == surfaceGeneration else { return hasUnsavedInput ? .scheduleSave : .none }
        savedVersion = version
        guard phase == .saving else { return .none }
        if hasUnsavedInput {
            phase = .dirty
            return .scheduleSave
        }
        phase = .clean
        return .none
    }

    /// The save failed because the file changed from outside; nothing was written.
    mutating func saveRefused() -> ChapterSaveAction {
        if phase == .missing { return .none }
        phase = .conflict
        return .showConflict
    }

    /// The save failed for `reason`; nothing was written.
    mutating func saveFailed(_ reason: String) -> ChapterSaveAction {
        switch phase {
        case .conflict, .missing:
            return .none
        default:
            phase = .failed(reason)
            return .none
        }
    }

    /// The file changed from outside or disappeared.
    mutating func disk(_ event: DiskEvent) -> ChapterSaveAction {
        switch event {
        case .removed:
            phase = .missing
            pendingReplace = nil
            return .showMissing
        case .modified:
            if phase == .clean && !hasUnsavedInput {
                return .replaceFromDisk
            }
            phase = .conflict
            pendingReplace = nil
            return .showConflict
        }
    }

    /// A check found the file as known: a missing file is back unchanged.
    mutating func diskUnchanged() -> ChapterSaveAction {
        guard phase == .missing else { return .none }
        phase = hasUnsavedInput ? .dirty : .clean
        return hasUnsavedInput ? .scheduleSave : .none
    }

    /// Before the version from outside, `text`, goes into the editor; only
    /// without unsaved input. `false`: there is some, which makes it a conflict.
    mutating func startReplace(with text: String) -> Bool {
        guard phase == .clean, !hasUnsavedInput else {
            if phase != .missing { phase = .conflict }
            return false
        }
        phase = .replacing
        pendingReplace = text
        return true
    }

    /// The version from outside equals the text in the editor: nothing to replace.
    mutating func replaceNotNeeded() {
        guard phase == .replacing else { return }
        pendingReplace = nil
        phase = .clean
    }

    /// The surface loaded its page again and shows `text`, the text it last
    /// reported, from version 0. `unsaved`: the file does not hold that text.
    /// An open decision stays open; a replacement under way becomes one.
    mutating func surfaceReloaded(text: String, unsaved: Bool) -> ChapterSaveAction {
        editorVersion = 0
        savedVersion = unsaved ? nil : 0
        surfaceGeneration += 1
        // The surface shows `text` now; it stays the last known text, so a
        // second reload or a save before any input never falls back to an
        // older one.
        latestText = EditorText(version: 0, text: text)
        pendingReplace = nil
        switch phase {
        case .conflict, .missing:
            return .none
        case .replacing:
            // The file already holds the version from outside, the editor the
            // old text: saving it would lose that version.
            phase = .conflict
            return .showConflict
        default:
            phase = unsaved ? .dirty : .clean
            return unsaved ? .scheduleSave : .none
        }
    }

    /// The file holds the text of the editor at `version` again, after the
    /// author chose a version or the file was written anew.
    mutating func resolved(version: Int) -> ChapterSaveAction {
        savedVersion = version
        pendingReplace = nil
        if hasUnsavedInput {
            phase = .dirty
            return .scheduleSave
        }
        phase = .clean
        return .none
    }
}

/// When the next automatic save is due: `pause` after the last input, but
/// at the latest `limit` after the first unsaved input, so long typing
/// without a pause is saved too.
enum SaveTiming {
    static let pause: TimeInterval = 2
    static let limit: TimeInterval = 10

    static func delay(sinceFirstUnsaved elapsed: TimeInterval) -> TimeInterval {
        max(0, min(pause, limit - elapsed))
    }
}
