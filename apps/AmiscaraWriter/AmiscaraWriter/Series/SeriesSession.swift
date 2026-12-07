import Foundation
import Observation

/// A chapter in the outline: folder of its book under `baende/` and file
/// name in `manuskript/`.
struct ChapterRef: Hashable, Sendable {
    let bookFolder: String
    let file: String
}

/// What is chosen in the outline: a chapter and, if it has scenes, maybe
/// one of them (`number` of the scene, from 1).
struct OutlineSelection: Hashable, Sendable {
    let chapter: ChapterRef
    var scene: UInt32?
}

/// The text of the chosen chapter.
enum ChapterState: Equatable {
    /// No chapter chosen.
    case none
    case loading
    case text(String)
    /// The file cannot be read; the reason for the author.
    case failed(String)
}

/// The state of one series window: the outline from the core, the message
/// if the folder no longer loads, the chosen chapter and its text.
@MainActor
@Observable
final class SeriesSession {
    let path: String
    private(set) var outline: SeriesOutline?
    /// The text of the core if the last load failed.
    private(set) var loadError: String?
    private(set) var isLoading = false
    var selection: OutlineSelection? {
        didSet {
            guard selection != oldValue else { return }
            if selection?.chapter != oldValue?.chapter {
                loadChapter()
            } else {
                jumpRevision += 1
            }
        }
    }
    private(set) var chapterState: ChapterState = .none
    /// Counts every text read into `chapterState`, also the same text again.
    private(set) var chapterRevision = 0
    /// Counts every change of the scene within the chapter already shown.
    private(set) var jumpRevision = 0
    /// Whether the file of the text in `chapterState` began with a byte order
    /// mark; the core counts it, the text has it removed.
    @ObservationIgnored private var chapterHadByteOrderMark = false
    /// Counts every successful `reload`.
    private(set) var outlineRevision = 0
    @ObservationIgnored private var chapterRequest = 0

    init(path: String) {
        self.path = path
    }

    /// Name of the series folder, the title until the outline is there.
    var folderName: String {
        URL(fileURLWithPath: path).lastPathComponent
    }

    /// Typography rules of the series, all off without an outline.
    var typography: SeriesTypography {
        outline?.typography ?? SeriesTypography(quotes: .off, dash: .off)
    }

    var title: String {
        if let title = outline?.title, !title.isEmpty { return title }
        return folderName
    }

    /// Loads the folder again in the background. The chosen chapter stays
    /// only if it still exists, and is then read again.
    func reload() async {
        guard !isLoading else { return }
        isLoading = true
        defer { isLoading = false }
        let path = path
        let result = await Task.detached { Result(catching: { try loadSeries(path: path) }) }.value
        switch result {
        case .success(let outline):
            self.outline = outline
            loadError = nil
            outlineRevision += 1
            if let selection, chapter(selection.chapter) == nil {
                self.selection = nil
            } else {
                // The outline lists scenes only for chapters with more than one.
                if let selection, let number = selection.scene,
                    scene(number, of: selection.chapter) == nil
                        || (chapter(selection.chapter)?.scenes.count ?? 0) < 2
                {
                    self.selection?.scene = nil
                }
                loadChapter()
            }
        case .failure(let error):
            outline = nil
            loadError = seriesErrorText(error)
            selection = nil
        }
    }

    /// Reads the chosen chapter in the background; only the result for the
    /// latest choice counts.
    private func loadChapter() {
        chapterRequest += 1
        let request = chapterRequest
        guard let selection else {
            chapterState = .none
            return
        }
        chapterState = .loading
        let file = URL(fileURLWithPath: path, isDirectory: true)
            .appending(components: "baende", selection.chapter.bookFolder, "manuskript", selection.chapter.file)
        Task {
            let result = await Task.detached { Result(catching: { try Self.readChapter(at: file) }) }.value
            guard request == chapterRequest else { return }
            switch result {
            case .success(let read):
                chapterHadByteOrderMark = read.hadByteOrderMark
                chapterState = .text(read.text)
                chapterRevision += 1
            case .failure(let error):
                chapterState = .failed(error.localizedDescription)
            }
        }
    }

    /// The file as UTF-8 text without a byte order mark, and whether it had one.
    nonisolated static func readChapter(at file: URL) throws -> (text: String, hadByteOrderMark: Bool) {
        let data = try Data(contentsOf: file)
        // Exactly one byte order mark is cut off, as in the core; a second one
        // stays text. Decoded without Foundation, which would drop it as well.
        let hadByteOrderMark = data.starts(with: [0xEF, 0xBB, 0xBF])
        let body = hadByteOrderMark ? data.dropFirst(3) : data[...]
        guard let text = String(validating: body, as: UTF8.self) else {
            throw ChapterReadError.notUTF8
        }
        return (text, hadByteOrderMark)
    }

    /// Where the editor puts the cursor: at the start of the chosen scene as
    /// the outline knows it, without a scene at the start of the text.
    var cursor: UInt64 {
        guard let selection, let number = selection.scene,
            let scene = scene(number, of: selection.chapter)
        else { return 0 }
        // The core counts a byte order mark as one unit, the text has none.
        let mark: UInt64 = chapterHadByteOrderMark ? 1 : 0
        return scene.cursor >= mark ? scene.cursor - mark : 0
    }

    func scene(_ number: UInt32, of ref: ChapterRef) -> SceneOutline? {
        chapter(ref)?.scenes.first { $0.number == number }
    }

    func book(folder: String) -> BookOutline? {
        outline?.books.first { $0.folder == folder }
    }

    func chapter(_ ref: ChapterRef) -> ChapterOutline? {
        book(folder: ref.bookFolder)?.chapters.first { $0.file == ref.file }
    }
}

/// Why a chapter file has no text.
enum ChapterReadError: LocalizedError {
    case notUTF8

    var errorDescription: String? {
        switch self {
        case .notUTF8: String(localized: "Die Datei ist kein gültiger UTF-8-Text.")
        }
    }
}
