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
    /// 1-based column of `old` in the line, for a mark in a chapter; `nil`
    /// for the age of an entry.
    let column: UInt64?
    let old: String
    let new: String
}

/// Finds the line of a finding again after its file changed, as the core gives it.
struct FindingAnchor: Equatable, Sendable {
    let line: UInt64
    let place: String
    let alone: Bool
    let file: String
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
    /// `nil` without a readable line.
    let anchor: FindingAnchor?
    /// Of the check "Erwähnungen": the place and the entries it may mean.
    var mention: FindingMentionChoice? = nil
}

/// A place the recognition only suggests, as the decisions in
/// `pruefung/erwaehnungen.yml` know it; or a decision that no longer finds
/// its place, then without candidates.
struct FindingMentionChoice: Equatable, Sendable {
    /// Fingerprint of the line.
    let line: String
    let word: String
    /// Which occurrence of the word in the line, from 1.
    let nr: UInt64
    /// The entries it may mean, with their keys `<kind>:<id>`.
    let candidates: [MentionCandidateChoice]

    /// A decision without its place: it can only be removed.
    var isOrphan: Bool { candidates.isEmpty }
}

/// An entry a place may mean.
struct MentionCandidateChoice: Equatable, Sendable {
    /// `<kind>:<id>`, as the marks of the editor name the entry.
    let key: String
    let name: String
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
    /// The finding is settled: the editor keeps its place but does not mark it.
    let hidden: Bool
}

/// The part of the series a run is about.
enum RunScope: Hashable, Sendable {
    case series
    case book(folder: String)
    case chapter(ChapterRef)

    /// Chapters got the new names `names`.
    func renamed(_ names: ChapterNames) -> RunScope {
        guard case .chapter(let chapter) = self else { return self }
        return .chapter(chapter.renamed(names))
    }
}

/// A part of the series the author can choose for a run.
struct RunScopeChoice: Hashable, Sendable {
    let scope: RunScope
    let name: String
}

/// A check the author can switch on or off for a run.
struct RunCheck: Hashable, Sendable {
    /// Stable name of the core, e.g. "konsistenz".
    let id: String
    /// The name for the author, e.g. "Konsistenz".
    let label: String
}

/// What a run checks or checked.
struct FindingRun: Equatable, Sendable {
    let scope: RunScope
    /// `RunCheck.id` of the checks chosen.
    let checks: Set<String>

    /// Chapters got the new names `names`.
    func renamed(_ names: ChapterNames) -> FindingRun {
        FindingRun(scope: scope.renamed(names), checks: checks)
    }

    /// The name of the whole series as a part to check.
    static var seriesName: String { String(localized: "Ganze Reihe") }

    /// The parts to choose from: the open chapter if there is one, every
    /// book, the whole series.
    static func choices(books: [(folder: String, name: String)], openChapter: (ref: ChapterRef, name: String)?) -> [RunScopeChoice] {
        var choices: [RunScopeChoice] = []
        if let openChapter {
            choices.append(RunScopeChoice(
                scope: .chapter(openChapter.ref), name: String(localized: "Offenes Kapitel: \(openChapter.name)")))
        }
        choices += books.map { RunScopeChoice(scope: .book(folder: $0.folder), name: $0.name) }
        choices.append(RunScopeChoice(scope: .series, name: seriesName))
        return choices
    }

    /// The choice that holds now: "Offenes Kapitel" follows the open
    /// chapter; without one, or if the book is gone, it is the whole series.
    static func valid(_ scope: RunScope, bookFolders: [String], openChapter: ChapterRef?) -> RunScope {
        switch scope {
        case .series: .series
        case .book(let folder): bookFolders.contains(folder) ? scope : .series
        case .chapter: openChapter.map(RunScope.chapter) ?? .series
        }
    }

    /// "Band 4: Der Reichsalmanach"; without number the title, without title the folder.
    static func bookName(number: String?, title: String?, folder: String) -> String {
        guard let title, !title.isEmpty else { return folder }
        guard let number, !number.isEmpty else { return title }
        return String(localized: "Band \(number): \(title)")
    }

    /// "Letzter Lauf: Band 4: Titel · Konsistenz, Stil · 09:30"; the checks
    /// in the order of `all`.
    func text(scopeName: String, all: [RunCheck], finished: Date, timeZone: TimeZone = .current) -> String {
        let labels = all.filter { checks.contains($0.id) }.map(\.label).joined(separator: ", ")
        let clock = DateFormatter()
        clock.locale = Locale(identifier: "en_US_POSIX")
        clock.timeZone = timeZone
        clock.dateFormat = "HH:mm"
        return String(localized: "Letzter Lauf: \(scopeName) · \(labels) · \(clock.string(from: finished))")
    }
}

/// The findings of the last check and what was set aside since the window
/// opened. A new check replaces the findings and keeps what was set aside.
struct FindingList: Equatable, Sendable {
    /// Most lines sent to the editor surface in one message (its limit).
    static let maxMarks = 1000

    private(set) var items: [FindingItem] = []
    private(set) var dismissed: Set<FindingKey> = []
    /// Chapters whose file changed since the check read it: the lines of
    /// their findings may no longer be right.
    private(set) var stale: Set<ChapterRef> = []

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

    /// The findings of a new check; `stale`: the chapters whose file
    /// changed while it ran.
    mutating func replace(with new: [FindingItem], stale: Set<ChapterRef> = []) {
        items = new
        self.stale = stale
    }

    /// The file of `chapter` changed since the check.
    mutating func markStale(_ chapter: ChapterRef) {
        stale.insert(chapter)
    }

    /// Whether the lines of the findings of `chapter` still fit its file.
    func isStale(_ chapter: ChapterRef) -> Bool {
        stale.contains(chapter)
    }

    /// Whether a finding is about a chapter whose file changed since the check.
    var hasStaleFindings: Bool {
        items.contains { item in item.chapter.map(stale.contains) ?? false }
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

    /// The lines of `chapter` for the editor: its findings that have a line,
    /// in the order of the list, at most `maxMarks`; those not open are
    /// hidden. The lines are those of the file the check read, so they only
    /// fit a text loaded from that file (`isStale`).
    func marks(for chapter: ChapterRef) -> [FindingLine] {
        var lines: [FindingLine] = []
        for item in items where item.chapter == chapter {
            guard let line = item.line, line >= 1 else { continue }
            lines.append(FindingLine(line: line, text: item.message, hidden: state(of: item) != .open))
            if lines.count == Self.maxMarks { break }
        }
        return lines
    }

    /// What the editor gets for `chapter`. With `keepingPlaces` (after a
    /// decision) every line, since the editor knows where they stand now.
    /// Else the lines place the marks, which only fits a text that is the
    /// file the check read: nothing for a chapter changed since, and
    /// nothing while the editor holds text not saved yet (`unsavedInput`).
    func lines(for chapter: ChapterRef, keepingPlaces: Bool, unsavedInput: Bool) -> [FindingLine] {
        keepingPlaces || (!isStale(chapter) && !unsavedInput) ? marks(for: chapter) : []
    }

    /// Chapters got the new names `names` while their text stayed: findings,
    /// what was set aside and the chapters changed since the check follow them.
    mutating func renameChapters(_ names: ChapterNames) {
        guard !names.isEmpty else { return }
        var paths: [String: String] = [:]
        for (old, new) in names { paths[old.path] = new.path }
        func renamed(_ key: FindingKey) -> FindingKey {
            guard let new = paths[key.path] else { return key }
            return FindingKey(kind: key.kind, path: new, message: key.message, place: key.place)
        }
        items = items.map { item in
            guard let chapter = item.chapter, let new = names[chapter] else { return item }
            return FindingItem(
                id: item.id, key: renamed(item.key), origin: item.origin, path: paths[item.path] ?? item.path,
                chapter: new, line: item.line, excerpt: item.excerpt, message: item.message,
                proposal: item.proposal, intended: item.intended, anchor: item.anchor)
        }
        dismissed = Set(dismissed.map(renamed))
        stale = Set(stale.map { $0.renamed(names) })
    }

    /// "<Kapitel>, Zeile 14" or "<Datei>, Zeile 9"; without a line the name alone.
    static func place(name: String, line: UInt64?) -> String {
        guard let line else { return name }
        return "\(name), Zeile \(line)"
    }
}
