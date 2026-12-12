// Prüft die Regeln der App ohne AppKit: das Öffnen von Reihen über Adressen
// von außen (ExternalOpen), die Auswahl in der Gliederung (OutlineSelection),
// das Startfenster beim Start von außen (StartWindowGate), das Sichern eines
// Kapitels samt Änderungen von außen (ChapterSaving), die Schreibmodi
// (WritingMode) und Liste und Formular des Almanachs (AlmanacRules).
// Aufruf über scripts/app-logic-test.sh.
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

if failures > 0 {
    FileHandle.standardError.write(Data("app-logic: \(failures) von \(checks) Prüfungen fehlgeschlagen\n".utf8))
    exit(1)
}
print("app-logic ok: \(checks) Prüfungen")
