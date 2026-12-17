import Foundation

/// Rules of choosing in the outline. Foundation only, so
/// `scripts/app-logic-test.sh` tests them without the app.

/// A chapter in the outline: folder of its book under `baende/` and file
/// name in `manuskript/`.
struct ChapterRef: Hashable, Sendable {
    let bookFolder: String
    let file: String

    /// The path of the chapter file in the series folder, parts joined with
    /// `/`, as the core names it.
    var path: String {
        "baende/\(bookFolder)/manuskript/\(file)"
    }
}

/// What is chosen in the outline: a chapter and, if it has scenes, maybe
/// one of them (`number` of the scene, from 1).
struct OutlineSelection: Hashable, Sendable {
    let chapter: ChapterRef
    var scene: UInt32?

    /// What a change of the choice asks of the editor.
    enum Change: Equatable {
        /// Nothing changed.
        case none
        /// Another chapter (or none): read its file.
        case load
        /// Another place in the chapter already shown: move the cursor only.
        case jump
    }

    static func change(from old: OutlineSelection?, to new: OutlineSelection?) -> Change {
        if old == new { return .none }
        return old?.chapter == new?.chapter ? .jump : .load
    }

    /// Whether the outline lists the scenes of a chapter with `sceneCount`
    /// scenes: only from two on, a single scene is the chapter itself.
    static func listsScenes(sceneCount: Int) -> Bool {
        sceneCount > 1
    }

    /// The scene that stays chosen after the outline was loaded again, whose
    /// chapter now has the scenes `numbers`: `nil` if it is gone or the
    /// outline no longer lists the scenes of the chapter.
    static func keptScene(_ scene: UInt32?, among numbers: [UInt32]) -> UInt32? {
        guard let scene, listsScenes(sceneCount: numbers.count), numbers.contains(scene) else { return nil }
        return scene
    }
}
