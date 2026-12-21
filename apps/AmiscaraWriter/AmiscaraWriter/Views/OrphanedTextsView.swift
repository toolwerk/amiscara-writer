import SwiftUI
import UniformTypeIdentifiers

/// The part of the start window that names unsaved text of series whose
/// folder is gone (`OrphanedTexts`): each to save anywhere or to discard,
/// all to put off until the next start.
struct OrphanedTextsView: View {
    let texts: OrphanedTexts
    /// "Später" was chosen.
    let onPostpone: () -> Void
    @State private var discarding: RecoveryFind?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("Ungesicherter Text aus einer Reihe, die nicht mehr da ist", systemImage: "arrow.counterclockwise.circle")
                .font(.headline)
            Text("Der Text bleibt auf diesem Mac, bis du ihn sicherst oder verwirfst. Liegt die Reihe wieder an ihrem Platz, bietet Writer ihn in ihrem Fenster an.")
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            ForEach(texts.finds) { row($0) }
            Button("Später", action: onPostpone)
                .help("Bis zum nächsten Start ausblenden")
        }
        .confirmationDialog(
            "Ungesicherten Text verwerfen?",
            isPresented: Binding(get: { discarding != nil }, set: { if !$0 { discarding = nil } }),
            presenting: discarding
        ) { find in
            Button("Verwerfen", role: .destructive) { Task { await texts.discard(find) } }
            Button("Abbrechen", role: .cancel) {}
        } message: { find in
            Text("Der Text aus „\(find.entry.file)“ ist danach nicht mehr zu holen.")
        }
    }

    private func row(_ find: RecoveryFind) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("„\(find.entry.file)“ (Band \(find.entry.bookFolder), \(find.entry.savedAt.formatted(date: .abbreviated, time: .shortened)))")
            Text(verbatim: find.entry.series)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.middle)
                .textSelection(.enabled)
                .help(find.entry.series)
            if let volume = RecoveryRule.missingVolume(of: find.entry.series) {
                Text("Das Laufwerk „\(volume)“ ist nicht angeschlossen.")
                    .foregroundStyle(.secondary)
            }
            if let problem = texts.problems[find.id] {
                Text(problem)
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Button("Sichern unter …") { save(find) }
                Button("Verwerfen …") { discarding = find }
                if texts.problems[find.id] != nil {
                    Button("Text kopieren") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(find.entry.text, forType: .string)
                    }
                    .help("Den Text in die Zwischenablage legen")
                }
            }
            .disabled(texts.busy.contains(find.id))
        }
    }

    /// Asks where the text goes; the panel itself asks before it replaces a file.
    private func save(_ find: RecoveryFind) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = RecoveryRule.suggestedName(for: find.entry)
        if let markdown = UTType(filenameExtension: "md") { panel.allowedContentTypes = [markdown] }
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { await texts.save(find, to: url) }
    }
}
