import Foundation

/// The rules of the settings window that need no AppKit.
///
/// Settings of the app (writing modes, known folders, what opens at the
/// start) are kept in the user defaults on this Mac and never in the folder
/// of a series. Only what belongs to a series lies in its `reihe.yml`: the
/// typography rules and the calendar file.
enum SettingsRules {
    /// Whether the series open at the last quit open again at the start.
    static let restoreKey = "start.reihenWiederOeffnen"

    /// The switch `restoreKey`; without a stored value it is on.
    static func restoresAtLaunch(_ defaults: UserDefaults) -> Bool {
        defaults.object(forKey: restoreKey) == nil ? true : defaults.bool(forKey: restoreKey)
    }

    /// The series to open at the start: those of the last quit, or none
    /// with the switch off.
    static func toRestore(_ lastOpen: [String], in defaults: UserDefaults) -> [String] {
        restoresAtLaunch(defaults) ? lastOpen : []
    }

    /// Why a chosen file cannot be the calendar of a series.
    enum CalendarRefusal: Error, Equatable, Sendable {
        /// The file does not lie in the series folder.
        case outside
        /// The file is no Markdown file.
        case notMarkdown
        /// A name on the way to the file has a character `reihe.yml` does
        /// not take in the path of the calendar.
        case unusualName

        /// The German text for the author.
        var text: String {
            switch self {
            case .outside: String(localized: "Der Kalender muss im Ordner der Reihe liegen.")
            case .notMarkdown: String(localized: "Der Kalender ist eine Markdown-Datei mit der Endung „.md“.")
            case .unusualName:
                String(localized: "Writer nimmt diesen Namen nicht als Kalender an: Datei und Ordner auf dem Weg dürfen kein „:“ und kein „\\“ enthalten, nicht „..“ heißen, der Pfad darf nicht mit „~“ beginnen und nicht mit einem Leerzeichen beginnen oder enden. Er darf auch keine unsichtbaren Zeichen enthalten. Bitte die Datei umbenennen.")
            }
        }
    }

    /// The value of `kalender` for the file at `chosen`: its path relative
    /// to the series folder at `seriesPath`, with `/` between the parts.
    /// Links and detours count as the place they lead to, so a link out of
    /// the folder is refused here already. A path the core would refuse or
    /// read as another one (it drops blanks at both ends) is refused with
    /// its own reason; the core checks the path again.
    static func calendarPath(chosen: String, seriesPath: String) -> Result<String, CalendarRefusal> {
        let file = resolved(chosen)
        let root = resolved(seriesPath)
        guard file.count > root.count, Array(file.prefix(root.count)) == root else {
            return .failure(.outside)
        }
        let parts = Array(file.dropFirst(root.count))
        guard let name = parts.last, name.lowercased().hasSuffix(".md"), name.count > 3 else {
            return .failure(.notMarkdown)
        }
        let relative = parts.joined(separator: "/")
        let unusual = relative.hasPrefix("~")
            || relative != relative.trimmingCharacters(in: .whitespacesAndNewlines)
            || parts.contains { $0 == ".." || $0.contains(":") || $0.contains("\\") }
            || relative.unicodeScalars.contains(where: invisible)
        return unusual ? .failure(.unusualName) : .success(relative)
    }

    /// Control characters and characters that show nothing; the same set
    /// the core refuses in the path of the calendar (`yaml::invisible`).
    static func invisible(_ scalar: Unicode.Scalar) -> Bool {
        if scalar.properties.generalCategory == .control { return true }
        let ranges: [ClosedRange<UInt32>] = [
            0x00AD...0x00AD, 0x061C...0x061C, 0x200B...0x200F, 0x2028...0x202E,
            0x034F...0x034F, 0x115F...0x1160, 0x17B4...0x17B5, 0x180B...0x180F,
            0x2060...0x206F, 0x3164...0x3164, 0xFE00...0xFE0F, 0xFEFF...0xFEFF,
            0xFFA0...0xFFA0, 0xFFF0...0xFFFB, 0x1BCA0...0x1BCA3, 0x1D173...0x1D17A,
            0xE0000...0xE0FFF,
        ]
        return ranges.contains { $0.contains(scalar.value) }
    }

    /// The parts of `path` without detours and links.
    private static func resolved(_ path: String) -> [String] {
        URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath().pathComponents
    }

    /// The series whose settings the window shows: the chosen one as long
    /// as it is open, else the one opened last, `nil` without open series.
    static func selection(current: String?, open: [String]) -> String? {
        if let current, open.contains(current) { return current }
        return open.last
    }

    /// `path` with `~` for the home folder.
    static func abbreviated(_ path: String, home: String) -> String {
        guard !home.isEmpty, home != "/" else { return path }
        if path == home { return "~" }
        return path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
    }

    /// The name of each series folder in a list: the name of the folder,
    /// and the whole path where two folders have the same name.
    static func labels(for paths: [String], home: String) -> [String: String] {
        let name = { (path: String) in URL(fileURLWithPath: path).lastPathComponent }
        var count: [String: Int] = [:]
        for path in Set(paths) { count[name(path), default: 0] += 1 }
        var labels: [String: String] = [:]
        for path in paths {
            labels[path] = count[name(path)] == 1 ? name(path) : abbreviated(path, home: home)
        }
        return labels
    }
}
