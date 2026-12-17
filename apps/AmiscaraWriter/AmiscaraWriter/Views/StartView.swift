import SwiftUI

/// The window without series: "Reihe öffnen …" and "Zuletzt geöffnet", a
/// hint while no series was opened yet, and the series of the last session
/// whose folder is gone.
/// Opens the series of the last quit and closes itself as soon as a series
/// window is open, unless it still names series that are gone.
struct StartView: View {
    let library: SeriesLibrary
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Text("Amiscara Writer")
                .font(.largeTitle)
            Button("Reihe öffnen …") { library.panelOpen() }
                .controlSize(.large)
                .keyboardShortcut(.defaultAction)
            if !library.missingAtRestore.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Label("Nicht mehr gefunden", systemImage: "questionmark.folder")
                        .font(.headline)
                    Text("Diese Reihen waren zuletzt offen, ihr Ordner ist nicht mehr da:")
                        .foregroundStyle(.secondary)
                    ForEach(library.missingAtRestore, id: \.self) { path in
                        Text(verbatim: path)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .textSelection(.enabled)
                            .help(path)
                    }
                    Button("OK") {
                        library.dismissMissing()
                        if !library.openSeries.isEmpty { dismissWindow() }
                    }
                }
            }
            if library.recentSeries.isEmpty, library.missingAtRestore.isEmpty {
                Text("Noch keine Reihe geöffnet. Eine Reihe ist ein Ordner, in dem eine reihe.yml liegt.")
                    .foregroundStyle(.secondary)
            }
            if !library.recentSeries.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Zuletzt geöffnet")
                        .font(.headline)
                    ForEach(library.recentSeries, id: \.self) { path in
                        Button {
                            library.open(path: path)
                        } label: {
                            Text(URL(fileURLWithPath: path).lastPathComponent)
                        }
                        .buttonStyle(.link)
                        .help(path)
                    }
                }
            }
            Spacer()
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .onAppear {
            library.openWindowAction = { openWindow(value: $0) }
            library.restore()
            if !library.openSeries.isEmpty, library.missingAtRestore.isEmpty { dismissWindow() }
        }
        // Closed by hand: the author has seen the series that are gone.
        .onDisappear { library.dismissMissing() }
        .onChange(of: library.openSeries.isEmpty) { _, isEmpty in
            // Stays while it names series that are gone, until the author has seen them.
            if !isEmpty, library.missingAtRestore.isEmpty { dismissWindow() }
        }
    }
}
