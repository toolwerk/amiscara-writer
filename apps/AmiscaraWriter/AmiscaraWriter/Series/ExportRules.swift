import Foundation

/// Rules of the sheet "Exportieren": which book it starts with, when it
/// offers the chosen chapter alone, how the name of the author is taken.
/// Foundation only, so `scripts/app-logic-test.sh` tests them without the
/// app; `SeriesSession+Export.swift` and `ExportSheet.swift` carry them out.

/// What the export makes of a book.
enum ExportFormat: String, CaseIterable, Hashable, Sendable {
    /// The manuscript for publishers and editors, as RTF.
    case manuscript
    /// The e-book, as EPUB; only of a whole book.
    case ebook

    /// The extension of the file the core makes.
    var fileExtension: String {
        switch self {
        case .manuscript: "rtf"
        case .ebook: "epub"
        }
    }
}

/// The layout of a manuscript.
enum ExportLayout: String, CaseIterable, Hashable, Sendable {
    /// 30 lines of at most 60 characters.
    case normPage
    /// Double-spaced.
    case standard
}

enum ExportDraft {
    /// Where the app keeps the name of the author for the next export, in its
    /// own preferences on the Mac and never in the series.
    static let authorKey = "export.autor"

    /// The name as typed, ready for the core: without blanks around it,
    /// `nil` if nothing is left.
    static func author(_ typed: String) -> String? {
        let name = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        return name.isEmpty ? nil : name
    }

    /// The book the sheet starts with: the one of the chosen chapter if the
    /// series has it, else the first; `nil` without books.
    static func defaultBook(selection: OutlineSelection?, books: [String]) -> String? {
        if let folder = selection?.chapter.bookFolder, books.contains(folder) { return folder }
        return books.first
    }

    /// The chapter the sheet may offer alone: the chosen one, only for a
    /// manuscript and only if it lies in `book`.
    static func chapter(for format: ExportFormat, book: String?, selection: OutlineSelection?) -> ChapterRef? {
        guard format == .manuscript, let chapter = selection?.chapter, chapter.bookFolder == book else { return nil }
        return chapter
    }
}
