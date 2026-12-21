import AppKit
import SwiftUI

/// The settings window (⌘,) with the tabs "Schreiben", "Typografie",
/// "Kalender" and "Ordner".
///
/// "Schreiben" and "Ordner" hold for this Mac and are kept in the user
/// defaults, never in the folder of a series. "Typografie" and "Kalender"
/// belong to one open series and are written to its `reihe.yml`
/// (`SeriesSettingsModel`). The rules are in `SettingsRules`.
struct SettingsView: View {
    let library: SeriesLibrary
    @State private var model: SeriesSettingsModel
    /// The series of the tabs "Typografie" and "Kalender".
    @State private var chosen: String?

    init(library: SeriesLibrary) {
        self.library = library
        _model = State(initialValue: SeriesSettingsModel(library: library))
    }

    var body: some View {
        TabView {
            Tab("Schreiben", systemImage: "pencil.line") {
                WritingSettingsPane()
            }
            Tab("Typografie", systemImage: "textformat") {
                SeriesSettingsPane(library: library, model: model, chosen: $chosen) {
                    TypographyFields(model: model)
                }
            }
            Tab("Kalender", systemImage: "calendar") {
                SeriesSettingsPane(library: library, model: model, chosen: $chosen) {
                    CalendarFields(model: model)
                }
            }
            Tab("Ordner", systemImage: "folder") {
                FolderSettingsPane(library: library)
            }
        }
        .frame(width: 560)
        .frame(minHeight: 320)
        .task(id: selection) {
            chosen = selection
            await model.show(path: selection)
        }
        // The file may have changed while another app was in front.
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            Task { await model.load() }
        }
    }

    private var selection: String? {
        SettingsRules.selection(current: chosen, open: library.openSeries)
    }
}

/// "Schreiben": the writing modes, the same values as in the view menu
/// (`WritingModeCommands`).
private struct WritingSettingsPane: View {
    @AppStorage(WritingMode.focusKey) private var focusRaw = FocusMode.off.rawValue
    @AppStorage(WritingMode.typewriterKey) private var typewriter = false

    var body: some View {
        Form {
            Section {
                Picker("Fokus:", selection: focus) {
                    Text("Aus").tag(FocusMode.off)
                    Text("Absatz").tag(FocusMode.paragraph)
                    Text("Satz").tag(FocusMode.sentence)
                }
                .pickerStyle(.segmented)
                Toggle("Schreibmaschine", isOn: $typewriter)
            } footer: {
                Note("Gilt auf diesem Mac für alle Fenster. Dieselben Schalter stehen im Menü „Darstellung“.")
            }
        }
        .formStyle(.grouped)
    }

    /// An unknown stored value counts as off, as in `WritingMode`.
    private var focus: Binding<FocusMode> {
        Binding(
            get: { WritingMode(focusRaw: focusRaw, typewriter: typewriter).focus },
            set: { focusRaw = $0.rawValue }
        )
    }
}

/// The frame of the tabs that belong to one series: the choice among the
/// open series, the fields, and why something did not work.
private struct SeriesSettingsPane<Fields: View>: View {
    let library: SeriesLibrary
    let model: SeriesSettingsModel
    @Binding var chosen: String?
    @ViewBuilder let fields: Fields

    var body: some View {
        Form {
            if library.openSeries.isEmpty {
                Text("Öffne eine Reihe, um ihre Einstellungen zu ändern.")
                    .foregroundStyle(.secondary)
            } else {
                Section {
                    Picker("Reihe:", selection: $chosen) {
                        ForEach(library.openSeries, id: \.self) { path in
                            Text(labels[path] ?? path).tag(Optional(path))
                        }
                    }
                    if model.isLoaded {
                        fields
                            .disabled(model.isWriting)
                    }
                    if let problem = model.problem {
                        Text(problem)
                            .foregroundStyle(.red)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                } footer: {
                    Note("Gilt für diese Reihe und steht in ihrer Datei „reihe.yml“.")
                }
            }
        }
        .formStyle(.grouped)
    }

    private var labels: [String: String] {
        SettingsRules.labels(for: library.openSeries, home: NSHomeDirectory())
    }
}

/// "Typografie": what the editor makes of straight quotes and of a hyphen
/// between blanks.
private struct TypographyFields: View {
    let model: SeriesSettingsModel

    var body: some View {
        Picker("Anführungszeichen:", selection: quotes) {
            Text("Aus").tag(QuoteStyle.off)
            Text("Deutsch „…“ und ‚…‘").tag(QuoteStyle.german)
            Text("Französisch »…« und ›…‹").tag(QuoteStyle.french)
            Text("Schweizerisch «…» und ‹…›").tag(QuoteStyle.swiss)
        }
        Picker("Gedankenstrich:", selection: dash) {
            Text("Aus").tag(DashStyle.off)
            Text("Halbgeviertstrich").tag(DashStyle.enDash)
            Text("Geviertstrich").tag(DashStyle.emDash)
        }
    }

    private var quotes: Binding<QuoteStyle> {
        Binding(
            get: { model.typography.quotes },
            set: { value in Task { await model.setQuotes(value) } }
        )
    }

    private var dash: Binding<DashStyle> {
        Binding(
            get: { model.typography.dash },
            set: { value in Task { await model.setDash(value) } }
        )
    }
}

/// "Kalender": which file of the series is its calendar.
private struct CalendarFields: View {
    let model: SeriesSettingsModel

    var body: some View {
        LabeledContent("Kalenderdatei:") {
            if let calendar = model.calendar {
                Text(calendar)
                    .textSelection(.enabled)
            } else if model.calendarRefused {
                Text("Die Zeile „kalender“ in der reihe.yml gilt nicht, Writer rechnet gregorianisch. „Gregorianisch rechnen“ entfernt sie.")
                    .foregroundStyle(.secondary)
            } else {
                Text("Keine, Writer rechnet gregorianisch")
                    .foregroundStyle(.secondary)
            }
        }
        HStack {
            Button("Kalenderdatei wählen …") { choose() }
            // Also for a `kalender` line the core refused: this removes it.
            Button("Gregorianisch rechnen") {
                Task { await model.removeCalendar() }
            }
            .disabled(model.calendar == nil && !model.calendarRefused)
        }
        Note("Monate, Wochentage und Feiertage stehen in der Kalenderdatei. Meldungen zum Kalender zeigt das Fenster der Reihe.")
    }

    private func choose() {
        guard let path = model.path else { return }
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.directoryURL = URL(fileURLWithPath: path)
        panel.prompt = String(localized: "Wählen")
        panel.message = String(localized: "Kalenderdatei im Ordner der Reihe wählen.")
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { await model.setCalendar(chosenFile: url.path) }
    }
}

/// "Ordner": the series folders Writer knows on this Mac and what opens at
/// the start. Removing a folder here only takes it off the list.
private struct FolderSettingsPane: View {
    let library: SeriesLibrary
    @AppStorage(SettingsRules.restoreKey) private var restores = SettingsRules.restoresByDefault

    var body: some View {
        Form {
            Section {
                Toggle("Beim Start die zuletzt offenen Reihen wieder öffnen", isOn: $restores)
            }
            Section {
                if library.recentSeries.isEmpty {
                    Text("Keine")
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(library.recentSeries, id: \.self) { path in
                        row(path)
                    }
                    Button("Liste leeren") { library.clearRecent() }
                }
            } header: {
                Text("Bekannte Reihenordner")
            } footer: {
                Note("Gilt auf diesem Mac. „Entfernen“ nimmt den Ordner nur aus der Liste, die Dateien bleiben.")
            }
        }
        .formStyle(.grouped)
    }

    private func row(_ path: String) -> some View {
        let exists = FileManager.default.fileExists(atPath: path)
        return HStack {
            VStack(alignment: .leading) {
                Text(SettingsRules.abbreviated(path, home: NSHomeDirectory()))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(path)
                if !exists {
                    Text("nicht gefunden")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            Spacer()
            Button("Im Finder zeigen") {
                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
            }
            .disabled(!exists)
            Button("Entfernen") { library.forgetRecent(path) }
        }
    }
}

/// A small explanation under a group of fields.
private struct Note: View {
    let text: LocalizedStringKey

    init(_ text: LocalizedStringKey) {
        self.text = text
    }

    var body: some View {
        Text(text)
            .font(.callout)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}
