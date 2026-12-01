import Foundation
import Observation

/// A chapter in the outline: folder of its book under `baende/` and file
/// name in `manuskript/`.
struct ChapterRef: Hashable, Sendable {
    let bookFolder: String
    let file: String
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
    var selection: ChapterRef? {
        didSet {
            if selection != oldValue { loadChapter() }
        }
    }
    private(set) var chapterState: ChapterState = .none
    /// Counts every text read into `chapterState`, also the same text again.
    private(set) var chapterRevision = 0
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
            if let selection, chapter(selection) == nil {
                self.selection = nil
            } else {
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
            .appending(components: "baende", selection.bookFolder, "manuskript", selection.file)
        Task {
            let result = await Task.detached { Result(catching: { try Self.readChapter(at: file) }) }.value
            guard request == chapterRequest else { return }
            switch result {
            case .success(let text):
                chapterState = .text(text)
                chapterRevision += 1
            case .failure(let error):
                chapterState = .failed(error.localizedDescription)
            }
        }
    }

    /// The file as UTF-8 text without a byte order mark.
    nonisolated static func readChapter(at file: URL) throws -> String {
        let data = try Data(contentsOf: file)
        guard var text = String(data: data, encoding: .utf8) else {
            throw ChapterReadError.notUTF8
        }
        if text.unicodeScalars.first == "\u{FEFF}" { text.unicodeScalars.removeFirst() }
        return text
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
