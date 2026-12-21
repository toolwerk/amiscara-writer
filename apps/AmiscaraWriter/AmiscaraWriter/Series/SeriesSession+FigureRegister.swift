import Foundation

/// The register of the figures of the series of the window. The rules are in
/// `FigureRegister.swift` and in the core; loading runs in the background.
extension SeriesSession {
    /// The register as the files hold them now. The open chapter and the
    /// form of the almanac are saved first, so that what was typed counts; if
    /// the chapter cannot be saved, `saved` is false and the register shows
    /// the files as they are.
    func loadFigureRegister() async -> (saved: Bool, result: Result<FigureRegister, TimelineProblem>) {
        let saved = await flush()
        await almanac.flush()
        let path = path
        let result = await Task.detached {
            Result { try AmiscaraWriter.loadFigureRegister(path: path) }
        }.value
        return (saved, result.mapError { TimelineProblem(text: seriesErrorText($0)) })
    }

    /// The files of the chapters of the book in `folder` a click can open
    /// now; empty while a reordering runs or if the outline lacks the book.
    func jumpableChapters(inBook folder: String) -> Set<String> {
        guard !isReordering, let book = book(folder: folder) else { return [] }
        return Set(book.chapters.map(\.file))
    }

    /// Chooses `chapter` in the outline and closes the sheet. Does nothing if
    /// the chapter is gone or a reordering runs.
    func jumpFromFigureRegister(to chapter: ChapterRef) {
        if jump(to: FigureCourseLine.target(chapter: chapter)) { showsFigureRegister = false }
    }
}
