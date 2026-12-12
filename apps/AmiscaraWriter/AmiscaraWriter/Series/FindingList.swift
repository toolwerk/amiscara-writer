import Foundation

/// Rules of the list of findings. Foundation only, so
/// `scripts/app-logic-test.sh` tests them without the app.

/// What tells one finding from another, also after the next check: kind,
/// file, message and the fingerprint of its line, as the core gives them.
struct FindingKey: Hashable, Sendable {
    let kind: String
    let path: String
    let message: String
    let place: String?
}

/// What Writer proposes to settle a finding.
struct FindingProposal: Equatable, Sendable {
    /// The proposal for the author.
    let text: String
    let line: UInt64
    let old: String
    let new: String
}

/// A finding of the last check.
struct FindingItem: Identifiable, Equatable, Sendable {
    /// Place in the list of the check; two findings may share a key.
    let id: Int
    let key: FindingKey
    /// Name of the check, e.g. "Konsistenz".
    let origin: String
    /// The file relative to the series folder.
    let path: String
    /// The chapter, if the file is one.
    let chapter: ChapterRef?
    /// 1-based line in the file.
    let line: UInt64?
    /// The line of the finding, shortened.
    let excerpt: String?
    let message: String
    let proposal: FindingProposal?
    /// Whether the author marked it as intended; kept in the series folder.
    var intended: Bool
}

/// What the author decided about a finding.
enum FindingState: Equatable, Sendable {
    case open
    /// Marked as intended; kept in the series folder.
    case intended
    /// Set aside while the window is open; nothing is kept.
    case dismissed
}

/// A line of the open chapter with what was found there.
struct FindingLine: Equatable, Sendable {
    let line: UInt64
    let text: String
}

/// The findings of the last check and what was set aside since the window
/// opened. A new check replaces the findings and keeps what was set aside.
struct FindingList: Equatable, Sendable {
    /// Most lines sent to the editor surface in one message (its limit).
    static let maxMarks = 1000

    private(set) var items: [FindingItem] = []
    private(set) var dismissed: Set<FindingKey> = []

    /// Intended wins: marking a finding set aside as intended keeps it.
    func state(of item: FindingItem) -> FindingState {
        if item.intended { return .intended }
        return dismissed.contains(item.key) ? .dismissed : .open
    }

    var openCount: Int {
        items.count { state(of: $0) == .open }
    }

    /// The checks with findings, in the order of their first finding.
    var origins: [String] {
        var seen = Set<String>()
        return items.map(\.origin).filter { seen.insert($0).inserted }
    }

    /// The findings to show: of `origin` (`nil` for all), the open ones and
    /// with `showDone` also the intended ones and those set aside.
    func visible(origin: String?, showDone: Bool) -> [FindingItem] {
        items.filter { item in
            (origin == nil || item.origin == origin) && (showDone || state(of: item) == .open)
        }
    }

    /// The findings of a new check.
    mutating func replace(with new: [FindingItem]) {
        items = new
    }

    mutating func dismiss(_ key: FindingKey) {
        dismissed.insert(key)
    }

    /// Takes back setting aside.
    mutating func restore(_ key: FindingKey) {
        dismissed.remove(key)
    }

    /// Every finding with the key, once the series folder holds the decision.
    mutating func setIntended(_ key: FindingKey, _ intended: Bool) {
        for index in items.indices where items[index].key == key {
            items[index].intended = intended
        }
    }

    /// The lines of `chapter` to mark in the editor: its open findings that
    /// have a line, in the order of the list, at most `maxMarks`.
    func marks(for chapter: ChapterRef) -> [FindingLine] {
        var lines: [FindingLine] = []
        for item in items where item.chapter == chapter && state(of: item) == .open {
            guard let line = item.line, line >= 1 else { continue }
            lines.append(FindingLine(line: line, text: item.message))
            if lines.count == Self.maxMarks { break }
        }
        return lines
    }

    /// "<Kapitel>, Zeile 14" or "<Datei>, Zeile 9"; without a line the name alone.
    static func place(name: String, line: UInt64?) -> String {
        guard let line else { return name }
        return "\(name), Zeile \(line)"
    }
}
