import Foundation

/// Rules of reordering in the outline. Foundation only, so
/// `scripts/app-logic-test.sh` tests them without the app. The work on the
/// files is in the core (`reorderChapters`, `moveChapter`, `moveScene`, `moveSceneTo`).
enum OutlineReorder {
    /// `items` after the rows at `offsets` were dropped before the row at
    /// `destination` (both counted in `items`, `destination` up to
    /// `items.count`), as a list reports a move. Offsets outside are passed over.
    static func moved<T>(_ items: [T], from offsets: [Int], to destination: Int) -> [T] {
        let taken = Set(offsets.filter { items.indices.contains($0) })
        guard !taken.isEmpty else { return items }
        let destination = min(max(destination, 0), items.count)
        var result: [T] = []
        result.reserveCapacity(items.count)
        let moving = taken.sorted().map { items[$0] }
        for (index, item) in items.enumerated() {
            if index == destination { result.append(contentsOf: moving) }
            if !taken.contains(index) { result.append(item) }
        }
        if destination == items.count { result.append(contentsOf: moving) }
        return result
    }

    /// The move of one scene as the core takes it: number of the scene and
    /// its number afterwards, both from 1. `nil` if nothing changes or more
    /// than one row is moved.
    static func sceneMove(from offsets: [Int], to destination: Int, count: Int) -> (from: UInt32, to: UInt32)? {
        guard offsets.count == 1, let source = offsets.first, (0..<count).contains(source),
            (0...count).contains(destination)
        else { return nil }
        let target = destination > source ? destination - 1 : destination
        guard target != source else { return nil }
        return (UInt32(source + 1), UInt32(target + 1))
    }

    /// Where the row at `index` of `count` rows is dropped to move one place
    /// up or down, for `moved` and `sceneMove`; `nil` at the edge.
    static func destination(movingRowAt index: Int, up: Bool, count: Int) -> Int? {
        guard (0..<count).contains(index) else { return nil }
        if up { return index > 0 ? index - 1 : nil }
        return index < count - 1 ? index + 2 : nil
    }

    /// The order the chapters `before` stood in, told in the names they have
    /// after the files got the new names `names`: what takes the reordering back.
    static func orderBefore(_ before: [String], renamed names: [String: String]) -> [String] {
        before.map { names[$0] ?? $0 }
    }

    /// The new names `names` of files in the book `bookFolder` as chapters.
    static func names(inBook bookFolder: String, _ names: [String: String]) -> ChapterNames {
        Dictionary(uniqueKeysWithValues: names.map {
            (ChapterRef(bookFolder: bookFolder, file: $0.key), ChapterRef(bookFolder: bookFolder, file: $0.value))
        })
    }

    /// Whether the dragged chapter `drag` may be dropped into the book
    /// `bookFolder` of the window of the series `series`: only from another
    /// book of the same series, and if the row it comes from (with the label
    /// `sourceLabel` now, `nil` if it is gone) is still the same.
    static func takes(_ drag: ChapterDrag, series: String, sourceLabel: String?, intoBook bookFolder: String) -> Bool {
        drag.series == series && drag.chapter.bookFolder != bookFolder && drag.label == sourceLabel
    }

    /// The move of scene `scene` of a chapter with `sceneCount` scenes into
    /// another chapter with `targetCount` scenes, dropped before the scene at
    /// `destination` (up to `targetCount`): number of the scene and its
    /// number in the other chapter, both from 1. `nil` if the scene is not
    /// there, the place is outside or it is the only scene of its chapter (a
    /// chapter without scene never comes about).
    static func sceneTransfer(
        scene: UInt32, sceneCount: Int, to destination: Int, targetCount: Int
    ) -> (from: UInt32, to: UInt32)? {
        guard sceneCount > 1, scene >= 1, Int(scene) <= sceneCount,
            (0...targetCount).contains(destination)
        else { return nil }
        return (scene, UInt32(destination + 1))
    }

    /// The move of the dragged scene `drag` into the chapter `target` of the
    /// window of the series `series`, dropped before its scene at
    /// `destination`: as `sceneTransfer(scene:...)`, `nil` also if the drag
    /// comes from another series, from `target` itself, or the chapter it
    /// comes from (with the scenes `sourceOpenings` now) no longer has that
    /// scene at that number.
    static func sceneTransfer(
        _ drag: SceneDrag, series: String, sourceOpenings: [String], to target: ChapterRef, at destination: Int,
        targetCount: Int
    ) -> (from: UInt32, to: UInt32)? {
        let index = Int(drag.scene) - 1
        guard drag.series == series, drag.chapter != target, sourceOpenings.indices.contains(index),
            sourceOpenings[index] == drag.opening
        else { return nil }
        return sceneTransfer(
            scene: drag.scene, sceneCount: sourceOpenings.count, to: destination, targetCount: targetCount)
    }

    /// The number scene `number` has after scene `from` moved to place `to`.
    static func sceneNumber(_ number: UInt32, afterMoveFrom from: UInt32, to: UInt32) -> UInt32 {
        if number == from { return to }
        if from < to, number > from, number <= to { return number - 1 }
        if to < from, number >= to, number < from { return number + 1 }
        return number
    }
}

/// Chapters with new names: the one before to the one since, also in another book.
typealias ChapterNames = [ChapterRef: ChapterRef]

/// What a drag in the outline carries under a type of its own, offered only
/// to Writer itself.
protocol OutlineDrag: Sendable {
    /// The type of the drag, declared in `project.yml`.
    static var typeIdentifier: String { get }
    var data: Data { get }
    /// `nil` for all data that is not such a drag.
    init?(data: Data)
}

/// A chapter dragged in the outline into another book. Within its book a
/// list moves the row itself.
struct ChapterDrag: OutlineDrag, Hashable {
    static let typeIdentifier = "net.staude.amiscara.writer.chapter"

    /// The path of the series folder of the window it was dragged in.
    let series: String
    let chapter: ChapterRef
    /// The label of the row, to know it is still the same chapter when it
    /// is dropped.
    let label: String

    private struct Payload: Codable {
        let series: String
        let book: String
        let file: String
        let label: String
    }

    var data: Data {
        let payload = Payload(series: series, book: chapter.bookFolder, file: chapter.file, label: label)
        return (try? JSONEncoder().encode(payload)) ?? Data()
    }

    init(series: String, chapter: ChapterRef, label: String) {
        self.series = series
        self.chapter = chapter
        self.label = label
    }

    init?(data: Data) {
        guard let payload = try? JSONDecoder().decode(Payload.self, from: data) else { return nil }
        self.init(
            series: payload.series, chapter: ChapterRef(bookFolder: payload.book, file: payload.file),
            label: payload.label)
    }
}

/// A scene dragged in the outline, as the data the drag carries under its
/// own type (`typeIdentifier`, offered only to Writer itself): only the
/// outline of a window of Writer reads it back, and only a window of the
/// same series takes it.
struct SceneDrag: OutlineDrag, Hashable {
    static let typeIdentifier = "net.staude.amiscara.writer.scene"

    /// The path of the series folder of the window it was dragged in.
    let series: String
    let chapter: ChapterRef
    let scene: UInt32
    /// The first words of the scene as the outline showed them, to know it
    /// is still the same scene when it is dropped.
    let opening: String

    private struct Payload: Codable {
        let series: String
        let book: String
        let file: String
        let scene: UInt32
        let opening: String
    }

    var data: Data {
        let payload = Payload(series: series, book: chapter.bookFolder, file: chapter.file, scene: scene, opening: opening)
        return (try? JSONEncoder().encode(payload)) ?? Data()
    }

    init(series: String, chapter: ChapterRef, scene: UInt32, opening: String) {
        self.series = series
        self.chapter = chapter
        self.scene = scene
        self.opening = opening
    }

    /// `nil` for all data that is not the drag of a scene.
    init?(data: Data) {
        guard let payload = try? JSONDecoder().decode(Payload.self, from: data) else { return nil }
        self.init(
            series: payload.series, chapter: ChapterRef(bookFolder: payload.book, file: payload.file),
            scene: payload.scene, opening: payload.opening)
    }
}

/// A chapter file a step changed, with its whole text before and after.
struct TextChange: Equatable, Sendable {
    let chapter: ChapterRef
    let before: String
    let after: String

    func renamed(inBook bookFolder: String, _ names: [String: String]) -> TextChange {
        TextChange(chapter: chapter.renamed(inBook: bookFolder, names), before: before, after: after)
    }
}

/// A source in the almanac that a step left as it was, though it no longer
/// names its chapter: taking the step back leaves it alone too.
struct SourceLeft: Equatable, Sendable {
    /// The file of the entry in the series folder.
    let path: String
    /// The name of the entry.
    let name: String
    let index: UInt32
    let source: String

    /// More names than this many are only counted.
    static let shownNames = 5

    /// The names of the entries for a message, each once and in order; `nil`
    /// without any.
    static func names(_ left: [SourceLeft]) -> String? {
        var seen = Set<String>()
        let entries = left.filter { seen.insert($0.path).inserted }.map(\.name)
        guard !entries.isEmpty else { return nil }
        let shown = entries.prefix(shownNames).map { "„\($0)“" }.joined(separator: ", ")
        let more = entries.count - shownNames
        return more > 0 ? "\(shown) und \(more) weitere" : shown
    }
}

extension ChapterRef {
    /// The chapter after files of the book `bookFolder` got the new names `names`.
    func renamed(inBook bookFolder: String, _ names: [String: String]) -> ChapterRef {
        guard self.bookFolder == bookFolder, let name = names[file] else { return self }
        return ChapterRef(bookFolder: bookFolder, file: name)
    }

    /// The chapter after chapters got the new names `names`.
    func renamed(_ names: ChapterNames) -> ChapterRef {
        names[self] ?? self
    }
}

extension OutlineSelection {
    /// The choice after chapters got the new names `names`.
    func renamed(_ names: ChapterNames) -> OutlineSelection {
        OutlineSelection(chapter: chapter.renamed(names), scene: scene)
    }

    /// The choice after scene `from` of `moved` went to place `to`: a chosen
    /// scene of that chapter stays the same scene.
    func afterSceneMove(in moved: ChapterRef, from: UInt32, to: UInt32) -> OutlineSelection {
        guard chapter == moved, let scene else { return self }
        return OutlineSelection(chapter: chapter, scene: OutlineReorder.sceneNumber(scene, afterMoveFrom: from, to: to))
    }

    /// The choice when the move of scene `scene` of `source` to place `place`
    /// of `target` is taken back: the scene again, if it is the one chosen,
    /// else `nil` (the choice then only changes its numbers).
    func followingBack(from target: ChapterRef, place: UInt32, to source: ChapterRef, scene: UInt32)
        -> OutlineSelection?
    {
        self == OutlineSelection(chapter: target, scene: place) ? OutlineSelection(chapter: source, scene: scene) : nil
    }

    /// The choice after scene `from` of `source` went to place `to` of
    /// `target`, as long as the editor stays in its chapter: a chosen scene
    /// keeps its scene, the moved one is no longer in the chapter.
    func afterSceneTransfer(from source: ChapterRef, scene from: UInt32, to target: ChapterRef, at to: UInt32)
        -> OutlineSelection
    {
        guard let scene else { return self }
        if chapter == source {
            if scene == from { return OutlineSelection(chapter: chapter, scene: nil) }
            return OutlineSelection(chapter: chapter, scene: scene > from ? scene - 1 : scene)
        }
        if chapter == target {
            return OutlineSelection(chapter: chapter, scene: scene >= to ? scene + 1 : scene)
        }
        return self
    }
}

/// A chapter written anew for its number, by its name since, and the times
/// of its file before and since.
struct ChapterRenumbering: Equatable, Sendable {
    let chapter: ChapterRef
    let before: Date
    let after: Date
}

/// A chapter that went into another book, with what takes it back.
struct ChapterMoveStep: Equatable, Sendable {
    /// The chapter in the book it left and in the one it came to.
    let from: ChapterRef
    let to: ChapterRef
    /// The new names of all chapters of both books, with the chapter itself.
    let names: ChapterNames
    /// Takes the move back in the series folder at the path it gets, with
    /// what the core noted about it, and returns the sources left and the
    /// chapters written anew for their number.
    let undo: @Sendable (String) throws -> (left: [SourceLeft], renumbered: [ChapterRenumbering])

    /// The names the chapters get when the move is taken back.
    var namesBack: ChapterNames {
        Dictionary(uniqueKeysWithValues: names.map { ($0.value, $0.key) })
    }

    static func == (a: ChapterMoveStep, b: ChapterMoveStep) -> Bool {
        a.from == b.from && a.to == b.to && a.names == b.names
    }
}

/// One step of reordering, with what takes it back.
enum ReorderStep: Equatable, Sendable {
    /// The chapters of a book were put into another order; `previousOrder`
    /// is the order before, in the file names the chapters have now, `left`
    /// the sources the step could not change.
    case chapters(bookFolder: String, previousOrder: [String], left: [SourceLeft] = [])
    /// Scene `from` of `chapter` went to place `to`; `textAfter` is the text
    /// of the file since, the only one the step is taken back in.
    case scene(chapter: ChapterRef, from: UInt32, to: UInt32, textAfter: String)
    /// Scene `scene` of `from` went to place `place` of `to`; `changes` are
    /// the two files in the order they were written, taken back only if
    /// both still hold their text after.
    case sceneTransfer(from: ChapterRef, scene: UInt32, to: ChapterRef, place: UInt32, changes: [TextChange])
    /// A chapter went into another book. The step speaks of the files as it
    /// left them, whatever comes later is taken back first.
    case chapterMove(ChapterMoveStep)

    /// The chapters the step changed.
    var chapters: [ChapterRef] {
        switch self {
        case .chapters: []
        case .scene(let chapter, _, _, _): [chapter]
        case .sceneTransfer(_, _, _, _, let changes): changes.map(\.chapter)
        case .chapterMove(let step): [step.to]
        }
    }

    /// The folders of the books the step changed.
    var books: Set<String> {
        switch self {
        case .chapters(let folder, _, _): [folder]
        case .scene(let chapter, _, _, _): [chapter.bookFolder]
        case .sceneTransfer(let source, _, let target, _, _): [source.bookFolder, target.bookFolder]
        case .chapterMove(let step): [step.from.bookFolder, step.to.bookFolder]
        }
    }
}

/// The steps of reordering in one window that can be taken back, newest last.
struct ReorderHistory: Equatable, Sendable {
    /// Older steps than this many are forgotten (`docs/format.md`, "Umordnen").
    static let limit = 50

    private(set) var steps: [ReorderStep] = []

    var last: ReorderStep? { steps.last }
    var isEmpty: Bool { steps.isEmpty }

    mutating func push(_ step: ReorderStep) {
        steps.append(step)
        if steps.count > Self.limit { steps.removeFirst(steps.count - Self.limit) }
    }

    /// Drops the newest step: it was taken back or can never be.
    mutating func dropLast() {
        if !steps.isEmpty { steps.removeLast() }
    }

    /// Drops the newest step, which can never be taken back.
    ///
    /// If it moved a chapter into another book, the steps before it in these
    /// books go too: they speak of the files as they were before the move,
    /// and the same names mean other chapters now. A move among them takes
    /// the steps before it in its books along.
    mutating func dropLost() {
        guard case .chapterMove(let move) = steps.popLast() else { return }
        var lost: Set = [move.from.bookFolder, move.to.bookFolder]
        steps = steps.reversed().filter { step in
            guard !step.books.isDisjoint(with: lost) else { return true }
            if case .chapterMove = step { lost.formUnion(step.books) }
            return false
        }.reversed()
    }

    /// Files of the book `bookFolder` got the new names `names`: the steps
    /// kept speak of the files by these names from now on.
    ///
    /// Only the steps since the last move into another book: it and the steps
    /// before speak of the files as they were then, and by the time they are
    /// taken back the files have those names again.
    mutating func renamed(inBook bookFolder: String, _ names: [String: String]) {
        guard !names.isEmpty else { return }
        let lastMove = steps.lastIndex { if case .chapterMove = $0 { true } else { false } }
        let first = lastMove.map { $0 + 1 } ?? 0
        steps[first...] = ArraySlice(steps[first...].map { step in
            switch step {
            case .chapters(let folder, let order, let left) where folder == bookFolder:
                return .chapters(bookFolder: folder, previousOrder: order.map { names[$0] ?? $0 }, left: left)
            case .scene(let chapter, let from, let to, let text):
                return .scene(chapter: chapter.renamed(inBook: bookFolder, names), from: from, to: to, textAfter: text)
            case .sceneTransfer(let source, let scene, let target, let place, let changes):
                return .sceneTransfer(
                    from: source.renamed(inBook: bookFolder, names), scene: scene,
                    to: target.renamed(inBook: bookFolder, names), place: place,
                    changes: changes.map { $0.renamed(inBook: bookFolder, names) })
            default:
                return step
            }
        })
    }
}
