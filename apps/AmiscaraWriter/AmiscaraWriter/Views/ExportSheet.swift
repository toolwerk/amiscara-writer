import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// "Exportieren": a book as manuscript (RTF) or e-book (EPUB), or the chosen
/// chapter alone as manuscript. The core makes the file first, so that its
/// message shows here before any place is chosen and no half file comes about;
/// then the author chooses where it goes, the name of the core suggested.
struct ExportSheet: View {
    let session: SeriesSession
    @Environment(\.dismiss) private var dismiss
    @AppStorage(ExportDraft.authorKey) private var author = ""
    @State private var book: String?
    @State private var format: ExportFormat = .manuscript
    @State private var layout: ManuscriptLayout = .normPage
    @State private var chapterAlone = false
    @State private var problem: String?
    @State private var isBusy = false

    init(session: SeriesSession) {
        self.session = session
        let folders = session.outline?.books.map(\.folder) ?? []
        _book = State(initialValue: ExportDraft.defaultBook(selection: session.selection, books: folders))
    }

    private var books: [BookOutline] { session.outline?.books ?? [] }

    /// The chapter the sheet may offer alone for the current choice.
    private var offeredChapter: ChapterRef? {
        ExportDraft.chapter(for: format, book: book, selection: session.selection)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Exportieren")
                .font(.headline)
            if books.isEmpty {
                Text("Die Reihe hat keinen Band, es gibt nichts zu exportieren.")
                    .foregroundStyle(.secondary)
            } else {
                Form {
                    Picker("Band:", selection: $book) {
                        ForEach(books, id: \.folder) { book in
                            Text(book.label).tag(Optional(book.folder))
                        }
                    }
                    Picker("Ziel:", selection: $format) {
                        Text("Manuskript (RTF)").tag(ExportFormat.manuscript)
                        Text("E-Book (EPUB)").tag(ExportFormat.ebook)
                    }
                    .pickerStyle(.radioGroup)
                    if let chapter = offeredChapter {
                        Picker("Umfang:", selection: $chapterAlone) {
                            Text("Ganzer Band").tag(false)
                            Text("Nur Kapitel „\(session.chapter(chapter)?.label ?? chapter.file)“").tag(true)
                        }
                        .pickerStyle(.radioGroup)
                    }
                    if format == .manuscript {
                        Picker("Layout:", selection: $layout) {
                            Text("Normseite").tag(ManuscriptLayout.normPage)
                            Text("Standardmanuskript").tag(ManuscriptLayout.standard)
                        }
                        .pickerStyle(.radioGroup)
                    }
                    TextField("Autor:", text: $author, prompt: Text("ohne Namen"))
                }
            }
            Text("Nur der Manuskripttext geht in den Export, ohne Front Matter, Werkstatt und Kommentare. Der Name des Autors bleibt für den nächsten Export erhalten.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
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
                    .disabled(isBusy)
                Button("Exportieren …") { export() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(isBusy || book == nil)
            }
        }
        .padding(20)
        .frame(width: 480)
    }

    private func export() {
        guard let book else { return }
        let chapter = chapterAlone ? offeredChapter : nil
        let format = format
        isBusy = true
        problem = nil
        Task {
            let result = await session.export(
                book: book, format: format, layout: layout, chapter: chapter, author: author)
            switch result {
            case .failure(let failure):
                problem = failure.text
                isBusy = false
            case .success(let file):
                await save(file)
            }
        }
    }

    /// Asks where the file goes and writes it there; a cancelled dialog writes
    /// nothing and leaves the sheet open.
    private func save(_ file: ExportedFile) async {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = file.fileName
        // The type follows the extension of the name the core suggests.
        if let type = UTType(filenameExtension: (file.fileName as NSString).pathExtension) {
            panel.allowedContentTypes = [type]
        }
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else {
            isBusy = false
            return
        }
        let bytes = file.bytes
        let written = await Task.detached { Result { try bytes.write(to: url, options: .atomic) } }.value
        isBusy = false
        switch written {
        case .success:
            session.info = String(localized: "Der Export liegt jetzt unter \(url.path).")
            dismiss()
        case .failure(let error):
            problem = String(localized: "Die Datei wurde nicht gesichert: \(error.localizedDescription)")
        }
    }
}
