import Foundation
import Observation

/// A chapter in the outline: folder of its book under `baende/` and file
/// name in `manuskript/`.
struct ChapterRef: Hashable, Sendable {
    let bookFolder: String
    let file: String
}

/// The state of one series window: the outline from the core, the message
/// if the folder no longer loads, and the chosen chapter.
@MainActor
@Observable
final class SeriesSession {
    let path: String
    private(set) var outline: SeriesOutline?
    /// The text of the core if the last load failed.
    private(set) var loadError: String?
    private(set) var isLoading = false
    var selection: ChapterRef?

    init(path: String) {
        self.path = path
    }

    /// Name of the series folder, the title until the outline is there.
    var folderName: String {
        URL(fileURLWithPath: path).lastPathComponent
    }

    var title: String {
        if let title = outline?.title, !title.isEmpty { return title }
        return folderName
    }

    /// Loads the folder again in the background. The chosen chapter stays
    /// only if it still exists.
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
            if let selection, chapter(selection) == nil {
                self.selection = nil
            }
        case .failure(let error):
            outline = nil
            loadError = seriesErrorText(error)
            selection = nil
        }
    }

    func book(folder: String) -> BookOutline? {
        outline?.books.first { $0.folder == folder }
    }

    func chapter(_ ref: ChapterRef) -> ChapterOutline? {
        book(folder: ref.bookFolder)?.chapters.first { $0.file == ref.file }
    }
}
