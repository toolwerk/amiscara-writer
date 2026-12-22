// Probelauf der Swift-Anbindung: lädt die Testreihe, deren Pfad das erste
// Argument ist, und prüft Gliederung (samt Erzählzeit und letzter Änderung), Typografie und Fehler, dazu Sichern,
// Änderung von außen und Konfliktkopie einer Kapiteldatei, Wortzahlen und Ziele,
// das Umordnen von Kapiteln und Szenen, den Zeitstrahl, den Figurenverlauf und den Almanach (Formulare,
// Beziehungen, Auftritte, Eintrag anlegen und ändern), den Import einer Tabelle,
// die Fundliste mit "gewollt" und Annehmen, den Export und die erkannten Namen. Aufruf über
// scripts/ffi-smoke.sh.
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
// Für die Reihenübersicht: Erzählzeit des Bandes und letzte Änderung je Kapitel.
guard outline.books.first?.storyStart == "2026-05", outline.books.first?.storyEnd == "2026-06" else {
    fail("Erzählzeit des ersten Bandes weicht ab: \(String(describing: outline.books.first?.storyStart)) bis \(String(describing: outline.books.first?.storyEnd))")
}
for book in outline.books {
    for chapter in book.chapters {
        guard let modified = chapter.modified, modified <= Date().addingTimeInterval(60) else {
            fail("Kapitel \(book.folder)/\(chapter.file) ohne brauchbare letzte Änderung")
        }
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

// Fassungen: Schnappschuss des Kapitels, Liste, Vergleich mit dem aktuellen Stand.
do {
    let scope = SnapshotScope.chapter(book: "01", file: "01-kapitel.md")
    let snapshot = try createSnapshot(seriesPath: temp.path, scope: scope, name: " Rohfassung ")
    guard snapshot.name == "Rohfassung", snapshot.scope == scope, snapshot.files == 1,
        try listSnapshots(seriesPath: temp.path) == [snapshot]
    else { fail("Schnappschuss oder Liste der Fassungen weichen ab") }
    let copy = temp.appendingPathComponent("fassungen/\(snapshot.id)/baende/01/manuskript/01-kapitel.md")
    guard try Data(contentsOf: copy) == Data(contentsOf: chapterFile) else {
        fail("Die Fassung hält das Kapitel nicht unverändert")
    }
    try Data("Danach\n".utf8).write(to: chapterFile)
    let older = VersionSide.snapshot(id: snapshot.id)
    let comparison = try compareVersions(seriesPath: temp.path, older: older, newer: .current)
    guard comparison.changes == [VersionFileChange(path: "baende/01/manuskript/01-kapitel.md", kind: .changed)],
        comparison.unchanged == 0
    else { fail("Vergleich mit dem aktuellen Stand weicht ab") }
    let lines = try diffVersionFile(
        seriesPath: temp.path, older: older, newer: .current, path: comparison.changes[0].path)
    guard lines.count == 2 else { fail("Vergleich der Datei hat \(lines.count) Zeilen statt 2") }
    do {
        _ = try compareVersions(seriesPath: temp.path, older: .current, newer: .current)
        fail("Der aktuelle Stand ließ sich mit sich selbst vergleichen")
    } catch VersionFailure.Invalid(let message) {
        guard !message.isEmpty else { fail("leere Meldung beim Vergleich ohne Fassung") }
    }
    // Wiederherstellen hält den Stand davor fest, Löschen nimmt nur die Fassung.
    let restored = try restoreSnapshot(
        seriesPath: temp.path, id: snapshot.id, file: "baende/01/manuskript/01-kapitel.md")
    guard restored.restored == 1, restored.left == 0, let backup = restored.backup,
        backup.name == "Vor Wiederherstellung",
        try Data(contentsOf: chapterFile) == Data(contentsOf: copy)
    else { fail("Wiederherstellen der Kapiteldatei weicht ab") }
    let held = temp.appendingPathComponent("fassungen/\(backup.id)/baende/01/manuskript/01-kapitel.md")
    guard try Data(contentsOf: held) == Data("Danach\n".utf8) else {
        fail("Der Stand vor dem Wiederherstellen ist nicht festgehalten")
    }
    try deleteSnapshot(seriesPath: temp.path, id: backup.id)
    guard try listSnapshots(seriesPath: temp.path) == [snapshot],
        FileManager.default.fileExists(atPath: chapterFile.path)
    else { fail("Löschen einer Fassung weicht ab") }
    do {
        try deleteSnapshot(seriesPath: temp.path, id: "..")
        fail("Ein Ordner außerhalb von fassungen ließ sich als Fassung löschen")
    } catch VersionFailure.Missing(let message) {
        guard !message.isEmpty else { fail("leere Meldung beim Löschen ohne Fassung") }
    }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("Fassungen: unerwarteter Fehler \(error)")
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
    // Einstellungen der Reihe: Typografie und Kalenderdatei in der reihe.yml.
    try setSeriesTypography(seriesPath: temp.path, quotes: .french, dash: nil)
    try setSeriesTypography(seriesPath: temp.path, quotes: nil, dash: .emDash)
    try setSeriesCalendar(seriesPath: temp.path, path: "almanach/zeit/kalender.md")
    let set = try loadSeries(path: temp.path)
    guard set.typography == SeriesTypography(quotes: .french, dash: .emDash),
          set.calendar == "almanach/zeit/kalender.md"
    else {
        fail("Einstellungen der Reihe nach dem Setzen nicht gelesen")
    }
    do {
        try setSeriesCalendar(seriesPath: temp.path, path: "../kalender.md")
        fail("Kalender außerhalb des Reihenordners gesetzt")
    } catch SettingFailure.Refused(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei fremdem Kalender") }
    }
    try setSeriesTypography(seriesPath: temp.path, quotes: .off, dash: .off)
    try setSeriesCalendar(seriesPath: temp.path, path: nil)
    guard try String(contentsOf: temp.appendingPathComponent("reihe.yml"), encoding: .utf8)
        == "titel: Reihe\ntypografie:\n  anfuehrungszeichen: aus\n  gedankenstrich: aus\n"
    else {
        fail("zurückgesetzte Einstellungen hinterlassen etwas anderes in der reihe.yml")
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

// Umordnen: Kapitel tauschen, eine Szene verschieben und beides zurücknehmen.
do {
    let first = book.appendingPathComponent("01-kapitel.md")
    let second = book.appendingPathComponent("02-kapitel.md")
    let firstText = "---\nkapitel: 1\n---\nEins.\n\n---\n\nZwei.\n"
    let secondText = "---\nkapitel: 2\n---\nDrei.\n"
    try Data(firstText.utf8).write(to: first)
    try Data(secondText.utf8).write(to: second)
    let renamed = try reorderChapters(
        seriesPath: temp.path, bookFolder: "01", order: ["02-kapitel.md", "01-kapitel.md"])
    guard Set(renamed.renames) == [
        ChapterRename(from: "02-kapitel.md", to: "01-kapitel.md"),
        ChapterRename(from: "01-kapitel.md", to: "02-kapitel.md"),
    ],
        try String(contentsOf: first, encoding: .utf8) == "---\nkapitel: 1\n---\nDrei.\n",
        try String(contentsOf: second, encoding: .utf8) == "---\nkapitel: 2\n---\nEins.\n\n---\n\nZwei.\n"
    else { fail("Kapitel nach dem Umordnen weichen ab: \(renamed)") }
    // Die gemeldete Zeit ist genau die, die die Gliederung danach liest.
    func modified(_ folder: String, _ file: String) throws -> Date? {
        try loadSeries(path: temp.path).books.first { $0.folder == folder }?
            .chapters.first { $0.file == file }?.modified
    }
    func fits(_ told: [RenumberedChapter], _ files: Set<String>) throws -> Bool {
        try Set(told.map { "\($0.bookFolder)/\($0.file)" }) == files
            && told.allSatisfy { try modified($0.bookFolder, $0.file) == $0.after && $0.before <= $0.after }
    }
    let both: Set = ["01/01-kapitel.md", "01/02-kapitel.md"]
    guard try fits(renamed.renumbered, both)
    else { fail("Zeiten der umnummerierten Kapitel weichen ab: \(renamed.renumbered)") }
    // Noch einmal umgeordnet: die alte Zeit ist genau die neue vom Schritt davor.
    let again = try reorderChapters(
        seriesPath: temp.path, bookFolder: "01", order: ["02-kapitel.md", "01-kapitel.md"])
    guard try fits(again.renumbered, both), again.renumbered.allSatisfy({ told in
        renamed.renumbered.contains { $0.file != told.file && $0.after == told.before }
    }) else { fail("Zeiten nach dem zweiten Umordnen weichen ab: \(again.renumbered)") }
    let back = try reorderChaptersBack(
        seriesPath: temp.path, bookFolder: "01", order: ["02-kapitel.md", "01-kapitel.md"], kept: again.sourcesKept)
    guard try fits(back.renumbered, both), back.renumbered.allSatisfy({ told in
        again.renumbered.contains { $0.file != told.file && $0.after == told.before }
    }) else { fail("Zeiten nach dem Zurücknehmen weichen ab: \(back.renumbered)") }
    let moved = try moveScene(
        seriesPath: temp.path, bookFolder: "01", file: "02-kapitel.md", from: 2, to: 1,
        openings: ["Eins.", "Zwei."])
    guard moved == "---\nkapitel: 2\n---\nZwei.\n\n---\n\nEins.\n",
        try String(contentsOf: second, encoding: .utf8) == moved
    else { fail("Szene nach dem Verschieben weicht ab: \(moved)") }
    guard try !fits(back.renumbered, both) else { fail("eine Änderung nach dem Umordnen fällt nicht auf") }
    do {
        _ = try moveScene(
            seriesPath: temp.path, bookFolder: "01", file: "02-kapitel.md", from: 1, to: 2,
            openings: ["Eins.", "Zwei."])
        fail("Szene nach einer veralteten Gliederung verschoben")
    } catch ReorderFailure.ChangedOnDisk(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei veralteter Gliederung") }
    }
    do {
        _ = try moveSceneBack(
            seriesPath: temp.path, bookFolder: "01", file: "02-kapitel.md", from: 1, to: 2,
            expectedText: "Anderer Text.\n")
        fail("Szene in einem anderen Text als erwartet zurückgenommen")
    } catch ReorderFailure.ChangedOnDisk(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei geändertem Kapitel") }
    }
    _ = try moveSceneBack(
        seriesPath: temp.path, bookFolder: "01", file: "02-kapitel.md", from: 1, to: 2, expectedText: moved)
    _ = try reorderChaptersBack(
        seriesPath: temp.path, bookFolder: "01", order: ["02-kapitel.md", "01-kapitel.md"], kept: renamed.sourcesKept)
    guard try String(contentsOf: first, encoding: .utf8) == firstText,
        try String(contentsOf: second, encoding: .utf8) == secondText
    else { fail("Zurücknehmen stellt die Kapitel nicht wieder her") }
    let other = temp.appending(path: "baende/02/manuskript")
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
    let intoOther = try moveChapter(
        seriesPath: temp.path, fromBook: "01", file: "01-kapitel.md", toBook: "02", seen: [], at: 0)
    guard intoOther.toFile == "01-kapitel.md", intoOther.fromFiles == ["01-kapitel.md"],
        try String(contentsOf: other.appending(path: "01-kapitel.md"), encoding: .utf8) == firstText
    else { fail("Kapitel in anderem Band weicht ab: \(intoOther)") }
    guard try fits(intoOther.renumbered, ["01/01-kapitel.md"])
    else { fail("Zeiten nach dem Verschieben in einen anderen Band weichen ab: \(intoOther.renumbered)") }
    let undone = try undoMoveChapter(seriesPath: temp.path, done: intoOther)
    guard undone.sourcesKept.isEmpty, try fits(undone.renumbered, ["01/02-kapitel.md"]),
        try String(contentsOf: first, encoding: .utf8) == firstText,
        try String(contentsOf: second, encoding: .utf8) == secondText
    else { fail("Zurücknehmen bringt das Kapitel nicht in seinen Band zurück") }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("Umordnen: unerwarteter Fehler \(error)")
}

// Almanach: Formulare, Einträge der Testreihe mit Beziehungen und Auftritten,
// dazu einen Eintrag anlegen und ändern, ohne eine Änderung von außen zu überschreiben.
let forms = entryForms()
guard forms.map(\.kind) == [.figure, .place, .item, .group, .term, .event, .rule, .thread],
    forms[0].fields.first?.key == "name", forms[0].sections.contains("Verlauf")
else { fail("Formulare weichen ab: \(forms.map(\.kind))") }
do {
    let almanac = try loadAlmanac(path: seriesPath)
    guard let bernadette = almanac.entries.first(where: { $0.kind == .figure && $0.id == "bernadette" }) else {
        fail("Bernadette fehlt im Almanach")
    }
    guard bernadette.relations.contains(where: {
        $0.direction == .outgoing && $0.field == "Herkunft" && $0.target == EntryRef(kind: .place, id: "aktenberg")
    }) else { fail("Beziehung Herkunft fehlt: \(bernadette.relations)") }
    guard bernadette.appearances.contains(where: {
        $0.book == "01-steuerpruefung" && $0.chapter == "00-prolog.md" && $0.linkLines == [16] && $0.source
    }) else { fail("Auftritt im Prolog fehlt: \(bernadette.appearances)") }

    try Data("titel: Probe\n".utf8).write(to: temp.appendingPathComponent("reihe.yml"))
    let entry = try EntryDocument.create(seriesPath: temp.path, kind: .place, name: "Alte Mole")
    guard entry.file() == "alte-mole.md", entry.id() == "alte-mole" else { fail("Dateiname weicht ab: \(entry.file())") }
    try entry.setField(key: "art", value: .text(value: "Hafen"))
    try entry.setProse(prose: "Am Wasser.")
    let entryFile = temp.appendingPathComponent("almanach/orte/alte-mole.md")
    guard try String(contentsOf: entryFile, encoding: .utf8)
        == "---\nname: Alte Mole\naliases: [Alte Mole]\nart: Hafen\nstand: entwurf\n---\n\nAm Wasser.\n"
    else { fail("Eintrag weicht ab: \(try String(contentsOf: entryFile, encoding: .utf8))") }
    guard entry.content()?.values.first(where: { $0.key == "art" })?.value == .text(value: "Hafen") else {
        fail("Inhalt des Eintrags weicht ab")
    }
    do {
        try entry.setField(key: "stand", value: .text(value: "halb"))
        fail("ein Wert außerhalb der Auswahl ging durch")
    } catch EntryFailure.Refused(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei abgelehntem Wert") }
    }
    let outside = "---\nname: Alte Mole\n---\nVon außen.\n"
    try Data(outside.utf8).write(to: entryFile)
    do {
        try entry.setField(key: "art", value: .text(value: "Kai"))
        fail("Ändern über eine Änderung von außen ging durch")
    } catch EntryFailure.ChangedOnDisk(let message) {
        guard !message.isEmpty else { fail("leere Meldung beim Konflikt im Eintrag") }
    }
    guard try String(contentsOf: entryFile, encoding: .utf8) == outside else {
        fail("Änderung von außen wurde überschrieben")
    }
    guard try loadAlmanac(path: temp.path).entries.map(\.name) == ["Alte Mole"] else {
        fail("angelegter Eintrag fehlt im Almanach")
    }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("Almanach: unerwarteter Fehler \(error)")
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

    // Typografie: Fund mit Spalte, Annehmen ersetzt genau das eine Zeichen.
    let typed = temp.appendingPathComponent("typografie")
    let chapter = typed.appendingPathComponent("baende/01-erster/manuskript/01-eins.md")
    try FileManager.default.createDirectory(
        at: chapter.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("titel: Probe\ntypografie:\n  anfuehrungszeichen: deutsch\n  gedankenstrich: halbgeviert\n".utf8)
        .write(to: typed.appendingPathComponent("reihe.yml"))
    try Data("band: 1\ntitel: Erster\n".utf8)
        .write(to: typed.appendingPathComponent("baende/01-erster/band.yml"))
    try Data("Sie kam - sp\u{e4}t und \u{201E}blieb\u{201C}.\n".utf8).write(to: chapter)
    let marks = try reviewSeries(path: typed.path).findings
    guard marks.count == 1, let mark = marks.first, mark.origin == "Typografie", mark.line == 1,
        mark.chapter?.file == "01-eins.md", let proposal = mark.suggestion,
        proposal.column == 9, proposal.old == "-", proposal.new == "\u{2013}"
    else { fail("Typografie-Fund weicht ab: \(marks)") }
    try applyFindingSuggestion(path: typed.path, file: mark.path, suggestion: proposal)
    guard try String(contentsOf: chapter, encoding: .utf8) == "Sie kam \u{2013} sp\u{e4}t und \u{201E}blieb\u{201C}.\n",
        try reviewSeries(path: typed.path).findings.isEmpty
    else { fail("Annehmen hat den Strich nicht ersetzt") }
    do {
        try applyFindingSuggestion(path: typed.path, file: mark.path, suggestion: proposal)
        fail("Annehmen eines Strichs ging zweimal durch")
    } catch ReviewFailure.Changed(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei geänderter Stelle") }
    }

    // Erwähnungen: ein Vorschlag mit seinen Einträgen, bestätigt im Fund und an der Marke.
    let named = temp.appendingPathComponent("erwaehnungen")
    let tann = named.appendingPathComponent("baende/01-erster/manuskript/01-eins.md")
    try FileManager.default.createDirectory(
        at: tann.deletingLastPathComponent(), withIntermediateDirectories: true)
    try FileManager.default.createDirectory(
        at: named.appendingPathComponent("almanach/figuren"), withIntermediateDirectories: true)
    try Data("titel: Probe\n".utf8).write(to: named.appendingPathComponent("reihe.yml"))
    try Data("band: 1\ntitel: Erster\n".utf8).write(to: named.appendingPathComponent("baende/01-erster/band.yml"))
    try Data("---\nname: Greta Tann\n---\n".utf8).write(to: named.appendingPathComponent("almanach/figuren/greta.md"))
    try Data("---\nname: Jost Tann\n---\n".utf8).write(to: named.appendingPathComponent("almanach/figuren/jost.md"))
    try Data("Tann kam.\n".utf8).write(to: tann)
    let suggested = try reviewSeriesRun(path: named.path, scope: .series, checks: ["erwaehnungen"]).findings
    guard suggested.count == 1, let open = suggested.first, open.origin == "Erwähnungen",
        let mention = open.mention, mention.candidates.map(\.name) == ["Greta Tann", "Jost Tann"]
    else { fail("Erwähnung weicht ab: \(suggested)") }
    try decideMention(
        path: named.path, place: mention.place, entry: mention.candidates[1].entry, file: open.path, saved: true)
    guard try reviewSeriesRun(path: named.path, scope: .series, checks: ["erwaehnungen"]).findings.isEmpty else {
        fail("die bestätigte Erwähnung steht noch in der Fundliste")
    }
    let confirmed = try NameScanner.open(path: named.path).scan(text: "Tann kam.\n", chapter: nil).marks
    guard confirmed.count == 1, confirmed[0].confirmed, confirmed[0].certain, confirmed[0].place == mention.place
    else { fail("Marke der bestätigten Erwähnung weicht ab: \(confirmed)") }
    try forgetMention(path: named.path, place: mention.place)
    guard try reviewSeriesRun(path: named.path, scope: .series, checks: ["erwaehnungen"]).findings.count == 1 else {
        fail("die zurückgenommene Erwähnung fehlt in der Fundliste")
    }
} catch {
    try? FileManager.default.removeItem(at: temp)
    fail("Fundliste: unerwarteter Fehler \(error)")
}
try? FileManager.default.removeItem(at: temp)

// Erkannte Namen: Marken in UTF-16 des übergebenen Textes und die Karte des Eintrags.
do {
    let scanner = try NameScanner.open(path: seriesPath)
    let text = "Ärger 😀 für Bernadette."
    let names = scanner.scan(text: text, chapter: nil)
    let units = Array(text.utf16)
    guard let mark = names.marks.first(where: { $0.entries.contains(EntryRef(kind: .figure, id: "bernadette")) }),
        String(decoding: units[Int(mark.from)..<Int(mark.to)], as: UTF16.self) == "Bernadette", mark.certain
    else {
        fail("Name nicht erkannt: \(names.marks)")
    }
    guard let card = names.cards.first(where: { $0.entry.id == "bernadette" }), card.name == "Bernadette von Aktenberg",
        card.stage == "importiert", card.fields.contains(CardField(label: "Beruf", value: "Reichsfinanzprüferin")),
        card.summary?.hasPrefix("Bernadette arbeitet") == true
    else {
        fail("Karte weicht ab: \(names.cards)")
    }
    // Mit dem Kapitel: das Datum der Szene und der Stand der Karte dazu (#35).
    let dated = "<!-- datum: 2027-04-10 -->\nBernadette kam."
    let atDate = scanner.scan(text: dated, chapter: "baende/01-steuerpruefung/manuskript/01-kapitel.md")
    guard atDate.dates.count == 1,
        let datedMark = atDate.marks.first(where: { $0.entries.contains(EntryRef(kind: .figure, id: "bernadette")) }),
        datedMark.date == 0,
        let stand = atDate.cards.first(where: { $0.entry.id == "bernadette" })?.stands.first,
        stand.date == 0, stand.age == "Alter 35"
    else {
        fail("Stand zum Datum weicht ab: \(atDate.dates) \(atDate.marks) \(atDate.cards.map(\.stands))")
    }
} catch {
    fail("Namen nicht geladen: \(error)")
}

// Zeitstrahl: Spuren je Figur und Strang, jedes Kapitel mit seinem Platz und seiner Datei.
do {
    let timeline = try loadTimeline(path: seriesPath)
    guard timeline.slots == 6, timeline.books.map(\.label) == ["Band 1", "Band 2", "Band 7"] else {
        fail("Zeitstrahl: Bände oder Plätze weichen ab: \(timeline.books), \(timeline.slots)")
    }
    guard timeline.tracks.contains(where: { $0.kind == .figure }),
        timeline.tracks.contains(where: { $0.kind == .thread && $0.id == "fundsache-ring" }),
        timeline.tracks.last?.kind == .rest
    else { fail("Zeitstrahl: Spuren weichen ab: \(timeline.tracks)") }
    let chapterItems = timeline.items.filter { $0.kind == .chapter }
    guard chapterItems.count == 6, chapterItems.map(\.slot) == (0..<6).map({ UInt32($0) }),
        chapterItems.allSatisfy({ $0.bookFolder != nil && $0.chapterFile != nil && $0.firstDay != nil && $0.lastDay != nil })
    else { fail("Zeitstrahl: Kapitel weichen ab: \(chapterItems)") }
    guard let event = timeline.items.first(where: { $0.kind == .event && $0.name == "Stempelfest" }),
        event.firstDay == event.lastDay, event.slot == nil, !event.dateText.isEmpty,
        event.tracks == [UInt32(timeline.tracks.count - 1)]
    else { fail("Zeitstrahl: Ereignis weicht ab: \(timeline.items)") }
    guard timeline.items.allSatisfy({ !$0.tracks.isEmpty && $0.tracks.allSatisfy { Int($0) < timeline.tracks.count } }),
        timeline.ticks.count == 2
    else { fail("Zeitstrahl: Spuren der Einträge oder Marken weichen ab") }
    // Die Erwähnungen kommen aus dem Index; nur erwähnt ist immer auch eine Spur des Eintrags.
    guard timeline.mentionProblem.isEmpty,
        timeline.items.allSatisfy({ Set($0.mentionedOnly).isSubset(of: Set($0.tracks)) })
    else { fail("Zeitstrahl: Erwähnungen weichen ab: \(timeline.mentionProblem)") }
    // Mit gefülltem Index ist der Zeitstrahl ohne Warten derselbe.
    let atOnce = try loadTimelineAtOnce(path: seriesPath)
    guard !atOnce.mentionsPending, atOnce == timeline else {
        fail("Zeitstrahl ohne Warten weicht ab: \(atOnce.mentionsPending)")
    }
} catch {
    fail("Zeitstrahl nicht geladen: \(error)")
}
do {
    _ = try loadTimeline(path: seriesPath + "/fehlt")
    fail("Zeitstrahl eines fehlenden Ordners geladen")
} catch SeriesError.NotAFolder(let message) {
    guard !message.isEmpty else { fail("leere Meldung beim Zeitstrahl eines fehlenden Ordners") }
} catch {
    fail("Zeitstrahl: unerwarteter Fehler \(error)")
}

// Figurenverlauf: die Figuren zur Wahl und für eine ihre Bände, Auftritte und den Stand je Band.
do {
    let courses = try loadFigureCourse(path: seriesPath, figure: "bernadette")
    guard courses.figures.count == 8, courses.figures.first(where: { $0.id == "bernadette" })?.appearances == 3 else {
        fail("Figurenverlauf: Figuren weichen ab: \(courses.figures)")
    }
    guard let bernadette = courses.course, bernadette.id == "bernadette",
        bernadette.books.map(\.label) == ["Band 1", "Band 2", "Band 7"], bernadette.lines.count == 6
    else { fail("Figurenverlauf: Bernadette weicht ab: \(String(describing: courses.course))") }
    let lines = bernadette.lines
    guard bernadette.books.allSatisfy({ book in
        book.states.allSatisfy { Int($0.line) < lines.count && Int($0.named) < lines.count }
            && book.within.allSatisfy { Int($0) < lines.count }
    }) else { fail("Figurenverlauf: ein Verweis führt zu keiner Zeile") }
    let first = bernadette.books[0]
    guard first.appearances.map(\.name) == ["Prolog", "Platzhalter A", "Platzhalter B"],
        first.appearances.allSatisfy({ $0.kind == .chapter && $0.bookFolder == first.folder && $0.chapterFile != nil }),
        first.stateKnown, !first.dateText.isEmpty,
        first.states.map({ lines[Int($0.named)].statement }) == ["geboren", "Beruf"],
        first.states.allSatisfy({ $0.certain && !$0.changed }),
        first.within.map({ lines[Int($0)].kind }) == [.at, .at], first.within.map({ lines[Int($0)].value }) == ["35", "31"]
    else { fail("Figurenverlauf: Band 1 weicht ab: \(first)") }
    guard bernadette.books[1].appearances.isEmpty,
        bernadette.books[1].states.contains(where: { lines[Int($0.named)].statement == "Beruf" && $0.changed && lines[Int($0.line)].line > 0 })
    else { fail("Figurenverlauf: Band 2 weicht ab: \(bernadette.books[1])") }

    // Der Index ist nutzbar; ein Kapitel, das eine Figur nur mit Namen nennt, kommt als nur erwähnt an.
    guard courses.mentionProblem.isEmpty else { fail("Figurenverlauf: Erwähnungen fehlen: \(courses.mentionProblem)") }
    // Mit gefülltem Index ist der Figurenverlauf ohne Warten derselbe.
    let courseAtOnce = try loadFigureCourseAtOnce(path: seriesPath, figure: "bernadette")
    guard !courseAtOnce.mentionsPending, courseAtOnce == courses else {
        fail("Figurenverlauf ohne Warten weicht ab: \(courseAtOnce.mentionsPending)")
    }
    let named = temp.appendingPathComponent("nur-erwaehnt")
    let namedBook = named.appendingPathComponent("baende/01/manuskript")
    try FileManager.default.createDirectory(at: namedBook, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(
        at: named.appendingPathComponent("almanach/figuren"), withIntermediateDirectories: true)
    try Data("titel: R\n".utf8).write(to: named.appendingPathComponent("reihe.yml"))
    try Data("band: 1\ntitel: Eins\n".utf8).write(to: named.appendingPathComponent("baende/01/band.yml"))
    try Data("Bo kam.\n".utf8).write(to: namedBook.appendingPathComponent("01.md"))
    try Data("---\nname: Bo\n---\n".utf8).write(to: named.appendingPathComponent("almanach/figuren/bo.md"))
    let bo = try loadFigureCourse(path: named.path, figure: "bo")
    guard bo.mentionProblem.isEmpty, let boCourse = bo.course,
        boCourse.books.flatMap(\.appearances).map({ "\($0.chapterFile ?? ""):\($0.mentionedOnly)" }) == ["01.md:true"]
    else { fail("Figurenverlauf: nur erwähntes Kapitel weicht ab: \(String(describing: bo.course)) \(bo.mentionProblem)") }
    // Ohne Wahl zeigt der Kern die erste Figur mit Auftritt.
    guard let adalbert = try loadFigureCourse(path: seriesPath, figure: nil).course, adalbert.id == "adalbert",
        adalbert.elsewhere.map(\.name) == ["Aktenfurt-Untersuchungskommission"],
        adalbert.elsewhere[0].kind == .event, adalbert.elsewhere[0].bookFolder == nil
    else { fail("Figurenverlauf: Ereignis ohne Band weicht ab") }
} catch {
    fail("Figurenverlauf nicht geladen: \(error)")
}
do {
    _ = try loadFigureCourse(path: seriesPath + "/fehlt", figure: nil)
    fail("Figurenverlauf eines fehlenden Ordners geladen")
} catch SeriesError.NotAFolder(let message) {
    guard !message.isEmpty else { fail("leere Meldung beim Figurenverlauf eines fehlenden Ordners") }
} catch {
    fail("Figurenverlauf: unerwarteter Fehler \(error)")
}

// Personenregister: alle Figuren mit Lebensdaten und den Kapiteln, die sie sicher nennen.
do {
    let register = try loadFigureRegister(path: seriesPath)
    guard register.figures.count == 8, register.mentionProblem.isEmpty else {
        fail("Personenregister: Figuren weichen ab: \(register.figures.map(\.id)), \(register.mentionProblem)")
    }
    guard let bernadette = register.figures.first(where: { $0.id == "bernadette" }),
        bernadette.life == "* 1991-05-07"
    else { fail("Personenregister: Lebensdaten weichen ab") }
    guard register.figures.contains(where: { !$0.books.isEmpty }),
        register.figures.allSatisfy({ figure in
            figure.mentions == figure.books.flatMap(\.chapters).reduce(0) { $0 + $1.mentions }
        })
    else { fail("Personenregister: Kapitel weichen ab") }
} catch {
    fail("Personenregister nicht geladen: \(error)")
}

// Import: was das Blatt anbieten darf, kommt aus dem Kern.
let targets = importTargets()
guard targets.maxSources == 20, targets.kinds.map(\.kind) == forms.map(\.kind),
    let figureTargets = targets.kinds.first, figureTargets.folder == "figuren",
    figureTargets.fields.contains(where: { $0.key == "aliase" }),
    !figureTargets.fields.contains(where: { $0.key == "name" || $0.key == "stand" }),
    figureTargets.sections == ["Aussehen", "Stimme", "Eigenarten"],
    !targets.kinds.contains(where: { $0.sections.contains("Verlauf") })
else { fail("Import: Ziele weichen ab: \(targets)") }

// Import: eine Tabelle ansehen, zuordnen, planen und anlegen; ein anderer Plan wird abgelehnt.
let importRoot = FileManager.default.temporaryDirectory.appendingPathComponent("writer-ffi-import-\(UUID().uuidString)")
do {
    try FileManager.default.createDirectory(at: importRoot, withIntermediateDirectories: true)
    try Data("titel: Probe\n".utf8).write(to: importRoot.appendingPathComponent("reihe.yml"))
    let table = importRoot.appendingPathComponent("orte.csv")
    try Data("Name;Art;Notiz\nAlte Mole;Hafen;Am Wasser.\n".utf8).write(to: table)
    let inspected = try importInspect(path: table.path, entryLevel: nil)
    guard case .csv(let delimiter, let columns, let rows) = inspected.content, delimiter == ";", columns.count == 3, rows == 1
    else { fail("Import: Tabelle weicht ab: \(inspected.content)") }
    var mapping = inspected.suggestion
    guard mapping.csvKind == .place, mapping.columns == [.name, .field(key: "art"), .skip] else {
        fail("Import: Vorschlag weicht ab: \(mapping)")
    }
    mapping.columns[2] = .prose
    let sources = [ImportSource(path: table.path, mapping: mapping)]
    let preview = try importPlan(seriesPath: importRoot.path, sources: sources)
    guard preview.entries.map(\.id) == ["alte-mole"], preview.entries[0].exists == false, preview.conflicts.isEmpty else {
        fail("Import: Vorschau weicht ab: \(preview)")
    }
    do {
        _ = try importApply(seriesPath: importRoot.path, sources: sources, fingerprint: "anders")
        fail("Import mit anderem Plan ging durch")
    } catch ImportFailure.Changed(let message) {
        guard !message.isEmpty else { fail("leere Meldung beim geänderten Plan") }
    }
    let result = try importApply(seriesPath: importRoot.path, sources: sources, fingerprint: preview.fingerprint)
    guard result.created == ["almanach/orte/alte-mole.md"], result.failure == nil else {
        fail("Import: Ergebnis weicht ab: \(result)")
    }
    guard try loadAlmanac(path: importRoot.path).entries.map(\.stage) == ["importiert"] else {
        fail("importierter Eintrag fehlt im Almanach")
    }
    do {
        _ = try importInspect(path: importRoot.appendingPathComponent("fehlt.md").path, entryLevel: nil)
        fail("fehlende Datei gelesen")
    } catch ImportFailure.Source(let message) {
        guard !message.isEmpty else { fail("leere Meldung bei fehlender Datei") }
    }
} catch {
    try? FileManager.default.removeItem(at: importRoot)
    fail("Import: unerwarteter Fehler \(error)")
}
try? FileManager.default.removeItem(at: importRoot)

// Export: Manuskript eines Bands in beiden Layouts und eines Kapitels, E-Book eines Bands;
// eine Meldung des Kerns kommt als Text, eine Datei gibt es dann nicht.
do {
    let normPage = try exportManuscript(
        seriesPath: seriesPath, bookFolder: "01-steuerpruefung", chapterFile: nil, layout: .normPage, author: "Ada")
    let standard = try exportManuscript(
        seriesPath: seriesPath, bookFolder: "01-steuerpruefung", chapterFile: nil, layout: .standard, author: nil)
    guard normPage.fileName == "01-steuerpruefung.rtf", standard.fileName == normPage.fileName,
        normPage.bytes.starts(with: Data("{\\rtf1".utf8)), standard.bytes.starts(with: Data("{\\rtf1".utf8)),
        normPage.bytes != standard.bytes
    else { fail("Export: Manuskript des Bands weicht ab") }
    let chapter = try exportManuscript(
        seriesPath: seriesPath, bookFolder: "01-steuerpruefung", chapterFile: "01-kapitel.md", layout: .normPage,
        author: nil)
    guard chapter.fileName == "01-steuerpruefung-01-kapitel.rtf" else {
        fail("Export: Name des Kapitel-Manuskripts weicht ab: \(chapter.fileName)")
    }
    let ebook = try exportEbook(seriesPath: seriesPath, bookFolder: "01-steuerpruefung", author: "Ada")
    guard ebook.fileName == "01-steuerpruefung.epub", ebook.bytes.starts(with: Data("PK".utf8)) else {
        fail("Export: E-Book weicht ab: \(ebook.fileName)")
    }
    do {
        _ = try exportEbook(seriesPath: seriesPath, bookFolder: "99-fehlt", author: nil)
        fail("Export: unbekannter Band exportiert")
    } catch ExportFailure.Refused(let message) {
        guard message.contains("keinen Band") else { fail("Export: Meldung weicht ab: \(message)") }
    }
} catch {
    fail("Export: unerwarteter Fehler \(error)")
}

let chapters = outline.books.reduce(0) { $0 + $1.chapters.count }
let scenes = outline.books.reduce(0) { $0 + $1.chapters.reduce(0) { $0 + $1.scenes.count } }
print("writer-ffi ok: \(outline.books.count) Bände, \(chapters) Kapitel, \(scenes) Szenen")
