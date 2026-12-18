import Foundation

/// Why an export gave no file; the text for the author.
struct ExportProblem: Error, Equatable {
    let text: String
}

/// The export of a book or of one chapter for the series of the window. The
/// rules are in `ExportRules.swift` and in the core; the core makes the file
/// in the background and writes nothing, the sheet saves it where the author
/// wants it.
extension SeriesSession {
    /// The file of the export, after saving the open chapter and the form of
    /// the almanac, so that it holds what the window shows. `chapter` only
    /// for a manuscript of that chapter alone.
    func export(
        book: String, format: ExportFormat, layout: ExportLayout, chapter: ChapterRef?, author typed: String
    ) async -> Result<ExportedFile, ExportProblem> {
        if let problem = await saveFirst() { return .failure(ExportProblem(text: problem.text)) }
        let path = path
        let author = ExportDraft.author(typed)
        let file = chapter?.file
        let coreLayout: ManuscriptLayout = layout == .standard ? .standard : .normPage
        let result = await Task.detached {
            Result { () throws -> ExportedFile in
                switch format {
                case .manuscript:
                    try exportManuscript(
                        seriesPath: path, bookFolder: book, chapterFile: file, layout: coreLayout, author: author)
                case .ebook:
                    try exportEbook(seriesPath: path, bookFolder: book, author: author)
                }
            }
        }.value
        return result.mapError { ExportProblem(text: exportFailureText($0)) }
    }
}

/// The text of the core for a failed export.
func exportFailureText(_ error: Error) -> String {
    switch error {
    case ExportFailure.Series(let message), ExportFailure.Refused(let message):
        return message
    default:
        return error.localizedDescription
    }
}
