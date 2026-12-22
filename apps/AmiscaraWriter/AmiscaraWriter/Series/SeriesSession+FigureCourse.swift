import Foundation

/// The course of a figure of the series of the window. The rules are in
/// `FigureCourse.swift` and in the core; loading runs in the background.
extension SeriesSession {
    /// The figures and the course of `figure` as the files hold them now;
    /// without one the core chooses. The open chapter and the form of the
    /// almanac are saved first, so that what was typed counts; if the chapter
    /// cannot be saved, `saved` is false and the course shows the files as
    /// they are.
    ///
    /// Without `waiting` a build of the index of the mentions is not waited
    /// for: the course comes at once with what the index holds and says so
    /// in `mentionsPending`; a load with `waiting` brings the rest.
    func loadFigureCourse(figure: String?, waiting: Bool = true) async
        -> (saved: Bool, result: Result<FigureCourses, TimelineProblem>) {
        let saved = await flush()
        await almanac.flush()
        let path = path
        let result = await Task.detached {
            Result {
                waiting
                    ? try AmiscaraWriter.loadFigureCourse(path: path, figure: figure)
                    : try loadFigureCourseAtOnce(path: path, figure: figure)
            }
        }.value
        return (saved, result.mapError { TimelineProblem(text: seriesErrorText($0)) })
    }

    /// Chooses the chapter of an appearance in the outline and closes the
    /// sheet. Does nothing if the chapter is gone or a reordering runs.
    func jumpFromFigureCourse(to chapter: ChapterRef?) {
        if jump(to: FigureCourseLine.target(chapter: chapter)) { showsFigureCourse = false }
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

    /// Chapters in the books that only mention the figure.
    var mentionedOnlyInBooks: Int {
        books.reduce(0) { $0 + $1.appearances.count(where: \.mentionedOnly) }
    }

    /// The line of the history at `index`; `nil` for an index the core did
    /// not pass a line for.
    func line(_ index: UInt32) -> CourseLine? {
        Int(index) < lines.count ? lines[Int(index)] : nil
    }
}
