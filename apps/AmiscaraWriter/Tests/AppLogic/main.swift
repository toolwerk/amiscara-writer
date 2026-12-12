// Prüft die Regeln der App ohne AppKit: das Öffnen von Reihen über Adressen
// von außen (ExternalOpen), die Auswahl in der Gliederung (OutlineSelection),
// das Startfenster beim Start von außen (StartWindowGate), das Sichern eines
// Kapitels samt Änderungen von außen (ChapterSaving), die Statistik
// (WritingStats, WritingLogStore), die Schreibmodi (WritingMode) und die
// Fundliste (FindingList). Aufruf über scripts/app-logic-test.sh.
import Foundation

var failures = 0
var checks = 0

@MainActor
func check(_ condition: Bool, _ message: String) {
    checks += 1
    if !condition {
        failures += 1
        FileHandle.standardError.write(Data("app-logic: \(message)\n".utf8))
    }
}

// Adressen lesen
check(ExternalOpen.seriesPath(fromOpenURL: URL(string: "amiscara-writer://open?path=/tmp/reihe")!) == "/tmp/reihe",
      "Pfad aus der Adresse nicht gelesen")
check(ExternalOpen.seriesPath(fromOpenURL: URL(string: "AMISCARA-WRITER://OPEN?path=/tmp/reihe")!) == "/tmp/reihe",
      "Schema und Host sollen ohne Groß- und Kleinschreibung gelten")
check(ExternalOpen.seriesPath(fromOpenURL: URL(string: "amiscara-writer://open?path=%2Ftmp%2Fmit%20leer")!) == "/tmp/mit leer",
      "kodierter Pfad nicht dekodiert")
check(ExternalOpen.seriesPath(fromOpenURL: URL(string: "amiscara-writer://open?path=")!) == nil,
      "leerer Pfad angenommen")
check(ExternalOpen.seriesPath(fromOpenURL: URL(string: "amiscara-writer://open")!) == nil,
      "Adresse ohne Pfad angenommen")
check(ExternalOpen.seriesPath(fromOpenURL: URL(string: "amiscara-writer://delete?path=/tmp/reihe")!) == nil,
      "fremder Befehl angenommen")
check(ExternalOpen.seriesPath(fromOpenURL: URL(string: "https://open?path=/tmp/reihe")!) == nil,
      "fremdes Schema angenommen")

// Entscheidung: bekannte Ordner direkt, alle anderen erst nach Bestätigung
let known = ["/Users/a/reihe", "/Users/a/andere"]
check(ExternalOpen.decision(for: "/Users/a/reihe", known: known).decision == .open,
      "bekannter Ordner soll ohne Rückfrage öffnen")
check(ExternalOpen.decision(for: "/Users/a/fremd", known: known).decision == .confirm,
      "unbekannter Ordner soll nur nach Bestätigung öffnen")
check(ExternalOpen.decision(for: "/Users/a/reihe/unter", known: known).decision == .confirm,
      "Unterordner eines bekannten Ordners gilt nicht als bekannt")
check(ExternalOpen.decision(for: "/Users/a/reihe", known: []).decision == .confirm,
      "ohne bekannte Ordner soll jede Adresse nachfragen")

// Umwege, Schrägstrich am Ende und Links zählen als der Ordner, auf den sie zeigen
let temp = FileManager.default.temporaryDirectory
    .appendingPathComponent("amiscara-writer-app-logic-\(ProcessInfo.processInfo.processIdentifier)")
let knownFolder = temp.appendingPathComponent("bekannt")
let otherFolder = temp.appendingPathComponent("fremd")
let linkToKnown = temp.appendingPathComponent("link-bekannt")
let linkToOther = temp.appendingPathComponent("link-fremd")
do {
    try FileManager.default.createDirectory(at: knownFolder, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: otherFolder, withIntermediateDirectories: true)
    try FileManager.default.createSymbolicLink(at: linkToKnown, withDestinationURL: knownFolder)
    try FileManager.default.createSymbolicLink(at: linkToOther, withDestinationURL: otherFolder)
} catch {
    FileHandle.standardError.write(Data("app-logic: Testordner nicht angelegt: \(error)\n".utf8))
    exit(1)
}
let knownNormalized = [ExternalOpen.normalized(knownFolder.path)]
check(ExternalOpen.decision(for: knownFolder.path + "/", known: knownNormalized).decision == .open,
      "Schrägstrich am Ende soll den bekannten Ordner treffen")
check(ExternalOpen.decision(for: otherFolder.path + "/../bekannt", known: knownNormalized).decision == .open,
      "Umweg über .. soll den bekannten Ordner treffen")
check(ExternalOpen.decision(for: linkToKnown.path + "/", known: knownNormalized).path == knownNormalized[0],
      "Pfad für Rückfrage und Fenster soll der aufgelöste sein")
check(ExternalOpen.decision(for: linkToKnown.path, known: knownNormalized).decision == .open,
      "Link auf den bekannten Ordner soll ihn treffen")
check(ExternalOpen.decision(for: linkToOther.path, known: knownNormalized).decision == .confirm,
      "Link auf einen fremden Ordner soll nachfragen")
check(ExternalOpen.decision(for: knownFolder.path + "/../fremd", known: knownNormalized).decision == .confirm,
      "Umweg aus dem bekannten Ordner hinaus soll nachfragen")
try? FileManager.default.removeItem(at: temp)

// Gemerkt für den nächsten Start wird nur, was der Autor selbst geöffnet hat
var unconfirmed = ExternalOpen.Unconfirmed()
unconfirmed.openedFromAddress("/Users/a/fremd")
check(unconfirmed.toKeep(["/Users/a/reihe", "/Users/a/fremd", "/Users/a/andere"]) == ["/Users/a/reihe", "/Users/a/andere"],
      "Ordner aus einer Adresse soll nicht für den nächsten Start gemerkt werden")
unconfirmed.openedByAuthor("/Users/a/fremd")
check(unconfirmed.toKeep(["/Users/a/reihe", "/Users/a/fremd"]) == ["/Users/a/reihe", "/Users/a/fremd"],
      "selbst geöffneter Ordner soll wieder gemerkt werden")
check(unconfirmed.paths.isEmpty, "selbst geöffneter Ordner bleibt als unbestätigt stehen")

// Auswahl in der Gliederung: anderes Kapitel lädt, andere Szene springt nur
let kapitelA = ChapterRef(bookFolder: "01", file: "a.md")
let kapitelB = ChapterRef(bookFolder: "01", file: "b.md")
let a1 = OutlineSelection(chapter: kapitelA, scene: 1)
let a2 = OutlineSelection(chapter: kapitelA, scene: 2)
let aKapitel = OutlineSelection(chapter: kapitelA, scene: nil)
let b1 = OutlineSelection(chapter: kapitelB, scene: 1)
check(OutlineSelection.change(from: a1, to: a1) == .none, "gleiche Auswahl soll nichts auslösen")
check(OutlineSelection.change(from: a1, to: a2) == .jump, "andere Szene im Kapitel soll nur springen")
check(OutlineSelection.change(from: a2, to: aKapitel) == .jump, "Kapitelzeile im selben Kapitel soll nur springen")
check(OutlineSelection.change(from: a1, to: b1) == .load, "anderes Kapitel soll laden")
check(OutlineSelection.change(from: nil, to: a1) == .load, "erste Auswahl soll laden")
check(OutlineSelection.change(from: a1, to: nil) == .load, "keine Auswahl soll den Text leeren")

// Szenenzeilen erst ab zwei Szenen
check(!OutlineSelection.listsScenes(sceneCount: 0), "ohne Szenen keine Szenenzeilen")
check(!OutlineSelection.listsScenes(sceneCount: 1), "eine Szene ist das Kapitel selbst")
check(OutlineSelection.listsScenes(sceneCount: 2), "ab zwei Szenen Szenenzeilen")

// Nach dem Neuladen bleibt eine Szene nur, wenn die Gliederung sie noch zeigt
check(OutlineSelection.keptScene(2, among: [1, 2, 3]) == 2, "vorhandene Szene soll gewählt bleiben")
check(OutlineSelection.keptScene(3, among: [1, 2]) == nil, "verschwundene Szene soll entfallen")
check(OutlineSelection.keptScene(1, among: [1]) == nil, "Szene eines Kapitels mit nur einer Szene soll entfallen")
check(OutlineSelection.keptScene(nil, among: [1, 2]) == nil, "ohne Szene bleibt keine")

// Sichern: Eingabe plant das Sichern, danach ist das Kapitel sauber
var state = ChapterSaveState()
check(!state.needsAttention, "frisch geladenes Kapitel soll nichts zu sichern haben")
check(state.changed(version: 1) == .scheduleSave, "Eingabe soll das Sichern planen")
check(state.phase == .dirty && state.hasUnsavedInput, "nach Eingabe soll etwas ungesichert sein")
check(state.changed(version: 2) == .scheduleSave, "weitere Eingabe soll das Sichern neu planen")
_ = state.text(EditorText(version: 2, text: "ab"))
check(state.latestText == EditorText(version: 2, text: "ab"), "letzter Text soll gemerkt sein")
check(state.startSave(), "Sichern soll starten dürfen")
check(state.phase == .saving, "während des Sicherns")
check(state.changed(version: 3) == .none, "Eingabe während des Sicherns plant erst nach dem Sichern")
check(state.saved(version: 2, generation: state.surfaceGeneration) == .scheduleSave, "Eingabe während des Sicherns soll ein weiteres Sichern planen")
check(state.phase == .dirty, "Eingabe während des Sicherns bleibt ungesichert")
check(state.startSave(), "zweites Sichern soll starten")
check(state.saved(version: 3, generation: state.surfaceGeneration) == .none, "letzter Stand gesichert")
check(state.phase == .clean && !state.needsAttention, "nach dem Sichern soll alles gesichert sein")

// Sichern scheitert: Text bleibt ungesichert, nächste Eingabe versucht es erneut
state = ChapterSaveState()
_ = state.changed(version: 1)
_ = state.startSave()
_ = state.saveFailed("Platte voll")
check(state.phase == .failed("Platte voll"), "Fehler beim Sichern soll gemeldet sein")
check(state.hasUnsavedInput && state.needsAttention, "nach Fehler soll Schließen nachfragen")
check(state.isWritable, "nach Fehler soll Schreiben weitergehen")
check(state.changed(version: 2) == .scheduleSave, "nach Fehler soll die nächste Eingabe erneut sichern")
check(state.startSave(), "nach Fehler soll Sichern wieder starten dürfen")

// Änderung von außen ohne ungesicherte Eingabe: übernehmen ohne Rückfrage
state = ChapterSaveState()
check(state.disk(.modified) == .replaceFromDisk, "saubere Änderung von außen soll übernommen werden")
check(state.startReplace(with: "neu von außen"), "Ersetzen soll starten")
check(!state.isWritable, "während des Ersetzens soll nicht getippt werden")
check(!state.startSave(), "während des Ersetzens soll nicht gesichert werden")
check(state.changed(version: 1) == .none, "Änderung durch das Ersetzen plant kein Sichern")
check(state.text(EditorText(version: 1, text: "neu von außen")) == .none, "Ersetzen angewandt")
check(state.phase == .clean && !state.needsAttention, "nach dem Ersetzen soll das Kapitel sauber sein")

// Ersetzen greift nicht, weil dazwischen getippt wurde: Konflikt statt Verlust
state = ChapterSaveState()
_ = state.disk(.modified)
_ = state.startReplace(with: "von außen")
check(state.text(EditorText(version: 1, text: "eigener Text")) == .showConflict,
      "abgelehntes Ersetzen soll als Konflikt gemeldet werden")
check(state.phase == .conflict && !state.isWritable && !state.startSave(),
      "im Konflikt soll weder getippt noch gesichert werden")

// Gleicher Text von außen: nichts zu ersetzen
state = ChapterSaveState()
_ = state.disk(.modified)
_ = state.startReplace(with: "gleich")
state.replaceNotNeeded()
check(state.phase == .clean, "gleicher Text von außen soll nichts ändern")

// Änderung von außen bei ungesicherter Eingabe: Konflikt, Sichern stoppt
state = ChapterSaveState()
_ = state.changed(version: 1)
check(state.disk(.modified) == .showConflict, "Änderung auf beiden Seiten soll ein Konflikt sein")
check(!state.startSave(), "im Konflikt soll nicht gesichert werden")
check(state.changed(version: 2) == .none, "im Konflikt plant Eingabe kein Sichern")
check(state.needsAttention, "Konflikt soll beim Schließen nachfragen")
check(!state.startReplace(with: "x") && state.phase == .conflict, "im Konflikt soll nichts ersetzt werden")
check(state.resolved(version: 2) == .none, "nach der Wahl soll das Kapitel sauber sein")
check(state.phase == .clean && !state.needsAttention, "nach der Wahl ist alles gesichert")

// Änderung von außen während des Sicherns: Konflikt, auch wenn das Sichern danach gelingt
state = ChapterSaveState()
_ = state.changed(version: 1)
_ = state.startSave()
check(state.disk(.modified) == .showConflict, "Änderung während des Sicherns soll ein Konflikt sein")
check(state.saved(version: 1, generation: state.surfaceGeneration) == .none && state.phase == .conflict, "der Konflikt soll bleiben")

// Sichern abgelehnt, weil die Datei sich geändert hat
state = ChapterSaveState()
_ = state.changed(version: 1)
_ = state.startSave()
check(state.saveRefused() == .showConflict, "abgelehntes Sichern soll ein Konflikt sein")
check(state.hasUnsavedInput, "abgelehntes Sichern lässt den Text ungesichert")

// Änderung von außen nach Fehler beim Sichern: Konflikt
state = ChapterSaveState()
_ = state.changed(version: 1)
_ = state.startSave()
_ = state.saveFailed("x")
check(state.disk(.modified) == .showConflict, "Änderung nach Fehler soll ein Konflikt sein")

// Datei verschwunden: Text bleibt, kein Sichern, kein Neuanlegen von selbst
state = ChapterSaveState()
check(state.disk(.removed) == .showMissing, "verschwundene Datei soll gemeldet werden")
check(state.phase == .missing && !state.isWritable && !state.startSave(),
      "fehlende Datei soll nicht von selbst neu angelegt werden")
check(state.needsAttention, "fehlende Datei soll beim Schließen nachfragen")
check(state.saveRefused() == .none && state.phase == .missing, "abgelehntes Sichern lässt die Meldung stehen")
check(state.saveFailed("x") == .none && state.phase == .missing, "Fehler lässt die Meldung stehen")
check(state.disk(.modified) == .showConflict, "zurückgekehrte andere Datei soll ein Konflikt sein")
_ = state.disk(.removed)
check(state.diskUnchanged() == .none && state.phase == .clean, "unverändert zurückgekehrte Datei soll sauber sein")
_ = state.changed(version: 1)
_ = state.disk(.removed)
check(state.diskUnchanged() == .scheduleSave, "zurückgekehrte Datei mit Eingabe soll sichern")
check(state.resolved(version: 1) == .none, "wieder angelegt")

// Verschwunden während des Ersetzens: Meldung statt Ersetzen
state = ChapterSaveState()
_ = state.disk(.modified)
_ = state.startReplace(with: "x")
check(state.disk(.removed) == .showMissing && state.pendingReplace == nil, "verschwunden beim Ersetzen")
check(state.text(EditorText(version: 0, text: "alt")) == .none && state.phase == .missing,
      "späte Antwort auf das Ersetzen ändert nichts")

// Neu geladene Fläche mit Text, den die Datei nicht hat: ungesichert
state = ChapterSaveState(unsaved: true)
check(state.hasUnsavedInput && state.needsAttention, "nachgeladener ungesicherter Text soll gesichert werden")
check(state.startSave(), "nachgeladener Text darf gesichert werden")
check(state.saved(version: 0, generation: state.surfaceGeneration) == .none && state.phase == .clean, "nachgeladener Text gesichert")

// Fläche lädt neu (Absturz ihres Prozesses) mit dem zuletzt gemeldeten Text
state = ChapterSaveState()
_ = state.changed(version: 3)
_ = state.text(EditorText(version: 3, text: "neu"))
check(state.surfaceReloaded(text: "neu", unsaved: true) == .scheduleSave, "nachgeladener ungesicherter Text soll gesichert werden")
check(state.hasUnsavedInput && state.editorVersion == 0, "Zählung beginnt neu, Text bleibt ungesichert")
check(state.latestText == EditorText(version: 0, text: "neu"),
      "nach dem Neuladen soll der gezeigte Text der letzte bekannte bleiben, nie der vom Öffnen")
check(state.surfaceReloaded(text: "neu", unsaved: false) == .none && state.phase == .clean, "gesicherter Text nach Neuladen")
_ = state.changed(version: 1)
_ = state.disk(.modified)
check(state.surfaceReloaded(text: "neu", unsaved: true) == .none && state.phase == .conflict, "offener Konflikt bleibt nach Neuladen")
_ = state.disk(.removed)
check(state.surfaceReloaded(text: "neu", unsaved: false) == .none && state.phase == .missing, "fehlende Datei bleibt nach Neuladen")
state = ChapterSaveState()
_ = state.disk(.modified)
_ = state.startReplace(with: "x")
check(state.surfaceReloaded(text: "neu", unsaved: true) == .showConflict && state.phase == .conflict && state.pendingReplace == nil,
      "Neuladen während des Ersetzens soll ein Konflikt sein, nie den alten Text über die neue Fassung sichern")

// Fläche lädt neu, während eine Sicherung der alten Seite läuft: deren Ende zählt nicht
state = ChapterSaveState()
_ = state.changed(version: 5)
_ = state.startSave()
let oldGeneration = state.surfaceGeneration
check(state.surfaceReloaded(text: "neu", unsaved: true) == .scheduleSave, "nachgeladener Text soll gesichert werden")
_ = state.changed(version: 5)
check(state.saved(version: 5, generation: oldGeneration) == .scheduleSave && state.hasUnsavedInput,
      "Sicherung der alten Seite soll Eingaben der neuen Seite nicht als gesichert zählen")

// Schließen eines Kapitels nur ohne ungesicherte Eingabe und ohne offene Wahl
state = ChapterSaveState()
check(state.mayCloseDocument, "sauberes Kapitel darf geschlossen werden")
_ = state.changed(version: 1)
check(!state.mayCloseDocument, "ungesicherte Eingabe verbietet das Schließen")
_ = state.startSave()
check(!state.mayCloseDocument, "laufendes Sichern verbietet das Schließen")
_ = state.saved(version: 1, generation: state.surfaceGeneration)
check(state.mayCloseDocument, "nach dem Sichern darf geschlossen werden")
_ = state.disk(.removed)
check(!state.mayCloseDocument, "fehlende Datei verbietet das Schließen")
state = ChapterSaveState()
_ = state.changed(version: 1)
_ = state.disk(.modified)
check(!state.mayCloseDocument, "offener Konflikt verbietet das Schließen")

// Nach einer Wahl: eine danach gefundene Fassung von außen wird wieder erkannt
_ = state.resolved(version: 1)
check(state.phase == .clean, "nach der Wahl sauber")
check(state.disk(.modified) == .replaceFromDisk, "die erneute Prüfung nach der Wahl soll eine dritte Fassung finden")
state = ChapterSaveState()
_ = state.changed(version: 1)
_ = state.disk(.modified)
_ = state.changed(version: 2)
check(state.resolved(version: 1) == .scheduleSave && state.hasUnsavedInput,
      "Eingabe nach dem gewählten Stand soll nach der Wahl gesichert werden")

// Zeitpunkt des Sicherns: zwei Sekunden Pause, höchstens zehn Sekunden nach der ersten Eingabe
check(SaveTiming.delay(sinceFirstUnsaved: 0) == 2, "Pause von zwei Sekunden")
check(SaveTiming.delay(sinceFirstUnsaved: 9) == 1, "spätestens zehn Sekunden nach der ersten Eingabe")
check(SaveTiming.delay(sinceFirstUnsaved: 30) == 0, "überfälliges Sichern sofort")

// Startfenster beim Start durch Adresse oder Ordner: höchstens eins je Lauf
do {
    var gate = StartWindowGate()
    gate.want(hasWindow: false)
    check(gate.take(hasWindow: false, canOpen: true), "ohne Fenster soll das Startfenster öffnen")
    check(!gate.take(hasWindow: false, canOpen: true), "dasselbe Startfenster soll nur einmal öffnen")
    gate.want(hasWindow: false)
    check(!gate.take(hasWindow: false, canOpen: true), "ein zweiter Aufruf im selben Lauf soll kein Startfenster öffnen")

    var withWindow = StartWindowGate()
    withWindow.want(hasWindow: true)
    check(!withWindow.take(hasWindow: true, canOpen: true), "mit Fenster soll kein Startfenster öffnen")

    var early = StartWindowGate()
    early.want(hasWindow: false)
    check(!early.take(hasWindow: false, canOpen: false), "ohne Menü soll das Startfenster warten")
    check(early.take(hasWindow: false, canOpen: true), "mit dem Menü soll das wartende Startfenster öffnen")

    var appeared = StartWindowGate()
    appeared.want(hasWindow: false)
    check(!appeared.take(hasWindow: true, canOpen: true), "ein inzwischen erschienenes Fenster soll das Startfenster ersetzen")

    var unasked = StartWindowGate()
    check(!unasked.take(hasWindow: false, canOpen: true), "ohne Pfade von außen soll kein Startfenster öffnen")
}

// Statistik: Tage als Schlüssel in Ortszeit
do {
    var berlin = Calendar(identifier: .gregorian)
    berlin.timeZone = TimeZone(identifier: "Europe/Berlin")!
    func date(_ iso: String) -> Date { ISO8601DateFormatter().date(from: iso)! }
    check(WritingDay.key(for: date("2026-12-12T10:00:00Z"), calendar: berlin) == "2026-12-12", "Tag als JJJJ-MM-TT")
    check(WritingDay.key(for: date("2026-12-12T23:30:00Z"), calendar: berlin) == "2026-12-13",
          "kurz nach Mitternacht Ortszeit zählt der neue Tag")
    check(WritingDay.key(for: date("2026-01-04T22:59:59Z"), calendar: berlin) == "2026-01-04",
          "kurz vor Mitternacht Ortszeit zählt der alte Tag")
    let recent = WritingDay.recent(3, until: date("2026-03-01T12:00:00Z"), calendar: berlin)
        .map { WritingDay.key(for: $0, calendar: berlin) }
    check(recent == ["2026-03-01", "2026-02-28", "2026-02-27"], "letzte Tage, neuester zuerst, über die Monatsgrenze")
    check(WritingDay.recent(0, until: Date(), calendar: berlin).isEmpty, "null Tage sind keine")

    // Verlauf je Tag
    var log = WritingLog()
    log.add(300, on: "2026-12-11")
    log.add(120, on: "2026-12-12")
    log.add(-20, on: "2026-12-12")
    log.add(0, on: "2026-12-10")
    check(log.words(on: "2026-12-12") == 100, "Saldo des Tages: Gelöschtes zieht ab")
    check(log.words(on: "2026-12-11") == 300 && log.words(on: "2026-12-09") == 0, "andere Tage bleiben, fehlende sind 0")
    check(log.days["2026-12-10"] == nil, "ein Sichern ohne Änderung legt keinen Tag an")
    let rows = log.recent(4, until: date("2026-12-12T10:00:00Z"), calendar: berlin)
    check(rows.map(\.words) == [100, 300, 0, 0], "Verlauf mit Tagen ohne Schreiben")
    log.add(-500, on: "2026-12-13")
    check(log.words(on: "2026-12-13") == -500, "ein Tag darf im Minus stehen")

    // Höchstens 400 Tage, die ältesten gehen
    var long = WritingLog()
    for day in 0..<(WritingLog.keptDays + 5) {
        long.add(1, on: String(format: "2000-%04d", day))
    }
    check(long.days.count == WritingLog.keptDays, "Verlauf wird auf die aufbewahrten Tage gekürzt")
    check(long.words(on: "2000-0004") == 0 && long.words(on: "2000-0005") == 1, "die ältesten Tage gehen zuerst")

    // Datei des Verlaufs: je Reihe, lesbar nach dem Schreiben, Unbekanntes scheitert sauber
    var file = WritingLogFile()
    file.series["/reihe"] = log
    let data = try! JSONEncoder().encode(file)
    check((try? JSONDecoder().decode(WritingLogFile.self, from: data)) == file, "Verlaufsdatei liest sich wie geschrieben")
    check(String(data: data, encoding: .utf8)!.contains("\"reihen\""), "Verlaufsdatei nennt die Reihen")
    check((try? JSONDecoder().decode(WritingLogFile.self, from: Data("[]".utf8))) == nil, "fremder Inhalt ist kein Verlauf")

    // Wörter des offenen Kapitels von Sichern zu Sichern
    var tracker = ChapterWordTracker()
    check(tracker.words == nil, "ohne Kapitel keine Wortzahl")
    check(tracker.saved(words: 50) == 0 && tracker.words == 50, "Sichern ohne geladenen Stand zählt nichts")
    tracker.loaded(words: 1000)
    check(tracker.saved(words: 1040) == 40, "neue Wörter zählen beim Sichern")
    check(tracker.saved(words: 1040) == 0, "Sichern ohne Änderung zählt nichts")
    check(tracker.saved(words: 1010) == -30, "gelöschte Wörter ziehen ab")
    tracker.loaded(words: 5000)
    check(tracker.saved(words: 5003) == 3, "eine Fassung von außen zählt nicht, erst was danach geschrieben wird")
    tracker.closed()
    check(tracker.words == nil, "nach dem Schließen keine Wortzahl")

    // Ziele
    check(WritingGoal.percent(words: 999, goal: 1000) == 99, "Prozent abgerundet, 100 erst am Ziel")
    check(WritingGoal.percent(words: 1500, goal: 1000) == 150, "Prozent über dem Ziel")
    check(WritingGoal.percent(words: Int.max, goal: 50) == Int.max, "riesige Wortzahl bricht die Prozente nicht ab")
    check(WritingGoal.percent(words: -5, goal: 1000) == 0 && WritingGoal.percent(words: 5, goal: 0) == nil,
          "Prozent nie unter 0, ohne Ziel keine")
    check(WritingGoal.parse("") == .none && WritingGoal.parse("  ") == .none, "leeres Feld heißt kein Ziel")
    check(WritingGoal.parse("90000") == .goal(90000) && WritingGoal.parse(" 0 ") == .goal(0), "Zahl als Ziel")
    check(WritingGoal.parse("90.000") == .goal(90000) && WritingGoal.parse("1 500") == .goal(1500),
          "Tausender mit Punkt oder Leerzeichen")
    for wrong in ["viele", "-5", "+5", "1,5", "12a", ".", "5.", "١٢", "99999999999999999999", "100000001"] {
        check(WritingGoal.parse(wrong) == .invalid, "„\(wrong)“ ist kein Ziel")
    }
    check(WritingGoal.parse("100000000") == .goal(WritingGoal.maximum), "das größte Ziel gilt noch")

    // Buchung eines Fensters: Sitzung, offenes Kapitel, Bände
    let chapters: [(file: String, words: UInt64)] = [("01.md", 100), ("02.md", 200), ("03.md", 300)]
    let first = WordBooking.key(bookFolder: "01-band", file: "01.md")
    let second = WordBooking.key(bookFolder: "01-band", file: "02.md")
    var booking = WordBooking()
    check(booking.session == 0 && booking.chapterWords == nil, "neues Fenster: Sitzung 0, kein Kapitel")
    check(booking.bookWords(folder: "01-band", chapters: chapters) == 600, "Band als Summe der Gliederung")
    booking.loaded(chapter: first, words: 100)
    check(booking.saved(words: 600) == 500 && booking.session == 500 && booking.chapterWords == 600,
          "Sichern bucht den Saldo auf die Sitzung")
    check(booking.bookWords(folder: "01-band", chapters: chapters) == 1100, "Band mit dem Stand des offenen Kapitels")
    booking.closed()
    booking.loaded(chapter: second, words: 200)
    check(booking.bookWords(folder: "01-band", chapters: chapters) == 1100,
          "nach dem Kapitelwechsel behält der Band die Wörter des vorigen Kapitels")
    check(booking.bookWords(folder: "02-band", chapters: chapters) == 600,
          "gleiche Dateinamen in einem anderen Band bleiben beim Stand der Gliederung")
    check(booking.saved(words: 180) == -20 && booking.session == 480, "Gelöschtes zieht von der Sitzung ab")
    check(booking.bookWords(folder: "01-band", chapters: chapters) == 1080, "Band folgt jedem Sichern")
    let reloaded: [(file: String, words: UInt64)] = [("01.md", 610), ("02.md", 150), ("03.md", 300)]
    booking.outlineLoaded()
    check(booking.bookWords(folder: "01-band", chapters: reloaded) == 1090,
          "neu geladene Gliederung gilt, nur das offene Kapitel behält seinen Stand")
    booking.closed()
    booking.outlineLoaded()
    check(booking.bookWords(folder: "01-band", chapters: reloaded) == 1060, "ohne offenes Kapitel gilt die Gliederung ganz")
    check(booking.session == 480, "die Sitzung übersteht Schließen und Neuladen")

    // Fassung von außen: zählt erst als Stand, wenn der Editor sie zeigt, und nie als geschrieben
    var outside = WordBooking()
    outside.loaded(chapter: first, words: 100)
    outside.replacing(with: "von außen")
    check(outside.chapterWords == 100, "vor der Antwort der Fläche gilt der alte Stand")
    check(!outside.tookOutside("getippt"), "anderer Text der Fläche ist nicht die Fassung von außen")
    check(outside.saved(words: 101) == 1 && outside.session == 1,
          "Konflikt nach Eingabe: meine Fassung zählt gegen den Stand davor, nicht gegen die Fassung von außen")
    outside.replacing(with: "von außen")
    check(outside.tookOutside("von außen"), "die Fläche zeigt die Fassung von außen")
    check(!outside.tookOutside("von außen"), "dieselbe Antwort zählt nur einmal")
    outside.loaded(chapter: first, words: 600)
    check(outside.session == 1 && outside.chapterWords == 600, "die Fassung von außen ändert den Stand, nicht die Sitzung")
    check(outside.saved(words: 603) == 3 && outside.session == 4, "danach zählt, was dazukommt")
    outside.replacing(with: "noch eine")
    outside.closed()
    check(!outside.tookOutside("noch eine"), "nach dem Schließen wartet kein Ersetzen mehr")
    var unnamed = WordBooking()
    unnamed.loaded(chapter: nil, words: 10)
    check(unnamed.saved(words: 15) == 5 && unnamed.bookWords(folder: "01-band", chapters: chapters) == 600,
          "ohne Schlüssel zählt die Sitzung, der Band bleibt bei der Gliederung")
    check(WordBooking().bookWords(folder: "01-band", chapters: []) == 0, "Band ohne Kapitel hat keine Wörter")
}

// Ablage des Verlaufs: je Reihe, übersteht einen neuen Start, überschreibt nichts Unverstandenes
do {
    let folder = temp.appendingPathComponent("verlauf")
    try? FileManager.default.removeItem(at: folder)
    let file = folder.appendingPathComponent("schreibverlauf.json")
    let store = WritingLogStore(file: file)
    check(store.log(forSeriesAt: "/reihe/a").days.isEmpty, "ohne Datei ist der Verlauf leer")
    check(store.add(120, on: "2026-12-12", forSeriesAt: "/reihe/a").words(on: "2026-12-12") == 120, "Sichern bucht auf den Tag")
    store.add(-20, on: "2026-12-12", forSeriesAt: "/reihe/a")
    store.add(7, on: "2026-12-12", forSeriesAt: "/reihe/b")
    let again = WritingLogStore(file: file)
    check(again.log(forSeriesAt: "/reihe/a").words(on: "2026-12-12") == 100, "der Verlauf übersteht einen neuen Start")
    check(again.log(forSeriesAt: "/reihe/b").words(on: "2026-12-12") == 7, "jede Reihe hat ihren Verlauf")
    check(again.log(forSeriesAt: "/reihe/a/../a/").words(on: "2026-12-12") == 100, "Umwege im Pfad zählen als dieselbe Reihe")

    // Unverstandene Datei: beiseitegelegt, dann neu begonnen
    try? Data("kein Verlauf".utf8).write(to: file)
    let fresh = WritingLogStore(file: file)
    let aside = folder.appendingPathComponent("schreibverlauf-unlesbar.json")
    check(fresh.log(forSeriesAt: "/reihe/a").days.isEmpty, "eine unverstandene Datei ergibt einen leeren Verlauf")
    check((try? String(contentsOf: aside, encoding: .utf8)) == "kein Verlauf", "die unverstandene Datei liegt beiseite")
    fresh.add(5, on: "2026-12-13", forSeriesAt: "/reihe/a")
    check(WritingLogStore(file: file).log(forSeriesAt: "/reihe/a").words(on: "2026-12-13") == 5,
          "nach dem Beiseitelegen wird wieder gesichert")

    // Vorhanden, aber nicht zu lesen: dieser Lauf schreibt nichts darüber
    let blocked = folder.appendingPathComponent("gesperrt.json")
    WritingLogStore(file: blocked).add(40, on: "2026-12-10", forSeriesAt: "/reihe/a")
    let held = try? Data(contentsOf: blocked)
    check(held != nil, "Datei für den gesperrten Fall nicht angelegt")
    try? FileManager.default.setAttributes([.posixPermissions: 0o000], ofItemAtPath: blocked.path)
    if (try? Data(contentsOf: blocked)) == nil {
        let unreadable = WritingLogStore(file: blocked)
        check(unreadable.log(forSeriesAt: "/reihe/a").days.isEmpty, "eine nicht lesbare Datei ergibt einen leeren Verlauf")
        unreadable.add(9, on: "2026-12-13", forSeriesAt: "/reihe/a")
        check(unreadable.log(forSeriesAt: "/reihe/a").words(on: "2026-12-13") == 9, "die Zahlen des Laufs bleiben im Speicher")
        try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: blocked.path)
        check((try? Data(contentsOf: blocked)) == held, "was nicht zu lesen ist, wird nicht ersetzt")
        check(WritingLogStore(file: blocked).log(forSeriesAt: "/reihe/a").words(on: "2026-12-10") == 40,
              "die Tage der gesperrten Datei sind nach dem Lauf noch da")
    } else {
        // Als root ist jede Datei lesbar; der Fall lässt sich dann nicht stellen.
        try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: blocked.path)
    }

    // Ohne Datei nur im Speicher
    let memory = WritingLogStore(file: nil)
    check(memory.add(3, on: "2026-12-13", forSeriesAt: "/reihe/a").words(on: "2026-12-13") == 3, "ohne Datei zählt der Lauf")
    try? FileManager.default.removeItem(at: temp)
}

// Schreibmodi: Abbildung auf die Editor-Fläche, Rückfall und Ablage
do {
    check(FocusMode.allCases.map(\.surfaceValue) == ["aus", "absatz", "satz"], "Stufen des Fokus falsch abgebildet")
    check(WritingMode() == WritingMode(focus: .off, typewriter: false), "ohne Angabe sollen beide Modi aus sein")
    check(WritingMode(focusRaw: "sentence", typewriter: true) == WritingMode(focus: .sentence, typewriter: true),
          "gespeicherte Stufe nicht gelesen")
    check(WritingMode(focusRaw: nil, typewriter: false).focus == .off, "fehlende Stufe soll aus sein")
    check(WritingMode(focusRaw: "wort", typewriter: true) == WritingMode(focus: .off, typewriter: true),
          "unbekannte Stufe soll aus sein, die Schreibmaschine bleibt")

    let settings = WritingMode(focus: .paragraph, typewriter: true).surfaceSettings
    check(settings.count == 2, "schreibmodus soll genau zwei Felder haben")
    check(settings["fokus"] as? String == "absatz", "fokus fehlt in den Einstellungen der Fläche")
    check(settings["schreibmaschine"] as? Bool == true, "schreibmaschine fehlt in den Einstellungen der Fläche")
    // Als JSON muss die Schreibmaschine ein Boolean bleiben, keine Zahl.
    let json = (try? JSONSerialization.data(withJSONObject: settings, options: [.sortedKeys]))
        .flatMap { String(data: $0, encoding: .utf8) }
    check(json == #"{"fokus":"absatz","schreibmaschine":true}"#, "Einstellungen der Fläche als JSON falsch: \(json ?? "nil")")

    let suite = "amiscara-writer-app-logic-\(UUID().uuidString)"
    if let defaults = UserDefaults(suiteName: suite) {
        check(WritingMode.stored(in: defaults) == WritingMode(), "ohne gespeicherte Werte sollen beide Modi aus sein")
        defaults.set(FocusMode.sentence.rawValue, forKey: WritingMode.focusKey)
        defaults.set(true, forKey: WritingMode.typewriterKey)
        check(WritingMode.stored(in: defaults) == WritingMode(focus: .sentence, typewriter: true),
              "gespeicherte Modi nicht gelesen")
        defaults.set(7, forKey: WritingMode.focusKey)
        check(WritingMode.stored(in: defaults).focus == .off, "ein fremder Wert soll als aus gelten")
        defaults.removePersistentDomain(forName: suite)
    } else {
        check(false, "eigene Ablage für den Test nicht angelegt")
    }
}

// Fundliste: offen, gewollt, verworfen, Filter und Markierungen im Kapitel
do {
    let markt = ChapterRef(bookFolder: "01-erster", file: "02-markt.md")
    let abschied = ChapterRef(bookFolder: "01-erster", file: "03-abschied.md")
    func item(
        _ id: Int, origin: String = "Konsistenz", chapter: ChapterRef? = nil, line: UInt64? = nil,
        message: String, place: String? = nil, intended: Bool = false
    ) -> FindingItem {
        let path = chapter.map { "baende/\($0.bookFolder)/manuskript/\($0.file)" } ?? "almanach/figuren/merle.md"
        return FindingItem(
            id: id, key: FindingKey(kind: "lebenszeit", path: path, message: message, place: place),
            origin: origin, path: path, chapter: chapter, line: line, excerpt: nil, message: message,
            proposal: nil, intended: intended)
    }
    let found = [
        item(0, line: 9, message: "Alter"),
        item(1, chapter: markt, line: 14, message: "Nach dem Tod", place: "aa"),
        item(2, chapter: markt, line: 20, message: "Nach dem Tod", place: "bb"),
        item(3, chapter: markt, message: "Ohne Zeile"),
        item(4, origin: "Stil", chapter: abschied, line: 3, message: "Füllwort", place: "cc", intended: true),
        item(5, origin: "Stil", chapter: markt, line: 14, message: "Füllwort", place: "aa"),
    ]
    var list = FindingList()
    check(list.openCount == 0 && list.origins.isEmpty && list.marks(for: markt).isEmpty, "leere Fundliste ist nicht leer")
    list.replace(with: found)
    check(list.openCount == 5, "offene Funde falsch gezählt: \(list.openCount)")
    check(list.origins == ["Konsistenz", "Stil"], "Herkunft nicht in der Reihenfolge der Funde: \(list.origins)")
    check(list.visible(origin: nil, showDone: false).map(\.id) == [0, 1, 2, 3, 5], "offene Funde falsch gefiltert")
    check(list.visible(origin: nil, showDone: true).map(\.id) == [0, 1, 2, 3, 4, 5], "erledigte Funde fehlen")
    check(list.visible(origin: "Stil", showDone: false).map(\.id) == [5], "Filter nach Herkunft falsch")
    check(list.visible(origin: "Stil", showDone: true).map(\.id) == [4, 5], "Filter nach Herkunft mit Erledigten falsch")
    check(list.state(of: found[4]) == .intended, "gewollter Fund gilt nicht als gewollt")
    func marked(_ list: FindingList, _ chapter: ChapterRef) -> [UInt64] {
        list.marks(for: chapter).filter { !$0.hidden }.map(\.line)
    }
    check(
        list.marks(for: markt) == [
            FindingLine(line: 14, text: "Nach dem Tod", hidden: false),
            FindingLine(line: 20, text: "Nach dem Tod", hidden: false),
            FindingLine(line: 14, text: "Füllwort", hidden: false),
        ], "Markierungen des Kapitels falsch: \(list.marks(for: markt))")
    check(list.marks(for: abschied) == [FindingLine(line: 3, text: "Füllwort", hidden: true)],
          "gewollter Fund ist im Text nicht verborgen")

    // Verwerfen gilt für genau eine Stelle und merkt nichts auf Dauer.
    list.dismiss(found[1].key)
    check(list.state(of: list.items[1]) == .dismissed && list.state(of: list.items[2]) == .open,
          "Verwerfen trifft nicht genau eine Stelle")
    check(list.openCount == 4 && marked(list, markt) == [20, 14], "verworfener Fund bleibt markiert")
    check(list.marks(for: markt).count == 3, "die Fläche verliert die Stelle eines verworfenen Funds")
    check(list.visible(origin: nil, showDone: false).map(\.id) == [0, 2, 3, 5], "verworfener Fund bleibt offen")
    check(list.visible(origin: nil, showDone: true).count == 6, "verworfener Fund fehlt unter den erledigten")
    // Ein neuer Lauf behält, was verworfen ist.
    list.replace(with: found)
    check(list.state(of: list.items[1]) == .dismissed, "neuer Lauf vergisst verworfene Funde")
    list.restore(found[1].key)
    check(list.state(of: list.items[1]) == .open && list.openCount == 5, "Zurücknehmen öffnet den Fund nicht")

    // Gewollt und zurück; gewollt gilt auch für einen verworfenen Fund.
    list.dismiss(found[2].key)
    list.setIntended(found[2].key, true)
    check(list.state(of: list.items[2]) == .intended && list.items[1].intended == false,
          "Gewollt trifft nicht genau eine Stelle")
    check(marked(list, markt) == [14, 14], "gewollter Fund bleibt markiert")
    list.setIntended(found[2].key, false)
    check(list.state(of: list.items[2]) == .dismissed, "nach dem Zurücknehmen von Gewollt gilt Verworfen nicht mehr")

    // Ein seit dem Lauf geändertes Kapitel: Seine Zeilen gelten bis zum nächsten Lauf nicht mehr.
    check(!list.isStale(markt) && !list.hasStaleFindings, "frische Liste gilt als veraltet")
    list.markStale(markt)
    check(list.isStale(markt) && !list.isStale(abschied) && list.hasStaleFindings, "geändertes Kapitel gilt nicht als veraltet")
    list.replace(with: found)
    check(!list.isStale(markt) && !list.hasStaleFindings, "neuer Lauf behält veraltete Kapitel")
    list.replace(with: found, stale: [abschied])
    check(list.isStale(abschied), "während des Laufs geändertes Kapitel gilt nicht als veraltet")
    list.replace(with: [found[0]], stale: [abschied])
    check(!list.hasStaleFindings, "veraltetes Kapitel ohne Funde zählt")

    // Die Fläche nimmt höchstens 1000 Markierungen.
    var many = FindingList()
    many.replace(with: (0..<1200).map { item($0, chapter: markt, line: UInt64($0 + 1), message: "Fund \($0)") })
    check(many.marks(for: markt).count == FindingList.maxMarks, "mehr Markierungen als die Fläche nimmt")
    check(FindingList.place(name: "02 Markt", line: 14) == "02 Markt, Zeile 14", "Fundstelle mit Zeile falsch")
    check(FindingList.place(name: "almanach/figuren/merle.md", line: nil) == "almanach/figuren/merle.md",
          "Fundstelle ohne Zeile falsch")
}

if failures > 0 {
    FileHandle.standardError.write(Data("app-logic: \(failures) von \(checks) Prüfungen fehlgeschlagen\n".utf8))
    exit(1)
}
print("app-logic ok: \(checks) Prüfungen")
