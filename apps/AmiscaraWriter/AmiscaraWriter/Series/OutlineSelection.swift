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

/// Which rows of the outline are open: the series, the books (open at
/// first) and the chapters that list their scenes (closed at first). It
/// belongs to the window, so it outlasts a change of the screen; it is not
/// saved. Rows of books or chapters that are gone stay listed, unseen.
struct OutlineExpansion: Equatable, Sendable {
    var seriesExpanded = true
    private(set) var collapsedBooks: Set<String> = []
    private(set) var expandedChapters: Set<ChapterRef> = []

    func isExpanded(book folder: String) -> Bool {
        !collapsedBooks.contains(folder)
    }

    mutating func setExpanded(_ expanded: Bool, book folder: String) {
        if expanded {
            collapsedBooks.remove(folder)
        } else {
            collapsedBooks.insert(folder)
        }
    }

    func isExpanded(chapter: ChapterRef) -> Bool {
        expandedChapters.contains(chapter)
    }

    mutating func setExpanded(_ expanded: Bool, chapter: ChapterRef) {
        if expanded {
            expandedChapters.insert(chapter)
        } else {
            expandedChapters.remove(chapter)
        }
    }

    /// Files of the book `bookFolder` got the new names `names`: open
    /// chapters stay open under them.
    mutating func renamed(inBook bookFolder: String, _ names: [String: String]) {
        expandedChapters = Set(expandedChapters.map { $0.renamed(inBook: bookFolder, names) })
    }
}
