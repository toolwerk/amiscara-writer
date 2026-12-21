import SwiftUI

/// The window without series: "Reihe öffnen …" and "Zuletzt geöffnet", a
/// hint while no series was opened yet, the series of the last session
/// whose folder is gone, and unsaved text of such series (`OrphanedTexts`).
/// Opens the series of the last quit and closes itself as soon as a series
/// window is open, unless it still names one of the two.
struct StartView: View {
    let library: SeriesLibrary
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow

    /// Whether nothing keeps the window beside an open series.
    private var isDone: Bool {
        !library.openSeries.isEmpty && library.missingAtRestore.isEmpty
            && library.orphaned.isLoaded && library.orphaned.finds.isEmpty
    }

    var body: some View {
        ScrollView {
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
                        Button("OK") { library.dismissMissing() }
                    }
                }
                if !library.orphaned.finds.isEmpty {
                    OrphanedTextsView(texts: library.orphaned) { library.orphaned.postpone() }
                }
                if library.recentSeries.isEmpty, library.missingAtRestore.isEmpty, library.orphaned.finds.isEmpty {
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
            }
            .padding(32)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
        .onAppear {
            library.openWindowAction = { openWindow(value: $0) }
            library.restore()
        }
        // The copies of a series with a window are its own to offer.
        .task(id: library.openSeries) { await library.orphaned.load(openSeries: library.openSeries) }
        // Closed by hand: the author has seen the series that are gone and
        // puts the text off. Not onDisappear: that also fires when the window
        // moves behind another tab.
        .background(
            WindowCloseObserver(onClose: { [library] in
                library.dismissMissing()
                library.orphaned.postpone()
            }))
        // Stays while it names something, until the author has seen it.
        .onChange(of: isDone, initial: true) { _, isDone in
            if isDone { dismissWindow() }
        }
    }
}
