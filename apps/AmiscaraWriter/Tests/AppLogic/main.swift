// Prüft die Regeln der App ohne AppKit: das Öffnen von Reihen über Adressen
// von außen (ExternalOpen), die Übergabe der geladenen Reihe an ihr neues
// Fenster (SeriesHandover), die Auswahl in der Gliederung (OutlineSelection),
// das Startfenster beim Start von außen (StartWindowGate), das Sichern eines
// Kapitels samt Änderungen von außen (ChapterSaving), die Statistik
// (WritingStats, WritingLogStore), die Schreibmodi (WritingMode),
// Schnappschüsse samt Vergleich zweier Fassungen (Versions), das
// Export-Blatt (ExportRules), die
// Reihenübersicht (SeriesOverview), das Umordnen in der Gliederung
// (OutlineReorder), die Lage der Einträge auf dem Zeitstrahl (Timeline),
// den Figurenverlauf (FigureCourse), das Personenregister (FigureRegister), Liste und Formular des Almanachs
// (AlmanacRules), den Import von Dateien (ImportRules), die Fundliste
// (FindingList), die Einstellungen (SettingsRules), Notkopien für die
// Wiederherstellung, auch die ohne Reihe (OrphanedTexts), und die Reihen der
// letzten Sitzung (Recovery), die
// Warteschlange für Sichern und Laden des Almanachs (SerialWork) und welche
// Erkennung von Namen zählt samt Karteikarte (NameMarks). Aufruf über
// scripts/app-logic-test.sh.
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

/// Der Schreibverlauf in den Reihenordnern, nachgestellt wie im Kern: je Reihe
/// und Gerät die Tage und die letzte Buchung.
final class FakeLogFolder: @unchecked Sendable {
    struct Failure: Error {}
    private let lock = NSLock()
    private var logs: [String: [String: WritingLogFolder.Log]] = [:]
    private var refused = false
    private var losesAnswer = false
    private var booked = 0
    private var isAway = false
    private var isUnreadable = false
    private var delay: TimeInterval = 0
    private let gate = NSCondition()
    private var isHeld = false

    /// Hält jedes Eintragen an, das ab jetzt beginnt, bis zum Freigeben.
    func hold(_ value: Bool) {
        gate.withLock {
            isHeld = value
            gate.broadcast()
        }
    }
    private func passGate() {
        gate.withLock { while isHeld { gate.wait() } }
    }
    /// Der Ordner ist geleert, oder eine andere Reihe liegt jetzt dort.
    func empty(_ path: String) { lock.withLock { logs[path] = nil } }
    func log(_ device: String, _ path: String) -> WritingLogFolder.Log? { lock.withLock { logs[path]?[device] } }

    /// Wie oft wirklich etwas dazukam.
    var bookings: Int { lock.withLock { booked } }
    func devices(_ path: String) -> [String] { lock.withLock { (logs[path] ?? [:]).keys.sorted() } }
    /// Ohne Schreibrecht im Reihenordner.
    func refuse(_ value: Bool) { lock.withLock { refused = value } }
    /// Schreibt noch, meldet danach aber einen Fehler: wie ein Ende der App dazwischen.
    func loseAnswer(_ value: Bool) { lock.withLock { losesAnswer = value } }
    /// Der Reihenordner ist gerade nicht da.
    func away(_ value: Bool) { lock.withLock { isAway = value } }
    /// Eintragen gelingt, das Lesen danach nicht.
    func unreadable(_ value: Bool) { lock.withLock { isUnreadable = value } }
    /// Ein Laufwerk, das erst nach einer Weile antwortet.
    func slow(_ value: TimeInterval) { lock.withLock { delay = value } }
    func put(_ days: [String: Int], device: String, path: String) {
        lock.withLock { logs[path, default: [:]][device] = .init(days: days, lastBooking: "x") }
    }

    var folder: WritingLogFolder {
        WritingLogFolder(
            read: { path, device in
                Thread.sleep(forTimeInterval: self.lock.withLock { self.delay })
                return try self.lock.withLock {
                    if self.isAway || self.isUnreadable { throw Failure() }
                    var sum = WritingLogFolder.Log()
                    for (name, log) in self.logs[path] ?? [:] {
                        sum.days.merge(log.days) { $0.addingReportingOverflow($1).overflow ? .max : $0 + $1 }
                        if name == device { sum.lastBooking = log.lastBooking }
                    }
                    return sum
                }
            },
            exists: { path, device in
                try self.lock.withLock {
                    if self.isAway || self.isUnreadable { throw Failure() }
                    return self.logs[path]?[device] != nil
                }
            },
            book: { path, device, booking, days in
                self.passGate()
                Thread.sleep(forTimeInterval: self.lock.withLock { self.delay })
                try self.lock.withLock {
                    if self.refused || self.isAway { throw Failure() }
                    var own = self.logs[path]?[device] ?? .init()
                    if own.lastBooking != booking {
                        own.days.merge(days, uniquingKeysWith: +)
                        own.lastBooking = booking
                        self.logs[path, default: [:]][device] = own
                        self.booked += 1
                    }
                    if self.losesAnswer { throw Failure() }
                }
            }
        )
    }
}

// Verlauf im Reihenordner: Übernahme genau einmal, alle Geräte zusammen, nichts geht verloren
do {
    let fm = FileManager.default
    let place = temp.appendingPathComponent("verlauf-reihe")
    try? fm.removeItem(at: place)
    try! fm.createDirectory(at: place, withIntermediateDirectories: true)
    let file = place.appendingPathComponent("schreibverlauf.json")
    let copy = place.appendingPathComponent("schreibverlauf-vor-uebernahme.json")
    let a = "/reihe/a", b = "/reihe/b", day = "2026-12-20", today = "2026-12-21"
    let old = Data(#"{"version":1,"reihen":{"/reihe/a":{"days":{"2026-12-20":300,"2026-12-21":40}},"/reihe/b":{"days":{"2026-12-20":7}}}}"#.utf8)
    try! old.write(to: file)
    let fake = FakeLogFolder()

    // Ohne Schreibrecht bleibt der bisherige Verlauf auf dem Mac
    fake.refuse(true)
    let first = WritingLogStore(file: file, folder: fake.folder)
    check(first.log(forSeriesAt: a).days == [day: 300, today: 40], "der bisherige Verlauf zählt schon vor der Übernahme")
    await first.settle(forSeriesAt: a).value
    check(first.log(forSeriesAt: a).days == [day: 300, today: 40] && fake.bookings == 0,
          "ohne Schreibrecht zeigt Writer dieselben Werte")
    check((try? Data(contentsOf: copy)) == old, "vor der Übernahme liegt eine Kopie des bisherigen Verlaufs da")
    first.add(5, on: today, forSeriesAt: a)
    await first.settle(forSeriesAt: a).value
    check(first.log(forSeriesAt: a).words(on: today) == 45, "auch neue Wörter zählen ohne Schreibrecht")

    // Neuer Start, jetzt mit Schreibrecht: Übernahme, dann Nachtrag
    fake.refuse(false)
    let second = WritingLogStore(file: file, folder: fake.folder)
    check(second.log(forSeriesAt: a).days == [day: 300, today: 45], "nichts geht mit dem Lauf verloren")
    await second.settle(forSeriesAt: a).value
    check(second.log(forSeriesAt: a).days == [day: 300, today: 45], "nach der Übernahme stehen dieselben Werte da")
    check(fake.devices(a).count == 1 && fake.devices(b).isEmpty, "eine Datei für dieses Gerät, nur in der geöffneten Reihe")
    let id = fake.devices(a).first ?? ""
    check(id.count == 32 && id.allSatisfy { "0123456789abcdef".contains($0) }, "die Kennung ist zufällig und kein Name")
    let count = fake.bookings
    for _ in 0..<3 {
        let again = WritingLogStore(file: file, folder: fake.folder)
        await again.settle(forSeriesAt: a).value
        check(again.log(forSeriesAt: a).days == [day: 300, today: 45], "jeder weitere Start zeigt dieselben Werte")
    }
    check(fake.bookings == count, "übernommen wird genau einmal")
    check((try? Data(contentsOf: copy)) == old, "die Kopie bleibt, wie sie war")

    // Ein anderes Gerät zählt mit
    fake.put([today: 1000], device: "anderes", path: a)
    let third = WritingLogStore(file: file, folder: fake.folder)
    await third.settle(forSeriesAt: a).value
    check(third.log(forSeriesAt: a).words(on: today) == 1045, "alle Geräte zählen zusammen")
    check(third.add(-45, on: today, forSeriesAt: a).words(on: today) == 1000, "gestrichene Wörter gehen vom eigenen Teil ab")
    check(third.log(forSeriesAt: b).days == [day: 7], "die andere Reihe wartet auf ihr Öffnen")
    await third.settle(forSeriesAt: b).value
    check(third.log(forSeriesAt: b).days == [day: 7] && fake.devices(b).count == 1, "auch sie wird dann übernommen")
    check(fake.devices(b) != [id], "jede Reihe hat ihre eigene Kennung")
    await third.settle(forSeriesAt: a).value
    check(third.log(forSeriesAt: a).words(on: today) == 1000, "nach dem Eintragen steht derselbe Wert da")

    // Ende der App nach dem Eintragen, bevor der Mac es weiß
    fake.loseAnswer(true)
    let crashed = WritingLogStore(file: file, folder: fake.folder)
    crashed.add(60, on: today, forSeriesAt: a)
    await crashed.settle(forSeriesAt: a).value
    check(crashed.log(forSeriesAt: a).words(on: today) == 1060, "schon eingetragen zählt nicht noch einmal")
    fake.loseAnswer(false)
    let after = WritingLogStore(file: file, folder: fake.folder)
    after.add(1, on: today, forSeriesAt: a)
    await after.settle(forSeriesAt: a).value
    check(after.log(forSeriesAt: a).words(on: today) == 1061, "nach dem Absturz wird nichts doppelt gebucht")

    // Schreiben, während eingetragen wird
    fake.slow(0.02)
    for n in 1...20 {
        // Was mit dem letzten Wort beginnt, wartet: vorher Begonnenes kennt es nicht.
        if n == 20 { fake.hold(true) }
        after.add(1, on: today, forSeriesAt: a)
        after.settle(forSeriesAt: a)
        await Task.yield()
        check(after.log(forSeriesAt: a).words(on: today) == 1061 + n, "zwischendurch fehlt nichts und zählt nichts doppelt")
    }
    fake.slow(0.2)
    after.settle(forSeriesAt: a)
    check((try? fake.folder.read(a, id))?.days[today] != 1081, "vor dem Beenden ist noch etwas einzutragen")
    await after.finish(within: .milliseconds(50))
    check((try? fake.folder.read(a, id))?.days[today] != 1081, "solange es hängt, ist es nicht eingetragen")
    let quitting = Task { await after.finish(within: .seconds(60)) }
    await Task.yield()
    fake.hold(false)
    await quitting.value
    fake.slow(0)
    check((try? fake.folder.read(a, id))?.days[today] == 1081, "das Beenden wartet auf das Eintragen")
    check(after.log(forSeriesAt: a).words(on: today) == 1081, "jedes Sichern zählt einmal")
    let last = WritingLogStore(file: file, folder: fake.folder)
    await last.settle(forSeriesAt: a).value
    check(last.log(forSeriesAt: a).words(on: today) == 1081, "der nächste Start zeigt denselben Wert")

    // Der Ordner ist für einen Moment weg: die Anzeige bleibt, neue Wörter kommen dazu
    fake.away(true)
    await last.settle(forSeriesAt: a).value
    check(last.log(forSeriesAt: a).words(on: today) == 1081, "ein fehlender Ordner ist kein leerer Verlauf")
    last.add(2, on: today, forSeriesAt: a)
    await last.settle(forSeriesAt: a).value
    check(last.log(forSeriesAt: a).words(on: today) == 1083, "neue Wörter zählen auch ohne den Ordner")
    fake.away(false)
    last.add(-2, on: today, forSeriesAt: a)
    await last.settle(forSeriesAt: a).value
    check((try? fake.folder.read(a, id))?.days[today] == 1081, "danach wird nachgetragen")

    // Eingetragen, aber danach nicht zu lesen
    fake.unreadable(true)
    last.add(4, on: today, forSeriesAt: a)
    await last.settle(forSeriesAt: a).value
    check(last.log(forSeriesAt: a).words(on: today) == 1085, "was eingetragen ist, zählt auch ohne neues Lesen einmal")
    fake.unreadable(false)
    last.add(-4, on: today, forSeriesAt: a)
    await last.settle(forSeriesAt: a).value
    check(last.log(forSeriesAt: a).words(on: today) == 1081, "danach stimmt der Wert wieder")

    // Ein Laufwerk, das nicht antwortet, hält das Beenden nicht auf
    fake.slow(2)
    let hanging = last.settle(forSeriesAt: a)
    let asked = ContinuousClock.now
    await last.finish(within: .milliseconds(50))
    check(ContinuousClock.now - asked < .seconds(2), "das Beenden wartet nicht ohne Ende")
    fake.slow(0)
    await hanging.value

    // Kennung von Hand entfernt, während noch etwas einzutragen ist: eine neue, nichts bleibt liegen
    let cloned = place.appendingPathComponent("geklont.json")
    let entry = String(repeating: "c", count: 32)
    try! Data(#"{"version":2,"reihen":{},"buchungen":{"/reihe/d":{"kennung":"\#(entry)","tage":{"days":{"2026-12-21":6}}}}}"#.utf8).write(to: cloned)
    let renewed = WritingLogStore(file: cloned, folder: fake.folder)
    await renewed.settle(forSeriesAt: "/reihe/d").value
    let fresh = fake.devices("/reihe/d")
    check(fresh.count == 1 && fresh[0].count == 32 && fresh[0] != id, "ohne Kennung entsteht vor dem Eintragen eine neue")
    let kept = (try? JSONDecoder().decode(WritingLogFile.self, from: Data(contentsOf: cloned)))
    check(kept?.devices == ["/reihe/d": fresh.first ?? ""] && kept?.bookings.isEmpty == true, "und der Mac behält sie")

    // Tage in der Zukunft aus fremder Hand verdrängen nichts, riesige Zahlen kippen nicht um
    let future = Dictionary(uniqueKeysWithValues: (0..<400).map { (String(format: "9999-%02d-%02d", 1 + $0 / 31 % 12, 1 + $0 % 31) + "x\($0)", 1) })
    fake.put(future.merging([day: Int.max]) { $1 }, device: "fremd", path: "/reihe/d")
    renewed.add(3, on: today, forSeriesAt: "/reihe/d")
    renewed.add(3, on: day, forSeriesAt: "/reihe/d")
    check(renewed.log(forSeriesAt: "/reihe/d").words(on: today) == 9, "vor dem Lesen zählt das eigene Gerät")
    await renewed.settle(forSeriesAt: "/reihe/d").value
    check(renewed.log(forSeriesAt: "/reihe/d").words(on: today) == 9, "fremde Tage verdrängen den heutigen nicht")
    check(renewed.add(3, on: day, forSeriesAt: "/reihe/d").words(on: day) == Int.max, "zu große Zahlen bleiben am Anschlag")

    // Der Mac kann nichts festhalten: dann geht auch nichts in die Reihe, es könnte doppelt zählen
    let before = fake.bookings
    try! fm.setAttributes([.posixPermissions: 0o500], ofItemAtPath: place.path)
    if !fm.isWritableFile(atPath: place.path) {
        last.add(9, on: today, forSeriesAt: a)
        await last.settle(forSeriesAt: a).value
        check(last.log(forSeriesAt: a).words(on: today) == 1090 && fake.bookings == before,
              "was der Mac nicht festhält, wird nicht eingetragen und zählt im Lauf")
    }
    try! fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: place.path)
    await last.settle(forSeriesAt: a).value
    check(last.log(forSeriesAt: a).words(on: today) == (try? fake.folder.read(a, id))?.days[today], "danach steht alles in der Reihe")

    // Umstieg von einer gemeinsamen Kennung für alle Reihen auf eine je Reihe
    let shared = String(repeating: "5", count: 32), done = String(repeating: "d", count: 32)
    let sharedFile = place.appendingPathComponent("gemeinsam.json")
    let e = "/reihe/e", f = "/reihe/f", g = "/reihe/g", h = "/reihe/h"
    let version2 = Data(#"{"version":2,"geraet":"\#(shared)","reihen":{"/reihe/e":{"days":{"2026-12-21":5}},"/reihe/f":{"days":{"2026-12-21":1}}},"buchungen":{"/reihe/f":{"kennung":"\#(done)","tage":{"days":{"2026-12-21":30}}},"/reihe/g":{"kennung":"\#(entry)","tage":{"days":{"2026-12-21":8}}},"/reihe/h":{"kennung":"\#(entry)","tage":{"days":{"2026-12-21":9}}}}}"#.utf8)
    try! version2.write(to: sharedFile)
    fake.put([day: 100], device: shared, path: e)
    fake.put([day: 50], device: shared, path: g)
    // Schon eingetragen, der Mac weiß es nur noch nicht
    try! fake.folder.book(f, shared, done, [today: 30])
    // Der Umstieg ist gesichert, das Nachtragen von F folgt erst nach einem neuen Start
    await WritingLogStore(file: sharedFile, folder: fake.folder).settle(forSeriesAt: e).value
    let moved = WritingLogStore(file: sharedFile, folder: fake.folder)
    for path in [e, f, g, h] { await moved.settle(forSeriesAt: path).value }
    check(moved.log(forSeriesAt: e).days == [day: 100, today: 5], "der Verlauf unter der gemeinsamen Kennung zählt weiter, einmal")
    check(moved.log(forSeriesAt: f).days == [today: 31], "schon Eingetragenes zählt beim Umstieg nicht noch einmal")
    check(moved.log(forSeriesAt: g).days == [day: 50, today: 8], "ein Eintragen unterwegs geht beim Umstieg nicht verloren")
    check(fake.log(shared, e)?.days == [day: 100] && fake.log(shared, f)?.days == [today: 30],
          "unter der gemeinsamen Kennung kommt nichts Neues dazu")
    moved.add(2, on: today, forSeriesAt: g)
    await moved.settle(forSeriesAt: g).value
    check(moved.log(forSeriesAt: g).days == [day: 50, today: 10] && fake.log(shared, g)?.days == [day: 50, today: 8],
          "nach dem Eintragen unterwegs gilt die eigene Kennung")
    check(moved.log(forSeriesAt: h).days == [today: 9] && fake.log(shared, h) == nil,
          "in eine Reihe ohne die gemeinsame Kennung kommt sie auch mit einem Eintragen unterwegs nicht")
    let own = [e, f, g, h].flatMap { path in fake.devices(path).filter { $0 != shared } }
    check(own.count == 4 && Set(own).count == 4, "jede Reihe hat danach ihre eigene Kennung")
    let movedAgain = WritingLogStore(file: sharedFile, folder: fake.folder)
    movedAgain.add(1, on: today, forSeriesAt: e)
    await movedAgain.settle(forSeriesAt: e).value
    check(movedAgain.log(forSeriesAt: e).days == [day: 100, today: 6] && fake.devices(e).count == 2,
          "ein neuer Start behält die Kennung der Reihe")
    let text = (try? String(contentsOf: sharedFile, encoding: .utf8)) ?? shared
    check(!text.contains(shared), "der Mac vergisst die gemeinsame Kennung")

    // Lässt sich nicht fragen, ob die Datei da ist, bleibt die Kennung
    fake.unreadable(true)
    movedAgain.add(1, on: today, forSeriesAt: e)
    await movedAgain.settle(forSeriesAt: e).value
    fake.unreadable(false)
    check(fake.devices(e).count == 2, "ohne Antwort des Ordners bleibt die Kennung")

    // Eine andere Reihe am selben Ort bekommt nicht die Kennung der ersten
    let earlier = fake.devices(e)
    fake.empty(e)
    movedAgain.add(4, on: today, forSeriesAt: e)
    await movedAgain.settle(forSeriesAt: e).value
    check(movedAgain.log(forSeriesAt: e).days == [today: 4], "in der anderen Reihe zählt nur das Neue")
    check(fake.devices(e).count == 1 && !earlier.contains(fake.devices(e)[0]), "eine andere Reihe am selben Ort bekommt eine neue Kennung")

    // Auch dann nicht, wenn ein Eintragen aus der ersten noch hängt
    let hung = fake.devices(e)
    fake.refuse(true)
    movedAgain.add(6, on: today, forSeriesAt: e)
    await movedAgain.settle(forSeriesAt: e).value
    fake.refuse(false)
    fake.empty(e)
    // Die neue Kennung geht erst in die Reihe, wenn der Mac sie festhält
    let booked = fake.bookings
    try! fm.setAttributes([.posixPermissions: 0o500], ofItemAtPath: place.path)
    if !fm.isWritableFile(atPath: place.path) {
        await movedAgain.settle(forSeriesAt: e).value
        check(fake.bookings == booked && movedAgain.log(forSeriesAt: e).words(on: today) == 6,
              "ohne festgehaltene neue Kennung wird nichts eingetragen")
    }
    try! fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: place.path)
    await movedAgain.settle(forSeriesAt: e).value
    check(movedAgain.log(forSeriesAt: e).days == [today: 6] && fake.devices(e).count == 1 && fake.devices(e) != hung,
          "auch ein hängendes Eintragen bringt die Kennung nicht in eine andere Reihe")

    // In der ersten Reihe angekommen, der Mac weiß es nicht: auch die Kennung des Eintragens bleibt dort
    fake.loseAnswer(true)
    movedAgain.add(3, on: today, forSeriesAt: e)
    await movedAgain.settle(forSeriesAt: e).value
    fake.loseAnswer(false)
    let arrived = fake.log(fake.devices(e)[0], e)?.lastBooking
    fake.empty(e)
    await movedAgain.settle(forSeriesAt: e).value
    let other = fake.log(fake.devices(e)[0], e)
    check(arrived != nil && other?.days == [today: 3] && other?.lastBooking != arrived,
          "zwei Reihen nennen nie dasselbe Eintragen")

    // Nur Nullen: keine Datei wegen nichts
    last.add(4, on: today, forSeriesAt: "/reihe/c")
    last.add(-4, on: today, forSeriesAt: "/reihe/c")
    await last.settle(forSeriesAt: "/reihe/c").value
    check(fake.devices("/reihe/c").isEmpty, "ohne Wörter entsteht keine Datei")

    // Ohne Kopie des bisherigen Verlaufs keine Übernahme
    let stuck = place.appendingPathComponent("ohne-kopie")
    try! fm.createDirectory(at: stuck, withIntermediateDirectories: true)
    let stuckFile = stuck.appendingPathComponent("schreibverlauf.json")
    try! old.write(to: stuckFile)
    // Eine Verknüpfung ins Leere: der Ordner ist beschreibbar, nur die Kopie gelingt nicht
    let stuckCopy = stuck.appendingPathComponent("schreibverlauf-vor-uebernahme.json")
    try! fm.createSymbolicLink(at: stuckCopy, withDestinationURL: stuck.appendingPathComponent("fehlt/ziel.json"))
    do {
        let other = FakeLogFolder()
        let uncopied = WritingLogStore(file: stuckFile, folder: other.folder)
        await uncopied.settle(forSeriesAt: a).value
        check(uncopied.log(forSeriesAt: a).days == [day: 300, today: 40] && other.bookings == 0,
              "ohne Kopie bleibt der Verlauf auf dem Mac")
    }
    check((try? Data(contentsOf: stuckFile)) == old, "und bleibt unverändert")
    // Eine Kopie liegt schon da: sie bleibt, die Übernahme läuft
    try! fm.removeItem(at: stuckCopy)
    try! Data("frühere Kopie".utf8).write(to: stuckCopy)
    let another = FakeLogFolder()
    let copied = WritingLogStore(file: stuckFile, folder: another.folder)
    await copied.settle(forSeriesAt: a).value
    check(copied.log(forSeriesAt: a).days == [day: 300, today: 40] && another.bookings == 1,
          "mit vorhandener Kopie wird übernommen")
    check((try? String(contentsOf: stuckCopy, encoding: .utf8)) == "frühere Kopie", "eine vorhandene Kopie wird nie ersetzt")
    try? fm.removeItem(at: temp)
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

// Fassungen: Umfang eines Schnappschusses folgt der Auswahl in der Gliederung
do {
    let chapter = ChapterRef(bookFolder: "01-eins", file: "01-anfang.md")
    check(SnapshotDraft.scopes(for: nil) == [.series], "ohne Kapitel soll nur die ganze Reihe wählbar sein")
    check(SnapshotDraft.scopes(for: OutlineSelection(chapter: chapter, scene: nil)) == [.chapter(chapter), .book("01-eins"), .series],
          "mit Kapitel sollen Kapitel, sein Band und die Reihe wählbar sein, das Kapitel zuerst")
    check(SnapshotDraft.scopes(for: OutlineSelection(chapter: chapter, scene: 2)).first == .chapter(chapter),
          "eine gewählte Szene soll für ihr Kapitel stehen")

    check(SnapshotDraft.name("  Rohfassung \n") == "Rohfassung", "der Name soll ohne Leerraum außen gelten")
    check(SnapshotDraft.name("   ") == nil && SnapshotDraft.name("") == nil, "ein leerer Name ist ein Schnappschuss ohne Namen")
    check(SnapshotDraft.isValid(name: "") && SnapshotDraft.isValid(name: "Für Lektorat (2. Runde)"), "leere und gewöhnliche Namen gelten")
    check(!SnapshotDraft.isValid(name: "zwei\nZeilen"), "ein Name mit Zeilenumbruch soll nicht gelten")
    check(!SnapshotDraft.isValid(name: "a\tb"), "ein Name mit Steuerzeichen soll nicht gelten")
    check(SnapshotDraft.isValid(name: String(repeating: "ä", count: 80)), "80 Zeichen sollen gelten")
    check(!SnapshotDraft.isValid(name: String(repeating: "x", count: 81)), "81 Zeichen sollen nicht gelten")
    check(SnapshotDraft.isValid(name: "Fa\u{00AD}ssung \u{1F469}\u{200D}\u{1F4BB}"), "Formatzeichen wie der weiche Trennstrich sollen gelten, wie im Kern")
    check(!SnapshotDraft.isValid(name: String(repeating: "e\u{0301}", count: 41)), "gezählt werden Zeichen wie im Kern, nicht sichtbare Buchstaben")
    check(SnapshotDraft.suggestedNames == ["Rohfassung", "Probelese", "Lektorat"], "Vorschläge für Namen")
}

// Export: Band zum Start, Kapitel allein nur beim Manuskript, Name des Autors
do {
    let chapter = ChapterRef(bookFolder: "02-zwei", file: "01-anfang.md")
    let chosen = OutlineSelection(chapter: chapter, scene: 2)
    let books = ["01-eins", "02-zwei"]
    check(ExportDraft.defaultBook(selection: nil, books: books) == "01-eins", "ohne Kapitel soll der erste Band gewählt sein")
    check(ExportDraft.defaultBook(selection: chosen, books: books) == "02-zwei", "mit Kapitel soll sein Band gewählt sein")
    check(ExportDraft.defaultBook(selection: chosen, books: ["01-eins"]) == "01-eins",
          "fehlt der Band des Kapitels, soll der erste gelten")
    check(ExportDraft.defaultBook(selection: chosen, books: []) == nil, "ohne Bände gibt es keinen Band")

    check(ExportDraft.chapter(for: .manuscript, book: "02-zwei", selection: chosen) == chapter,
          "das gewählte Kapitel soll beim Manuskript seines Bands allein wählbar sein")
    check(ExportDraft.chapter(for: .manuscript, book: "01-eins", selection: chosen) == nil,
          "in einem anderen Band soll das Kapitel nicht wählbar sein")
    check(ExportDraft.chapter(for: .ebook, book: "02-zwei", selection: chosen) == nil,
          "ein E-Book eines einzelnen Kapitels gibt es nicht")
    check(ExportDraft.chapter(for: .manuscript, book: "02-zwei", selection: nil) == nil, "ohne Kapitel nur der Band")

    check(ExportDraft.author("  Ada Autorin \n") == "Ada Autorin", "der Name soll ohne Leerraum außen gelten")
    check(ExportDraft.author(" ") == nil && ExportDraft.author("") == nil, "ein leerer Name gilt als nicht angegeben")
    check(ExportDraft.authorKey == "export.autor", "Schlüssel für den Namen des Autors")
}

// Fassungen: Vorgabe und Erhalt der beiden Seiten im Vergleich
do {
    check(VersionPick.initial(snapshotIDs: []) == nil, "ohne Fassungen gibt es nichts zu vergleichen")
    let start = VersionPick.initial(snapshotIDs: ["neu", "alt"])
    check(start == VersionPick(older: .snapshot("neu"), newer: .current),
          "Vorgabe soll die neueste Fassung gegen den aktuellen Stand sein")
    check(start?.isComparable == true, "die Vorgabe soll vergleichbar sein")
    check(!VersionPick(older: .current, newer: .current).isComparable, "der aktuelle Stand zweimal ist nicht vergleichbar")
    check(!VersionPick(older: .snapshot("a"), newer: .snapshot("a")).isComparable, "dieselbe Fassung zweimal ist nicht vergleichbar")
    check(VersionPick(older: .snapshot("a"), newer: .snapshot("b")).isComparable, "zwei Fassungen sind vergleichbar")

    let pick = VersionPick(older: .snapshot("alt"), newer: .snapshot("neu"))
    check(pick.kept(snapshotIDs: ["neu", "alt"]) == pick, "vorhandene Seiten sollen bleiben")
    check(pick.kept(snapshotIDs: ["neu"]) == VersionPick(older: .snapshot("neu"), newer: .snapshot("neu")),
          "eine verschwundene ältere Seite soll auf die neueste Fassung fallen")
    check(pick.kept(snapshotIDs: ["alt"]) == VersionPick(older: .snapshot("alt"), newer: .current),
          "eine verschwundene neuere Seite soll auf den aktuellen Stand fallen")
    check(pick.kept(snapshotIDs: []) == nil, "ohne Fassungen bleibt keine Wahl")
}

// Fassungen: was sich aus einem Vergleich wiederherstellen und löschen lässt
do {
    let fromOlder = VersionPick(older: .snapshot("a"), newer: .current)
    let fromNewer = VersionPick(older: .current, newer: .snapshot("a"))
    let two = VersionPick(older: .snapshot("a"), newer: .snapshot("b"))
    check(fromOlder.restorable == "a" && fromNewer.restorable == "a",
          "eine Fassung gegen den aktuellen Stand soll sich wiederherstellen lassen, gleich auf welcher Seite")
    check(two.restorable == nil, "aus dem Vergleich zweier Fassungen wird nichts wiederhergestellt")
    check(VersionPick(older: .current, newer: .current).restorable == nil, "ohne Fassung gibt es nichts wiederherzustellen")

    check(fromOlder.holds(.changed) && fromOlder.holds(.removed) && !fromOlder.holds(.added),
          "Fassung als ältere Seite: geänderte und entfernte Dateien liegen in ihr, neue nicht")
    check(fromNewer.holds(.changed) && fromNewer.holds(.added) && !fromNewer.holds(.removed),
          "Fassung als neuere Seite: geänderte und neue Dateien liegen in ihr, entfernte nicht")
    check(!two.holds(.changed) && !two.holds(.added) && !two.holds(.removed),
          "ohne wiederherstellbare Fassung lässt sich keine Datei wiederherstellen")

    check(two.snapshotIDs == ["a", "b"], "beide Fassungen sollen zum Löschen angeboten werden, die ältere Seite zuerst")
    check(fromNewer.snapshotIDs == ["a"], "der aktuelle Stand lässt sich nicht löschen")
    check(VersionPick(older: .snapshot("a"), newer: .snapshot("a")).snapshotIDs == ["a"], "dieselbe Fassung steht nur einmal da")
    check(VersionPick(older: .current, newer: .current).snapshotIDs.isEmpty, "ohne Fassung gibt es nichts zu löschen")
}

// Fassungen: Wiederherstellen überschreibt kein offenes Kapitel mit ungesichertem Text oder offenem Konflikt
do {
    let open = ChapterRef(bookFolder: "01-eins", file: "01-anfang.md")
    let other = ChapterRef(bookFolder: "01-eins", file: "02-mitte.md")
    let path = "baende/01-eins/manuskript/01-anfang.md"
    check(open.path == path, "Pfad eines Kapitels wie im Kern")
    check(RestoreTarget.file(path).touches(open) && !RestoreTarget.file(path).touches(other),
          "eine Datei trifft nur ihr Kapitel")
    check(!RestoreTarget.file("baende/01-eins/band.yml").touches(open), "band.yml trifft kein Kapitel")
    check(RestoreTarget.scope(.series).touches(open), "die ganze Reihe trifft jedes Kapitel")
    check(RestoreTarget.scope(.book("01-eins")).touches(open) && !RestoreTarget.scope(.book("02-zwei")).touches(open),
          "ein Band trifft nur seine Kapitel")
    check(RestoreTarget.scope(.chapter(open)).touches(open) && !RestoreTarget.scope(.chapter(other)).touches(open),
          "ein Kapitel trifft nur sich selbst")

    check(RestoreGate.refuses(open: open, needsAttention: true, target: .file(path)),
          "das offene Kapitel mit ungesichertem Text oder Konflikt wird nicht überschrieben")
    check(RestoreGate.refuses(open: open, needsAttention: true, target: .scope(.series))
          && RestoreGate.refuses(open: open, needsAttention: true, target: .scope(.book("01-eins"))),
          "auch nicht als Teil eines Bandes oder der Reihe")
    check(!RestoreGate.refuses(open: open, needsAttention: true, target: .file(other.path))
          && !RestoreGate.refuses(open: open, needsAttention: true, target: .scope(.book("02-zwei"))),
          "andere Dateien lassen sich trotzdem wiederherstellen")
    check(!RestoreGate.refuses(open: open, needsAttention: false, target: .file(path))
          && !RestoreGate.refuses(open: nil, needsAttention: false, target: .scope(.series)),
          "ein gesichertes oder kein offenes Kapitel hält nichts auf")
    check(RestoreGate.refuses(open: nil, needsAttention: true, target: .file("reihe.yml")),
          "ungesicherter Text ohne bekanntes Kapitel hält alles auf")

    // Der Zustand des Sicherns liefert, was das Tor braucht.
    var saving = ChapterSaveState()
    check(!RestoreGate.refuses(open: open, needsAttention: saving.needsAttention, target: .file(path)), "sauberes Kapitel")
    _ = saving.changed(version: 1)
    check(RestoreGate.refuses(open: open, needsAttention: saving.needsAttention, target: .file(path)), "ungesicherte Eingabe")
    _ = saving.disk(.modified)
    check(saving.phase == .conflict && RestoreGate.refuses(open: open, needsAttention: saving.needsAttention, target: .file(path)),
          "offener Konflikt")
    var missing = ChapterSaveState()
    _ = missing.disk(.removed)
    check(RestoreGate.refuses(open: open, needsAttention: missing.needsAttention, target: .file(path)),
          "eine fehlende Datei wartet auf die Wahl des Autors")
}

// Fassungen: Texte der Liste
check(VersionText.title(name: "Rohfassung", plain: "Schnappschuss", created: "12.12.2026 14:30", scope: "Band 1")
      == "Rohfassung · 12.12.2026 14:30 · Band 1", "Titel einer Fassung mit Namen")
check(VersionText.title(name: nil, plain: "Schnappschuss", created: "12.12.2026 14:30", scope: "Reihe")
      == "Schnappschuss · 12.12.2026 14:30 · Reihe", "Titel eines Schnappschusses ohne Namen")
check(VersionText.fileName(ofPath: "baende/01/manuskript/01-kapitel.md") == "01-kapitel.md", "Dateiname aus dem Pfad")
check(VersionText.folder(ofPath: "baende/01/manuskript/01-kapitel.md") == "baende/01/manuskript", "Ordner aus dem Pfad")
check(VersionText.fileName(ofPath: "reihe.yml") == "reihe.yml" && VersionText.folder(ofPath: "reihe.yml") == "",
      "Datei direkt im Reihenordner")

// Reihenübersicht: Erzählzeit eines Bandes als Text
check(StoryTimeText.span(start: "2026-05", end: "2026-06") == "2026-05 bis 2026-06", "Beginn und Ende der Erzählzeit")
check(StoryTimeText.span(start: "2027-04", end: "2027-04") == "2027-04", "gleicher Beginn und gleiches Ende stehen einmal da")
check(StoryTimeText.span(start: "2026-05", end: nil) == "ab 2026-05", "nur der Beginn")
check(StoryTimeText.span(start: nil, end: "2026-06") == "bis 2026-06", "nur das Ende")
check(StoryTimeText.span(start: nil, end: nil) == nil, "ohne Erzählzeit kein Text")
check(StoryTimeText.span(start: "  ", end: "") == nil, "leere Angaben zählen nicht")
check(StoryTimeText.span(start: " 2026-05 ", end: "\n") == "ab 2026-05", "Leerraum um die Angabe fällt weg")

// Reihenübersicht: zuletzt bearbeitete Kapitel
do {
    func ref(_ book: String, _ file: String) -> ChapterRef { ChapterRef(bookFolder: book, file: file) }
    let base = Date(timeIntervalSince1970: 1_800_000_000)
    func at(_ hours: Double) -> Date { base.addingTimeInterval(hours * 3600) }
    let candidates = [
        RecentChapters.Candidate(chapter: ref("01", "01.md"), modified: at(1)),
        RecentChapters.Candidate(chapter: ref("01", "02.md"), modified: at(5)),
        RecentChapters.Candidate(chapter: ref("01", "03.md"), modified: nil),
        RecentChapters.Candidate(chapter: ref("02", "01.md"), modified: at(5)),
        RecentChapters.Candidate(chapter: ref("02", "02.md"), modified: at(9)),
        RecentChapters.Candidate(chapter: ref("02", "03.md"), modified: at(2)),
        RecentChapters.Candidate(chapter: ref("07", "01.md"), modified: at(3)),
    ]
    let newest = RecentChapters.newest(candidates).map(\.chapter)
    check(newest == [ref("02", "02.md"), ref("01", "02.md"), ref("02", "01.md"), ref("07", "01.md"), ref("02", "03.md")],
          "die fünf jüngsten Kapitel, bei gleicher Zeit in der Reihenfolge der Gliederung: \(newest)")
    check(RecentChapters.limit == 5, "die Liste zeigt fünf Kapitel")
    check(RecentChapters.newest(candidates, limit: 2).map(\.chapter) == [ref("02", "02.md"), ref("01", "02.md")], "Grenze der Liste")
    check(RecentChapters.newest(candidates, limit: 0).isEmpty && RecentChapters.newest(candidates, limit: -1).isEmpty,
          "keine oder eine negative Grenze ergibt nichts")
    check(RecentChapters.newest([]).isEmpty, "ohne Kapitel keine Liste")
    check(RecentChapters.newest([RecentChapters.Candidate(chapter: ref("01", "01.md"), modified: nil)]).isEmpty,
          "ein Kapitel ohne Zeit steht nicht in der Liste")

    // Karte eines Bandes: das zuletzt bearbeitete Kapitel, ohne Zeit das erste
    check(RecentChapters.entry(of: Array(candidates.prefix(3))) == ref("01", "02.md"), "die Karte öffnet das jüngste Kapitel")
    check(RecentChapters.entry(of: [
        RecentChapters.Candidate(chapter: ref("01", "01.md"), modified: nil),
        RecentChapters.Candidate(chapter: ref("01", "02.md"), modified: nil),
    ]) == ref("01", "01.md"), "ohne Zeiten öffnet die Karte das erste Kapitel")
    check(RecentChapters.entry(of: []) == nil, "ein Band ohne Kapitel öffnet nichts")

    // Sichern im Fenster ist neuer als die Gliederung
    let saved = [ref("01", "01.md"): at(8)]
    check(RecentChapters.time(of: ref("01", "01.md"), outline: at(1), saved: saved) == at(8), "das Sichern im Fenster gilt vor der Gliederung")
    check(RecentChapters.time(of: ref("01", "01.md"), outline: at(10), saved: saved) == at(10), "eine neuere Zeit der Gliederung bleibt")
    check(RecentChapters.time(of: ref("01", "01.md"), outline: nil, saved: saved) == at(8), "ohne Zeit der Gliederung gilt das Sichern")
    check(RecentChapters.time(of: ref("01", "02.md"), outline: at(5), saved: saved) == at(5), "ein anderes Kapitel behält seine Zeit")
    check(RecentChapters.time(of: ref("01", "02.md"), outline: nil, saved: saved) == nil, "ohne beides keine Zeit")

    // Neu laden: nur ein Sichern seit Beginn des Ladens bleibt gemerkt
    let both = [ref("01", "01.md"): at(8), ref("01", "02.md"): at(6)]
    check(RecentChapters.kept(both, afterLoadFrom: at(7)) == [ref("01", "01.md"): at(8)], "ein Sichern vor dem Laden kennt die Gliederung schon")
    check(RecentChapters.kept(both, afterLoadFrom: at(8)) == [ref("01", "01.md"): at(8)], "ein Sichern im Augenblick des Ladens bleibt")
    check(RecentChapters.kept(both, afterLoadFrom: at(9)).isEmpty, "nach dem Laden ist nichts mehr gemerkt")
    check(RecentChapters.kept(both, afterLoadFrom: at(1)) == both, "ein Sichern während des Ladens bleibt")

    // Umordnen ist keine Bearbeitung: die Zeit von vorher gilt, bis sich die Datei wieder ändert
    let one = ref("01", "01.md"), two = ref("01", "02.md"), three = ref("01", "03.md"), away = ref("02", "01.md")
    var times = RenumberedTimes()
    times.follow([one: two, two: one])
    times.add(two, before: at(1), after: at(20))
    times.add(one, before: at(5), after: at(21))
    check(times.shown(two, modified: at(20)) == at(1) && times.shown(one, modified: at(21)) == at(5),
          "nach dem Umordnen gilt die Zeit von vorher")
    check(times.shown(two, modified: at(20.5)) == at(20.5), "eine spätere Änderung gilt")
    check(times.shown(two, modified: at(19)) == at(19), "auch eine Fassung mit älterem Datum gilt, wie sie ist")
    check(times.shown(two, modified: nil) == nil && times.shown(three, modified: at(3)) == at(3),
          "ohne Zeit oder ohne Umordnen bleibt alles, wie die Gliederung es liest")
    check(RecentChapters.time(of: two, outline: times.shown(two, modified: at(20)), saved: [two: at(30)]) == at(30),
          "ein Sichern im Fenster gilt vor der gemerkten Zeit")
    // Noch einmal: 02 wird 03, dann in den anderen Band, dann alles zurück
    times.follow([two: three, three: two])
    times.add(three, before: at(20), after: at(40))
    check(times.shown(three, modified: at(40)) == at(1), "mehrfaches Umordnen führt die Zeit weiter")
    check(times.shown(two, modified: at(20)) == at(20), "der frei gewordene Name erbt nichts")
    times.follow([three: away])
    check(times.shown(away, modified: at(40)) == at(1), "auch nur umbenannt in einem anderen Band gilt sie weiter")
    times.follow([away: two])
    times.add(two, before: at(40), after: at(50))
    check(times.shown(two, modified: at(50)) == at(1), "nach dem Zurücknehmen steht die ursprüngliche Zeit da")
    // Dazwischen geschrieben: ab dann zählt diese Bearbeitung
    times.add(two, before: at(55), after: at(60))
    check(times.shown(two, modified: at(60)) == at(55), "nach einer Bearbeitung beginnt das Merken neu")
    // Ein liegen gebliebener Eintrag gehört nie der Datei, die den Namen bekommt
    var stale = RenumberedTimes(chapters: [one: .init(worked: at(1), written: at(2))])
    stale.follow([three: one])
    check(stale.chapters.isEmpty, "ein neuer Name bringt den Eintrag der früheren Datei nicht mit")
    times.prune([one: at(21), two: at(61)])
    check(times.chapters.keys.sorted { $0.path < $1.path } == [one], "geänderte Kapitel werden vergessen, unveränderte nicht")
    times.prune([:])
    check(times.chapters.count == 1, "ein Kapitel, dessen Zeit gerade fehlt, wird nicht vergessen")

    // Ablage auf dem Mac: je Reihe, übersteht einen neuen Start, stört nie
    let place = FileManager.default.temporaryDirectory.appendingPathComponent("amiscara-umnummeriert-\(UUID().uuidString)")
    let file = place.appendingPathComponent("unter/umnummeriert.json")
    let store = RenumberedStore(file: file)
    let exact = Date(timeIntervalSinceReferenceDate: 819_500_123.123_456_7)
    store.change(forSeriesAt: "/reihe/a") { $0.add(one, before: at(1), after: exact) }
    let again = RenumberedStore(file: file)
    check(again.times(forSeriesAt: "/reihe/a/../a").shown(one, modified: exact) == at(1), "die Zeit übersteht einen neuen Start, auf den Bruchteil genau")
    check(again.times(forSeriesAt: "/reihe/b").chapters.isEmpty, "jede Reihe hat ihre eigenen Zeiten")
    try? Data("kein json".utf8).write(to: file)
    let broken = RenumberedStore(file: file)
    check(broken.times(forSeriesAt: "/reihe/a").chapters.isEmpty, "eine unlesbare Datei gilt als leer")
    broken.change(forSeriesAt: "/reihe/a") { $0.add(one, before: at(2), after: at(3)) }
    check(RenumberedStore(file: file).times(forSeriesAt: "/reihe/a").shown(one, modified: at(3)) == at(2), "und wird ersetzt")
    broken.change(forSeriesAt: "/reihe/a") { $0.prune([one: at(9)]) }
    check(RenumberedStore(file: file).times(forSeriesAt: "/reihe/a").chapters.isEmpty, "Vergessenes steht auch nicht mehr in der Datei")
    let blocked = RenumberedStore(file: file.appendingPathComponent("geht-nicht.json"))
    blocked.change(forSeriesAt: "/reihe/a") { $0.add(one, before: at(2), after: at(3)) }
    check(blocked.times(forSeriesAt: "/reihe/a").shown(one, modified: at(3)) == at(2), "ohne Schreibrecht gilt der Stand im Lauf")
    try? FileManager.default.removeItem(at: place)

    // Umordnen: die Zeit des Sicherns folgt dem Kapitel zum neuen Dateinamen
    let swapped = ["01.md": "02.md", "02.md": "01.md"]
    let saves = [ref("01", "01.md"): at(8), ref("02", "01.md"): at(4)]
    check(RecentChapters.renamed(saves, OutlineReorder.names(inBook: "01", swapped)) == [ref("01", "02.md"): at(8), ref("02", "01.md"): at(4)],
          "die Zeit folgt dem Kapitel, ein anderer Band bleibt")
    check(RecentChapters.renamed([ref("01", "01.md"): at(8), ref("01", "02.md"): at(6)], OutlineReorder.names(inBook: "01", swapped))
          == [ref("01", "02.md"): at(8), ref("01", "01.md"): at(6)], "getauschte Namen tauschen die Zeiten")
    check(RecentChapters.renamed(saves, OutlineReorder.names(inBook: "01", [:])) == saves, "ohne Umbenennung bleibt alles")
}

// Reihenübersicht: heute, gestern, früher
do {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(identifier: "Europe/Berlin")!
    func date(_ day: Int, _ hour: Int, _ minute: Int = 0) -> Date {
        calendar.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hour, minute: minute))!
    }
    let now = date(12, 10)
    check(RecentDay.kind(of: date(12, 9, 12), now: now, calendar: calendar) == .today, "heute früh ist heute")
    check(RecentDay.kind(of: date(12, 0), now: now, calendar: calendar) == .today, "Mitternacht gehört zu heute")
    check(RecentDay.kind(of: date(11, 23, 59), now: now, calendar: calendar) == .yesterday, "kurz vor Mitternacht ist gestern")
    check(RecentDay.kind(of: date(11, 0), now: now, calendar: calendar) == .yesterday, "der Beginn von gestern ist gestern")
    check(RecentDay.kind(of: date(10, 23, 59), now: now, calendar: calendar) == .earlier, "vorgestern ist früher")
    check(RecentDay.kind(of: date(13, 8), now: now, calendar: calendar) == .today, "eine Zeit in der Zukunft zählt als heute")
}

// Reihenübersicht: Balken zum Ziel
check(OverviewProgress.share(words: 500, goal: 1000) == 0.5, "halbes Ziel ist ein halber Balken")
check(OverviewProgress.share(words: 1500, goal: 1000) == 1, "über dem Ziel ist der Balken voll")
check(OverviewProgress.share(words: -20, goal: 1000) == 0, "ein Minus ergibt einen leeren Balken")
check(OverviewProgress.share(words: 500, goal: nil) == nil, "ohne Ziel kein Balken")
check(OverviewProgress.share(words: 500, goal: 0) == nil, "das Ziel 0 ergibt keinen Balken")

// Reihenübersicht: Wörter eines Kapitels mit dem Stand seit der Gliederung
do {
    var booking = WordBooking()
    check(booking.chapterWords(folder: "01-band", file: "01.md", outline: 100) == 100, "ohne neueren Stand gilt die Gliederung")
    booking.loaded(chapter: WordBooking.key(bookFolder: "01-band", file: "01.md"), words: 120)
    _ = booking.saved(words: 150)
    check(booking.chapterWords(folder: "01-band", file: "01.md", outline: 100) == 150, "das gesicherte Kapitel zählt mit seinem Stand")
    check(booking.chapterWords(folder: "01-band", file: "02.md", outline: 70) == 70, "ein anderes Kapitel bleibt beim Stand der Gliederung")
    booking.closed()
    check(booking.chapterWords(folder: "01-band", file: "01.md", outline: 100) == 150, "der Stand bleibt nach dem Schließen")
    booking.outlineLoaded()
    check(booking.chapterWords(folder: "01-band", file: "01.md", outline: 155) == 155, "nach dem Laden gilt die Gliederung wieder")
}

// Umordnen: Zeilen verschieben, wie die Liste es meldet
do {
    let rows = ["a", "b", "c", "d"]
    check(OutlineReorder.moved(rows, from: [3], to: 1) == ["a", "d", "b", "c"], "letzte Zeile nach oben")
    check(OutlineReorder.moved(rows, from: [0], to: 3) == ["b", "c", "a", "d"], "erste Zeile nach unten")
    check(OutlineReorder.moved(rows, from: [0], to: 4) == ["b", "c", "d", "a"], "erste Zeile ans Ende")
    check(OutlineReorder.moved(rows, from: [1], to: 1) == rows, "Ablegen vor sich selbst ändert nichts")
    check(OutlineReorder.moved(rows, from: [1], to: 2) == rows, "Ablegen hinter sich selbst ändert nichts")
    check(OutlineReorder.moved(rows, from: [3, 0], to: 2) == ["b", "a", "d", "c"], "mehrere Zeilen bleiben in ihrer Folge")
    check(OutlineReorder.moved(rows, from: [9], to: 0) == rows, "eine Zeile außerhalb ändert nichts")
    check(OutlineReorder.moved(rows, from: [], to: 0) == rows, "ohne Zeile ändert sich nichts")
    check(OutlineReorder.moved(rows, from: [1], to: 99) == ["a", "c", "d", "b"], "ein Ziel hinter dem Ende gilt als Ende")
    check(OutlineReorder.moved([String](), from: [0], to: 0).isEmpty, "leere Liste bleibt leer")
}

// Umordnen: eine Szene, wie der Kern sie verschiebt
do {
    func move(_ source: Int, _ destination: Int, _ count: Int) -> [UInt32]? {
        OutlineReorder.sceneMove(from: [source], to: destination, count: count).map { [$0.from, $0.to] }
    }
    check(move(2, 0, 3) == [3, 1], "dritte Szene an den Anfang")
    check(move(0, 3, 3) == [1, 3], "erste Szene ans Ende")
    check(move(0, 2, 3) == [1, 2], "erste Szene hinter die zweite")
    check(move(1, 1, 3) == nil && move(1, 2, 3) == nil, "Ablegen an derselben Stelle ist kein Zug")
    check(move(3, 0, 3) == nil && move(0, 4, 3) == nil, "Szene oder Ziel außerhalb ist kein Zug")
    check(OutlineReorder.sceneMove(from: [0, 1], to: 3, count: 3) == nil, "nur eine Szene je Zug")

    // Der Zug aus der Liste und der Zug des Kerns ergeben dieselbe Reihenfolge.
    for source in 0..<4 {
        for destination in 0...4 {
            let rows: [UInt32] = [1, 2, 3, 4]
            let listed = OutlineReorder.moved(rows, from: [source], to: destination)
            guard let move = OutlineReorder.sceneMove(from: [source], to: destination, count: 4) else {
                check(listed == rows, "kein Zug, aber die Liste ändert sich (\(source) nach \(destination))")
                continue
            }
            var core = rows
            let scene = core.remove(at: Int(move.from) - 1)
            core.insert(scene, at: Int(move.to) - 1)
            check(core == listed, "Zug des Kerns weicht von der Liste ab (\(source) nach \(destination))")
            // Jede Szene kennt danach ihre neue Nummer.
            for number in rows {
                let now = OutlineReorder.sceneNumber(number, afterMoveFrom: move.from, to: move.to)
                check(listed[Int(now) - 1] == number, "neue Nummer der Szene \(number) falsch (\(source) nach \(destination))")
            }
        }
    }
}

// Umordnen: eine Zeile nach oben oder unten
check(OutlineReorder.destination(movingRowAt: 0, up: true, count: 3) == nil, "die erste Zeile geht nicht nach oben")
check(OutlineReorder.destination(movingRowAt: 2, up: false, count: 3) == nil, "die letzte Zeile geht nicht nach unten")
check(OutlineReorder.destination(movingRowAt: 5, up: true, count: 3) == nil, "eine Zeile außerhalb bewegt sich nicht")
do {
    let rows = ["a", "b", "c"]
    let up = OutlineReorder.destination(movingRowAt: 2, up: true, count: 3)
    let down = OutlineReorder.destination(movingRowAt: 0, up: false, count: 3)
    check(up.map { OutlineReorder.moved(rows, from: [2], to: $0) } == ["a", "c", "b"], "eine Zeile nach oben")
    check(down.map { OutlineReorder.moved(rows, from: [0], to: $0) } == ["b", "a", "c"], "eine Zeile nach unten")
}

// Umordnen: Auswahl und Schritte folgen neuen Dateinamen
do {
    let names = ["01-a.md": "02-a.md", "02-b.md": "01-b.md"]
    let chosen = OutlineSelection(chapter: ChapterRef(bookFolder: "01", file: "01-a.md"), scene: 2)
    check(chosen.renamed(OutlineReorder.names(inBook: "01", names)) == OutlineSelection(chapter: ChapterRef(bookFolder: "01", file: "02-a.md"), scene: 2),
          "die Auswahl soll dem neuen Dateinamen folgen")
    check(chosen.renamed(OutlineReorder.names(inBook: "02", names)) == chosen, "ein anderer Band ändert die Auswahl nicht")
    check(chosen.renamed(OutlineReorder.names(inBook: "01", ["03-c.md": "04-c.md"])) == chosen, "eine andere Datei ändert die Auswahl nicht")
    check(chosen.afterSceneMove(in: chosen.chapter, from: 2, to: 1).scene == 1, "die gewählte Szene bleibt dieselbe Szene")
    check(chosen.afterSceneMove(in: chosen.chapter, from: 1, to: 3).scene == 1, "eine Szene davor rückt die gewählte nach vorn")
    check(chosen.afterSceneMove(in: ChapterRef(bookFolder: "01", file: "09-x.md"), from: 2, to: 1) == chosen,
          "ein Zug in einem anderen Kapitel ändert die Auswahl nicht")
    check(OutlineSelection(chapter: chosen.chapter, scene: nil).afterSceneMove(in: chosen.chapter, from: 2, to: 1).scene == nil,
          "ohne gewählte Szene bleibt es dabei")

    var expansion = OutlineExpansion()
    let first = ChapterRef(bookFolder: "01", file: "01-a.md")
    let other = ChapterRef(bookFolder: "02", file: "01-a.md")
    check(expansion.seriesExpanded && expansion.isExpanded(book: "01") && !expansion.isExpanded(chapter: first),
          "zu Beginn sind Reihe und Bände offen und Kapitel zu")
    expansion.setExpanded(false, book: "01")
    expansion.setExpanded(true, chapter: first)
    expansion.setExpanded(true, chapter: other)
    check(!expansion.isExpanded(book: "01") && expansion.isExpanded(book: "02"), "nur der zugeklappte Band ist zu")
    expansion.setExpanded(true, book: "01")
    check(expansion.isExpanded(book: "01"), "ein Band lässt sich wieder aufklappen")
    expansion.setExpanded(false, chapter: other)
    check(!expansion.isExpanded(chapter: other) && expansion.isExpanded(chapter: first), "nur das zugeklappte Kapitel ist zu")
    expansion.setExpanded(true, chapter: other)
    expansion.setExpanded(true, chapter: ChapterRef(bookFolder: "01", file: "02-b.md"))
    expansion.renamed(OutlineReorder.names(inBook: "01", names))
    check(expansion.expandedChapters
          == [ChapterRef(bookFolder: "01", file: "02-a.md"), ChapterRef(bookFolder: "01", file: "01-b.md"), other],
          "aufgeklappte Kapitel sollen beim Tausch beide dem neuen Dateinamen folgen, ein anderer Band bleibt")

    // Die Reihenfolge davor, in den Namen danach: Sie nimmt das Umordnen zurück.
    check(OutlineReorder.orderBefore(["01-a.md", "02-b.md", "03-c.md"], renamed: names) == ["02-a.md", "01-b.md", "03-c.md"],
          "die alte Reihenfolge soll die neuen Dateinamen nennen")
    let swapped = ["01-kapitel.md": "02-kapitel.md", "02-kapitel.md": "01-kapitel.md"]
    check(OutlineReorder.orderBefore(["01-kapitel.md", "02-kapitel.md"], renamed: swapped) == ["02-kapitel.md", "01-kapitel.md"],
          "getauschte Namen: zurück führt die umgekehrte Reihenfolge")
    check(OutlineReorder.orderBefore(["01-a.md"], renamed: [:]) == ["01-a.md"], "ohne Umbenennung bleibt die Reihenfolge")

    var history = ReorderHistory()
    check(history.isEmpty && history.last == nil, "am Anfang gibt es keinen Schritt")
    history.push(.scene(chapter: ChapterRef(bookFolder: "01", file: "01-a.md"), from: 1, to: 2, textAfter: "t"))
    let left = [SourceLeft(path: "almanach/orte/mole.md", name: "Mole", index: 0, source: "Band 1, 1")]
    history.push(.chapters(bookFolder: "01", previousOrder: ["01-a.md", "02-b.md"], left: left))
    history.push(.chapters(bookFolder: "02", previousOrder: ["01-a.md"]))
    history.renamed(inBook: "01", names)
    check(history.steps == [
        .scene(chapter: ChapterRef(bookFolder: "01", file: "02-a.md"), from: 1, to: 2, textAfter: "t"),
        .chapters(bookFolder: "01", previousOrder: ["02-a.md", "01-b.md"], left: left),
        .chapters(bookFolder: "02", previousOrder: ["01-a.md"]),
    ], "ältere Schritte sollen die neuen Dateinamen nennen")
    history.dropLast()
    check(history.last == .chapters(bookFolder: "01", previousOrder: ["02-a.md", "01-b.md"], left: left), "der neueste Schritt geht zuerst")
    history.dropLast()
    history.dropLast()
    history.dropLast()
    check(history.isEmpty, "mehr Schritte als vorhanden zurückzunehmen ändert nichts")
    for n in 0..<(ReorderHistory.limit + 5) {
        history.push(.chapters(bookFolder: "\(n)", previousOrder: []))
    }
    check(history.steps.count == ReorderHistory.limit, "der Stapel soll begrenzt bleiben")
    check(history.steps.first == .chapters(bookFolder: "5", previousOrder: []), "die ältesten Schritte fallen weg")

    check(SourceLeft.names([]) == nil, "ohne Quelle nennt die Meldung nichts")
    check(SourceLeft.names(left + left) == "„Mole“", "ein Eintrag mit zwei Quellen steht einmal da")
    let many = (1...7).map { SourceLeft(path: "\($0)", name: "E\($0)", index: 0, source: "") }
    check(SourceLeft.names(many) == "„E1“, „E2“, „E3“, „E4“, „E5“ und 2 weitere", "viele Einträge werden gezählt")
}

// Umordnen: Szenen in ein anderes Kapitel ziehen
do {
    let a = ChapterRef(bookFolder: "01", file: "01-a.md")
    let b = ChapterRef(bookFolder: "02", file: "01-b.md")
    let transfer = { (scene: UInt32, count: Int, destination: Int, target: Int) in
        OutlineReorder.sceneTransfer(scene: scene, sceneCount: count, to: destination, targetCount: target).map { [$0.from, $0.to] }
    }
    check(transfer(2, 3, 0, 2) == [2, 1], "vor die erste Szene des anderen Kapitels")
    check(transfer(1, 2, 2, 2) == [1, 3], "ans Ende des anderen Kapitels")
    check(transfer(1, 1, 0, 2) == nil, "die einzige Szene eines Kapitels bleibt")
    check(transfer(4, 3, 0, 2) == nil, "eine Szene, die es nicht gibt, wandert nicht")
    check(transfer(1, 3, 3, 2) == nil, "ein Platz außerhalb wird abgelehnt")

    let drag = SceneDrag(series: "/Reihen/Flut", chapter: a, scene: 2, opening: "Merle lief: \"zum\" Hafen…")
    check(SceneDrag(data: drag.data) == drag, "die gezogenen Daten sollen die Szene wiedergeben")
    check(SceneDrag(data: Data("Merle lief zum Hafen".utf8)) == nil, "fremder Text ist keine Szene")
    check(SceneDrag(data: Data("{kaputt".utf8)) == nil, "kaputte Daten sind keine Szene")

    // Ablegen: nur aus derselben Reihe, aus einem anderen Kapitel, und nur die Szene von damals.
    let openings = ["Eins.", "Merle lief: \"zum\" Hafen…", "Drei."]
    let drop = { (drag: SceneDrag, series: String, sources: [String], target: ChapterRef) in
        OutlineReorder.sceneTransfer(drag, series: series, sourceOpenings: sources, to: target, at: 1, targetCount: 2)
            .map { [$0.from, $0.to] }
    }
    check(drop(drag, "/Reihen/Flut", openings, b) == [2, 2], "eine Szene derselben Reihe wandert")
    check(drop(drag, "/Reihen/Kopie", openings, b) == nil, "eine Szene einer anderen Reihe wandert nicht")
    check(drop(drag, "/Reihen/Flut", openings, a) == nil, "ins eigene Kapitel geht der Zug über das Umordnen im Kapitel")
    check(drop(drag, "/Reihen/Flut", ["Eins.", "Neu.", "Drei."], b) == nil, "eine inzwischen andere Szene wandert nicht")
    check(drop(drag, "/Reihen/Flut", ["Eins."], b) == nil, "eine Szene, die es nicht mehr gibt, wandert nicht")

    let chosen = OutlineSelection(chapter: a, scene: 3)
    check(chosen.afterSceneTransfer(from: a, scene: 2, to: b, at: 1).scene == 2, "die gewählte Szene rückt nach vorn, wenn eine davor geht")
    check(chosen.afterSceneTransfer(from: a, scene: 3, to: b, at: 1).scene == nil, "die gegangene Szene ist im Kapitel nicht mehr gewählt")
    check(OutlineSelection(chapter: b, scene: 1).afterSceneTransfer(from: a, scene: 2, to: b, at: 1).scene == 2,
          "im anderen Kapitel rückt die gewählte Szene nach hinten")
    check(OutlineSelection(chapter: b, scene: 1).followingBack(from: b, place: 1, to: a, scene: 2)
          == OutlineSelection(chapter: a, scene: 2), "die gewählte Szene folgt beim Zurücknehmen zurück")
    check(OutlineSelection(chapter: b, scene: 2).followingBack(from: b, place: 1, to: a, scene: 2) == nil,
          "eine andere gewählte Szene folgt nicht")
    // Zurück ist derselbe Zug in die andere Richtung.
    let there = OutlineSelection(chapter: b, scene: 2).afterSceneTransfer(from: a, scene: 2, to: b, at: 1)
    check(there.afterSceneTransfer(from: b, scene: 1, to: a, at: 2) == OutlineSelection(chapter: b, scene: 2),
          "nach dem Zurücknehmen ist wieder dieselbe Szene gewählt")
    check(chosen.afterSceneTransfer(from: b, scene: 1, to: ChapterRef(bookFolder: "02", file: "02-c.md"), at: 1) == chosen,
          "ein Zug zwischen anderen Kapiteln ändert die Auswahl nicht")

    var history = ReorderHistory()
    history.push(.sceneTransfer(from: a, scene: 2, to: b, place: 1, changes: [
        TextChange(chapter: b, before: "b", after: "b2"), TextChange(chapter: a, before: "a", after: "a2"),
    ]))
    history.renamed(inBook: "01", ["01-a.md": "03-a.md"])
    let renamedA = ChapterRef(bookFolder: "01", file: "03-a.md")
    check(history.last == .sceneTransfer(from: renamedA, scene: 2, to: b, place: 1, changes: [
        TextChange(chapter: b, before: "b", after: "b2"), TextChange(chapter: renamedA, before: "a", after: "a2"),
    ]), "der Schritt soll die neuen Dateinamen nennen")
    check(history.last?.chapters == [b, renamedA], "der Schritt nennt beide Kapitel")
}

// Umordnen: ein Kapitel in einen anderen Band
do {
    func ref(_ book: String, _ file: String) -> ChapterRef { ChapterRef(bookFolder: book, file: file) }
    let moved = ref("01", "02-kapitel.md")
    let drag = ChapterDrag(series: "/Reihen/Flut", chapter: moved, label: "Kapitel 2: \"Ebbe\"")
    check(ChapterDrag(data: drag.data) == drag, "die gezogenen Daten sollen das Kapitel wiedergeben")
    check(ChapterDrag(data: Data("{kaputt".utf8)) == nil, "kaputte Daten sind kein Kapitel")
    check(ChapterDrag(data: SceneDrag(series: "/R", chapter: moved, scene: 1, opening: "A").data) == nil,
          "eine Szene ist kein Kapitel")
    check(SceneDrag(data: drag.data) == nil, "ein Kapitel ist keine Szene")
    let takes = { (series: String, label: String?, book: String) in
        OutlineReorder.takes(drag, series: series, sourceLabel: label, intoBook: book)
    }
    check(takes("/Reihen/Flut", drag.label, "02"), "ein Kapitel eines anderen Bands wandert")
    check(!takes("/Reihen/Flut", drag.label, "01"), "im eigenen Band geht der Zug über das Umordnen im Band")
    check(!takes("/Reihen/Kopie", drag.label, "02"), "ein Kapitel einer anderen Reihe wandert nicht")
    check(!takes("/Reihen/Flut", "Kapitel 2: Sturm", "02"), "ein inzwischen anderes Kapitel wandert nicht")
    check(!takes("/Reihen/Flut", nil, "02"), "ein Kapitel, das es nicht mehr gibt, wandert nicht")

    // In beiden Bänden heißen die Dateien gleich: Alles folgt in einem Schritt.
    let names: ChapterNames = [
        moved: ref("02", "01-kapitel.md"),
        ref("01", "03-kapitel.md"): ref("01", "02-kapitel.md"),
        ref("02", "01-kapitel.md"): ref("02", "02-kapitel.md"),
    ]
    let step = ChapterMoveStep(from: moved, to: ref("02", "01-kapitel.md"), names: names) { _ in ([], []) }
    let all = [ref("01", "01-kapitel.md"), moved, ref("01", "03-kapitel.md"), ref("02", "01-kapitel.md")]
    check(all.map { $0.renamed(names) } == [
        ref("01", "01-kapitel.md"), ref("02", "01-kapitel.md"), ref("01", "02-kapitel.md"), ref("02", "02-kapitel.md"),
    ], "jedes Kapitel soll seinem neuen Namen folgen")
    check(all.map { $0.renamed(names).renamed(step.namesBack) } == all, "zurück haben alle ihren alten Namen")
    check(OutlineSelection(chapter: moved, scene: 2).renamed(names) == OutlineSelection(chapter: step.to, scene: 2),
          "die Auswahl folgt dem Kapitel in den anderen Band")
    let time = Date(timeIntervalSince1970: 1)
    check(RecentChapters.renamed([moved: time], names) == [step.to: time], "die Zeit folgt in den anderen Band")

    var history = ReorderHistory()
    history.push(.chapters(bookFolder: "01", previousOrder: ["02-kapitel.md", "01-kapitel.md", "03-kapitel.md"]))
    history.push(.chapterMove(step))
    check(history.last == .chapterMove(step) && history.last?.chapters == [step.to], "der Schritt nennt das Kapitel, wo es liegt")
    history.dropLast()
    check(history.last == .chapters(bookFolder: "01", previousOrder: ["02-kapitel.md", "01-kapitel.md", "03-kapitel.md"]),
          "ältere Schritte behalten ihre Namen, bis der Zug zurückgenommen ist")

    // Umordnen im Band 2 nach dem Zug, dann alles zurück: Die Schritte vor dem
    // Zug meinen mit denselben Dateinamen andere Kapitel und bleiben, wie sie sind.
    var mixed = ReorderHistory()
    let before: [ReorderStep] = [
        .chapters(bookFolder: "02", previousOrder: ["02-sturm.md", "01-ebbe.md"]),
        .scene(chapter: ref("02", "02-sturm.md"), from: 1, to: 2, textAfter: "t"),
    ]
    before.forEach { mixed.push($0) }
    mixed.push(.chapterMove(step))
    let down = ["02-abschied.md": "03-abschied.md", "03-sturm.md": "02-sturm.md"]
    mixed.push(.scene(chapter: ref("02", "03-sturm.md"), from: 1, to: 2, textAfter: "u"))
    mixed.renamed(inBook: "02", down)
    check(mixed.steps == before + [.chapterMove(step), .scene(chapter: ref("02", "02-sturm.md"), from: 1, to: 2, textAfter: "u")],
          "ein Umordnen nach dem Zug ändert nur die Schritte danach")
    mixed.renamed(inBook: "02", ["03-abschied.md": "02-abschied.md", "02-sturm.md": "03-sturm.md"])
    mixed.dropLast()
    mixed.dropLast()
    check(mixed.steps == before, "nach dem Zurücknehmen nennen die Schritte vor dem Zug ihre alten Namen")

    // Lässt sich ein Zug nie mehr zurücknehmen, meinen ältere Schritte in seinen
    // Bänden mit denselben Namen andere Kapitel und fallen mit ihm weg.
    let intoThird = ChapterMoveStep(from: ref("03", "01-kapitel.md"), to: ref("02", "03-kapitel.md"), names: [:]) { _ in ([], []) }
    let inThird = ReorderStep.chapters(bookFolder: "03", previousOrder: ["02-kapitel.md", "01-kapitel.md"])
    let inFourth = ReorderStep.chapters(bookFolder: "04", previousOrder: ["02-kapitel.md", "01-kapitel.md"])
    var lost = ReorderHistory()
    for next in [inThird, inFourth, .chapterMove(intoThird), inThird, before[0], .chapterMove(step)] { lost.push(next) }
    lost.dropLost()
    check(lost.steps == [inFourth, inThird], "ältere Schritte der betroffenen Bände fallen weg, andere bleiben: \(lost.steps)")
    lost.dropLost()
    check(lost.steps == [inFourth], "ein Schritt im Band nimmt keinen anderen mit")
}

// Zeitstrahl: Lage in beiden Sichten, Zeilen ohne Überdeckung, Sprungziel
do {
    func near(_ a: Double, _ b: Double) -> Bool { abs(a - b) < 1e-9 }
    let first = ChapterRef(bookFolder: "01", file: "01-a.md")
    let entries = [
        // Tage 0 bis 49 von 100, erster Platz
        TimelineEntry(tracks: [0], days: 0...49, slot: 0, chapter: first),
        // überdeckt den ersten in der erzählten Zeit, liegt auf zwei Spuren
        TimelineEntry(tracks: [0, 1], days: 25...74, slot: 1, chapter: ChapterRef(bookFolder: "01", file: "02-b.md")),
        // beginnt, wo der erste endet
        TimelineEntry(tracks: [0], days: 50...99, slot: 1, chapter: nil),
        // ohne Datum und ohne Platz
        TimelineEntry(tracks: [1], days: nil, slot: nil, chapter: nil),
    ]
    check(TimelineLayout.extent(of: entries) == 0...99, "die Spanne reicht vom ersten bis zum letzten Tag")
    check(TimelineLayout.extent(of: [entries[3]]) == nil, "ohne Datum gibt es keine Spanne")

    let story = TimelineLayout.make(entries: entries, axis: .storyTime, trackCount: 2, slots: 2)
    check(story.leftOut == 1, "ein Eintrag ohne Datum steht nicht in der erzählten Zeit")
    check(story.rows == [2, 1], "zwei Zeilen auf der ersten Spur, eine auf der zweiten")
    check(story.bars.map(\.entry) == [0, 1, 2, 1] && story.bars.map(\.track) == [0, 0, 0, 1],
          "Balken je Spur von links nach rechts: \(story.bars)")
    check(story.bars.map(\.row) == [0, 1, 0, 0], "wer überdeckt, rutscht eine Zeile tiefer; wer anschließt, nicht: \(story.bars)")
    check(near(story.bars[0].start, 0) && near(story.bars[0].width, 0.5), "50 von 100 Tagen sind die halbe Achse")
    check(near(story.bars[1].start, 0.25) && near(story.bars[2].start, 0.5), "der Beginn folgt dem ersten Tag")
    for bar in story.bars {
        for other in story.bars where other.track == bar.track && other.row == bar.row && other.entry != bar.entry {
            check(bar.start + bar.width <= other.start + 1e-9 || other.start + other.width <= bar.start + 1e-9,
                  "Balken einer Zeile überdecken sich: \(bar) und \(other)")
        }
    }

    let publication = TimelineLayout.make(entries: entries, axis: .publication, trackCount: 2, slots: 2)
    check(publication.leftOut == 1, "ein Eintrag ohne Platz steht nicht in der Erscheinungsreihenfolge")
    check(publication.bars.allSatisfy { near($0.width, 0.5) }, "jeder Platz ist gleich breit")
    check(publication.bars.filter { $0.track == 0 }.map(\.start) == [0, 0.5, 0.5], "der Beginn folgt dem Platz")
    check(publication.rows == [2, 1], "zwei Einträge am selben Platz stehen untereinander")

    // Ein einzelner Tag unter vielen bleibt breit genug und in der Achse
    let wide = [
        TimelineEntry(tracks: [0], days: 0...0, slot: nil, chapter: nil),
        TimelineEntry(tracks: [0], days: 365_000_000...365_000_000, slot: nil, chapter: nil),
    ]
    let far = TimelineLayout.make(entries: wide, axis: .storyTime, trackCount: 1, slots: 0)
    check(far.bars.count == 2 && far.bars.allSatisfy { near($0.width, TimelineLayout.minWidth) }, "Mindestbreite fehlt")
    check(near(far.bars[1].start + far.bars[1].width, 1), "der letzte Balken ragt über die Achse")
    check(far.rows == [1], "zwei weit entfernte Tage stehen in einer Zeile")
    check(far.leftOut == 0, "datierte Einträge fehlen")

    // Nur ein Tag insgesamt: keine Division durch null, der Balken füllt die Achse
    let single = TimelineLayout.make(entries: [wide[0]], axis: .storyTime, trackCount: 1, slots: 0)
    check(single.bars.count == 1 && near(single.bars[0].start, 0) && near(single.bars[0].width, 1), "ein einziger Tag: \(single.bars)")

    // Ohne Kapitel hat nichts einen Platz; Spuren außerhalb werden übergangen
    let none = TimelineLayout.make(entries: entries, axis: .publication, trackCount: 2, slots: 0)
    check(none.bars.isEmpty && none.leftOut == 4 && none.rows == [1, 1], "ohne Plätze steht nichts auf der Achse")
    let outside = TimelineLayout.make(
        entries: [TimelineEntry(tracks: [5, -1], days: 0...1, slot: 0, chapter: nil)], axis: .storyTime, trackCount: 1, slots: 1)
    check(outside.bars.isEmpty && outside.rows == [1], "eine unbekannte Spur ergibt keinen Balken")
    let beyond = TimelineLayout.make(
        entries: [TimelineEntry(tracks: [0], days: nil, slot: 3, chapter: nil)], axis: .publication, trackCount: 1, slots: 2)
    check(beyond.bars.isEmpty && beyond.leftOut == 1, "ein Platz hinter dem letzten Kapitel steht nicht auf der Achse")
    check(TimelineLayout.make(entries: [], axis: .storyTime, trackCount: 0, slots: 0) == TimelineLayout(bars: [], rows: [], leftOut: 0),
          "ein leerer Zeitstrahl hat keine Balken")

    // Zeilensuche: eine Zeile wird frei und wieder genutzt, die kleinste freie gewinnt
    let reuse = TimelineLayout.make(entries: [
        TimelineEntry(tracks: [0], days: 0...29, slot: nil, chapter: nil),
        TimelineEntry(tracks: [0], days: 10...19, slot: nil, chapter: nil),
        TimelineEntry(tracks: [0], days: 15...49, slot: nil, chapter: nil),
        // beginnt, wo die ersten beiden enden: Zeile 0 und 1 sind frei, 0 gewinnt
        TimelineEntry(tracks: [0], days: 30...39, slot: nil, chapter: nil),
        TimelineEntry(tracks: [0], days: 30...99, slot: nil, chapter: nil),
    ], axis: .storyTime, trackCount: 1, slots: 0)
    check(reuse.bars.map(\.entry) == [0, 1, 2, 3, 4] && reuse.bars.map(\.row) == [0, 1, 2, 0, 1] && reuse.rows == [3],
          "freie Zeilen werden von oben wieder belegt: \(reuse.bars)")

    // Dieselben Zeilen wie die bisherige Regel "erste Zeile, deren letzter Balken vorher endet"
    func referenceRows(_ layout: TimelineLayout, trackCount: Int) -> [Int] {
        var ends = Array(repeating: [Double](), count: trackCount)
        var rows: [Int: Int] = [:]
        let order = layout.bars.indices.sorted {
            let a = layout.bars[$0], b = layout.bars[$1]
            return (a.start, a.entry, a.track) < (b.start, b.entry, b.track)
        }
        for index in order {
            let bar = layout.bars[index]
            let row = ends[bar.track].firstIndex { $0 <= bar.start + 1e-9 } ?? ends[bar.track].count
            if row == ends[bar.track].count { ends[bar.track].append(0) }
            ends[bar.track][row] = bar.start + bar.width
            rows[index] = row
        }
        return layout.bars.indices.map { rows[$0]! }
    }
    var seed: UInt64 = 42
    func random(_ bound: Int) -> Int {
        seed = seed &* 6364136223846793005 &+ 1442695040888963407
        return Int((seed >> 33) % UInt64(bound))
    }
    let shuffled = (0..<400).map { _ -> TimelineEntry in
        let first = Int64(random(300))
        return TimelineEntry(tracks: [random(3), random(3)], days: first...(first + Int64(random(40))), slot: random(25), chapter: nil)
    }
    for axis in TimelineAxis.allCases {
        let layout = TimelineLayout.make(entries: shuffled, axis: axis, trackCount: 3, slots: 20)
        check(layout.bars.map(\.row) == referenceRows(layout, trackCount: 3), "Zeilen weichen von der bisherigen Regel ab (\(axis))")
    }

    // Nur die Balken im Ausschnitt
    let wideRow = [
        // breit, beginnt links vom Ausschnitt
        TimelineEntry(tracks: [0], days: 0...59, slot: nil, chapter: nil),
        TimelineEntry(tracks: [0], days: 60...69, slot: nil, chapter: nil),
        TimelineEntry(tracks: [0], days: 70...99, slot: nil, chapter: nil),
        // zweite Zeile, im Ausschnitt
        TimelineEntry(tracks: [0], days: 50...54, slot: nil, chapter: nil),
        // zweite Spur, weit unten
        TimelineEntry(tracks: [1], days: 0...99, slot: nil, chapter: nil),
    ]
    let placed = TimelinePlacement(
        entries: wideRow, axis: .storyTime, trackCount: 2, slots: 0, top: 26, rowHeight: 26, trackGap: 8)
    check(placed.tops == [26, 86, 120], "Spuren beginnen unter der Achse, mit Abstand: \(placed.tops)")
    check(placed.extent == 0...99, "die Spanne gehört zur Lage")
    func shown(_ indexes: [Int]) -> [Int] { indexes.map { placed.layout.bars[$0].entry } }
    check(shown(placed.bars(fromY: 0, toY: 85, from: 0.55, to: 0.65)) == [0, 1, 3],
          "der breite Balken von links und die zweite Zeile gehören dazu")
    check(shown(placed.bars(fromY: 0, toY: 51, from: 0.55, to: 0.65)) == [0, 1], "nur die erste Zeile")
    check(shown(placed.bars(fromY: 53, toY: 85, from: 0.75, to: 0.9)).isEmpty, "rechts in der zweiten Zeile liegt nichts")
    check(shown(placed.bars(fromY: 90, toY: 100, from: 0, to: 1)) == [4], "nur die zweite Spur")
    check(placed.tracks(fromY: 0, toY: 85) == 0..<1 && placed.tracks(fromY: 0, toY: 1000) == 0..<2
          && placed.tracks(fromY: 500, toY: 900).isEmpty, "Spuren im Ausschnitt")
    check(shown(placed.bars(fromY: 0, toY: 1000, from: 0, to: 1)).sorted() == [0, 1, 2, 3, 4], "alles im ganzen Ausschnitt")

    // Ausschnitt beim Rollen: Fenster samt Rand von einer Fenstergröße
    check(TimelinePlacement.band(offset: 500, size: 400) == 100...1300, "Rand von einer Fenstergröße auf beiden Seiten")
    check(TimelinePlacement.band(offset: 0, size: 0) == -100...100, "ohne Fenstergröße bleibt ein kleiner Rand")

    // Lage je Laden und Sicht einmal; die ältere bleibt, bis die neue fertig ist
    var cache = TimelinePlacements<String>()
    cache.loaded()
    check(cache.needsPlacement(.storyTime) && cache[.storyTime] == nil, "nach dem ersten Laden fehlt die Lage")
    check(cache.store("erzählt 1", axis: .storyTime, load: 1), "die Lage des Ladens wird behalten")
    check(!cache.needsPlacement(.storyTime) && cache.needsPlacement(.publication),
          "eine Sicht wird je Laden einmal berechnet, die andere erst beim Umschalten")
    cache.loaded()
    check(cache.needsPlacement(.storyTime) && cache[.storyTime] == "erzählt 1",
          "nach neuem Laden wird neu berechnet, bis dahin bleibt die alte Lage")
    check(!cache.store("veraltet", axis: .storyTime, load: 1) && cache[.storyTime] == "erzählt 1",
          "eine Lage aus einem älteren Laden wird verworfen")
    check(cache.store("erzählt 2", axis: .storyTime, load: 2) && cache[.storyTime] == "erzählt 2" && !cache.needsPlacement(.storyTime),
          "die Lage des neuen Ladens ersetzt die alte")

    // Viele Einträge an einem Tag auf einer Spur: schnell, keiner fehlt
    let crowd = (0..<50_000).map { _ in TimelineEntry(tracks: [0], days: 7...7, slot: 0, chapter: nil) }
    let began = Date()
    let crowded = TimelinePlacement(
        entries: crowd, axis: .storyTime, trackCount: 1, slots: 1, top: 26, rowHeight: 26, trackGap: 8)
    let seconds = Date().timeIntervalSince(began)
    print("Zeitstrahl: Lage von 50.000 Einträgen auf einer Spur in \(String(format: "%.2f", seconds)) s")
    check(seconds < 5, "die Lage von 50.000 Einträgen dauert \(seconds) s")
    check(crowded.layout.rows == [50_000] && crowded.layout.bars.count == 50_000, "jeder Eintrag in einer eigenen Zeile")
    check(crowded.bars(fromY: 26, toY: 26 + 26 * 10 - 1, from: 0, to: 1).count == 10, "im Ausschnitt nur zehn Zeilen")

    // Marken der Achse
    check(near(TimelineLayout.position(ofDay: 50, in: 0...99), 0.5), "Tag 50 von 100 liegt in der Mitte")
    check(TimelineLayout.position(ofDay: -5, in: 0...99) == 0 && TimelineLayout.position(ofDay: 500, in: 0...99) == 1,
          "ein Tag außerhalb liegt am Rand")
    check(near(TimelineLayout.position(ofSlot: 3, slots: 6), 0.5) && TimelineLayout.position(ofSlot: 1, slots: 0) == 0,
          "Platz 3 von 6 liegt in der Mitte, ohne Plätze am Anfang")

    // Sprungziel: das Kapitel ohne Szene, sonst keins
    check(TimelineLayout.target(of: entries[0]) == OutlineSelection(chapter: first, scene: nil), "ein Eintrag mit Kapitel führt dorthin")
    let scene = TimelineEntry(tracks: [0], days: nil, slot: 0, chapter: first, scene: 2, slotPart: 1, slotParts: 4)
    check(TimelineLayout.target(of: scene) == OutlineSelection(chapter: first, scene: 2), "eine Szene führt an ihren Anfang")

    var expansion = OutlineExpansion()
    expansion.seriesExpanded = false
    expansion.setExpanded(false, book: first.bookFolder)
    let folded = expansion
    expansion.reveal(OutlineSelection(chapter: first, scene: nil))
    check(expansion == folded, "ein Sprung zum Kapitel klappt nichts auf")
    expansion.reveal(OutlineSelection(chapter: first, scene: 2))
    check(expansion.seriesExpanded && expansion.isExpanded(book: first.bookFolder) && expansion.isExpanded(chapter: first),
          "ein Sprung zur Szene klappt Reihe, Band und Kapitel auf")

    // Szenen teilen sich den Platz ihres Kapitels
    let shared = TimelineLayout.make(
        entries: (0..<4).map { TimelineEntry(tracks: [0], days: nil, slot: 1, chapter: first, scene: UInt32($0 + 1), slotPart: $0, slotParts: 4) },
        axis: .publication, trackCount: 1, slots: 2)
    check(shared.rows == [1], "Szenen eines Kapitels stehen in einer Zeile: \(shared.rows)")
    check(shared.bars.map(\.start) == [0.5, 0.625, 0.75, 0.875], "vier Szenen teilen den zweiten Platz: \(shared.bars)")
    check(shared.bars.allSatisfy { near($0.width, 0.125) }, "jede Szene ist gleich breit")
    let odd = TimelineLayout.span(slot: 1, part: 4, parts: 4, slots: 2)
    check(near(odd.start, 0.5) && near(odd.width, 0.5), "ein Teil, den es nicht gibt, ist der ganze Platz")
    check(TimelineLayout.target(of: entries[2]) == nil, "ein Eintrag ohne Kapitel führt nirgends hin")

    check(TimelineText.help(name: "Fund", date: "1. Mai 2026", toldIn: "erzählt in Band 1") == "Fund\n1. Mai 2026\nerzählt in Band 1",
          "Name, Datum und Fundstelle je in einer Zeile")
    check(TimelineText.help(name: "Fund", date: "", toldIn: "") == "Fund", "leere Angaben fallen weg")
    check(TimelineText.help(name: "Hafen", date: "", toldIn: "erzählt in Band 1", mentionedOnly: true)
            == "Hafen\nerzählt in Band 1\nNur erwähnt, ohne Angabe im Kapitel",
          "nur erwähnt steht in der letzten Zeile")

    // Nur erwähnt gilt je Spur: auf Spur 1 erwähnt, auf Spur 0 ausdrücklich.
    var named = TimelineEntry(tracks: [0, 1], days: 0...9, slot: 0, chapter: first)
    named.mentionedOnly = [1]
    let mentioned = TimelineLayout.make(entries: [named], axis: .publication, trackCount: 2, slots: 1)
    check(mentioned.bars.map(\.mentionedOnly) == [false, true], "nur erwähnt je Spur: \(mentioned.bars)")
    check(story.bars.allSatisfy { !$0.mentionedOnly }, "ohne Erwähnungen ist kein Balken nur erwähnt")
}

// Figurenverlauf: Punkte auf der Linie, Wahl der Figur, Texte
do {
    check(FigureCourseLine.positions(count: 0).isEmpty, "ohne Auftritt gibt es keinen Punkt")
    check(FigureCourseLine.positions(count: 1) == [0.5], "ein Auftritt liegt in der Mitte des Bandes")
    let four = FigureCourseLine.positions(count: 4)
    check(four == [0.125, 0.375, 0.625, 0.875], "vier Auftritte liegen gleichmäßig: \(four)")
    check(FigureCourseLine.positions(count: -2).isEmpty, "eine negative Zahl ergibt keinen Punkt")
    let many = FigureCourseLine.positions(count: 500)
    check(many.count == 500 && many.allSatisfy { $0 > 0 && $0 < 1 } && zip(many, many.dropFirst()).allSatisfy { $0 < $1 },
          "viele Auftritte bleiben im Band und in ihrer Reihenfolge")

    let chapter = ChapterRef(bookFolder: "01", file: "01-a.md")
    check(FigureCourseLine.target(chapter: chapter) == OutlineSelection(chapter: chapter, scene: nil), "ein Auftritt mit Kapitel führt dorthin")
    check(FigureCourseLine.target(chapter: nil) == nil, "ein Auftritt ohne Kapitel führt nirgends hin")

    // Welche Figur das Blatt lädt
    check(FigureCourseRequest.figure(chosen: nil, shown: nil) == nil, "ohne Wahl entscheidet der Kern")
    check(FigureCourseRequest.figure(chosen: nil, shown: "bo") == "bo", "nach dem Neuladen bleibt die gezeigte Figur")
    check(FigureCourseRequest.figure(chosen: "ada", shown: "bo") == "ada", "die Wahl gilt vor der gezeigten Figur")
    check(FigureCourseRequest(revision: 1, figure: "ada") != FigureCourseRequest(revision: 2, figure: "ada"),
          "eine neu geladene Gliederung lädt den Verlauf neu")
    check(FigureCourseRequest(revision: 1, figure: "ada") != FigureCourseRequest(revision: 1, figure: "bo"),
          "eine andere Figur lädt ihren Verlauf")
    check(FigureCourseRequest(revision: 1, figure: "ada") == FigureCourseRequest(revision: 1, figure: "ada"),
          "dieselbe Figur bei gleicher Gliederung lädt nicht neu")

    check(FigureCourseText.summary(inBooks: 0, elsewhere: 0, booksWith: 0, books: 3) == "Kein Auftritt", "ohne Auftritt")
    check(FigureCourseText.summary(inBooks: 3, elsewhere: 0, booksWith: 1, books: 3) == "3 Auftritte in 1 von 3 Bänden", "mehrere Auftritte")
    check(FigureCourseText.summary(inBooks: 1, elsewhere: 0, booksWith: 1, books: 1) == "1 Auftritt in 1 von 1 Band", "ein Auftritt, ein Band")
    check(FigureCourseText.summary(inBooks: 2, elsewhere: 1, booksWith: 2, books: 3) == "2 Auftritte in 2 von 3 Bänden, dazu 1 ohne Band",
          "Auftritte in und neben den Bänden")
    check(FigureCourseText.summary(inBooks: 3, elsewhere: 1, booksWith: 2, books: 3, mentionedOnly: 2)
          == "3 Auftritte in 2 von 3 Bänden, davon 2 nur erwähnt, dazu 1 ohne Band", "nur erwähnte Kapitel")
    check(FigureCourseText.summary(inBooks: 0, elsewhere: 2, booksWith: 0, books: 3) == "Kein Auftritt in einem Band, dazu 2 ohne Band",
          "nur Auftritte ohne Band")

    check(FigureCourseText.state(statement: "Beruf", value: "Lotsin", certain: true) == "Beruf: Lotsin", "sicherer Stand")
    check(FigureCourseText.state(statement: "Beruf", value: "Lotsin", certain: false) == "Beruf: Lotsin (unsicher)", "unsicherer Stand")
    check(FigureCourseText.line(at: true, start: "Band 1", statement: "Alter", value: "35") == "am Band 1: Alter: 35", "Zeile mit am")
    check(FigureCourseText.line(at: false, start: "2026-06-10", statement: "Wohnort", value: "Turm") == "ab 2026-06-10: Wohnort: Turm", "Zeile mit ab")
    check(FigureCourseText.origin(at: false, start: "Band 1", source: "Figurendatei") == "ab Band 1\nQuelle: Figurendatei", "Beginn und Quelle")
    check(FigureCourseText.origin(at: true, start: "2026", source: nil) == "am 2026", "ohne Quelle nur der Beginn")
    check(FigureCourseText.origin(at: false, start: "", source: "") == "", "leere Angaben fallen weg")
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
            proposal: nil, intended: intended, anchor: nil)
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

    // Was die Fläche bekommt: Zeilen setzen nur in einem Text, der die geprüfte Datei ist.
    list.replace(with: found, stale: [abschied])
    check(list.lines(for: markt, keepingPlaces: false, unsavedInput: false).count == 3, "frisches Kapitel wird nicht markiert")
    check(list.lines(for: markt, keepingPlaces: false, unsavedInput: true).isEmpty, "ungesicherter Text wird nach Zeilen markiert")
    check(list.lines(for: abschied, keepingPlaces: false, unsavedInput: false).isEmpty, "veraltetes Kapitel wird nach Zeilen markiert")
    check(list.lines(for: abschied, keepingPlaces: true, unsavedInput: true).count == 1,
          "nach einer Entscheidung fehlen der Fläche die Funde, deren Stellen sie kennt")

    // Umbenannte Kapiteldateien (Umordnen): Funde, Verworfenes und Veraltetes folgen den neuen Namen.
    do {
        var renamed = FindingList()
        renamed.replace(with: found, stale: [abschied])
        renamed.dismiss(found[1].key)
        renamed.renameChapters(OutlineReorder.names(inBook: "01-erster", ["02-markt.md": "03-markt.md", "03-abschied.md": "02-abschied.md"]))
        let neuMarkt = ChapterRef(bookFolder: "01-erster", file: "03-markt.md")
        let neuAbschied = ChapterRef(bookFolder: "01-erster", file: "02-abschied.md")
        check(renamed.marks(for: markt).isEmpty && renamed.marks(for: neuMarkt).count == 3,
              "Funde folgen dem neuen Dateinamen nicht")
        check(renamed.items[1].path == "baende/01-erster/manuskript/03-markt.md"
              && renamed.items[1].key.path == renamed.items[1].path, "Pfad des Funds nennt den alten Dateinamen")
        check(renamed.state(of: renamed.items[1]) == .dismissed, "verworfener Fund ist nach dem Umbenennen wieder offen")
        check(renamed.isStale(neuAbschied) && !renamed.isStale(abschied), "veraltetes Kapitel folgt dem neuen Namen nicht")
        check(renamed.items[0] == found[0], "ein Fund im Almanach ändert sich beim Umbenennen")
        check(renamed.items[4].chapter == neuAbschied && renamed.items[4].intended, "gewollter Fund folgt dem neuen Namen nicht")
        // Ein Tausch: Jeder neue Name ist zugleich ein alter, ersetzt wird in einem Schritt.
        var swapped = FindingList()
        swapped.replace(with: found, stale: [markt])
        swapped.dismiss(found[4].key)
        swapped.renameChapters(OutlineReorder.names(inBook: "01-erster", ["02-markt.md": "03-abschied.md", "03-abschied.md": "02-markt.md"]))
        check(swapped.marks(for: abschied).map(\.line) == [14, 20, 14] && swapped.marks(for: markt).map(\.line) == [3],
              "nach einem Tausch der Namen stehen die Funde nicht im jeweils anderen Kapitel")
        check(swapped.items[1].path == "baende/01-erster/manuskript/03-abschied.md"
              && swapped.items[4].key.path == "baende/01-erster/manuskript/02-markt.md", "Pfade nach dem Tausch falsch")
        check(swapped.isStale(abschied) && !swapped.isStale(markt), "veraltetes Kapitel folgt dem Tausch nicht")
        check(swapped.dismissed == [swapped.items[4].key], "Verworfenes folgt dem Tausch nicht")

        var other = FindingList()
        other.replace(with: found)
        other.renameChapters(OutlineReorder.names(inBook: "02-zweiter", ["02-markt.md": "09-markt.md"]))
        other.renameChapters(OutlineReorder.names(inBook: "01-erster", [:]))
        check(other.items == found, "ein anderer Band oder keine Umbenennung ändert die Funde")
        let weg = ChapterRef(bookFolder: "02-zweiter", file: "01-markt.md")
        other.renameChapters([markt: weg])
        check(other.marks(for: markt).isEmpty && other.marks(for: weg).count == 3
              && other.items[1].path == "baende/02-zweiter/manuskript/01-markt.md",
              "Funde folgen dem Kapitel nicht in den anderen Band")
    }

    // Umfang und Prüfungen eines Laufs
    let books = [(folder: "01-erster", name: "Band 1: Erster"), (folder: "02-zweiter", name: "Zweiter")]
    check(FindingRun.choices(books: books, openChapter: (markt, "2 Markt")).map(\.name)
          == ["Offenes Kapitel: 2 Markt", "Band 1: Erster", "Zweiter", "Ganze Reihe"], "Auswahl des Umfangs mit offenem Kapitel falsch")
    check(FindingRun.choices(books: books, openChapter: nil).map(\.scope)
          == [.book(folder: "01-erster"), .book(folder: "02-zweiter"), .series], "Auswahl des Umfangs ohne offenes Kapitel falsch")
    let folders = books.map(\.folder)
    check(FindingRun.valid(.chapter(markt), bookFolders: folders, openChapter: markt) == .chapter(markt), "offenes Kapitel gilt nicht")
    check(FindingRun.valid(.chapter(markt), bookFolders: folders, openChapter: abschied) == .chapter(abschied),
          "„Offenes Kapitel“ folgt nicht dem offenen Kapitel")
    check(FindingRun.valid(.chapter(markt), bookFolders: folders, openChapter: nil) == .series, "ohne offenes Kapitel gilt nicht die Reihe")
    check(FindingRun.valid(.book(folder: "02-zweiter"), bookFolders: folders, openChapter: nil) == .book(folder: "02-zweiter"), "Band gilt nicht")
    check(FindingRun.valid(.book(folder: "03-weg"), bookFolders: folders, openChapter: markt) == .series, "fehlender Band gilt weiter")
    check(FindingRun.valid(.series, bookFolders: [], openChapter: markt) == .series, "ganze Reihe gilt nicht")
    check(RunScope.chapter(markt).renamed(OutlineReorder.names(inBook: "01-erster", ["02-markt.md": "05-markt.md"]))
          == .chapter(ChapterRef(bookFolder: "01-erster", file: "05-markt.md")), "Kapitel des Laufs folgt dem neuen Namen nicht")
    check(RunScope.chapter(markt).renamed(OutlineReorder.names(inBook: "02-zweiter", ["02-markt.md": "05-markt.md"])) == .chapter(markt),
          "Kapitel des Laufs folgt einem fremden Band")
    check(RunScope.book(folder: "01-erster").renamed(OutlineReorder.names(inBook: "01-erster", ["02-markt.md": "05-markt.md"])) == .book(folder: "01-erster"),
          "Band des Laufs ändert sich beim Umbenennen")
    check(FindingRun.bookName(number: "4", title: "Almanach", folder: "04-a") == "Band 4: Almanach", "Name des Bands falsch")
    check(FindingRun.bookName(number: nil, title: "Almanach", folder: "04-a") == "Almanach", "Name des Bands ohne Nummer falsch")
    check(FindingRun.bookName(number: "4", title: nil, folder: "04-a") == "04-a", "Name des Bands ohne Titel falsch")
    let checks = [
        RunCheck(id: "konsistenz", label: "Konsistenz"), RunCheck(id: "stil", label: "Stil"),
        RunCheck(id: "typografie", label: "Typografie"),
    ]
    let lauf = FindingRun(scope: .book(folder: "01-erster"), checks: ["typografie", "konsistenz"])
    let zeile = lauf.text(
        scopeName: "Band 1: Erster", all: checks, finished: Date(timeIntervalSince1970: 9 * 3600 + 30 * 60),
        timeZone: TimeZone(secondsFromGMT: 0)!)
    check(zeile == "Letzter Lauf: Band 1: Erster · Konsistenz, Typografie · 09:30", "Zeile zum letzten Lauf falsch: \(zeile)")

    // Die Fläche nimmt höchstens 1000 Markierungen.
    var many = FindingList()
    many.replace(with: (0..<1200).map { item($0, chapter: markt, line: UInt64($0 + 1), message: "Fund \($0)") })
    check(many.marks(for: markt).count == FindingList.maxMarks, "mehr Markierungen als die Fläche nimmt")
    check(FindingList.place(name: "02 Markt", line: 14) == "02 Markt, Zeile 14", "Fundstelle mit Zeile falsch")
    check(FindingList.place(name: "almanach/figuren/merle.md", line: nil) == "almanach/figuren/merle.md",
          "Fundstelle ohne Zeile falsch")
}

// Almanach: Suche und Filter der Liste
do {
    let items = [
        AlmanacItem(id: "konrad", name: "Konrad von Aktenberg", stage: "importiert", module: "Recht"),
        AlmanacItem(id: "bernadette", name: "Bernadette von Aktenberg", aliases: ["Berni"], stage: "importiert",
                    category: "Hauptfigur"),
        AlmanacItem(id: "baer", name: "Bär", stage: "entwurf", module: "Wald", hasGaps: true),
        AlmanacItem(id: "adalbert", name: "adalbert", hasGaps: true, checkKind: true),
    ]
    func ids(_ query: String, _ filter: AlmanacFilter = AlmanacFilter()) -> [String] {
        AlmanacList.visible(items, query: query, filter: filter).map(\.id)
    }
    check(ids("") == ["adalbert", "baer", "bernadette", "konrad"], "ohne Suche alle Einträge nach Namen, ohne Groß- und Kleinschreibung")
    check(ids("  ") == ["adalbert", "baer", "bernadette", "konrad"], "eine Suche nur aus Leerzeichen zeigt alle")
    check(ids("AKTENBERG") == ["bernadette", "konrad"], "Suche im Namen ohne Groß- und Kleinschreibung")
    check(ids("berni") == ["bernadette"], "Suche soll Aliase treffen")
    check(ids("bar") == ["baer"], "Suche ohne Rücksicht auf Umlaute und Akzente")
    check(ids("baer") == ["baer"], "Suche soll den Dateinamen treffen")
    check(ids("von bern") == ["bernadette"], "mehrere Wörter müssen alle vorkommen")
    check(ids("von xyz").isEmpty, "ein Wort ohne Treffer leert die Liste")

    var filter = AlmanacFilter()
    check(!filter.isActive, "ein neuer Filter ist nicht aktiv")
    filter.stage = .named("importiert")
    check(filter.isActive && ids("", filter) == ["bernadette", "konrad"], "Filter nach Stand")
    check(ids("konrad", filter) == ["konrad"], "Suche und Filter gelten zusammen")
    filter.stage = .none
    check(ids("", filter) == ["adalbert"], "Filter nach Einträgen ohne Stand")
    filter = AlmanacFilter(module: "Wald")
    check(ids("", filter) == ["baer"], "Filter nach Modul")
    filter = AlmanacFilter(category: "Hauptfigur")
    check(ids("", filter) == ["bernadette"], "Filter nach Kategorie")
    filter = AlmanacFilter(onlyGaps: true)
    check(ids("", filter) == ["adalbert", "baer"], "Filter nur mit Lücken")
    filter.onlyCheckKind = true
    check(ids("", filter) == ["adalbert"], "Filter Typ prüfen zusammen mit Lücken")

    check(AlmanacList.values(items, of: \.module) == ["Recht", "Wald"], "Module für das Filtermenü je einmal, sortiert")
    check(AlmanacList.values(items, of: \.category) == ["Hauptfigur"], "Kategorien für das Filtermenü")
    let stale = AlmanacFilter(stage: .named("fertig"), module: "Meer", category: "Hauptfigur", onlyGaps: true)
    let kept = AlmanacList.kept(stale, for: items)
    check(kept == AlmanacFilter(category: "Hauptfigur", onlyGaps: true),
          "Filterwerte, die kein Eintrag mehr hat, sollen zurückgenommen werden")
    let twins = [AlmanacItem(id: "b", name: "Konrad"), AlmanacItem(id: "a", name: "Konrad")]
    check(AlmanacList.visible(twins, query: "", filter: AlmanacFilter()).map(\.id) == ["a", "b"],
          "gleiche Namen nach Dateiname")
}

// Almanach: was das Formular schreibt
do {
    var file = EntryDraft()
    file.add(field: "name", kind: .text, value: .text("Merle"))
    file.add(field: "aliase", kind: .list, value: .list(["Merle F.", "Lotsin"]))
    file.add(field: "beruf", kind: .text, value: .empty)
    file.add(field: "typ_pruefen", kind: .flag, value: .empty)
    file.addProse("Erste Zeile.\n\nZweite.")
    file.add(section: "Verlauf", text: "")
    check(file[.field("aliase")] == "Merle F.\nLotsin", "Listen stehen im Formular zeilenweise")
    check(file.slots == [.field("name"), .field("aliase"), .field("beruf"), .field("typ_pruefen"), .prose, .section("Verlauf")],
          "Reihenfolge des Formulars")

    var draft = file
    check(draft.changes(against: file).isEmpty && !draft.isDirty(against: file), "ohne Eingabe nichts zu schreiben")
    draft[.field("name")] = "  Merle  "
    draft[.field("aliase")] = "Merle F.\n\n  Lotsin \n"
    draft[.prose] = "\n  \nErste Zeile.\n\nZweite.\n\n"
    draft[.section("Verlauf")] = " \n"
    check(draft.changes(against: file).isEmpty, "Leerraum an den Rändern und leere Listenzeilen sind keine Änderung")

    draft[.field("beruf")] = " Lotsin "
    draft[.field("aliase")] = "Lotsin"
    draft[.field("typ_pruefen")] = EntryDraft.on
    draft[.prose] = "  Eingerückt bleibt.\n"
    draft[.section("Verlauf")] = "- ab 1488 | Beruf | Lotsin\n"
    check(draft.changes(against: file) == [
        .field(key: "aliase", value: .list(["Lotsin"])),
        .field(key: "beruf", value: .text("Lotsin")),
        .field(key: "typ_pruefen", value: .flag(true)),
        .prose("  Eingerückt bleibt."),
        .section(title: "Verlauf", text: "- ab 1488 | Beruf | Lotsin"),
    ], "Änderungen in der Reihenfolge des Formulars, Werte ohne Leerraum an den Rändern")
    check(draft.isDirty(against: file), "offene Eingabe erkannt")

    var emptied = file
    emptied[.field("name")] = " "
    emptied[.field("aliase")] = "\n"
    emptied[.prose] = ""
    check(emptied.changes(against: file) == [
        .field(key: "name", value: .empty), .field(key: "aliase", value: .empty), .prose(""),
    ], "geleerte Felder werden als leer geschrieben")
    var unknown = file
    unknown[.field("fremd")] = "x"
    check(unknown == file, "ein Platz außerhalb des Formulars nimmt keinen Text an")

    // Die Datei hat sich geändert: Plätze ohne offene Eingabe übernehmen sie
    var outside = EntryDraft()
    outside.add(field: "name", kind: .text, value: .text("Merle Fanholt"))
    outside.add(field: "aliase", kind: .list, value: .list(["Merle F.", "Lotsin"]))
    outside.add(field: "beruf", kind: .text, value: .text("Hafenmeisterin"))
    outside.add(field: "typ_pruefen", kind: .flag, value: .empty)
    outside.addProse("Erste Zeile.\n\nZweite.")
    outside.add(section: "Verlauf", text: "- ab 1490 | Wohnort | Mole")
    var typing = file
    typing[.field("beruf")] = "Lotsin"
    typing[.prose] = "Erste Zeile.\n\nZweite.\n"
    typing.rebase(from: file, onto: outside)
    check(typing[.field("name")] == "Merle Fanholt", "ein Feld ohne Eingabe übernimmt den Wert von außen")
    check(typing[.field("beruf")] == "Lotsin", "ein Feld mit offener Eingabe behält sie")
    check(typing[.prose] == "Erste Zeile.\n\nZweite.\n", "ein Text, der schon dem neuen Stand entspricht, bleibt wie getippt")
    check(typing[.section("Verlauf")] == "- ab 1490 | Wohnort | Mole", "ein Abschnitt ohne Eingabe übernimmt den Text von außen")
    check(typing.changes(against: outside) == [.field(key: "beruf", value: .text("Lotsin"))],
          "nach dem Umsetzen bleibt nur die offene Eingabe zu schreiben")

    // Nach dem Sichern: getippter Text bleibt, auch mit Leerraum am Rand
    var saved = file
    saved[.field("beruf")] = "Lotsin "
    var onDisk = EntryDraft()
    onDisk.add(field: "name", kind: .text, value: .text("Merle"))
    onDisk.add(field: "aliase", kind: .list, value: .list(["Merle F.", "Lotsin"]))
    onDisk.add(field: "beruf", kind: .text, value: .text("Lotsin"))
    onDisk.add(field: "typ_pruefen", kind: .flag, value: .empty)
    onDisk.addProse("Erste Zeile.\n\nZweite.")
    onDisk.add(section: "Verlauf", text: "")
    saved.rebase(from: file, onto: onDisk)
    check(saved[.field("beruf")] == "Lotsin " && !saved.isDirty(against: onDisk),
          "nach dem Sichern bleibt der getippte Text stehen und gilt als gesichert")

    check(EntryDraft.withoutBlankEdges("\n \n a \n\n b\n \n") == " a \n\n b", "nur leere Zeilen an den Rändern fallen weg")
    check(EntryDraft.withoutBlankEdges(" \n") == "", "nur Leerraum ist leer")
}

// Almanach: Auftritte
check(AppearanceText.detail(linkLines: [16], source: true) == "Verweis in Zeile 16, Quelle", "ein Verweis mit Zeile und Quelle")
check(AppearanceText.detail(linkLines: [3, 9, 12], source: false) == "3 Verweise", "mehrere Verweise als Anzahl")
check(AppearanceText.detail(linkLines: [], source: true) == "Quelle", "nur Quelle")

// Notkopien: je Kapitel und Fenster eine, übersteht einen neuen Start, nur die eigene Reihe
do {
    let folder = temp.appendingPathComponent("wiederherstellung")
    try? FileManager.default.removeItem(at: folder)
    let store = RecoveryStore(folder: folder)
    let series = RecoveryStore.key("/reihe/a")
    let early = Date(timeIntervalSince1970: 1_800_000_000)
    let first = RecoveryEntry(series: series, bookFolder: "01-band", file: "01-anfang.md", text: "Erster Text", savedAt: early)
    check(store.entries(forSeriesAt: "/reihe/a").isEmpty, "ohne Ordner gibt es keine Notkopie")
    check(store.keep(first, run: "lauf1"), "Notkopie nicht geschrieben")
    check(RecoveryStore(folder: folder).entries(forSeriesAt: "/reihe/a").map(\.entry) == [first], "die Notkopie übersteht einen neuen Start")
    check(store.entries(forSeriesAt: "/reihe/a/../a/").map(\.entry) == [first], "Umwege im Pfad zählen als dieselbe Reihe")
    check(store.entries(forSeriesAt: "/reihe/b").isEmpty, "eine andere Reihe sieht die Notkopie nicht")

    // Dasselbe Kapitel im selben Fenster ersetzt, ein anderes Fenster und ein anderer Band kommen dazu
    let newer = RecoveryEntry(
        series: series, bookFolder: "01-band", file: "01-anfang.md", text: "Zweiter Text", savedAt: early.addingTimeInterval(60))
    let later = RecoveryEntry(
        series: series, bookFolder: "01-band", file: "01-anfang.md", text: "Späterer Lauf", savedAt: early.addingTimeInterval(90))
    let other = RecoveryEntry(
        series: series, bookFolder: "02-band", file: "01-anfang.md", text: "Anderer Band", savedAt: early.addingTimeInterval(30))
    check(store.keep(newer, run: "lauf1") && store.keep(later, run: "lauf2") && store.keep(other, run: "lauf1"),
          "weitere Notkopien nicht geschrieben")
    let finds = store.entries(forSeriesAt: "/reihe/a")
    check(finds.map(\.entry) == [other, newer, later], "je Kapitel und Fenster eine Notkopie, die älteste zuerst")
    check(Set(finds.map(\.name)).count == 3, "jede Notkopie hat ihre Datei")
    check(finds.allSatisfy { !$0.name.contains("anfang") && !$0.name.contains("reihe") }, "der Dateiname nennt keinen Pfad des Autors")
    let mode = (try? FileManager.default.attributesOfItem(atPath: folder.appendingPathComponent(finds[0].name).path))?[.posixPermissions] as? NSNumber
    check(mode?.intValue == 0o600, "die Notkopie liest nur der Autor")
    check(RecoveryStore.newRun() != RecoveryStore.newRun() && RecoveryStore.newRun().count == 12, "jedes Fenster bekommt einen eigenen Namen")
    check(!store.keep(first, run: "../weg") && !store.keep(first, run: ""), "ein Name mit Weg darin wird nicht geschrieben")

    // Unverstandenes, Umbenanntes und Einträge mit Wegen nach draußen zählen nicht und bleiben liegen
    let junk = folder.appendingPathComponent("kaputt.json")
    try? Data("kein Eintrag".utf8).write(to: junk)
    let stray = folder.appendingPathComponent("0000000000000000-lauf1.json")
    try? FileManager.default.copyItem(at: folder.appendingPathComponent(finds[0].name), to: stray)
    let outside = RecoveryEntry(series: series, bookFolder: "..", file: "01-anfang.md", text: "x", savedAt: early)
    let nested = RecoveryEntry(series: series, bookFolder: "01-band", file: "../../weg.md", text: "x", savedAt: early)
    check(store.keep(outside, run: "lauf3") && store.keep(nested, run: "lauf3"), "Einträge für den Test nicht geschrieben")
    check(store.entries(forSeriesAt: "/reihe/a").map(\.entry) == [other, newer, later],
          "unverstandene, umbenannte und nach draußen zeigende Dateien zählen nicht")
    check(FileManager.default.fileExists(atPath: junk.path), "eine unverstandene Datei bleibt liegen")
    check(RecoveryStore.isPlainName("01-band") && !RecoveryStore.isPlainName("a/b") && !RecoveryStore.isPlainName("..")
        && !RecoveryStore.isPlainName(".") && !RecoveryStore.isPlainName(""), "nur einfache Namen gelten")

    // Verknüpfungen in der Ablage werden nicht gelesen
    let linked = RecoveryEntry(series: series, bookFolder: "03-band", file: "01.md", text: "x", savedAt: early)
    check(store.keep(linked, run: "lauf4"), "Eintrag für den Test nicht geschrieben")
    let linkedName = store.entries(forSeriesAt: "/reihe/a").first { $0.entry == linked }?.name ?? ""
    let elsewhere = temp.appendingPathComponent("woanders.json")
    try? FileManager.default.moveItem(at: folder.appendingPathComponent(linkedName), to: elsewhere)
    try? FileManager.default.createSymbolicLink(at: folder.appendingPathComponent(linkedName), withDestinationURL: elsewhere)
    check(!linkedName.isEmpty && RecoveryStore.plainFile(at: folder.appendingPathComponent(linkedName)) == nil
        && RecoveryStore.plainFile(at: elsewhere) != nil && RecoveryStore.plainFile(at: folder) == nil,
          "nur gewöhnliche Dateien werden gelesen")
    check(store.entries(forSeriesAt: "/reihe/a").map(\.entry) == [other, newer, later], "eine Verknüpfung in der Ablage zählt nicht")
    try? FileManager.default.removeItem(at: folder.appendingPathComponent(linkedName))

    // Der Band eines Funds darf nicht aus der Reihe hinausführen
    let seriesFolder = temp.appendingPathComponent("reihe-mit-link")
    try? FileManager.default.createDirectory(
        at: seriesFolder.appendingPathComponent("baende/01-band"), withIntermediateDirectories: true)
    try? FileManager.default.createSymbolicLink(
        at: seriesFolder.appendingPathComponent("baende/hinaus"), withDestinationURL: temp)
    check(RecoveryStore.bookLiesInSeries("01-band", seriesPath: seriesFolder.path), "ein gewöhnlicher Band liegt in der Reihe")
    check(RecoveryStore.bookLiesInSeries("fehlt", seriesPath: seriesFolder.path), "ein fehlender Band führt nirgends hin")
    check(!RecoveryStore.bookLiesInSeries("hinaus", seriesPath: seriesFolder.path), "ein Band als Verknüpfung führt hinaus")
    check(!RecoveryStore.bookLiesInSeries("..", seriesPath: seriesFolder.path), "kein einfacher Name, kein Band")
    try? FileManager.default.createDirectory(
        at: seriesFolder.appendingPathComponent("baende/02-band"), withIntermediateDirectories: true)
    try? FileManager.default.createSymbolicLink(
        at: seriesFolder.appendingPathComponent("baende/02-band/manuskript"), withDestinationURL: temp)
    check(!RecoveryStore.bookLiesInSeries("02-band", seriesPath: seriesFolder.path), "ein Manuskript als Verknüpfung führt hinaus")

    // Ein vorhandener Ordner mit weiten Rechten wird beim Schreiben enger
    try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: folder.path)
    check(store.keep(later, run: "lauf2"), "Notkopie in den vorhandenen Ordner nicht geschrieben")
    let folderMode = (try? FileManager.default.attributesOfItem(atPath: folder.path))?[.posixPermissions] as? NSNumber
    check(folderMode?.intValue == 0o700, "den Ordner der Notkopien liest nur der Autor")

    // Löschen: das eigene Fenster nimmt nur seine Datei, ein Fund geht einzeln
    store.drop(series: series, bookFolder: "01-band", file: "01-anfang.md", run: "lauf1")
    store.drop(series: series, bookFolder: "01-band", file: "01-anfang.md", run: "lauf1")
    check(store.entries(forSeriesAt: "/reihe/a").map(\.entry) == [other, later],
          "Löschen nimmt nur die Notkopie des eigenen Fensters, zweimal schadet nicht")
    store.drop(finds[0])
    check(store.entries(forSeriesAt: "/reihe/a").map(\.entry) == [later], "ein Fund geht einzeln")
    // Eine Datei neben dem Ordner, auf die ein Name mit einem Weg zeigt.
    let besideFolder = folder.deletingLastPathComponent().appendingPathComponent("kaputt.json")
    try? Data("außerhalb".utf8).write(to: besideFolder)
    store.drop(RecoveryFind(name: "../kaputt.json", entry: later))
    check(FileManager.default.fileExists(atPath: besideFolder.path), "ein Fund mit einem Weg im Namen löscht nichts")

    // Ohne Ordner und mit einem Ordner, der sich nicht anlegen lässt
    let none = RecoveryStore(folder: nil)
    check(!none.keep(first, run: "lauf1") && none.entries(forSeriesAt: "/reihe/a").isEmpty, "ohne Ordner wird nichts gehalten")
    none.drop(finds[0])
    let blocker = temp.appendingPathComponent("wiederherstellung-datei")
    try? Data("x".utf8).write(to: blocker)
    let blockedStore = RecoveryStore(folder: blocker.appendingPathComponent("unter"))
    check(!blockedStore.keep(first, run: "lauf1"), "ein Ordner, der sich nicht anlegen lässt, meldet den Fehlschlag")
    check(blockedStore.entries(forSeriesAt: "/reihe/a").isEmpty, "und liefert nichts")
    try? FileManager.default.removeItem(at: temp)
}

// Notkopien ohne Reihe: Ordner weg, ohne reihe.yml, offen, umbenannt, hinter einer Verknüpfung
do {
    let root = temp.appendingPathComponent("ohne-reihe")
    try? FileManager.default.removeItem(at: root)
    func makeSeries(_ name: String) -> String {
        let url = root.appendingPathComponent(name)
        try! FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        try! Data("titel: Test\n".utf8).write(to: url.appendingPathComponent("reihe.yml"))
        return url.path
    }
    let folder = root.appendingPathComponent("wiederherstellung")
    let store = RecoveryStore(folder: folder)
    let start = Date(timeIntervalSince1970: 1_800_000_000)
    func keep(_ path: String, _ text: String, after seconds: TimeInterval) -> RecoveryEntry {
        let entry = RecoveryEntry(
            series: RecoveryStore.key(path), bookFolder: "01-band", file: "01-kapitel.md", text: text,
            savedAt: start.addingTimeInterval(seconds))
        check(store.keep(entry, run: "lauf1"), "Notkopie für den Test nicht geschrieben")
        return entry
    }
    func files() -> Set<String> {
        Set((try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? [])
    }
    let there = makeSeries("da"), gone = makeSeries("weg"), empty = makeSeries("leer")
    let linked = makeSeries("verlinkt"), cased = makeSeries("Schreibweise")
    let inThere = keep(there, "da", after: 0)
    let inEmpty = keep(empty, "leer", after: 20)
    let inGone = keep(gone, "weg", after: 10)
    let inLinked = keep(linked, "verlinkt", after: 30)
    let inCased = keep(cased, "Schreibweise", after: 40)
    check(store.orphans(openSeries: []).isEmpty, "solange alle Reihen da sind, fehlt keine")

    let fm = FileManager.default
    try! fm.moveItem(atPath: gone, toPath: gone + "-neu")
    try! fm.removeItem(atPath: empty + "/reihe.yml")
    try! fm.moveItem(atPath: linked, toPath: linked + "-neu")
    try! fm.createSymbolicLink(atPath: linked, withDestinationPath: linked + "-neu")
    try! fm.moveItem(atPath: cased, toPath: root.path + "/schreibweise")
    let before = files()
    check(store.orphans(openSeries: []).map(\.entry) == [inGone, inEmpty],
          "nur Reihen ohne Ordner oder ohne reihe.yml fehlen, die älteste Notkopie zuerst")
    check(store.orphans(openSeries: [gone]).map(\.entry) == [inEmpty], "das offene Fenster hält seine Notkopien selbst")
    check(store.entries(forSeriesAt: there).map(\.entry) == [inThere], "eine vorhandene Reihe zeigt sie in ihrem Fenster")
    check(store.entries(forSeriesAt: linked + "-neu").map(\.entry) == [inLinked],
          "liegt am alten Platz eine Verknüpfung, gehört die Notkopie zur Reihe am neuen")
    check(store.entries(forSeriesAt: root.path + "/schreibweise").map(\.entry) == [inCased],
          "nur anders geschrieben ist es dieselbe Reihe")
    check(store.entries(forSeriesAt: gone + "-neu").isEmpty, "eine verschobene Reihe wird nicht erraten")
    try! fm.createDirectory(atPath: gone + "/reihe.yml", withIntermediateDirectories: true)
    check(store.orphans(openSeries: []).map(\.entry) == [inGone, inEmpty], "ein Ordner reihe.yml ist keine Reihe")
    try! fm.removeItem(atPath: gone)
    check(files() == before, "Nachsehen löscht nichts")

    // Startfenster: sichern, verwerfen, später
    let texts = OrphanedTexts(store: store)
    check(!texts.isLoaded && texts.finds.isEmpty, "vor dem Laden ist nichts bekannt")
    await texts.load(openSeries: [])
    check(texts.isLoaded && texts.finds.map(\.entry) == [inGone, inEmpty], "das Startfenster nennt die Notkopien ohne Reihe")
    let first = texts.finds[0], second = texts.finds[1]
    let blocked = root.appendingPathComponent("fehlt/ziel.md")
    await texts.save(first, to: blocked)
    check(texts.problems[first.id] != nil && texts.finds.count == 2 && files() == before && texts.busy.isEmpty,
          "scheitert das Sichern, bleibt die Notkopie und der Grund steht da")
    let target = root.appendingPathComponent("ziel.md")
    try! Data("alt".utf8).write(to: target)
    await texts.save(first, to: target)
    check((try? String(contentsOf: target, encoding: .utf8)) == "weg", "der Text liegt am gewählten Ort")
    check(texts.problems.isEmpty && texts.finds == [second] && !files().contains(first.name),
          "erst nach dem Sichern ist die Notkopie weg")
    texts.postpone()
    check(texts.finds.isEmpty && files().contains(second.name), "Später blendet aus und löscht nichts")
    await texts.load(openSeries: [])
    check(texts.finds.isEmpty, "in diesem Lauf bleibt sie ausgeblendet")
    let nextStart = OrphanedTexts(store: store)
    await nextStart.load(openSeries: [])
    check(nextStart.finds == [second], "beim nächsten Start steht sie wieder da")
    try! fm.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.path)
    await nextStart.discard(second)
    check(nextStart.finds == [second] && nextStart.problems[second.id] != nil,
          "lässt sich die Notkopie nicht löschen, steht der Grund da")
    await nextStart.save(second, to: target)
    check(nextStart.finds == [second] && nextStart.problems[second.id]?.hasPrefix("Der Text ist gesichert") == true,
          "gesichert, aber die Notkopie bleibt: auch das steht da")
    try! fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path)
    // Während ein Schritt läuft: Später und ein zweiter Schritt. Ein Task,
    // der sofort beginnt, ist hier sicher mitten in seinem Schritt.
    let failing = Task.immediate { await nextStart.save(second, to: blocked) }
    check(!nextStart.busy.isEmpty, "der Schritt läuft")
    nextStart.postpone()
    check(nextStart.finds == [second], "Später lässt den Text stehen, für den ein Schritt läuft")
    await nextStart.discard(second)
    await failing.value
    check(nextStart.finds == [second] && nextStart.problems[second.id]?.hasPrefix("Der Text wurde nicht gesichert") == true
              && files().contains(second.name),
          "ein zweiter Schritt am selben Text läuft nicht, der Grund des ersten steht da")
    let discarding = Task.immediate { await nextStart.discard(second) }
    await nextStart.finish()
    check(!files().contains(second.name), "das Beenden wartet auf den laufenden Schritt")
    await discarding.value
    check(nextStart.finds.isEmpty && nextStart.problems.isEmpty, "Verwerfen löscht nur diese Notkopie")
    let twice = OrphanedTexts(store: store)
    let again = keep(empty, "leer", after: 20)
    await twice.load(openSeries: [])
    check(twice.finds.map(\.entry) == [again], "eine neue Notkopie steht wieder da")
    if let find = twice.finds.first {
        try! fm.removeItem(at: folder.appendingPathComponent(find.name))
        await twice.discard(find)
    }
    check(twice.finds.isEmpty && twice.problems.isEmpty, "ist die Notkopie schon weg, ist das Verwerfen fertig")
    check(files().count == before.count - 2, "die Notkopien vorhandener Reihen bleiben")

    let onVolume = "/Volumes/Reise/reihe"
    check(RecoveryRule.missingVolume(of: onVolume, exists: { _ in false }) == "Reise", "ein fehlendes Laufwerk beim Namen nennen")
    check(RecoveryRule.missingVolume(of: onVolume, exists: { $0 == "/Volumes/Reise" }) == nil, "das Laufwerk ist da")
    check(RecoveryRule.missingVolume(of: "/Users/a/Volumes/x", exists: { _ in false }) == nil, "kein Laufwerk")
    check(RecoveryRule.suggestedName(for: inGone) == "01-kapitel-notkopie.md", "der Vorschlag ersetzt nicht das Kapitel")
    try? fm.removeItem(at: root)
}

// Notkopien: wann eine nötig ist und wann sie geht
do {
    check(RecoveryRule.needsCopy(phase: .missing, text: "a", fileText: "a"), "fehlt die Datei, braucht auch gleicher Text eine Notkopie")
    check(RecoveryRule.needsCopy(phase: .conflict, text: "a", fileText: "b"), "Konflikt mit eigenem Text braucht eine Notkopie")
    check(!RecoveryRule.needsCopy(phase: .conflict, text: "a", fileText: "a"), "Konflikt ohne eigenen Text braucht keine")
    check(RecoveryRule.needsCopy(phase: .failed("voll"), text: "a", fileText: "b"), "gescheitertes Sichern braucht eine Notkopie")
    check(!RecoveryRule.needsCopy(phase: .failed("voll"), text: "a", fileText: "a"), "gescheitertes Sichern ohne neuen Text braucht keine")
    for phase in [ChapterSavePhase.clean, .dirty, .saving, .replacing] {
        check(!RecoveryRule.needsCopy(phase: phase, text: "a", fileText: "b"), "\(phase) sichert sich selbst")
    }
    check(RecoveryRule.isSettled(phase: .clean, hasUnsavedInput: false), "gesichert heißt erledigt")
    check(!RecoveryRule.isSettled(phase: .clean, hasUnsavedInput: true), "ungesicherte Eingabe hält die Notkopie")
    check(!RecoveryRule.isSettled(phase: .conflict, hasUnsavedInput: false), "ein offener Konflikt hält die Notkopie")
    check(RecoveryRule.isSuperseded(phase: .dirty), "gesichert und weiter getippt: die alte Notkopie geht")
    check(RecoveryRule.isSuperseded(phase: .clean), "gesichert: die Notkopie geht")
    check(!RecoveryRule.isSuperseded(phase: .conflict), "Konflikt nach dem Sichern hält die Notkopie")
    check(!RecoveryRule.isSuperseded(phase: .missing), "fehlende Datei nach dem Sichern hält die Notkopie")
    check(!RecoveryRule.isSuperseded(phase: .failed("x")), "gescheitertes Sichern hält die Notkopie")
    check(!RecoveryRule.isSettled(phase: .failed("voll"), hasUnsavedInput: false), "gescheitertes Sichern hält die Notkopie")

    let entry = RecoveryEntry(series: "/reihe/a", bookFolder: "01-band", file: "01.md", text: "Text", savedAt: Date())
    check(RecoveryRule.isObsolete(entry, fileText: "Text"), "die Datei hält den Text schon")
    check(RecoveryRule.isObsolete(entry, fileText: "\u{feff}Text"), "eine Marke am Anfang der Datei zählt nicht")
    check(!RecoveryRule.isObsolete(entry, fileText: "Text."), "anderer Text in der Datei")
    check(!RecoveryRule.isObsolete(entry, fileText: nil), "ohne lesbare Datei ist die Notkopie alles, was bleibt")
}

// Reihen der letzten Sitzung: was sich wieder öffnen lässt
do {
    let plan = RestorePlan.split(["/a", "/weg", "/b", "/a", "/weg"]) { $0 != "/weg" }
    check(plan.open == ["/a", "/b"] && plan.gone == ["/weg"], "vorhandene öffnen, fehlende nennen, jede einmal")
    let none = RestorePlan.split([]) { _ in true }
    check(none.open.isEmpty && none.gone.isEmpty, "ohne Reihen nichts zu tun")
}

// Einstellungen: Start, Kalenderdatei, Auswahl der Reihe, Namen der Ordner
do {
    let suite = "amiscara-writer-app-logic-einstellungen-\(UUID().uuidString)"
    if let defaults = UserDefaults(suiteName: suite) {
        check(SettingsRules.restoresAtLaunch(defaults) == SettingsRules.restoresByDefault,
              "ohne gespeicherten Wert gilt die Vorgabe des Schalters")
        check(SettingsRules.restoresByDefault, "ohne gespeicherten Wert sollen die Reihen wieder öffnen")
        check(SettingsRules.toRestore(["/a", "/b"], in: defaults) == ["/a", "/b"], "die Reihen des letzten Endes sollen öffnen")
        defaults.set(false, forKey: SettingsRules.restoreKey)
        check(!SettingsRules.restoresAtLaunch(defaults), "ausgeschalteter Schalter nicht gelesen")
        check(SettingsRules.toRestore(["/a", "/b"], in: defaults).isEmpty, "mit Schalter aus soll keine Reihe öffnen")
        defaults.set(true, forKey: SettingsRules.restoreKey)
        check(SettingsRules.toRestore(["/a"], in: defaults) == ["/a"], "eingeschalteter Schalter nicht gelesen")
        defaults.removePersistentDomain(forName: suite)
    } else {
        check(false, "eigene Ablage für den Test nicht angelegt")
    }

    let root = FileManager.default.temporaryDirectory
        .appendingPathComponent("amiscara-writer-app-logic-einstellungen-\(ProcessInfo.processInfo.processIdentifier)")
    let series = root.appendingPathComponent("reihe")
    let zeit = series.appendingPathComponent("almanach/zeit")
    let outside = root.appendingPathComponent("fremd")
    do {
        try FileManager.default.createDirectory(at: zeit, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: outside, withIntermediateDirectories: true)
        try Data().write(to: zeit.appendingPathComponent("kalender.md"))
        try Data().write(to: outside.appendingPathComponent("kalender.md"))
        try FileManager.default.createSymbolicLink(
            at: zeit.appendingPathComponent("link.md"), withDestinationURL: outside.appendingPathComponent("kalender.md"))
        try FileManager.default.createSymbolicLink(at: root.appendingPathComponent("link-reihe"), withDestinationURL: series)
    } catch {
        check(false, "Ordner für den Test der Einstellungen nicht angelegt: \(error)")
    }
    let choose = { (file: String) in SettingsRules.calendarPath(chosen: file, seriesPath: series.path) }
    check(choose(zeit.appendingPathComponent("kalender.md").path) == .success("almanach/zeit/kalender.md"),
          "Kalender im Reihenordner soll relativ zum Ordner stehen")
    check(choose(series.path + "/almanach/../almanach/zeit/Neu.MD") == .success("almanach/zeit/Neu.MD"),
          "Umwege im Pfad und große Endung sollen gelten")
    check(SettingsRules.calendarPath(
        chosen: zeit.appendingPathComponent("kalender.md").path,
        seriesPath: root.appendingPathComponent("link-reihe").path + "/") == .success("almanach/zeit/kalender.md"),
          "ein Link auf den Reihenordner zählt als der Ordner")
    check(choose(outside.appendingPathComponent("kalender.md").path) == .failure(.outside),
          "Kalender außerhalb des Reihenordners angenommen")
    check(choose(zeit.appendingPathComponent("link.md").path) == .failure(.outside),
          "Link aus dem Reihenordner hinaus angenommen")
    check(choose(series.path) == .failure(.outside), "der Reihenordner selbst ist keine Kalenderdatei")
    check(choose(series.path + "-zwei/kalender.md") == .failure(.outside),
          "Ordner mit gleichem Namensanfang gilt nicht als Reihenordner")
    check(choose(zeit.appendingPathComponent("kalender.yml").path) == .failure(.notMarkdown),
          "Datei ohne Endung .md angenommen")
    check(choose(zeit.appendingPathComponent(".md").path) == .failure(.notMarkdown), "Datei ohne Namen angenommen")
    // Welche Namen der Kern im Pfad nicht annimmt, prüft er selbst und nennt den Grund.
    check(choose(series.appendingPathComponent(" k.md").path) == .success(" k.md"),
          "Namen mit Leerzeichen am Rand gibt die App unverändert an den Kern")
    check(choose(zeit.appendingPathComponent("ka\u{200B}lender.md").path) == .success("almanach/zeit/ka\u{200B}lender.md"),
          "Namen mit unsichtbaren Zeichen gibt die App unverändert an den Kern")
    check(choose(zeit.appendingPathComponent("Jahr 1488.md").path) == .success("almanach/zeit/Jahr 1488.md"),
          "Leerzeichen mitten im Namen sollen gelten")
    for refusal in [SettingsRules.CalendarRefusal.outside, .notMarkdown] {
        check(!refusal.text.isEmpty, "Ablehnung ohne Text: \(refusal)")
    }
    try? FileManager.default.removeItem(at: root)

    check(SettingsRules.selection(current: nil, open: []) == nil, "ohne offene Reihe gibt es keine Auswahl")
    check(SettingsRules.selection(current: "/a", open: []) == nil, "eine geschlossene Reihe bleibt nicht gewählt")
    check(SettingsRules.selection(current: nil, open: ["/a", "/b"]) == "/b", "ohne Wahl gilt die zuletzt geöffnete Reihe")
    check(SettingsRules.selection(current: "/a", open: ["/a", "/b"]) == "/a", "die Wahl bleibt, solange die Reihe offen ist")
    check(SettingsRules.selection(current: "/c", open: ["/a", "/b"]) == "/b", "nach dem Schließen gilt die zuletzt geöffnete Reihe")

    check(SettingsRules.abbreviated("/Users/a/Bücher/reich", home: "/Users/a") == "~/Bücher/reich", "Heimordner nicht gekürzt")
    check(SettingsRules.abbreviated("/Users/a", home: "/Users/a") == "~", "der Heimordner selbst nicht gekürzt")
    check(SettingsRules.abbreviated("/Users/ab/reich", home: "/Users/a") == "/Users/ab/reich", "fremder Ordner gekürzt")
    check(SettingsRules.abbreviated("/tmp/reich", home: "") == "/tmp/reich", "ohne Heimordner bleibt der Pfad")
    check(SettingsRules.labels(for: ["/Users/a/reich", "/Users/a/hafen"], home: "/Users/a")
        == ["/Users/a/reich": "reich", "/Users/a/hafen": "hafen"], "eindeutige Ordner sollen ihren Namen zeigen")
    check(SettingsRules.labels(for: ["/Users/a/reich", "/Users/a/alt/reich", "/tmp/hafen"], home: "/Users/a")
        == ["/Users/a/reich": "~/reich", "/Users/a/alt/reich": "~/alt/reich", "/tmp/hafen": "hafen"],
          "gleiche Ordnernamen sollen den Pfad zeigen")
}

// Import: Dateien, Zuordnung und Vorschau
do {
    let figure = ImportKind(
        id: "figuren", label: "Figur",
        fields: [ImportField(key: "rolle", label: "Rolle"), ImportField(key: "art", label: "Art")],
        sections: ["Aussehen"])
    let place = ImportKind(
        id: "orte", label: "Ort",
        fields: [ImportField(key: "art", label: "Art"), ImportField(key: "liegt_in", label: "Liegt in")])
    let kinds = [figure, place]

    let taken = ImportRules.accepted(["/a.md", "/b.md", "/a.md", "/c.csv"], having: ["/b.md"], limit: 20)
    check(taken.taken == ["/a.md", "/c.csv"] && taken.refused == 0, "jede Datei nur einmal, vorhandene nicht noch einmal")
    let many = (0..<25).map { "/f\($0).md" }
    let limited = ImportRules.accepted(many, having: ["/x.md"], limit: 20)
    check(limited.taken.count == 19 && limited.refused == 6, "nicht mehr Dateien als die Grenze")
    let small = ImportRules.accepted(many, having: [], limit: 3)
    check(small.taken == ["/f0.md", "/f1.md", "/f2.md"] && small.refused == 22, "die Grenze kommt vom Aufrufer")
    let full = ImportRules.accepted(["/y.md"], having: ["/a.md", "/b.md", "/c.md"], limit: 3)
    check(full.taken.isEmpty && full.refused == 1, "bei erreichter Grenze kommt keine Datei dazu")
    let twins = ImportRules.accepted(["/b/Figuren.md", "/c/orte.md"], having: ["/a/figuren.md"], limit: 20)
    check(twins.taken == ["/c/orte.md"] && twins.sameName == ["Figuren.md"], "zwei Dateien gleichen Namens nimmt das Blatt nicht")

    check(ImportRules.levels(headingCounts: [1, 3, 5, 0, 0, 0]) == [1, 2, 3], "nur Ebenen mit Überschriften stehen zur Wahl")

    var markdown = ImportFile.Markdown(
        level: 3, headingCounts: [1, 2, 4, 0, 0, 0],
        groups: [
            ImportGroupRow(title: "Hauptfiguren", entries: 3, kind: "figuren"),
            ImportGroupRow(title: "", entries: 1, kind: nil),
        ],
        labels: [
            ImportLabelRow(part: .line, label: "Beruf", count: 2, choice: .field("rolle")),
            ImportLabelRow(part: .line, label: "Aussehen", count: 1, choice: .section("Aussehen")),
            ImportLabelRow(part: .headingDash, label: "", count: 2, choice: .field("rolle")),
        ],
        textBlocks: 1)
    var file = ImportFile(path: "/figuren.md", name: "figuren.md", fingerprint: "f", content: .markdown(markdown))
    check(ImportRules.detail(of: file) == "Markdown, 4 Überschriften der Ebene 3", "Angabe zur Markdown-Datei")
    check(ImportRules.kinds(of: file, among: kinds) == [figure], "die Typen einer Datei sind die ihrer Abschnitte")
    check(ImportRules.choices(for: .line, kinds: [figure])
            == [.prose, .field("rolle"), .field("art"), .section("Aussehen")],
          "eine Feldzeile geht in den Freitext, ein Feld oder einen Abschnitt")
    check(ImportRules.choices(for: .headingDash, kinds: [figure]) == [.prose, .field("rolle"), .field("art")],
          "ein Teil der Überschrift geht nur in ein Feld")
    check(ImportRules.fields(of: kinds).map(\.key) == ["rolle", "art", "liegt_in"], "jedes Feld mehrerer Typen einmal")
    check(ImportRules.problem(of: file) == nil, "ein Abschnitt mit Typ reicht für die Vorschau")
    check(ImportRules.title(of: markdown.groups[0]) == "Hauptfiguren (3)" && ImportRules.title(of: markdown.groups[1]) == "ohne Abschnitt (1)",
          "Abschnitte mit Zahl ihrer Einträge")
    check(ImportRules.title(of: markdown.labels[0]) == "Beruf (2)", "Feldname mit Zahl")
    check(ImportRules.title(of: ImportChoice.field("rolle"), part: .line, kinds: kinds) == "Feld Rolle"
            && ImportRules.title(of: ImportChoice.prose, part: .line, kinds: kinds) == "Freitext"
            && ImportRules.title(of: ImportChoice.prose, part: .headingDash, kinds: kinds) == "bleibt im Namen",
          "Namen der Ziele")

    // Überschriften der Eintragsebene: eine Sammelüberschrift ist ausgenommen, bis sie übernommen wird.
    var headings = ImportFile.Markdown(
        level: 3, headingCounts: [0, 2, 3, 0, 0, 0],
        groups: [
            ImportGroupRow(title: "A", entries: 2, kind: "figuren", headings: [
                ImportHeadingRow(line: 3, title: "Merle", collection: false, taken: true),
                ImportHeadingRow(line: 7, title: "Nachträge (2026-12-12)", collection: true, taken: false),
            ]),
            ImportGroupRow(title: "B", entries: 1, kind: "figuren", headings: [
                ImportHeadingRow(line: 12, title: "Jakob", collection: false, taken: true),
            ]),
        ],
        labels: [], textBlocks: 0)
    check(ImportRules.leftOut(of: headings) == [7], "ausgenommen ist anfangs nur die Sammelüberschrift")
    ImportRules.setTaken(true, line: 7, group: 0, in: &headings)
    ImportRules.setTaken(false, line: 12, group: 1, in: &headings)
    check(ImportRules.leftOut(of: headings) == [12], "der Autor nimmt eine Sammelüberschrift doch und eine andere aus")
    ImportRules.setTaken(false, line: 12, group: 0, in: &headings)
    ImportRules.setTaken(false, line: 99, group: 5, in: &headings)
    check(ImportRules.leftOut(of: headings) == [12], "eine Zeile, die der Abschnitt nicht hat, ändert nichts")

    // Der Typ wechselt: was das neue Formular nicht hat, geht zurück.
    markdown.groups[0].kind = "orte"
    file.content = .markdown(markdown)
    guard case .markdown(let settled) = ImportRules.settled(file, kinds: kinds).content else { fatalError() }
    check(settled.labels.map(\.choice) == [.prose, .prose, .prose], "Ziele, die der Typ nicht hat, fallen auf Freitext zurück")
    markdown.groups[0].kind = nil
    file.content = .markdown(markdown)
    check(ImportRules.problem(of: file) != nil && !ImportRules.canPreview([file]), "ohne Abschnitt mit Typ keine Vorschau")

    // Absätze mit fettem Anfang: nur gewählt und nur mit Typ werden sie Einträge.
    var bold = ImportFile.Markdown(
        level: 3, headingCounts: [0, 1, 0, 0, 0, 0],
        groups: [ImportGroupRow(title: "Nachträge", entries: 0, kind: "figuren", paragraphs: 2)],
        labels: [], textBlocks: 0)
    var boldFile = ImportFile(path: "/nach.md", name: "nach.md", fingerprint: "n", content: .markdown(bold))
    check(ImportRules.problem(of: boldFile) != nil, "ohne Überschriften und ohne gewählte Absätze entsteht kein Eintrag")
    bold.groups[0].asEntries = true
    boldFile.content = .markdown(bold)
    check(ImportRules.problem(of: boldFile) == nil, "gewählte Absätze mit fettem Anfang reichen für die Vorschau")
    bold.groups[0].kind = nil
    boldFile.content = .markdown(bold)
    guard case .markdown(let untypedBold) = ImportRules.settled(boldFile, kinds: kinds).content else { fatalError() }
    check(!untypedBold.groups[0].asEntries, "ohne Typ sind die Absätze keine Einträge")

    // Beschriftete Absätze: ein eigener Schalter, ebenfalls nur mit Typ.
    var labelled = ImportFile.Markdown(
        level: 3, headingCounts: [0, 1, 1, 0, 0, 0],
        groups: [ImportGroupRow(title: "Lexikon", entries: 1, kind: "figuren", labelled: 4, labelledAsEntries: true)],
        labels: [], textBlocks: 0)
    var labelledFile = ImportFile(path: "/lexikon.md", name: "lexikon.md", fingerprint: "l", content: .markdown(labelled))
    guard case .markdown(let typedLabelled) = ImportRules.settled(labelledFile, kinds: kinds).content else { fatalError() }
    check(typedLabelled.groups[0].labelledAsEntries && !typedLabelled.groups[0].asEntries,
          "der Schalter für beschriftete Absätze steht für sich")
    labelled.groups[0].kind = nil
    labelledFile.content = .markdown(labelled)
    guard case .markdown(let untypedLabelled) = ImportRules.settled(labelledFile, kinds: kinds).content else { fatalError() }
    check(!untypedLabelled.groups[0].labelledAsEntries, "ohne Typ sind beschriftete Absätze keine Einträge")
    markdown.labels[0].choice = .field("liegt_in")
    file.content = .markdown(markdown)
    guard case .markdown(let open) = ImportRules.settled(file, kinds: kinds).content else { fatalError() }
    check(open.labels[0].choice == .field("liegt_in"), "ohne gewählten Typ bleibt ein Ziel stehen, das irgendein Typ hat")
    check(!ImportRules.canPreview([]), "ohne Datei keine Vorschau")

    var table = ImportFile.Table(
        kind: nil,
        columns: [
            ImportColumnRow(header: "Name", filled: 3, choice: .name),
            ImportColumnRow(header: "Art", filled: 2, choice: .field("art")),
            ImportColumnRow(header: "Notiz", filled: 1, choice: .skip),
        ],
        rows: 3)
    var csv = ImportFile(path: "/orte.csv", name: "orte.csv", fingerprint: "c", content: .csv(table))
    check(ImportRules.detail(of: csv) == "CSV, 3 Zeilen, 3 Spalten", "Angabe zur CSV-Datei")
    check(ImportRules.problem(of: csv) != nil, "eine Tabelle braucht einen Typ")
    guard case .csv(let untyped) = ImportRules.settled(csv, kinds: kinds).content else { fatalError() }
    check(untyped.columns.map(\.choice) == [.name, .field("art"), .skip], "ohne gewählten Typ bleibt der Vorschlag des Kerns stehen")
    check(ImportRules.kinds(of: csv, among: kinds) == kinds, "ohne gewählten Typ stehen die Ziele aller Typen zur Wahl")
    table.kind = "orte"
    ImportRules.setColumn(2, to: .name, in: &table)
    check(table.columns.map(\.choice) == [.skip, .field("art"), .name], "nur eine Spalte ist der Name")
    ImportRules.setColumn(9, to: .prose, in: &table)
    csv.content = .csv(table)
    check(ImportRules.problem(of: csv) == nil && ImportRules.canPreview([csv]), "Typ und Namensspalte reichen für die Vorschau")
    ImportRules.setColumn(2, to: .prose, in: &table)
    csv.content = .csv(table)
    check(ImportRules.problem(of: csv) != nil, "ohne Namensspalte keine Vorschau")
    check(ImportRules.columnChoices(kinds: [place]) == [.skip, .name, .field("art"), .field("liegt_in"), .prose],
          "Ziele einer Spalte")
    check(ImportRules.title(of: ImportColumnChoice.skip, kinds: kinds) == "nicht übernehmen"
            && ImportRules.title(of: ImportColumnChoice.field("liegt_in"), kinds: kinds) == "Feld Liegt in",
          "Namen der Ziele einer Spalte")

    let first = ImportSummaryRow(file: "figuren.md", entries: 4, new: 3, merged: 0, existing: 1, notImported: 1, leftOut: 1, textBlocks: 1)
    check(ImportRules.summary(of: first)
            == "figuren.md: 4 Einträge, 3 neu, 1 schon im Almanach, 2 nicht übernommen, 1 Textblock ohne Eintrag",
          "Zahlen einer Quelle: \(ImportRules.summary(of: first))")
    let copy = ImportSummaryRow(file: "figuren.csv", entries: 3, merged: 3, addsNothing: true)
    check(ImportRules.summary(of: copy).contains("nichts Neues"), "eine Kopie wird als solche genannt")
    check(ImportRules.summary(of: ImportSummaryRow(file: "leer.md")) == "leer.md: keine Einträge", "Quelle ohne Einträge")
    check(ImportRules.applyTitle(new: 1) == "1 Eintrag anlegen" && ImportRules.applyTitle(new: 75) == "75 Einträge anlegen",
          "Beschriftung des Knopfs zum Anlegen")

    let conflict = ImportConflictRow(
        kind: "Figur", name: "Merle", field: "Altersangabe", keptValue: "41 Jahre", keptPlace: "figuren.md, Zeile 15",
        otherValue: "43 Jahre", otherPlace: "figuren.csv, Zeile 2")
    let skipped = [
        ImportSkippedRow(file: "figuren.md", line: 6, what: "Stand", reason: "Text ohne Eintrag"),
        ImportSkippedRow(file: "figuren.md", line: nil, what: "", reason: "Grund"),
    ]
    let report = ImportRules.report(
        summaries: [first], new: ["Figur Kai"], existing: [], conflicts: [conflict], conflictsTotal: 1,
        skipped: skipped, skippedTotal: 5)
    check(report.contains("\nNicht übernommen (5)\n") && report.contains("Gezeigt sind die ersten 2 von 5."),
          "der Bericht sagt, wenn eine Liste gekürzt ist")
    check(ImportRules.more(listed: 3, of: 3) == nil, "eine vollständige Liste braucht keinen Hinweis")
    check(ImportRules.fileName("/a/or\u{202e}te\n.md") == "or te .md", "ein Dateiname steht in Meldungen auf einer Zeile und ohne Richtungszeichen")
    let long = String(repeating: "ä", count: ImportRules.maxShownCharacters + 5)
    check(ImportRules.shown(long).cut && ImportRules.shown(long).text.count == ImportRules.maxShownCharacters,
          "ein sehr langer Eintrag wird in der Vorschau gekürzt gezeigt")
    check(ImportRules.shown("kurz") == ("kurz", false), "ein kurzer Eintrag steht ganz da")
    check(report.contains("\nNeu (1)\n- Figur Kai\n"), "der Bericht nennt die neuen Einträge")
    check(!report.contains("Schon vorhanden"), "leere Listen fehlen im Bericht")
    check(report.contains("- Figur Merle, Altersangabe: bleibt „41 Jahre“ (figuren.md, Zeile 15), nicht übernommen „43 Jahre“ (figuren.csv, Zeile 2)"),
          "der Bericht nennt beide Werte eines Widerspruchs mit Fundstelle")
    check(report.contains("- figuren.md, Zeile 6: Stand: Text ohne Eintrag\n- figuren.md: Grund\n"),
          "der Bericht nennt nicht Übernommenes mit Fundstelle")
    let nowhere = ImportOpenLinkRow(file: "verweise.md", line: 10, entry: "Ole Harms", target: "Weltkarte", ambiguous: false)
    let twice = ImportOpenLinkRow(file: "verweise.md", line: 16, entry: "Grete Harms", target: "Ostmole", ambiguous: true)
    check(ImportRules.place(of: nowhere) == "verweise.md, Zeile 10", "ein offener Verweis steht mit Datei und Zeile")
    check(ImportRules.reason(of: nowhere) == "in Ole Harms · führt zu keinem Eintrag", "ein offener Verweis nennt seinen Eintrag")
    check(ImportRules.reason(of: twice) == "in Grete Harms · passt zu mehreren Einträgen",
          "ein mehrdeutiger Verweis sagt, dass er zu mehreren passt")
    let linked = ImportRules.report(
        summaries: [first], new: [], existing: [], conflicts: [], conflictsTotal: 0, skipped: [], skippedTotal: 0,
        openLinks: [nowhere, twice], openLinksTotal: 3)
    check(linked.contains("\nVerweise ohne Ziel (3)\n- verweise.md, Zeile 10: [[Weltkarte]] in Ole Harms · führt zu keinem Eintrag\n"),
          "der Bericht nennt offene Verweise mit Fundstelle")
    check(!report.contains("Verweise ohne Ziel"), "ohne offene Verweise fehlt die Liste im Bericht")
}

// Almanach: ein Fund in einem Eintrag
do {
    let folders: [(kind: String, folder: String)] = [("figure", "figuren"), ("place", "orte")]
    let target = EntryFindingPlace.entry(path: "almanach/figuren/merle.md", folders: folders)
    check(target?.kind == "figure" && target?.file == "merle.md", "ein Fund in einer Figur führt zu ihrem Eintrag")
    check(EntryFindingPlace.entry(path: "almanach/zettel/merle.md", folders: folders) == nil,
          "ein unbekannter Ordner unter almanach ist kein Eintrag")
    check(EntryFindingPlace.entry(path: "almanach/figuren/alt/merle.md", folders: folders) == nil,
          "eine Datei in einem Unterordner ist kein Eintrag")
    check(EntryFindingPlace.entry(path: "almanach/figuren/", folders: folders) == nil, "ein Ordner ist kein Eintrag")
    check(EntryFindingPlace.entry(path: "baende/01-erster/manuskript/01-ankunft.md", folders: folders) == nil,
          "ein Kapitel ist kein Eintrag")
    check(EntryFindingPlace.entry(path: "reihe.yml", folders: folders) == nil, "reihe.yml ist kein Eintrag")

    let sections: [(title: String, textLine: UInt64?, text: String)] = [
        ("Erscheinung", nil, ""),
        ("Verlauf", 9, "- am 2025-01-01 | Alter | 35\n- am 2026-03-01 | Alter | 31"),
        ("Notizen", 14, "a\r\nb\rc"),
    ]
    func place(_ line: UInt64) -> String? {
        EntryFindingPlace.section(fileLine: line, sections: sections).map { "\($0.title) \($0.index)" }
    }
    check(place(9) == "Verlauf 0", "die erste Zeile des Verlaufs")
    check(place(10) == "Verlauf 1", "die letzte Zeile des Verlaufs")
    check(place(8) == nil, "die Überschrift oder eine Zeile vor dem Abschnitt liegt in keinem Abschnitt")
    check(place(11) == nil, "eine Zeile hinter dem Ende des Verlaufs liegt in keinem Abschnitt")
    check(place(3) == nil, "eine Zeile im Front Matter liegt in keinem Abschnitt")
    check(place(15) == "Notizen 1" && place(16) == "Notizen 2" && place(17) == nil,
          "Zeilen enden wie im Kern mit \\r\\n oder \\r")
    check(EntryFindingPlace.section(fileLine: 9, sections: [("Verlauf", 9, "")]) == nil,
          "ein leerer Abschnitt hat keine Zeile")

    let text = "- eins\r\n- zwei\n"
    check(EntryFindingPlace.range(ofLine: 1, in: text).map { String(text[$0]) } == "- zwei",
          "die Zeile ohne ihren Umbruch")
    check(EntryFindingPlace.range(ofLine: 0, in: text).map { String(text[$0]) } == "- eins",
          "eine Zeile vor \\r\\n ohne den Umbruch")
    check(EntryFindingPlace.range(ofLine: 2, in: text) == nil, "der Umbruch am Ende beginnt keine Zeile")
}

// Warteschlange für Sichern und Laden des Almanachs (SerialWork): ein Laden
// läuft, ein zweites wartet, dann kommt ein Sichern dazu. Keine zwei Vorgänge
// laufen gleichzeitig, sie laufen in der Reihenfolge ihres Eintreffens, und
// jeder Aufrufer bekommt sein Ergebnis.
@MainActor
final class SerialWorkLog {
    var events: [String] = []
    var releaseFirst: CheckedContinuation<Void, Never>?
}

do {
    let queue = SerialWork()
    let log = SerialWorkLog()
    let first = Task { @MainActor in
        await queue.run {
            log.events.append("A start")
            await withCheckedContinuation { log.releaseFirst = $0 }
            log.events.append("A end")
        }
    }
    while log.releaseFirst == nil { await Task.yield() }
    let second = Task { @MainActor in
        log.events.append("B asked")
        await queue.run {
            log.events.append("B start")
            await Task.yield()
            log.events.append("B end")
        }
    }
    while !log.events.contains("B asked") { await Task.yield() }
    let save = Task { @MainActor () -> Bool in
        log.events.append("S asked")
        return await queue.run {
            log.events.append("S start")
            await Task.yield()
            log.events.append("S end")
            return true
        }
    }
    while !log.events.contains("S asked") { await Task.yield() }
    for _ in 0..<10 { await Task.yield() }
    check(log.events == ["A start", "B asked", "S asked"],
          "solange das erste Laden läuft, darf nichts anderes starten: \(log.events)")
    log.releaseFirst?.resume()
    await first.value
    await second.value
    let saved = await save.value
    check(log.events == ["A start", "B asked", "S asked", "A end", "B start", "B end", "S start", "S end"],
          "Laden und Sichern sollen nacheinander in der Reihenfolge ihres Eintreffens laufen: \(log.events)")
    check(saved, "das Sichern soll sein Ergebnis an den Aufrufer geben")

    let alone = await queue.run { 42 }
    check(alone == 42, "eine leere Warteschlange soll den Vorgang ausführen und sein Ergebnis geben")
}

// Verlauf als Tabelle: eine Zeile ersetzen, entfernen und anfügen
do {
    let text = "Ein Satz.\n- ab 1488 | Beruf | Lotsin\r\n- 1490 Wärterin\n\nNoch ein Satz."
    check(HistoryText.replacing(line: 1, with: "- ab 1489 | Beruf | Lotsin", in: text)
          == "Ein Satz.\n- ab 1489 | Beruf | Lotsin\r\n- 1490 Wärterin\n\nNoch ein Satz.",
          "Ersetzen soll nur die Zeile ändern, ihr Zeilenende bleibt")
    check(HistoryText.replacing(line: 9, with: "x", in: text) == text, "eine fehlende Zeile ändert nichts")
    check(HistoryText.removing(line: 1, in: text) == "Ein Satz.\n- 1490 Wärterin\n\nNoch ein Satz.",
          "Entfernen soll die Zeile samt ihrem Zeilenende nehmen")
    check(HistoryText.removing(line: 4, in: text) == "Ein Satz.\n- ab 1488 | Beruf | Lotsin\r\n- 1490 Wärterin\n",
          "die letzte Zeile geht mit dem Zeilenende davor")
    check(HistoryText.removing(line: 0, in: "- a | b | c\n") == "", "die einzige Zeile geht ganz")
    check(HistoryText.removing(line: 1, in: "x\n- a\n") == "x\n", "die letzte Zeile mit Zeilenende dahinter")
    check(HistoryText.removing(line: 7, in: text) == text, "eine fehlende Zeile entfernt nichts")
    check(HistoryText.appending("- am 1 | A | b", after: 2, in: text)
          == "Ein Satz.\n- ab 1488 | Beruf | Lotsin\r\n- 1490 Wärterin\n- am 1 | A | b\n\nNoch ein Satz.",
          "Anfügen soll hinter der Zeile einfügen, mit deren Zeilenende")
    check(HistoryText.appending("- am 1 | A | b", after: 1, in: text)
          == "Ein Satz.\n- ab 1488 | Beruf | Lotsin\r\n- am 1 | A | b\r\n- 1490 Wärterin\n\nNoch ein Satz.",
          "die neue Zeile übernimmt den Zeilenumbruch der Zeile davor")
    check(HistoryText.appending("- am 1 | A | b", after: nil, in: text) == text + "\n- am 1 | A | b",
          "ohne Tabellenzeile kommt die neue Zeile ans Ende")
    check(HistoryText.appending("- am 1 | A | b", after: nil, in: "") == "- am 1 | A | b", "ein leerer Abschnitt")
    check(HistoryText.appending("- am 1 | A | b", after: 0, in: "- a\n") == "- a\n- am 1 | A | b\n",
          "hinter der letzten Zeile mit Zeilenende")
    check(HistoryText.appendedIndex(after: 2, in: text) == 3, "die neue Zeile steht hinter der Zeile")
    check(HistoryText.appendedIndex(after: nil, in: text) == 5, "am Ende ohne Zeilenende davor")
    check(HistoryText.appendedIndex(after: nil, in: "") == 0, "im leeren Abschnitt die erste Zeile")
    check(HistoryText.appendedIndex(after: 0, in: "- a\n") == 1, "hinter der letzten Zeile")
    for (after, base) in [(2, text), (1, text), (0, "- a\n"), (0, "- a")] {
        let new = HistoryText.appending("- neu", after: after, in: base)
        let index = HistoryText.appendedIndex(after: after, in: base)
        check(EntryFindingPlace.range(ofLine: index, in: new).map { String(new[$0]) } == "- neu",
              "die gezählte Zeile soll die neue sein: \(after) in \(base.debugDescription)")
    }
    check(HistoryText.freeLine("  1490 Wärterin ") == .line("- 1490 Wärterin"), "eine freie Zeile bekommt ihr Listenzeichen")
    for refused in ["", "   ", "a\nb", "<!-- alt", "``` code", "~~~"] {
        if case .line = HistoryText.freeLine(refused) {
            check(false, "\(refused.debugDescription) darf nicht als Zeile geschrieben werden")
        }
    }
    check(HistoryText.hasFreeText(text, rows: [1, 2]), "Sätze sind Freitext")
    check(!HistoryText.hasFreeText("- a\n\n  \n- b", rows: [0, 3]), "Leerzeilen sind kein Freitext")
}

// Übergabe der geladenen Reihe an ihr neues Fenster
do {
    let start = Date(timeIntervalSince1970: 1_000)
    let end = start.addingTimeInterval(1)
    var handover = SeriesHandover<String>()
    check(handover.take("/a", now: end) == nil, "ohne geladene Reihe muss das Fenster selbst laden")
    handover.keep(.init(series: "A", started: start, finished: end), for: "/a")
    handover.keep(.init(series: "B", started: start, finished: end), for: "/b")
    let first = handover.take("/a", now: end)
    check(first?.series == "A" && first?.started == start, "das Fenster soll die Reihe seines Ordners bekommen")
    check(handover.take("/a", now: end) == nil, "eine geladene Reihe gibt es nur einmal")
    check(handover.take("/b", now: end.addingTimeInterval(5))?.series == "B", "nach 5 Sekunden gilt sie noch")
    handover.keep(.init(series: "B", started: start, finished: end), for: "/b")
    check(handover.take("/b", now: end.addingTimeInterval(5.1)) == nil, "danach lädt das Fenster neu")
    check(handover.take("/b", now: end) == nil, "auch eine zu alte Reihe ist danach weg")
    handover.keep(.init(series: "A", started: start, finished: end), for: "/a")
    check(handover.take("/a", now: end.addingTimeInterval(-1)) == nil, "nach zurückgestellter Uhr lädt das Fenster neu")
    handover.keep(.init(series: "alt", started: start, finished: end), for: "/a")
    handover.keep(.init(series: "neu", started: start, finished: end), for: "/a")
    check(handover.take("/a", now: end)?.series == "neu", "die zuletzt geladene Reihe gilt")
}

// Personenregister: Suche, Buchstaben, Texte
do {
    check(FigureRegisterFilter.matches(name: "Ada", query: ""), "eine leere Suche behält jede Figur")
    check(FigureRegisterFilter.matches(name: "Ada", query: "  "), "nur Leerzeichen gelten als leere Suche")
    check(FigureRegisterFilter.matches(name: "Greta Tann", query: "tann"), "die Suche achtet nicht auf Groß und klein")
    check(FigureRegisterFilter.matches(name: "Öde", query: "ode"), "die Suche achtet nicht auf Umlaute")
    check(!FigureRegisterFilter.matches(name: "Ada", query: "bo"), "ein fremder Name fällt weg")

    check(FigureRegisterFilter.letter(of: "ada") == "A", "der Buchstabe steht groß")
    check(FigureRegisterFilter.letter(of: "Ärmel") == "A", "Ä steht unter A")
    check(FigureRegisterFilter.letter(of: "Émile") == "E", "É steht unter E")
    check(FigureRegisterFilter.letter(of: "ßa") == "S", "ß steht unter S: \(FigureRegisterFilter.letter(of: "ßa"))")
    check(FigureRegisterFilter.letter(of: "42er") == "#", "ein Name ohne Buchstaben am Anfang steht unter #")
    check(FigureRegisterFilter.letter(of: "") == "#", "ein leerer Name steht unter #")

    let sections = FigureRegisterFilter.sections(["Ada", "Ärmel", "Bo", "Zora", "Émile"], name: { $0 })
    check(sections.map(\.letter) == ["A", "B", "Z", "E"], "jeder Buchstabe steht einmal: \(sections.map(\.letter))")
    check(sections.first?.items == ["Ada", "Ärmel"], "die Figuren eines Buchstabens bleiben in ihrer Reihenfolge")
    check(FigureRegisterFilter.sections([String](), name: { $0 }).isEmpty, "ohne Figuren gibt es keinen Buchstaben")

    check(FigureRegisterText.summary(figures: 42, withMentions: 31) == "42 Figuren, 31 mit Erwähnung", "Zeile oben")
    check(FigureRegisterText.summary(figures: 1, withMentions: 0) == "1 Figur, 0 mit Erwähnung", "eine Figur")
    check(FigureRegisterText.count(0) == "keine Erwähnung", "ohne Stelle")
    check(FigureRegisterText.count(1) == "1 Stelle", "eine Stelle")
    check(FigureRegisterText.count(12) == "12 Stellen", "viele Stellen")
    check(FigureRegisterText.chapter(name: "Der Antrag", mentions: 12) == "Der Antrag (12)", "Kapitel mit Zahl")
    check(FigureRegisterText.book(label: "Band 1", title: "Das Amt") == "Band 1 - Das Amt", "Band mit Titel")
    check(FigureRegisterText.book(label: "band-x", title: "") == "band-x", "Band ohne Titel")
}

// Erkannte Namen: nur die jüngste Anfrage im selben Kapitel zählt, die Karte bleibt bis zum Kapitelwechsel
do {
    func karte(_ key: String, _ name: String) -> NameCard {
        NameCard(key: key, name: name, kind: "Figur", draft: false, fields: [], summary: nil)
    }
    let merle = karte("figure:merle", "Merle")
    let greta = karte("figure:greta", "Greta Tann")
    let jost = karte("figure:jost", "Jost Tann")
    let gefunden = ScannedNames(
        marks: [NameMarkValue(from: 0, to: 5, keys: [merle.key], certain: true)], cards: [merle, greta, jost])
    var names = NameMarks()
    check(names.latest == nil && names.shown.isEmpty, "ohne Anfrage gibt es keine Namen")
    let erste = names.request(chapter: "01/a.md")
    let zweite = names.request(chapter: "01/a.md")
    check(!names.finish(generation: erste, chapter: "01/a.md", version: 1, names: gefunden),
          "eine überholte Anfrage zählt nicht")
    check(names.latest == nil, "eine überholte Anfrage ändert nichts")
    check(names.finish(generation: zweite, chapter: "01/a.md", version: 2, names: gefunden),
          "die jüngste Anfrage zählt")
    check(names.latest?.version == 2, "die Version des Textes bleibt beim Ergebnis")
    names.cursor(keys: ["figure:greta", "figure:jost"], certain: false)
    check(names.shown == [greta, jost] && !names.shownCertain, "ein Vorschlag zeigt alle möglichen Einträge")
    names.cursor(keys: ["figure:unbekannt"], certain: true)
    check(names.shown == [greta, jost], "ein Name ohne Karte lässt die Karte stehen")
    names.cursor(keys: [merle.key], certain: true)
    check(names.shown == [merle] && names.shownCertain, "der Cursor an einem anderen Namen zeigt dessen Karte")
    // Neue Erkennung nach einer Änderung im Almanach: die Karte zeigt den neuen Stand.
    let neu = NameCard(key: merle.key, name: "Merle Fanholt", kind: "Figur", draft: true, fields: [], summary: "Kurz")
    let dritte = names.request(chapter: "01/a.md")
    check(names.shown == [merle], "eine neue Anfrage im selben Kapitel lässt die Karte stehen")
    check(names.finish(generation: dritte, chapter: "01/a.md", version: 0, names: ScannedNames(marks: [], cards: [neu])),
          "das neue Ergebnis zählt")
    check(names.shown == [neu], "die Karte zeigt den neuen Stand ihres Eintrags")
    check(names.finish(generation: dritte, chapter: "01/a.md", version: 0, names: ScannedNames()),
          "ein Ergebnis ohne Namen zählt auch")
    check(names.shown == [neu], "eine Karte ohne neuen Stand bleibt stehen")
    // Ein anderes Kapitel: die Karte geht, ein Ergebnis für das Kapitel davor zählt nicht.
    let alt = names.request(chapter: "01/a.md")
    let anderes = names.request(chapter: "01/b.md")
    check(names.shown.isEmpty && names.latest == nil, "im anderen Kapitel ist die Karte weg")
    check(!names.finish(generation: alt, chapter: "01/a.md", version: 0, names: gefunden),
          "ein Ergebnis des Kapitels davor zählt nicht")
    check(!names.finish(generation: anderes, chapter: "01/a.md", version: 0, names: gefunden),
          "ein Ergebnis zählt nur für sein Kapitel")
    check(names.finish(generation: anderes, chapter: "01/b.md", version: 0, names: gefunden),
          "das Ergebnis des neuen Kapitels zählt")
    names.cursor(keys: [merle.key], certain: true)
    names.close()
    check(names.shown.isEmpty && names.latest == nil && names.chapter == nil, "ohne Kapitel ist alles weg")
    check(!names.finish(generation: anderes, chapter: "01/b.md", version: 0, names: gefunden),
          "nach dem Schließen zählt kein Ergebnis von vorher")
    // Umordnen gibt das offene Kapitel frei und öffnet es neu: die Karte bleibt.
    let vorher = names.request(chapter: "3")
    check(names.finish(generation: vorher, chapter: "3", version: 0, names: gefunden), "das Kapitel hat Namen")
    names.cursor(keys: [merle.key], certain: true)
    names.release()
    check(names.shown == [merle] && names.latest == nil && names.chapter == nil,
          "beim Freigeben bleibt die Karte, sonst zählt nichts mehr")
    check(!names.finish(generation: vorher, chapter: "3", version: 0, names: gefunden),
          "nach dem Freigeben zählt kein Ergebnis von vorher")
    names.release()
    let wieder = names.request(chapter: "4")
    check(names.shown == [merle], "das neu geöffnete Kapitel behält die Karte")
    check(names.finish(generation: wieder, chapter: "4", version: 0, names: ScannedNames(marks: [], cards: [neu])),
          "das Ergebnis des neu geöffneten Kapitels zählt")
    check(names.shown == [neu], "die behaltene Karte zeigt den neuen Stand")
    _ = names.request(chapter: "5")
    check(names.shown.isEmpty, "danach leert ein anderes Kapitel die Karte wieder")
}

// Karteikarte zum Datum der Szene: der Stand folgt dem Datum der Marke unter dem Cursor (#35)
do {
    let frueh = NameCardStand(
        date: "2. April 1488", age: "Alter 31",
        states: [NameCardState(statement: "Beruf", value: "Schreiberin", certain: true)])
    let spaet = NameCardStand(
        date: "1491", age: "Alter 33 oder 34",
        states: [NameCardState(statement: "Beruf", value: "Rätin", certain: false)])
    let merle = NameCard(
        key: "figure:merle", name: "Merle", kind: "Figur", draft: false, fields: [], summary: nil,
        stands: [frueh, spaet])
    let gefunden = ScannedNames(
        marks: [
            NameMarkValue(from: 0, to: 5, keys: [merle.key], certain: true, date: 0),
            NameMarkValue(from: 20, to: 25, keys: [merle.key], certain: true, date: 1),
        ],
        cards: [merle], dates: ["2. April 1488", "1491"])
    var names = NameMarks()
    let erste = names.request(chapter: "01/a.md")
    check(names.finish(generation: erste, chapter: "01/a.md", version: 1, names: gefunden), "das Ergebnis zählt")
    names.cursor(keys: [merle.key], certain: true, date: "2. April 1488")
    check(names.stand(of: names.shown[0]) == frueh, "die Karte zeigt den Stand der ersten Szene")
    names.cursor(keys: [merle.key], certain: true, date: "1491")
    check(names.stand(of: names.shown[0]) == spaet, "in der zweiten Szene den Stand der zweiten")
    names.cursor(keys: [merle.key], certain: true, date: nil)
    check(names.stand(of: names.shown[0]) == nil, "ohne Datum kein Stand")
    names.cursor(keys: [merle.key], certain: true, date: "1500")
    check(names.stand(of: names.shown[0]) == nil, "ohne Stand an diesem Datum keiner")
    // Ein neues Ergebnis: der Stand mit demselben Datum gilt weiter, ein geändertes Datum fehlt.
    names.cursor(keys: [merle.key], certain: true, date: "1491")
    let neu = NameCard(
        key: merle.key, name: "Merle", kind: "Figur", draft: false, fields: [], summary: nil,
        stands: [NameCardStand(date: "1491", age: "Alter 34", states: [])])
    let zweite = names.request(chapter: "01/a.md")
    check(names.finish(generation: zweite, chapter: "01/a.md", version: 2, names: ScannedNames(cards: [neu])),
          "das neue Ergebnis zählt")
    check(names.stand(of: names.shown[0])?.age == "Alter 34", "der Stand kommt aus dem neuen Ergebnis")
    _ = names.request(chapter: "01/b.md")
    check(names.shownDate == nil, "im anderen Kapitel ist das Datum vergessen")
    check(NameMarks.valueText(spaet.states[0]) == "Rätin (unsicher)", "ein unsicherer Wert ist markiert")
    check(NameMarks.valueText(frueh.states[0]) == "Schreiberin", "ein sicherer Wert steht allein")
}

// Neue Namen: die Seite bietet sie an, legt einen nach dem anderen an und zeigt danach die Karte
do {
    let merle = NameCard(key: "figure:merle", name: "Merle", kind: "Figur", draft: false, fields: [], summary: nil)
    let quasten = NameCard(
        key: "figure:quastenfels", name: "Quastenfels", kind: "Figur", draft: true, fields: [], summary: nil)
    var names = NameMarks()
    let erste = names.request(chapter: "a")
    let neu = NewNameMark(from: 6, to: 17, name: "Quastenfels", kind: .figure)
    check(names.finish(generation: erste, chapter: "a", version: 0,
                       names: ScannedNames(marks: [], cards: [merle], unknown: [neu])),
          "ein Ergebnis mit neuen Namen zählt")
    check(names.latest?.names.unknown == [neu], "die neuen Namen bleiben beim Ergebnis")
    names.cursor(keys: [merle.key], certain: true)
    names.cursorNew(name: "Quastenfels", kind: .figure)
    check(names.shownNew == NewName(name: "Quastenfels", kind: .figure) && names.shown.isEmpty,
          "am neuen Namen bietet die Seite ihn an statt einer Karte")
    names.cursor(keys: [merle.key], certain: true)
    check(names.shownNew == nil && names.shown == [merle], "eine Karte nimmt das Angebot weg")
    names.cursorNew(name: "Ödwald", kind: .place)
    check(names.startCreating("Ödwald"), "das Anlegen beginnt")
    check(!names.startCreating("Quastenfels"), "solange eins angelegt wird, beginnt kein zweites")
    names.finishCreating(error: "Die Datei gibt es schon.", key: nil)
    check(names.creating == nil && names.notice == "Die Datei gibt es schon.", "ein Fehler steht auf der Seite")
    check(names.shownNew == NewName(name: "Ödwald", kind: .place), "nach einem Fehler bleibt das Angebot")
    names.say("Text auswählen")
    check(names.notice == "Text auswählen", "die Seite sagt, was fehlt")
    names.cursorNew(name: "Quastenfels", kind: .figure)
    check(names.notice == nil, "ein anderer Name nimmt die Meldung weg")
    check(names.startCreating("Quastenfels"), "das nächste Anlegen beginnt")
    names.finishCreating(error: nil, key: quasten.key)
    check(names.creating == nil && names.notice == nil && names.awaitsCard, "angelegt ohne Meldung, die Karte wird erwartet")
    check(names.startCreating("Quastenfels"), "ein zweiter Versuch beginnt")
    names.finishCreating(error: "Die Datei gibt es schon.", key: nil)
    check(names.awaitsCard, "ein gescheiterter zweiter Versuch behält die erwartete Karte")
    check(names.shownNew == NewName(name: "Quastenfels", kind: .figure), "bis zum neuen Ergebnis bleibt das Angebot")
    let zweite = names.request(chapter: "a")
    check(names.finish(generation: zweite, chapter: "a", version: 3,
                       names: ScannedNames(marks: [], cards: [merle], unknown: [])),
          "ein Ergebnis ohne die neue Karte zählt")
    check(names.shownNew != nil, "ohne ihre Karte bleibt das Angebot")
    let dritte = names.request(chapter: "a")
    check(names.finish(generation: dritte, chapter: "a", version: 4,
                       names: ScannedNames(marks: [], cards: [merle, quasten], unknown: [])),
          "das Ergebnis mit dem neuen Eintrag zählt")
    check(names.shown == [quasten] && names.shownNew == nil && names.shownCertain && !names.awaitsCard,
          "danach zeigt die Seite die Karte des neuen Eintrags")
    check(names.startCreating("Ort"), "anlegen")
    names.finishCreating(error: nil, key: "place:ort")
    names.cursor(keys: [merle.key], certain: true)
    check(!names.awaitsCard, "ein anderer Name am Cursor nimmt die erwartete Karte weg")
    let vierte = names.request(chapter: "a")
    check(names.finish(generation: vierte, chapter: "a", version: 5,
                       names: ScannedNames(marks: [], cards: [merle, NameCard(key: "place:ort", name: "Ort", kind: "Ort", draft: true, fields: [], summary: nil)], unknown: [])),
          "ein späteres Ergebnis zählt")
    check(names.shown == [merle], "die Karte springt nicht später auf den angelegten Eintrag")
    names.cursorNew(name: "Kunz", kind: .figure)
    _ = names.request(chapter: "b")
    check(names.shownNew == nil, "ein anderes Kapitel nimmt das Angebot weg")
    names.cursorNew(name: "Kunz", kind: .figure)
    check(names.startCreating("Kunz"), "anlegen")
    names.close()
    check(names.shownNew == nil && names.notice == nil, "ohne Kapitel ist das Angebot weg")
    check(names.creating == "Kunz", "ein laufendes Anlegen bleibt bis zu seinem Ende")
    names.finishCreating(error: nil, key: "figure:kunz")
    check(names.creating == nil, "danach ist es vorbei")
    let kunz = NameCard(key: "figure:kunz", name: "Kunz", kind: "Figur", draft: true, fields: [], summary: nil)
    let fuenfte = names.request(chapter: "c")
    check(names.finish(generation: fuenfte, chapter: "c", version: 0,
                       names: ScannedNames(marks: [], cards: [kunz], unknown: [])),
          "ein Ergebnis im nächsten Kapitel zählt")
    check(names.shown.isEmpty, "die Karte eines Namens aus einem anderen Kapitel springt nicht auf")

    // Angelegt wird eine Auswahl, nicht der angebotene Name: das Angebot bleibt frei.
    names.cursorNew(name: "Quastenfels", kind: .figure)
    check(names.startCreating("Reichsarchiv der Verstorbenen"), "eine Auswahl wird angelegt")
    names.finishCreating(error: nil, key: "place:reichsarchiv-der-verstorbenen")
    check(!names.awaitsCard, "das Angebot eines anderen Namens bleibt frei")

    // Beim Umordnen ist das Kapitel kurz losgelassen, bleibt aber dasselbe.
    names.cursorNew(name: "Ödwald", kind: .place)
    names.release()
    check(names.startCreating("Ödwald"), "angelegt wird auch beim Umordnen")
    _ = names.request(chapter: "d")
    names.finishCreating(error: nil, key: "place:odwald")
    check(names.awaitsCard, "nach dem Umordnen wird die Karte erwartet")
}

// Entscheidungen an der Karteikarte: nur an einem Vorschlag oder einer bestätigten Stelle, eine zur Zeit
do {
    let greta = NameCard(key: "figure:greta", name: "Greta Tann", kind: "Figur", draft: false, fields: [], summary: nil)
    let jost = NameCard(key: "figure:jost", name: "Jost Tann", kind: "Figur", draft: false, fields: [], summary: nil)
    var names = NameMarks()
    let anfrage = names.request(chapter: "01/a.md")
    _ = names.finish(generation: anfrage, chapter: "01/a.md", version: 1, names: ScannedNames(marks: [], cards: [greta, jost]))
    check(!names.startDeciding(), "ohne Stelle gibt es nichts zu entscheiden")
    names.cursor(keys: [greta.key, jost.key], certain: false, place: "x:1:Tann")
    check(names.shownPlace == "x:1:Tann" && !names.shownConfirmed, "ein Vorschlag bietet die Entscheidung an")
    check(names.startDeciding(), "die Entscheidung beginnt")
    check(!names.startDeciding(), "eine zweite beginnt nicht, solange die erste läuft")
    names.finishDeciding(error: "Grund.")
    check(names.notice == "Grund." && names.shownPlace == "x:1:Tann", "ein Fehler lässt die Stelle stehen und nennt den Grund")
    check(names.startDeciding(), "nach dem Fehler geht es noch einmal")
    names.finishDeciding(error: nil)
    check(names.shownPlace == nil && !names.deciding && names.shown == [greta, jost],
          "nach der Entscheidung bleibt die Karte, bietet aber nichts mehr an")
    names.cursor(keys: [jost.key], certain: true, place: "x:1:Tann", confirmed: true)
    check(names.shownConfirmed && names.shownCertain, "eine bestätigte Stelle lässt sich zurücknehmen")
    names.cursor(keys: [jost.key], certain: true)
    check(names.shownPlace == nil && !names.shownConfirmed, "ein sicherer Name bietet keine Entscheidung an")
    names.cursor(keys: [greta.key], certain: true, confirmed: true)
    check(!names.shownConfirmed, "ohne Stelle ist nichts bestätigt")
    names.cursorNew(name: "Quast", kind: .figure)
    check(names.shownPlace == nil, "ein neuer Name vergisst die Stelle")
    // Ein neues Ergebnis ohne die Stelle (ihre Zeile hat sich geändert): nichts mehr zu entscheiden.
    names.cursor(keys: [greta.key, jost.key], certain: false, place: "x:1:Tann")
    let neue = names.request(chapter: "01/a.md")
    let mitStelle = ScannedNames(
        marks: [NameMarkValue(from: 0, to: 4, keys: [greta.key, jost.key], certain: false, place: "x:1:Tann")],
        cards: [greta, jost])
    _ = names.finish(generation: neue, chapter: "01/a.md", version: 2, names: mitStelle)
    check(names.shownPlace == "x:1:Tann", "eine Stelle im neuen Ergebnis bleibt entscheidbar")
    let spaeter = names.request(chapter: "01/a.md")
    _ = names.finish(generation: spaeter, chapter: "01/a.md", version: 3, names: ScannedNames(marks: [], cards: [greta, jost]))
    check(names.shownPlace == nil && names.shown == [greta, jost], "eine verschwundene Stelle bietet nichts mehr an")
    check(NameKey.split("figure:jost-tann").map { [$0.kind, $0.id] } == ["figure", "jost-tann"], "Schlüssel in Art und Id")
    check(NameKey.split("place:a:b").map { [$0.kind, $0.id] } == ["place", "a:b"], "nur der erste Doppelpunkt trennt")
    check(NameKey.split("figure:") == nil && NameKey.split(":x") == nil && NameKey.split("x") == nil,
          "ein Schlüssel ohne Art oder Id gilt nicht")
    let mention = FindingMentionChoice(line: "x", word: "Tann", nr: 1, candidates: [])
    check(mention.isOrphan, "eine Entscheidung ohne Kandidaten hat keine Stelle mehr")
}

// Ausstehende Erwähnungen: das Blatt kommt sofort und lädt nach, bis sie vollständig sind.
do {
    final class Calls { var first = 0, waiting = 0 }
    let done = Calls()
    await PendingMentions.reload(first: { done.first += 1; return false }, waiting: { done.waiting += 1; return false })
    check(done.first == 1 && done.waiting == 0, "vollständige Erwähnungen laden nicht nach")
    let later = Calls()
    var answers = [true, false]
    await PendingMentions.reload(
        first: { later.first += 1; return true },
        waiting: { later.waiting += 1; return answers.removeFirst() })
    check(later.first == 1 && later.waiting == 2, "ausstehende Erwähnungen laden nach, bis sie vollständig sind")
    let gone = Calls()
    await Task { @MainActor in
        await PendingMentions.reload(
            first: { gone.first += 1; return true },
            waiting: {
                gone.waiting += 1
                withUnsafeCurrentTask { $0?.cancel() }
                return true
            })
    }.value
    check(gone.waiting == 1, "ein geschlossenes Blatt lädt nicht weiter nach")
}

if failures > 0 {
    FileHandle.standardError.write(Data("app-logic: \(failures) von \(checks) Prüfungen fehlgeschlagen\n".utf8))
    exit(1)
}
print("app-logic ok: \(checks) Prüfungen")
