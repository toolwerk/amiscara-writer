import Foundation

/// What the focus mode keeps at full strength around the cursor.
enum FocusMode: String, CaseIterable, Sendable {
    case off
    case paragraph
    case sentence

    /// Value of `fokus` in the protocol of the surface.
    var surfaceValue: String {
        switch self {
        case .off: "aus"
        case .paragraph: "absatz"
        case .sentence: "satz"
        }
    }
}

/// The writing modes of the editor surface: focus and typewriter. They are
/// a preference of the writer on this device, kept in the user defaults and
/// never in the folder of a series. They change the look only, never the text.
struct WritingMode: Equatable, Sendable {
    var focus: FocusMode
    var typewriter: Bool

    /// Keys in the user defaults, shared by the menu and the editor pane.
    static let focusKey = "schreibmodus.fokus"
    static let typewriterKey = "schreibmodus.schreibmaschine"

    init(focus: FocusMode = .off, typewriter: Bool = false) {
        self.focus = focus
        self.typewriter = typewriter
    }

    /// From stored values; a missing or unknown focus counts as off.
    init(focusRaw: String?, typewriter: Bool) {
        self.init(focus: focusRaw.flatMap(FocusMode.init(rawValue:)) ?? .off, typewriter: typewriter)
    }

    /// The modes stored in `defaults`; without stored values both are off.
    static func stored(in defaults: UserDefaults) -> WritingMode {
        WritingMode(focusRaw: defaults.string(forKey: focusKey), typewriter: defaults.bool(forKey: typewriterKey))
    }

    /// Value of `schreibmodus` in a `settings` message to the surface.
    var surfaceSettings: [String: Any] {
        ["fokus": focus.surfaceValue, "schreibmaschine": typewriter]
    }
}
