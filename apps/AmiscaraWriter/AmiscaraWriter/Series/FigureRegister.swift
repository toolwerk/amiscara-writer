import Foundation

/// Rules of the register of the figures: which figures the search keeps,
/// under which letter a figure stands and what the texts say. Foundation
/// only, so `scripts/app-logic-test.sh` tests them without the app; the core
/// says which chapters name a figure and in which order the figures stand
/// (`writer_model::register`).

enum FigureRegisterFilter {
    /// Whether a figure called `name` stays for the search `query`: always
    /// for an empty search, else if the name contains it, without regard to
    /// case and accents ("ode" finds "Öde").
    static func matches(name: String, query: String) -> Bool {
        let query = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return true }
        return name.range(of: query, options: [.caseInsensitive, .diacriticInsensitive]) != nil
    }

    /// The letter a figure called `name` stands under: its first letter in
    /// upper case without accents ("Ä" under "A", "ß" under "S"), "#" for a
    /// name that does not begin with a letter.
    static func letter(of name: String) -> String {
        guard let first = name.trimmingCharacters(in: .whitespacesAndNewlines).first, first.isLetter else {
            return "#"
        }
        let folded = String(first).folding(options: [.diacriticInsensitive, .caseInsensitive], locale: german)
        return String(folded.uppercased().prefix(1))
    }

    private static let german = Locale(identifier: "de_DE")

    /// `items` in groups under their letter, in the order they come; the
    /// core has sorted them already. An item whose letter had a group before
    /// joins it, so every letter stands once.
    static func sections<Item>(_ items: [Item], name: (Item) -> String) -> [(letter: String, items: [Item])] {
        var sections: [(letter: String, items: [Item])] = []
        var at: [String: Int] = [:]
        for item in items {
            let letter = letter(of: name(item))
            if let index = at[letter] {
                sections[index].items.append(item)
            } else {
                at[letter] = sections.count
                sections.append((letter, [item]))
            }
        }
        return sections
    }
}

/// Texts of the register that need no app.
enum FigureRegisterText {
    /// The line at the top, e.g. "42 Figuren, 31 mit Erwähnung".
    static func summary(figures: Int, withMentions: Int) -> String {
        let all = figures == 1 ? String(localized: "1 Figur") : String(localized: "\(figures) Figuren")
        return all + ", " + String(localized: "\(withMentions) mit Erwähnung")
    }

    /// How often a figure is mentioned: "1 Stelle", "12 Stellen" or
    /// "keine Erwähnung".
    static func count(_ mentions: Int) -> String {
        switch mentions {
        case ...0: String(localized: "keine Erwähnung")
        case 1: String(localized: "1 Stelle")
        default: String(localized: "\(mentions) Stellen")
        }
    }

    /// A chapter with the number of its places, e.g. "Der Antrag (12)".
    static func chapter(name: String, mentions: Int) -> String {
        "\(name) (\(mentions))"
    }

    /// A book, e.g. "Band 1 - Das Amt"; without a title only the label.
    static func book(label: String, title: String) -> String {
        title.isEmpty ? label : "\(label) - \(title)"
    }
}
