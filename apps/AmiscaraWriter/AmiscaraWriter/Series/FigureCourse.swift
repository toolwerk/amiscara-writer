import Foundation

/// Rules of the course of a figure through the books: where the points of
/// its appearances lie on the line, which figure the sheet asks for and what
/// the texts say. Foundation only, so `scripts/app-logic-test.sh` tests them
/// without the app; the core says where a figure appears, what holds for
/// it in a book and which figure is shown (`writer_model::course`).

enum FigureCourseLine {
    /// Where the points of `count` appearances lie on the part of the line
    /// that belongs to one book, as shares 0...1 from left to right: evenly,
    /// with half a step to both edges, so the points of two books next to
    /// each other keep their distance. Empty without appearances.
    static func positions(count: Int) -> [Double] {
        guard count > 0 else { return [] }
        return (0..<count).map { (Double($0) + 0.5) / Double(count) }
    }

    /// What a click on an appearance told in `chapter` chooses in the
    /// outline: the chapter, no scene. `nil` if only a book or nothing is
    /// known.
    static func target(chapter: ChapterRef?) -> OutlineSelection? {
        chapter.map { OutlineSelection(chapter: $0, scene: nil) }
    }
}

/// What the sheet asks the core for.
struct FigureCourseRequest: Hashable, Sendable {
    /// Counts the loads of the outline; a new one asks again.
    var revision: Int
    /// Id of the figure the author chose; `nil` until they choose one, then
    /// the core shows the first figure with an appearance.
    var figure: String?

    /// The figure to ask for: the one chosen, else the one shown, so a load
    /// after a change of the files keeps the figure.
    static func figure(chosen: String?, shown: String?) -> String? {
        chosen ?? shown
    }
}

/// Texts of the course that need no app.
enum FigureCourseText {
    /// The line under the name: how often the figure appears and in how many
    /// of the books, e.g. "3 Auftritte in 1 von 3 Bänden, dazu 1 ohne Band".
    /// `inBooks` counts the appearances in books, `elsewhere` those beside;
    /// `mentionedOnly` of those in books are chapters that only mention the
    /// figure, e.g. "3 Auftritte in 1 von 3 Bänden, davon 1 nur erwähnt".
    static func summary(inBooks: Int, elsewhere: Int, booksWith: Int, books: Int, mentionedOnly: Int = 0) -> String {
        guard inBooks > 0 || elsewhere > 0 else { return String(localized: "Kein Auftritt") }
        var text: String
        if inBooks == 0 {
            text = String(localized: "Kein Auftritt in einem Band")
        } else {
            let count = inBooks == 1 ? String(localized: "1 Auftritt") : String(localized: "\(inBooks) Auftritte")
            let among = books == 1
                ? String(localized: "in \(booksWith) von 1 Band")
                : String(localized: "in \(booksWith) von \(books) Bänden")
            text = count + " " + among
            if mentionedOnly > 0 { text += ", " + String(localized: "davon \(mentionedOnly) nur erwähnt") }
        }
        if elsewhere > 0 { text += ", " + String(localized: "dazu \(elsewhere) ohne Band") }
        return text
    }

    /// A state at the start of a book, e.g. "Beruf: Lotsin"; one that does
    /// not hold for sure says so.
    static func state(statement: String, value: String, certain: Bool) -> String {
        let text = "\(statement): \(value)"
        return certain ? text : text + " " + String(localized: "(unsicher)")
    }

    /// A line of the history that falls into a book, e.g.
    /// "am Band 1: Alter: 35" or "ab 2026-06-10: Wohnort: Turm".
    static func line(at: Bool, start: String, statement: String, value: String) -> String {
        "\(at ? "am" : "ab") \(start): \(statement): \(value)"
    }

    /// What the pointer over a state or line shows: since when it holds and
    /// its source, one per line; an empty part is left out.
    static func origin(at: Bool, start: String, source: String?) -> String {
        var parts: [String] = []
        if !start.isEmpty { parts.append("\(at ? "am" : "ab") \(start)") }
        if let source, !source.isEmpty { parts.append(String(localized: "Quelle: \(source)")) }
        return parts.joined(separator: "\n")
    }
}
