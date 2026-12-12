import Foundation

/// The courses of the figures of the series of the window. The rules are in
/// `FigureCourse.swift` and in the core; loading runs in the background.
extension SeriesSession {
    /// The courses as the files hold them now. The open chapter and the form
    /// of the almanac are saved first, so that what was typed counts; if the
    /// chapter cannot be saved, `saved` is false and the courses show the
    /// files as they are.
    func loadFigureCourses() async -> (saved: Bool, result: Result<[FigureCourse], TimelineProblem>) {
        let saved = await flush()
        await almanac.flush()
        let path = path
        let result = await Task.detached { Result { try AmiscaraWriter.loadFigureCourses(path: path) } }.value
        return (saved, result.mapError { TimelineProblem(text: seriesErrorText($0)) })
    }

    /// Whether a click can open `chapter` now: the outline still has it, and
    /// no reordering runs.
    func canJump(toChapter chapter: ChapterRef?) -> Bool {
        guard let chapter else { return false }
        return !isReordering && self.chapter(chapter) != nil
    }

    /// Chooses the chapter of an appearance in the outline and closes the
    /// sheet. Does nothing if the chapter is gone or a reordering runs.
    func jumpFromFigureCourse(to chapter: ChapterRef?) {
        guard canJump(toChapter: chapter), let target = FigureCourseLine.target(chapter: chapter) else { return }
        if selection?.chapter != target.chapter {
            selection = target
        }
        showsFigureCourse = false
        // From the almanac the chapter is shown in the writing screen.
        if screen != .writing { Task { await show(.writing) } }
    }
}

extension CourseAppearance {
    /// The chapter that tells it; `nil` if only a book or nothing is known.
    var chapter: ChapterRef? {
        guard let book = bookFolder, let file = chapterFile else { return nil }
        return ChapterRef(bookFolder: book, file: file)
    }
}

extension FigureCourse {
    /// Appearances in the books.
    var appearancesInBooks: Int {
        books.reduce(0) { $0 + $1.appearances.count }
    }

    var option: FigureCourseOption {
        FigureCourseOption(id: id, appearances: appearancesInBooks + elsewhere.count)
    }
}
