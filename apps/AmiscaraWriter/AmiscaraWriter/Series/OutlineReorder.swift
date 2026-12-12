import Foundation

/// Rules of reordering in the outline. Foundation only, so
/// `scripts/app-logic-test.sh` tests them without the app. The work on the
/// files is in the core (`reorderChapters`, `moveScene`).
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

    /// The number scene `number` has after scene `from` moved to place `to`.
    static func sceneNumber(_ number: UInt32, afterMoveFrom from: UInt32, to: UInt32) -> UInt32 {
        if number == from { return to }
        if from < to, number > from, number <= to { return number - 1 }
        if to < from, number >= to, number < from { return number + 1 }
        return number
    }
}

extension ChapterRef {
    /// The chapter after files of the book `bookFolder` got the new names `names`.
    func renamed(inBook bookFolder: String, _ names: [String: String]) -> ChapterRef {
        guard self.bookFolder == bookFolder, let name = names[file] else { return self }
        return ChapterRef(bookFolder: bookFolder, file: name)
    }
}

extension OutlineSelection {
    /// The choice after files of the book `bookFolder` got the new names `names`.
    func renamed(inBook bookFolder: String, _ names: [String: String]) -> OutlineSelection {
        OutlineSelection(chapter: chapter.renamed(inBook: bookFolder, names), scene: scene)
    }

    /// The choice after scene `from` of `moved` went to place `to`: a chosen
    /// scene of that chapter stays the same scene.
    func afterSceneMove(in moved: ChapterRef, from: UInt32, to: UInt32) -> OutlineSelection {
        guard chapter == moved, let scene else { return self }
        return OutlineSelection(chapter: chapter, scene: OutlineReorder.sceneNumber(scene, afterMoveFrom: from, to: to))
    }
}

/// One step of reordering, with what takes it back.
enum ReorderStep: Equatable, Sendable {
    /// The chapters of a book were put into another order; `previousOrder`
    /// is the order before, in the file names the chapters have now.
    case chapters(bookFolder: String, previousOrder: [String])
    /// Scene `from` of `chapter` went to place `to`; `textAfter` is the text
    /// of the file since, the only one the step is taken back in.
    case scene(chapter: ChapterRef, from: UInt32, to: UInt32, textAfter: String)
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

    /// Files of the book `bookFolder` got the new names `names`: the steps
    /// kept speak of the files by these names from now on.
    mutating func renamed(inBook bookFolder: String, _ names: [String: String]) {
        guard !names.isEmpty else { return }
        steps = steps.map { step in
            switch step {
            case .chapters(let folder, let order) where folder == bookFolder:
                return .chapters(bookFolder: folder, previousOrder: order.map { names[$0] ?? $0 })
            case .scene(let chapter, let from, let to, let text):
                return .scene(chapter: chapter.renamed(inBook: bookFolder, names), from: from, to: to, textAfter: text)
            default:
                return step
            }
        }
    }
}

/// The latest renaming of chapter files, for views that keep chapters by name.
struct ChapterRenames: Equatable, Sendable {
    let bookFolder: String
    let names: [String: String]

    func applied(to chapters: Set<ChapterRef>) -> Set<ChapterRef> {
        Set(chapters.map { $0.renamed(inBook: bookFolder, names) })
    }
}
