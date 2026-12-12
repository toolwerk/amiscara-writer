import Foundation

/// German labels of the almanac, values as in `docs/format.md`.
extension EntryType {
    /// Name of the kind for one entry.
    var label: String {
        switch self {
        case .figure: String(localized: "Figur")
        case .place: String(localized: "Ort")
        case .item: String(localized: "Gegenstand")
        case .group: String(localized: "Gruppe")
        case .term: String(localized: "Begriff")
        case .event: String(localized: "Ereignis")
        case .rule: String(localized: "Regel")
        case .thread: String(localized: "Strang")
        }
    }

    /// Name of the kind for its list.
    var pluralLabel: String {
        switch self {
        case .figure: String(localized: "Figuren")
        case .place: String(localized: "Orte")
        case .item: String(localized: "Gegenstände")
        case .group: String(localized: "Gruppen")
        case .term: String(localized: "Begriffe")
        case .event: String(localized: "Ereignisse")
        case .rule: String(localized: "Regeln")
        case .thread: String(localized: "Stränge")
        }
    }
}

extension EntryRelation {
    /// How the two entries are related: the label of the field that names
    /// the other one, or that a wiki-link in the text does.
    var detail: String {
        field ?? String(localized: "im Text")
    }
}
