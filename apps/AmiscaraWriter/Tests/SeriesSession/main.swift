// Prüft die geöffnete Reihe (SeriesSession) ohne Fenster gegen eine Kopie der
// Testreihe, deren Pfad das erste Argument ist: Umordnen zählt in der
// Reihenübersicht nicht als Bearbeitung, und die Karteikarte des offenen
// Kapitels bleibt dabei stehen. Die Ablagen des Macs liegen wie die
// Kopie in einem temporären Ordner, nie im echten Application Support.
// Aufruf über scripts/series-session-test.sh.
import Foundation

let files = FileManager.default
let place = files.temporaryDirectory
    .appendingPathComponent("amiscara-writer-series-session-\(ProcessInfo.processInfo.processIdentifier)")
let copy = place.appendingPathComponent("reihe")
var checks = 0

@MainActor
func fail(_ message: String) -> Never {
    try? files.removeItem(at: place)
    FileHandle.standardError.write(Data("series-session: \(message)\n".utf8))
    exit(1)
}

@MainActor
func check(_ condition: Bool, _ message: @autoclosure () -> String) {
    checks += 1
    if !condition { fail(message()) }
}

@MainActor
func file(_ chapter: ChapterRef) -> URL {
    SeriesSession.chapterFile(seriesPath: copy.path, chapter: chapter)
}

@MainActor
func diskTime(_ chapter: ChapterRef) -> Date? {
    (try? files.attributesOfItem(atPath: file(chapter).path))?[.modificationDate] as? Date
}

@MainActor
func openSeries() async -> SeriesSession {
    let mac = place.appendingPathComponent("mac")
    let session = SeriesSession(
        path: copy.path,
        logStore: WritingLogStore(file: mac.appendingPathComponent("schreibverlauf.json")),
        recoveryStore: RecoveryStore(folder: mac.appendingPathComponent("wiederherstellung")),
        renumberedStore: RenumberedStore(file: mac.appendingPathComponent("umnummeriert.json")))
    await session.reload()
    return session
}

/// Was "Zuletzt bearbeitet" zeigt.
@MainActor
func recent(_ session: SeriesSession) -> [ChapterRef: Date] {
    Dictionary(uniqueKeysWithValues: session.recentChapters.map { ($0.chapter, $0.modified) })
}

guard CommandLine.arguments.count == 2 else { fail("Aufruf: series-session <Pfad der Testreihe>") }
let one = "01-steuerpruefung", two = "02-ring-und-fundbuero", seven = "07-heldenquest"
func ref(_ book: String, _ file: String) -> ChapterRef { ChapterRef(bookFolder: book, file: file) }
let start = Date(timeIntervalSince1970: 1_700_000_000)
func day(_ n: Int) -> Date { start.addingTimeInterval(Double(n) * 86_400) }
do {
    try files.createDirectory(at: place, withIntermediateDirectories: true)
    try files.copyItem(at: URL(fileURLWithPath: CommandLine.arguments[1]), to: copy)
    // Der Prolog ist am ältesten: die Liste zeigt fünf der sechs Kapitel.
    for (n, chapter) in [
        ref(one, "00-prolog.md"), ref(one, "01-kapitel.md"), ref(two, "01-kapitel.md"),
        ref(two, "02-kapitel.md"), ref(seven, "01-kapitel.md"), ref(one, "02-kapitel.md"),
    ].enumerated() {
        try files.setAttributes([.modificationDate: day(n)], ofItemAtPath: file(chapter).path)
    }
} catch {
    fail("Testreihe nicht vorbereitet: \(error)")
}

let session = await openSeries()
let before = recent(session)
check(before == [
    ref(one, "01-kapitel.md"): day(1), ref(two, "01-kapitel.md"): day(2), ref(two, "02-kapitel.md"): day(3),
    ref(seven, "01-kapitel.md"): day(4), ref(one, "02-kapitel.md"): day(5),
], "Zuletzt bearbeitet vor dem Umordnen: \(before)")

// Kapitel 1 und 2 getauscht: die Zeiten gehen mit, die Dateien sind neu geschrieben
await session.moveChapters(in: one, from: [1], to: 3)
var swapped = before
swapped[ref(one, "01-kapitel.md")] = day(5)
swapped[ref(one, "02-kapitel.md")] = day(1)
check(session.canUndoReorder, "nicht umgeordnet: \(session.info ?? "-")")
check(recent(session) == swapped, "Zuletzt bearbeitet nach dem Umordnen: \(recent(session))")
check(session.book(folder: one).flatMap(session.entryChapter) == ref(one, "01-kapitel.md"),
      "die Karte des Bandes öffnet ein anderes Kapitel")
for name in ["01-kapitel.md", "02-kapitel.md"] {
    check(diskTime(ref(one, name)).map { $0 > day(1000) } == true, "\(name) hat auf der Platte kein neues Datum")
}

// Noch einmal umordnen, dann beide Schritte zurück
await session.moveChapters(in: one, from: [1], to: 3)
check(recent(session) == before, "nach dem zweiten Umordnen: \(recent(session))")
await session.undoReorder()
check(recent(session) == swapped, "nach dem Zurücknehmen: \(recent(session))")
await session.undoReorder()
check(!session.canUndoReorder && recent(session) == before, "nach beiden zurück: \(recent(session))")

// In einen anderen Band an den Anfang und zurück: dort rücken die Kapitel weiter
await session.moveChapter(ref(one, "02-kapitel.md"), toBook: two, at: 0)
check(session.canUndoReorder, "nicht verschoben: \(session.info ?? "-")")
let away = recent(session)
check(away.values.sorted() == before.values.sorted(), "nach dem Verschieben in einen anderen Band: \(away)")
check(session.book(folder: two)?.chapters.count == 3
      && session.book(folder: two).flatMap(session.entryChapter)?.bookFolder == two
      && away.filter { $0.key.bookFolder == two }.values.sorted() == [day(2), day(3), day(5)],
      "die Zeiten im anderen Band: \(away)")

// Ein neuer Start kennt die Zeiten noch
let again = await openSeries()
check(recent(again) == away, "nach einem neuen Start: \(recent(again))")

await session.undoReorder()
check(recent(session) == before, "nach dem Zurücknehmen aus dem anderen Band: \(recent(session))")

// Von außen geschrieben: ab dann gilt das Datum der Datei
do {
    let changed = file(ref(one, "01-kapitel.md"))
    try (String(contentsOf: changed, encoding: .utf8) + "\nNoch ein Satz.\n")
        .write(to: changed, atomically: true, encoding: .utf8)
} catch {
    fail("Kapitel nicht geändert: \(error)")
}
await session.reload()
let written = recent(session)[ref(one, "01-kapitel.md")]
check(written.map { $0 > day(1000) } == true, "eine Änderung von außen zählt nicht: \(String(describing: written))")
check(recent(session)[ref(one, "02-kapitel.md")] == day(5), "das andere Kapitel verliert seine Zeit")

/// Wartet bis zu zehn Sekunden, bis `done` gilt.
@MainActor
func wait(_ what: String, _ done: () -> Bool) async {
    for _ in 0..<1000 {
        if done() { return }
        try? await Task.sleep(for: .milliseconds(10))
    }
    fail("\(what) kam nicht")
}

// Die Karteikarte des offenen Kapitels bleibt, wenn Umordnen es freigibt und neu öffnet.
let open = ref(one, "01-kapitel.md")
session.selection = OutlineSelection(chapter: open)
await wait("das Kapitel") { session.shownChapter == open }
await wait("die Erkennung der Namen") { session.nameScanner != nil }
let revision = session.namesRevision
session.scanNames(text: "Bernadette kommt.", version: 1)
await wait("das Ergebnis der Erkennung") { session.namesRevision > revision }
guard let card = session.names.latest?.names.cards.first else { fail("kein Name erkannt") }
session.cursorNames(keys: [card.key], certain: true)
check(session.names.shown == [card], "die Karte steht nicht rechts: \(session.names.shown)")
await session.moveChapters(in: one, from: [1], to: 3)
let moved = ref(one, "02-kapitel.md")
await wait("das umbenannte Kapitel") { session.shownChapter == moved }
check(session.names.shown == [card], "die Karte ist nach dem Umordnen weg: \(session.names.shown)")
session.selection = OutlineSelection(chapter: ref(one, "00-prolog.md"))
await wait("das andere Kapitel") { session.shownChapter == ref(one, "00-prolog.md") }
check(session.names.shown.isEmpty, "die Karte bleibt im anderen Kapitel: \(session.names.shown)")
await session.undoReorder()

try? files.removeItem(at: place)
print("series-session ok: \(checks) Prüfungen")
