import SwiftUI

/// The window without series: "Reihe öffnen …" and "Zuletzt geöffnet".
/// Opens the series of the last quit and closes itself as soon as a series
/// window is open.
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
            if !library.openSeries.isEmpty { dismissWindow() }
        }
        .onChange(of: library.openSeries.isEmpty) { _, isEmpty in
            if !isEmpty { dismissWindow() }
        }
    }
}
