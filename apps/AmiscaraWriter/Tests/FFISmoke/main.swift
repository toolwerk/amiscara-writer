// Probelauf der Swift-Anbindung: lädt die Testreihe, deren Pfad das erste
// Argument ist, und prüft Gliederung, Typografie und Fehler. Aufruf über scripts/ffi-smoke.sh.
import Foundation

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("writer-ffi: \(message)\n".utf8))
    exit(1)
}

guard CommandLine.arguments.count == 2 else {
    fail("Aufruf: ffi-smoke <Pfad der Testreihe>")
}
let seriesPath = CommandLine.arguments[1]

let outline: SeriesOutline
do {
    outline = try loadSeries(path: seriesPath)
} catch {
    fail("Testreihe nicht geladen: \(error)")
}

guard let title = outline.title, !title.isEmpty else {
    fail("Reihentitel fehlt")
}

let expected: [(String, Int)] = [
    ("01-steuerpruefung", 3),
    ("02-ring-und-fundbuero", 2),
    ("07-heldenquest", 1),
]
let found = outline.books.map { ($0.folder, $0.chapters.count) }
guard found.map(\.0) == expected.map(\.0), found.map(\.1) == expected.map(\.1) else {
    fail("Bände weichen ab: \(found)")
}
for book in outline.books {
    guard let bookTitle = book.title, !bookTitle.isEmpty else {
        fail("Band \(book.folder) ohne Titel")
    }
}
guard outline.typography == SeriesTypography(quotes: .german, dash: .enDash) else {
    fail("Typografie weicht ab: \(outline.typography)")
}
if let error = outline.messages.first(where: { $0.severity == .error }) {
    fail("Fehler in der Testreihe: \(error.text)")
}

// Ein fehlender Pfad und ein Ordner ohne reihe.yml kommen als Fehler mit Text an.
let temp = FileManager.default.temporaryDirectory
    .appendingPathComponent("amiscara-writer-ffi-smoke-\(ProcessInfo.processInfo.processIdentifier)")
do {
    _ = try loadSeries(path: temp.appendingPathComponent("fehlt").path)
    fail("fehlender Pfad wurde geladen")
} catch SeriesError.NotAFolder(let message) {
    guard !message.isEmpty else { fail("leere Meldung bei fehlendem Pfad") }
} catch {
    fail("fehlender Pfad: unerwarteter Fehler \(error)")
}

do {
    try FileManager.default.createDirectory(at: temp, withIntermediateDirectories: true)
} catch {
    fail("Temp-Ordner nicht angelegt: \(error)")
}
do {
    _ = try loadSeries(path: temp.path)
    try? FileManager.default.removeItem(at: temp)
    fail("leerer Ordner wurde geladen")
} catch SeriesError.NoSeriesFile(let message) {
    guard !message.isEmpty else {
        try? FileManager.default.removeItem(at: temp)
        fail("leere Meldung bei fehlender reihe.yml")
    }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("leerer Ordner: unerwarteter Fehler \(error)")
}
try? FileManager.default.removeItem(at: temp)

let chapters = outline.books.reduce(0) { $0 + $1.chapters.count }
let scenes = outline.books.reduce(0) { $0 + $1.chapters.reduce(0) { $0 + $1.scenes.count } }
print("writer-ffi ok: \(outline.books.count) Bände, \(chapters) Kapitel, \(scenes) Szenen")
