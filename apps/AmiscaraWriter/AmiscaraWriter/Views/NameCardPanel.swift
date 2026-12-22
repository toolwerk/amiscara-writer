import SwiftUI

/// The card of the name under the cursor, beside the text: name and kind of
/// the entry, whether it is a draft, at the date of the scene the age and the
/// values of the history, its filled fields and the start of its text. For a suggestion every entry it may mean. The card stays while the
/// author writes on, until the cursor comes to another name. At a new name,
/// one the almanac does not know, it offers to add it as a draft.
struct NameCardPanel: View {
    let session: SeriesSession

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Karteikarte")
                    .font(.headline)
                Spacer()
            }
            .padding(12)
            Divider()
            content
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    @ViewBuilder private var content: some View {
        let cards = session.names.shown
        if let new = session.names.shownNew, cards.isEmpty {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    NewNameView(session: session, new: new)
                    notice
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        } else if cards.isEmpty, session.names.notice != nil || session.names.creating != nil {
            VStack(alignment: .leading, spacing: 12) {
                notice
            }
            .padding(12)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } else if cards.isEmpty {
            Text("Cursor auf einen markierten Namen setzen")
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .padding(24)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if !session.names.shownCertain {
                        Label(
                            cards.count > 1
                                ? String(localized: "Vorschlag: \(cards.count) mögliche Einträge")
                                : String(localized: "Vorschlag"),
                            systemImage: "questionmark.circle"
                        )
                        .foregroundStyle(.secondary)
                    }
                    if session.names.shownConfirmed {
                        Label("Bestätigt", systemImage: "checkmark.circle")
                            .foregroundStyle(.secondary)
                    }
                    ForEach(Array(cards.enumerated()), id: \.element.key) { index, card in
                        if index > 0 { Divider() }
                        NameCardView(card: card, stand: session.names.stand(of: card))
                        if canDecide {
                            Button("Gemeint") { session.decideName(key: card.key) }
                                .help("In der Reihe merken, dass an dieser Stelle dieser Eintrag gemeint ist (pruefung/erwaehnungen.yml)")
                                .disabled(session.names.deciding)
                        }
                    }
                    decisionChoices
                    notice
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }
}

extension NameCardPanel {
    /// Whether the cards are those of a suggestion the author can decide about.
    fileprivate var canDecide: Bool {
        session.names.shownPlace != nil && !session.names.shownConfirmed && !session.names.shownCertain
    }

    /// "Keiner gemeint" at a suggestion, "Entscheidung zurücknehmen" at a
    /// place confirmed before.
    @ViewBuilder fileprivate var decisionChoices: some View {
        if canDecide {
            Button("Keiner gemeint") { session.decideName(key: nil) }
                .help("In der Reihe merken, dass an dieser Stelle kein Eintrag gemeint ist")
                .disabled(session.names.deciding)
        } else if session.names.shownConfirmed {
            Button("Entscheidung zurücknehmen") { session.forgetNameDecision() }
                .help("Die Stelle ist danach wieder ein Vorschlag")
                .disabled(session.names.deciding)
        }
    }

    /// What is being added and why the last step with a new name failed.
    @ViewBuilder fileprivate var notice: some View {
        if let creating = session.names.creating {
            HStack(spacing: 8) {
                ProgressView()
                    .controlSize(.small)
                Text("„\(creating)“ wird angelegt …")
                    .foregroundStyle(.secondary)
            }
        }
        if let notice = session.names.notice {
            Label {
                Text(verbatim: notice)
                    .fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image(systemName: "exclamationmark.triangle")
            }
            .foregroundStyle(.secondary)
        }
    }
}

/// A new name: "Neuer Name", the name, and the ways to add it to the almanac
/// as a draft, the kind it is offered as first in front; or to ignore it, if
/// it is a single word.
private struct NewNameView: View {
    let session: SeriesSession
    let new: NewName

    private var first: EntryType { new.kind == .place ? .place : .figure }
    private var second: EntryType { new.kind == .place ? .figure : .place }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Neuer Name")
                .foregroundStyle(.secondary)
            Text(verbatim: new.name)
                .font(.title3.weight(.semibold))
                .textSelection(.enabled)
            button(first)
                .buttonStyle(.borderedProminent)
            button(second)
            HStack {
                Menu("Andere Art") {
                    ForEach(others, id: \.self) { kind in
                        Button(kind.label) { session.createName(new.name, kind: kind) }
                    }
                }
                .fixedSize()
                if !new.name.contains(" ") {
                    Button("Ignorieren") { session.ignoreName(new.name) }
                        .help("Writer bietet das Wort in dieser Reihe nicht mehr als neuen Namen an (erwaehnungen.ignoriert in reihe.yml)")
                }
            }
        }
        .disabled(session.names.creating != nil || session.names.awaitsCard)
    }

    private var others: [EntryType] {
        session.almanac.forms.map(\.kind).filter { $0 != first && $0 != second }
    }

    private func button(_ kind: EntryType) -> some View {
        Button {
            session.createName(new.name, kind: kind)
        } label: {
            HStack {
                Text(kind == .place ? "Als Ort anlegen" : "Als Figur anlegen")
                Spacer()
                Text(verbatim: kind == .place ? "⌃⌥⌘N" : "⌃⌘N")
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity)
        }
        .help("Legt den Namen als Entwurf im Almanach an, der Almanach-Bildschirm bleibt zu")
    }
}

/// One card of an entry, with its stand at the date of the scene if it has one.
private struct NameCardView: View {
    let card: NameCard
    let stand: NameCardStand?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: card.name)
                    .font(.title3.weight(.semibold))
                    .textSelection(.enabled)
                Spacer()
                Text(verbatim: card.kind)
                    .foregroundStyle(.secondary)
            }
            if card.draft {
                Text("Entwurf")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let stand {
                StandView(stand: stand)
                Divider()
            }
            if !card.fields.isEmpty {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 4) {
                    ForEach(Array(card.fields.enumerated()), id: \.offset) { _, field in
                        GridRow {
                            Text(verbatim: field.label)
                                .foregroundStyle(.secondary)
                            Text(verbatim: field.value)
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
            if let summary = card.summary {
                Text(verbatim: summary)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

/// "Stand am …", the age and the values of the history at the date of the
/// scene; values that may not hold then are marked "(unsicher)".
private struct StandView: View {
    let stand: NameCardStand

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Stand am \(stand.date)")
                .foregroundStyle(.secondary)
            if let age = stand.age {
                Text(verbatim: age)
                    .textSelection(.enabled)
            }
            if !stand.states.isEmpty {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 4) {
                    ForEach(Array(stand.states.enumerated()), id: \.offset) { _, state in
                        GridRow {
                            Text(verbatim: state.statement)
                                .foregroundStyle(.secondary)
                            Text(verbatim: NameMarks.valueText(state))
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
        }
    }
}
