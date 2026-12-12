// Probelauf der Swift-Anbindung: lädt die Testreihe, deren Pfad das erste
// Argument ist, und prüft Gliederung, Typografie und Fehler, dazu Sichern,
// Änderung von außen und Konfliktkopie einer Kapiteldatei, Wortzahlen und Ziele
// und die Fundliste mit "gewollt" und Annehmen. Aufruf über scripts/ffi-smoke.sh.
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

// Kapiteldatei: öffnen, sichern, von außen ändern, Konflikt, Konfliktkopie.
let book = temp.appendingPathComponent("baende/01/manuskript")
let chapterFile = book.appendingPathComponent("01-kapitel.md")
do {
    try FileManager.default.createDirectory(at: book, withIntermediateDirectories: true)
    try Data("Anfang\r\n".utf8).write(to: chapterFile)
    let document = try ChapterDocument.open(path: chapterFile.path)
    guard document.text() == "Anfang\n" else { fail("Kapiteltext weicht ab: \(document.text())") }
    try document.save(text: "Gesichert\n", overwrite: false)
    guard try Data(contentsOf: chapterFile) == Data("Gesichert\r\n".utf8) else {
        fail("Sichern hat das Zeilenende nicht behalten")
    }
    try Data("Von außen\n".utf8).write(to: chapterFile)
    guard try document.checkDisk() == .modified else { fail("Änderung von außen nicht erkannt") }
    do {
        try document.save(text: "Meins\n", overwrite: false)
        fail("Sichern über eine Änderung von außen ging durch")
    } catch DocumentFailure.ChangedOnDisk(let message) {
        guard !message.isEmpty else { fail("leere Meldung beim Konflikt") }
    }
    let copy = try document.keepMine(text: "Meins\n")
    guard copy.contains("/baende/01/werkstatt/konflikte/01-kapitel-"),
        try String(contentsOfFile: copy, encoding: .utf8) == "Von außen\n",
        try String(contentsOf: chapterFile, encoding: .utf8) == "Meins\n"
    else { fail("Konfliktkopie oder Kapitel nach „Meine Fassung behalten“ weichen ab") }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("Kapiteldatei: unerwarteter Fehler \(error)")
}

// Wortzahlen der Gliederung und Ziele in reihe.yml und band.yml.
for book in outline.books {
    guard book.words > 0, book.words == book.chapters.reduce(0, { $0 + $1.words }) else {
        fail("Band \(book.folder): Wortzahl \(book.words) passt nicht zu den Kapiteln")
    }
}
guard manuscriptWordCount(text: "---\ntitel: T\n---\nEins zwei. <!-- drei -->\n\n## Werkstatt\n\nvier\n") == 2 else {
    fail("Wortzahl zählt nicht nur den Manuskripttext")
}
do {
    let bookFolder = temp.appendingPathComponent("baende/01")
    try Data("titel: Reihe\n".utf8).write(to: temp.appendingPathComponent("reihe.yml"))
    try Data("titel: Band\n".utf8).write(to: bookFolder.appendingPathComponent("band.yml"))
    try setDailyWordGoal(seriesPath: temp.path, goal: 1000)
    try setBookWordGoal(seriesPath: temp.path, bookFolder: "01", goal: 90000)
    let small = try loadSeries(path: temp.path)
    guard small.dailyWordGoal == 1000, small.books.first?.wordGoal == 90000 else {
        fail("Ziele nach dem Setzen nicht gelesen")
    }
    try setDailyWordGoal(seriesPath: temp.path, goal: nil)
    guard try String(contentsOf: temp.appendingPathComponent("reihe.yml"), encoding: .utf8) == "titel: Reihe\n" else {
        fail("geleertes Tagesziel hinterlässt etwas in der reihe.yml")
    }
    do {
        try setBookWordGoal(seriesPath: temp.path, bookFolder: "../01", goal: 5)
        fail("Ziel für einen Ordner außerhalb von baende gesetzt")
    } catch GoalFailure.NoBook(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei fremdem Bandordner") }
    }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("Ziele: unerwarteter Fehler \(error)")
}

// Fundliste: Lauf, "gewollt" merken und zurücknehmen, Vorschlag annehmen.
do {
    let review = try reviewSeries(path: seriesPath)
    if let note = review.note { fail("Fundliste der Testreihe mit Hinweis: \(note)") }

    let small = temp.appendingPathComponent("fundliste")
    let figure = small.appendingPathComponent("almanach/figuren/merle.md")
    try FileManager.default.createDirectory(
        at: figure.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("titel: Probe\nsprache: de\n".utf8).write(to: small.appendingPathComponent("reihe.yml"))
    try Data(
        "---\nname: Merle\ngeburt: 1990-01-01\n---\n\n## Verlauf\n\n- am 2026-03-01 | Alter | 31\n".utf8
    ).write(to: figure)
    let found = try reviewSeries(path: small.path).findings
    guard found.count == 1, let finding = found.first, finding.origin == "Konsistenz",
        finding.line == 8, !finding.intended, let suggestion = finding.suggestion
    else { fail("Fundliste weicht ab: \(found)") }
    try setFindingIntended(path: small.path, mark: finding.mark, intended: true)
    guard try reviewSeries(path: small.path).findings.first?.intended == true else {
        fail("„gewollt“ wurde nicht gemerkt")
    }
    try setFindingIntended(path: small.path, mark: finding.mark, intended: false)
    try applyFindingSuggestion(path: small.path, file: finding.path, suggestion: suggestion)
    guard try String(contentsOf: figure, encoding: .utf8).hasSuffix("| Alter | 36\n"),
        try reviewSeries(path: small.path).findings.isEmpty
    else { fail("Annehmen hat das Alter nicht eingetragen") }
    do {
        try applyFindingSuggestion(path: small.path, file: finding.path, suggestion: suggestion)
        fail("Annehmen ging zweimal durch")
    } catch ReviewFailure.Changed(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei geänderter Stelle") }
    }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("Fundliste: unerwarteter Fehler \(error)")
}
try? FileManager.default.removeItem(at: temp)

let chapters = outline.books.reduce(0) { $0 + $1.chapters.count }
let scenes = outline.books.reduce(0) { $0 + $1.chapters.reduce(0) { $0 + $1.scenes.count } }
print("writer-ffi ok: \(outline.books.count) Bände, \(chapters) Kapitel, \(scenes) Szenen")
