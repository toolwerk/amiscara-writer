import SwiftUI

/// "Schnappschuss anlegen": what the snapshot holds (the chosen chapter, its
/// book or the whole series) and, if wanted, a name, which makes it a named
/// version.
struct SnapshotSheet: View {
    let session: SeriesSession
    @Environment(\.dismiss) private var dismiss
    @State private var scope: VersionScope
    @State private var name = ""
    @State private var problem: String?
    @State private var isBusy = false

    init(session: SeriesSession) {
        self.session = session
        _scope = State(initialValue: session.snapshotScopes.first ?? .series)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Schnappschuss anlegen")
                .font(.headline)
            Form {
                Picker("Umfang:", selection: $scope) {
                    ForEach(session.snapshotScopes, id: \.self) { scope in
                        Text(session.label(of: scope)).tag(scope)
                    }
                }
                .pickerStyle(.radioGroup)
                TextField("Name:", text: $name, prompt: Text("ohne Namen"))
                LabeledContent("Vorschläge:") {
                    HStack {
                        ForEach(SnapshotDraft.suggestedNames, id: \.self) { suggestion in
                            Button(suggestion) { name = suggestion }
                                .buttonStyle(.link)
                        }
                    }
                }
            }
            Text("Ohne Namen ist es ein einfacher Schnappschuss. Die Fassung hält die Dateien fest, wie sie jetzt sind, und liegt danach im Ordner „fassungen“ der Reihe.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if !SnapshotDraft.isValid(name: name) {
                Text("Der Name darf höchstens \(SnapshotDraft.maxNameLength) Zeichen haben und keinen Zeilenumbruch enthalten.")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let problem {
                Text(problem)
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                if isBusy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Abbrechen") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Anlegen") { create() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(isBusy || !SnapshotDraft.isValid(name: name))
            }
        }
        .padding(20)
        .frame(width: 460)
    }

    private func create() {
        isBusy = true
        problem = nil
        Task {
            let result = await session.createSnapshot(scope: scope, name: name)
            isBusy = false
            switch result {
            case .success: dismiss()
            case .failure(let failure): problem = failure.text
            }
        }
    }
}
