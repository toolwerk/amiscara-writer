import SwiftUI

/// The card of the name under the cursor, beside the text: name and kind of
/// the entry, whether it is a draft, its filled fields and the start of its
/// text. For a suggestion every entry it may mean. The card stays while the
/// author writes on, until the cursor comes to another name.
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
        if cards.isEmpty {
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
                    ForEach(Array(cards.enumerated()), id: \.element.key) { index, card in
                        if index > 0 { Divider() }
                        NameCardView(card: card)
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }
}

/// One card of an entry.
private struct NameCardView: View {
    let card: NameCard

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
