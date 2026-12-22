import AppKit
import SwiftUI

/// The list of findings beside the text: lets the author choose the part of
/// the series and the checks for a run, runs them, shows every
/// finding with the check it comes from, its place and the proposal, and
/// offers to accept the proposal, to set the finding aside or to mark it as
/// intended. A click on a finding in a chapter shows the chapter at its line,
/// one in an entry of the almanac shows the entry with the finding.
struct FindingsPanel: View {
    let session: SeriesSession
    @Bindable var review: FindingsReview

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            content
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        // The chapter was closed or the book is gone: the choice stays with
        // what holds instead, also once another chapter is opened.
        .onChange(of: review.scope, initial: true) { review.chosenScope = review.scope }
    }

    @ViewBuilder private var header: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Fundliste")
                    .font(.headline)
                Spacer()
                if review.isRunning || review.isActing {
                    ProgressView().controlSize(.small)
                }
            }
            runChoice
            if review.phase != .never {
                if case .failed = review.phase {} else if let last = review.lastRun {
                    Text(verbatim: last.run.text(
                        scopeName: name(of: last.run.scope), all: review.allChecks, finished: last.finished))
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack {
                    Text(openSummary)
                        .foregroundStyle(.secondary)
                    Spacer()
                    if review.list.origins.count > 1 {
                        Picker("Herkunft", selection: $review.origin) {
                            Text("Alle").tag(String?.none)
                            ForEach(review.list.origins, id: \.self) { origin in
                                Text(origin).tag(String?.some(origin))
                            }
                        }
                        .labelsHidden()
                        .fixedSize()
                    }
                }
                Toggle("Erledigte zeigen", isOn: $review.showsDone)
                    .help("Auch gewollte und verworfene Funde zeigen")
            }
            if let note = review.note {
                notice(note, symbol: "exclamationmark.triangle.fill", color: .orange)
            }
            if review.list.hasStaleFindings {
                notice(
                    String(localized: "Seit der Prüfung wurde Text geändert. Zeilen und Markierungen stimmen erst nach erneutem Prüfen wieder."),
                    symbol: "clock.arrow.circlepath", color: .secondary)
            }
            if review.unsavedEntry {
                notice(
                    String(localized: "Der Eintrag im Almanach war nicht gesichert. Geprüft wurde der Stand seiner Datei."),
                    symbol: "exclamationmark.triangle.fill", color: .orange)
            }
            if let error = review.actionError {
                notice(error, symbol: "exclamationmark.circle.fill", color: .red)
            }
        }
        .padding(12)
    }

    /// What the next run checks, and its button.
    @ViewBuilder private var runChoice: some View {
        Picker("Umfang", selection: Binding(get: { review.scope }, set: { review.chosenScope = $0 })) {
            ForEach(choices, id: \.scope) { choice in
                Text(verbatim: choice.name).tag(choice.scope)
            }
        }
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 100), alignment: .leading)], alignment: .leading, spacing: 4) {
            ForEach(review.allChecks, id: \.id) { check in
                Toggle(isOn: chosen(check)) { Text(verbatim: check.label) }
                    .toggleStyle(.checkbox)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Prüfungen")
        HStack {
            Spacer()
            Button("Prüfen") {
                Task { await review.run() }
            }
            .disabled(!review.canRun)
            .help("Mit dem gewählten Umfang prüfen")
        }
    }

    private var choices: [RunScopeChoice] {
        FindingRun.choices(
            books: (session.outline?.books ?? []).map { ($0.folder, bookName($0)) },
            openChapter: (session.selection?.chapter).map { ($0, chapterName($0)) })
    }

    private func chosen(_ check: RunCheck) -> Binding<Bool> {
        Binding(
            get: { review.checks.contains(check.id) },
            set: { on in
                if on { review.checks.insert(check.id) } else { review.checks.remove(check.id) }
            })
    }

    private func bookName(_ book: BookOutline) -> String {
        FindingRun.bookName(number: book.number, title: book.title, folder: book.folder)
    }

    private func chapterName(_ chapter: ChapterRef) -> String {
        session.chapter(chapter)?.label ?? chapter.file
    }

    private func name(of scope: RunScope) -> String {
        switch scope {
        case .series: FindingRun.seriesName
        case .book(let folder): session.book(folder: folder).map(bookName) ?? folder
        case .chapter(let chapter): chapterName(chapter)
        }
    }

    @ViewBuilder private var content: some View {
        switch review.phase {
        case .never:
            empty("Noch nicht geprüft", detail: String(localized: "„Prüfen“ sucht mit den gewählten Prüfungen hier: \(name(of: review.scope))."))
        case .failed(let reason):
            empty("Reihe nicht geprüft", detail: reason)
        case .running where review.list.items.isEmpty:
            empty("Prüfung läuft …", detail: nil)
        case .running, .done:
            let visible = review.visible
            if visible.isEmpty {
                empty(
                    review.list.items.isEmpty ? "Keine Funde" : "Keine offenen Funde",
                    detail: review.list.items.isEmpty ? nil : "„Erledigte zeigen“ blendet gewollte und verworfene Funde ein.")
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(visible) { item in
                            FindingRow(
                                item: item, state: review.list.state(of: item),
                                place: place(of: item), busy: review.isRunning || review.isActing,
                                open: open(item),
                                openHelp: item.chapter == nil
                                    ? String(localized: "Eintrag im Almanach zeigen")
                                    : String(localized: "Kapitel an dieser Zeile zeigen"),
                                reveal: { reveal(item) },
                                accept: { Task { await review.accept(item) } },
                                dismiss: { review.dismiss(item) },
                                restore: { review.restore(item) },
                                setIntended: { intended in Task { await review.setIntended(item, intended) } },
                                decide: { key in Task { await review.decideMention(item, key: key) } },
                                forgetDecision: { Task { await review.forgetMention(item) } })
                            Divider()
                        }
                    }
                }
            }
        }
    }

    private var openSummary: String {
        let count = review.list.openCount
        return count == 1 ? String(localized: "1 offener Fund") : String(localized: "\(count) offene Funde")
    }

    /// The label of the chapter as in the outline or the name of the entry,
    /// else the path, with the line.
    private func place(of item: FindingItem) -> String {
        let name = item.chapter.flatMap { session.chapter($0)?.label }
            ?? (item.chapter == nil ? session.entry(atPath: item.path)?.name : nil)
            ?? item.path
        return FindingList.place(name: name, line: item.line)
    }

    /// Shows the place of `item` in its own screen; `nil` for a file without one.
    private func open(_ item: FindingItem) -> (() -> Void)? {
        if let chapter = item.chapter {
            return { Task { await session.show(chapter: chapter, line: item.line) } }
        }
        guard session.isEntryFile(item.path) else { return nil }
        return {
            Task {
                await session.show(
                    entryAt: item.path, line: item.line, anchor: item.anchor, message: item.message,
                    excerpt: item.excerpt)
            }
        }
    }

    private func reveal(_ item: FindingItem) {
        let url = URL(fileURLWithPath: session.path, isDirectory: true).appending(path: item.path)
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    private func notice(_ text: String, symbol: String, color: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Image(systemName: symbol)
                .foregroundStyle(color)
            Text(text)
                .font(.callout)
                .textSelection(.enabled)
        }
    }

    private func empty(_ title: LocalizedStringKey, detail: String?) -> some View {
        VStack(spacing: 8) {
            Text(title)
                .font(.title3)
            if let detail {
                Text(detail)
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// One finding: origin, place, excerpt, message, proposal and the choices.
private struct FindingRow: View {
    let item: FindingItem
    let state: FindingState
    let place: String
    let busy: Bool
    /// Shows the chapter at the line or the entry in the almanac; `nil` for
    /// a file without a screen of its own.
    let open: (() -> Void)?
    let openHelp: String
    let reveal: () -> Void
    let accept: () -> Void
    let dismiss: () -> Void
    let restore: () -> Void
    let setIntended: (Bool) -> Void
    /// A finding of the check "Erwähnungen": the entry meant, `nil` for none.
    let decide: (String?) -> Void
    /// A decision without its place: removes it.
    let forgetDecision: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(item.origin.uppercased())
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                switch state {
                case .open: EmptyView()
                case .intended: stateLabel("Gewollt")
                case .dismissed: stateLabel("Verworfen")
                }
            }
            placeLine
            if let excerpt = item.excerpt, !excerpt.isEmpty {
                Text(verbatim: "„\(excerpt)“")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
            Text(verbatim: item.message)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            if let proposal = item.proposal {
                Text("Vorschlag: \(proposal.text)")
                    .font(.callout)
            } else if item.mention != nil {
                EmptyView()
            } else {
                Text("Kein Vorschlag")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            choices
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .opacity(state == .open ? 1 : 0.6)
    }

    @ViewBuilder private var placeLine: some View {
        if let open {
            Button(action: open) {
                Text(verbatim: place)
                    .font(.callout.weight(.medium))
                    .multilineTextAlignment(.leading)
            }
            .buttonStyle(.link)
            .help(Text(verbatim: openHelp))
        } else {
            Text(verbatim: place)
                .font(.callout.weight(.medium))
                .textSelection(.enabled)
        }
    }

    @ViewBuilder private var choices: some View {
        HStack {
            if let mention = item.mention {
                mentionChoices(mention)
            } else {
                findingChoices
            }
            if open == nil {
                Button("Datei zeigen", action: reveal)
                    .help("Die Datei im Finder zeigen")
            }
        }
        .controlSize(.small)
        .disabled(busy)
    }

    /// A suggestion of the recognition: which entry is meant, kept in
    /// `pruefung/erwaehnungen.yml`; a decision without its place can go.
    @ViewBuilder private func mentionChoices(_ mention: FindingMentionChoice) -> some View {
        if mention.isOrphan {
            Button("Entfernen", action: forgetDecision)
                .help("Die Entscheidung aus pruefung/erwaehnungen.yml entfernen")
        } else {
            Menu("Bestätigen") {
                ForEach(mention.candidates, id: \.key) { candidate in
                    Button(candidate.name) { decide(candidate.key) }
                }
            }
            .fixedSize()
            .help("In der Reihe merken, welcher Eintrag hier gemeint ist")
            Button("Verwerfen") { decide(nil) }
                .help("In der Reihe merken, dass hier kein Eintrag gemeint ist")
        }
    }

    @ViewBuilder private var findingChoices: some View {
        // Why the decisions cannot be read: nothing to decide, only to set aside.
        if item.key.kind == "erwaehnung-ohne-stelle" {
            if state == .dismissed {
                Button("Zurücknehmen", action: restore)
            } else {
                Button("Verwerfen", action: dismiss)
                    .help("Ausblenden, solange das Fenster offen ist")
            }
        } else {
            standardChoices
        }
    }

    @ViewBuilder private var standardChoices: some View {
        switch state {
        case .open:
            if item.proposal != nil {
                Button("Annehmen", action: accept)
                    .help("Den Vorschlag in die Datei schreiben")
            }
            Button("Verwerfen", action: dismiss)
                .help("Ausblenden, solange das Fenster offen ist")
            Button("Gewollt") { setIntended(true) }
                .help("In der Reihe merken, dass diese Stelle so gewollt ist")
        case .intended:
            Button("Zurücknehmen") { setIntended(false) }
        case .dismissed:
            Button("Zurücknehmen", action: restore)
            Button("Gewollt") { setIntended(true) }
        }
    }

    private func stateLabel(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .font(.caption2)
            .foregroundStyle(.secondary)
    }
}
