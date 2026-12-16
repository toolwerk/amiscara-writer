import Foundation

/// German labels of the outline, values as in `docs/format.md`.
extension BookOutline {
    /// "<band> <titel>"; without `band.yml` the folder name.
    var label: String {
        guard let title else { return folder }
        guard let number, !number.isEmpty else { return title }
        return "\(number) \(title)"
    }
}

extension ChapterOutline {
    /// Whether the outline shows its scenes as rows of their own.
    var listsScenes: Bool {
        OutlineSelection.listsScenes(sceneCount: scenes.count)
    }

    /// "<nummer> <titel>"; without number only the title, without title
    /// the file name.
    var label: String {
        let name = (title?.isEmpty == false ? title : nil) ?? file
        guard let number, !number.isEmpty else { return name }
        return "\(number) \(name)"
    }
}

extension SceneOutline {
    /// "<nummer>. <erste Worte>".
    var label: String {
        "\(number). \(opening)"
    }
}

extension ChapterStage {
    var label: String {
        switch self {
        case .sketch: String(localized: "Skizze")
        case .draft: String(localized: "Rohfassung")
        case .revised: String(localized: "Überarbeitet")
        case .final: String(localized: "Final")
        }
    }
}

extension BookStatus {
    var label: String {
        switch self {
        case .idea: String(localized: "Idee")
        case .planning: String(localized: "Planung")
        case .writing: String(localized: "In Schreibung")
        case .draft: String(localized: "Rohfassung")
        case .revision: String(localized: "Überarbeitung")
        case .finished: String(localized: "Abgeschlossen")
        case .other(let value): value
        }
    }
}
