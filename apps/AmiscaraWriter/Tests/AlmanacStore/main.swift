// Prüft den Zustand des Almanach-Formulars (AlmanacStore) ohne Fenster gegen
// eine Kopie der Testreihe, deren Pfad das erste Argument ist: Laden, Feld
// ändern und sichern, abgelehnter Wert, Änderung von außen, Eintrag anlegen,
// Datei entfernt und wieder da; dazu den Schreibverlauf (WritingLogStore) auf
// dem Weg in den Reihenordner. Die Kopie liegt in einem temporären Ordner und
// wird danach gelöscht. Aufruf über scripts/almanac-store-test.sh.
import Foundation

let files = FileManager.default
let copy = files.temporaryDirectory
    .appendingPathComponent("amiscara-writer-almanac-store-\(ProcessInfo.processInfo.processIdentifier)")
var checks = 0

@MainActor
func fail(_ message: String) -> Never {
    try? files.removeItem(at: copy)
    FileHandle.standardError.write(Data("almanac-store: \(message)\n".utf8))
    exit(1)
}

@MainActor
func check(_ condition: Bool, _ message: @autoclosure () -> String) {
    checks += 1
    if !condition { fail(message()) }
}

/// Waits until `condition` holds, at most 5 s: the file of a chosen entry is
/// read in a task of its own.
@MainActor
func settle(_ what: String, _ condition: () -> Bool) async {
    for _ in 0..<500 {
        if condition() { return }
        try? await Task.sleep(nanoseconds: 10_000_000)
    }
    fail("\(what): nach 5 s nicht erreicht")
}

@MainActor
func read(_ path: String) -> String {
    (try? String(contentsOf: copy.appendingPathComponent(path), encoding: .utf8)) ?? ""
}

@MainActor
func write(_ text: String, to path: String) {
    do {
        try Data(text.utf8).write(to: copy.appendingPathComponent(path))
    } catch {
        fail("\(path) nicht geschrieben: \(error)")
    }
}

guard CommandLine.arguments.count == 2 else {
    fail("Aufruf: almanac-store <Pfad der Testreihe>")
}
do {
    try files.copyItem(at: URL(fileURLWithPath: CommandLine.arguments[1]), to: copy)
} catch {
    fail("Testreihe nicht kopiert: \(error)")
}

let store = AlmanacStore(path: copy.path)

// Laden
await store.shown()
check(store.almanac != nil && store.loadError == nil, "Almanach nicht geladen: \(store.loadError ?? "-")")
check(!store.isLoading, "nach dem Laden soll nichts mehr laden")
check(store.entries(of: .figure).contains { $0.id == "bernadette" }, "Bernadette fehlt in der Liste")

// Feld ändern und sichern
let bernadette = EntryRef(kind: .figure, id: "bernadette")
let bernadetteFile = "almanach/figuren/bernadette.md"
await store.open(bernadette)
check(store.selection == bernadette, "Bernadette nicht gewählt")
await settle("Formular von Bernadette") { store.draft != nil }
check(store.text(.field("beruf")) == "Reichsfinanzprüferin", "Feld beruf nicht gelesen: \(store.text(.field("beruf")))")
let writesBefore = store.writes
store.setText(.field("beruf"), "Prüferin")
check(store.hasUnsavedInput, "geändertes Feld gilt nicht als ungesichert")
check(await store.flush(), "Sichern meldet keinen Erfolg: \(store.problem ?? "-")")
check(!store.hasUnsavedInput && store.problem == nil, "nach dem Sichern bleibt Eingabe oder Meldung: \(store.problem ?? "-")")
check(store.writes == writesBefore + 1, "Sichern nicht gezählt: \(store.writes)")
check(read(bernadetteFile).contains("beruf: Prüferin\n"), "Datei enthält das gesicherte Feld nicht")

// Abgelehnter Wert
let beforeRefusal = read(bernadetteFile)
store.setText(.field("stand"), "halb")
check(!(await store.flush()), "ein Wert außerhalb der Auswahl wurde gesichert")
let refusal = store.problem ?? ""
check(!refusal.isEmpty && refusal != String(localized: "Unerwarteter Fehler im Kern."),
      "abgelehnter Wert ohne den Grund aus dem Kern: \(refusal)")
check(store.text(.field("stand")) == "halb", "abgelehnte Eingabe ist aus dem Formular verschwunden")
check(read(bernadetteFile) == beforeRefusal, "abgelehnter Wert hat die Datei geändert")
store.discardInput()
check(!store.hasUnsavedInput && store.problem == nil, "Verwerfen lässt Eingabe oder Meldung stehen")

// Änderung von außen
let outside = read(bernadetteFile).replacingOccurrences(of: "art: Mensch\n", with: "art: Elfe\n")
check(outside != read(bernadetteFile), "Testreihe ohne Zeile art: Mensch bei Bernadette")
write(outside, to: bernadetteFile)
store.setText(.field("beruf"), "Revisorin")
check(!(await store.flush()), "Sichern über eine Änderung von außen ging durch")
check((store.problem ?? "").contains("außerhalb geändert"), "Meldung zur Änderung von außen fehlt: \(store.problem ?? "-")")
check(store.text(.field("beruf")) == "Revisorin", "Eingabe nach der Änderung von außen verloren")
check(read(bernadetteFile) == outside, "Änderung von außen wurde überschrieben")
check(await store.flush(), "zweites Sichern nach der Änderung von außen meldet keinen Erfolg: \(store.problem ?? "-")")
check(read(bernadetteFile).contains("art: Elfe\n") && read(bernadetteFile).contains("beruf: Revisorin\n"),
      "Datei enthält nicht beide Änderungen")
check(!store.hasUnsavedInput && store.problem == nil, "nach dem zweiten Sichern bleibt Eingabe oder Meldung")

// Verlauf als Tabelle: eine Zeile ändern, anfügen und entfernen
let finn = EntryRef(kind: .figure, id: "finn")
let finnFile = "almanach/figuren/finn.md"
await store.open(finn)
await settle("Formular von Finn") { store.draft != nil && store.selection == finn }
let historySlot = EntrySlot.section(HistoryText.section)
// Mit der ersten Änderung kommt das Feld aliases dazu, jede andere Zeile bleibt.
check(!read(finnFile).contains("aliases:"), "Testreihe: Finn soll noch kein aliases haben")
let finnBefore = read(finnFile).replacingOccurrences(
    of: "aliase: [Finn]\n", with: "aliase: [Finn]\naliases: [Finn Formlos, Finn]\n")
let finnRows = historyRows(text: store.text(historySlot))
check(finnRows.count == 1 && finnRows[0].parts?.statement == "Beruf", "Verlauf von Finn nicht als Zeile gelesen: \(finnRows)")
if let row = finnRows.first, var parts = row.parts {
    parts.value = "Fundbüro"
    let line = (try? historyLine(parts: parts)) ?? ""
    store.setText(historySlot, HistoryText.replacing(line: Int(row.index), with: line, in: store.text(historySlot)))
    check(await store.flush(), "geänderte Verlauf-Zeile nicht gesichert: \(store.problem ?? "-")")
    check(read(finnFile) == finnBefore.replacingOccurrences(
              of: "- ab Band 2 | Beruf | arbeitslos | Figurendatei", with: "- ab Band 2 | Beruf | Fundbüro | Figurendatei"),
          "Ändern einer Zeile soll nur diese Zeile der Datei ändern")
    let added = (try? historyLine(parts: EntryHistoryParts(
        kind: .at, start: "Band 3", end: nil, statement: "Alter", value: "40", source: nil))) ?? ""
    store.setText(historySlot, HistoryText.appending(added, after: Int(row.index), in: store.text(historySlot)))
    check(await store.flush(), "angefügte Verlauf-Zeile nicht gesichert: \(store.problem ?? "-")")
    let finnChanged = finnBefore.replacingOccurrences(
        of: "- ab Band 2 | Beruf | arbeitslos | Figurendatei", with: "- ab Band 2 | Beruf | Fundbüro | Figurendatei")
    check(read(finnFile) == finnChanged.replacingOccurrences(
              of: "- ab Band 2 | Beruf | Fundbüro | Figurendatei",
              with: "- ab Band 2 | Beruf | Fundbüro | Figurendatei\n- am Band 3 | Alter | 40"),
          "Anfügen soll nur die neue Zeile hinter die Zeile setzen: \(read(finnFile))")
    let rows = historyRows(text: store.text(historySlot))
    check(rows.count == 2 && rows[1].parts?.value == "40", "angefügte Zeile nicht in der Tabelle: \(rows)")
    store.setText(historySlot, HistoryText.removing(line: Int(rows[1].index), in: store.text(historySlot)))
    check(await store.flush(), "Entfernen nicht gesichert: \(store.problem ?? "-")")
    check(read(finnFile) == finnChanged, "Entfernen soll genau die angefügte Zeile nehmen: \(read(finnFile))")
}

// Eintrag anlegen
await store.choose(kind: .place)
check(store.kind == .place && store.selection == nil, "Wechsel zu den Orten hat nicht geklappt")
let created = await store.create(name: "Alte Mole")
check(created == nil, "Eintrag nicht angelegt: \(created ?? "-")")
let mole = EntryRef(kind: .place, id: "alte-mole")
let moleFile = "almanach/orte/alte-mole.md"
check(store.selection == mole, "angelegter Eintrag nicht gewählt: \(String(describing: store.selection))")
check(files.fileExists(atPath: copy.appendingPathComponent(moleFile).path), "Datei des angelegten Eintrags fehlt")
await settle("Formular des angelegten Eintrags") { store.draft != nil }

// Entwurf aus dem Schreiben: angelegt, ohne ihn zu wählen und ohne das Formular anzufassen
store.setText(.field("art"), "Hafenbecken")
let writesBeforeDraft = store.writes
let drafted = await store.createDraft(kind: .figure, name: "Quastenfels")
guard case .success(let quastenfels) = drafted else { fail("Entwurf nicht angelegt: \(drafted)") }
check(quastenfels == EntryRef(kind: .figure, id: "quastenfels"), "Entwurf mit falscher Kennung: \(quastenfels)")
check(read("almanach/figuren/quastenfels.md").contains("stand: entwurf\n"), "der Entwurf ist nicht als Entwurf gekennzeichnet")
check(store.writes == writesBeforeDraft + 1, "Entwurf nicht gezählt: \(store.writes)")
check(store.selection == mole && store.text(.field("art")) == "Hafenbecken" && store.hasUnsavedInput,
      "der Entwurf hat Wahl oder Formular geändert")
check(store.entry(quastenfels) != nil, "der Almanach kennt den Entwurf nicht")
let again = await store.createDraft(kind: .figure, name: "Quastenfels")
guard case .failure(let draftRefusal) = again else { fail("derselbe Entwurf wurde zweimal angelegt") }
check(!draftRefusal.text.isEmpty && draftRefusal.text != String(localized: "Unerwarteter Fehler im Kern."),
      "zweiter Entwurf ohne den Grund aus dem Kern: \(draftRefusal.text)")
store.discardInput()

// Datei entfernt und wieder da
let moleText = read(moleFile)
store.setText(.field("art"), "Hafen")
try? files.removeItem(at: copy.appendingPathComponent(moleFile))
await store.refresh()
check((store.problem ?? "").contains("gibt es nicht mehr"), "Meldung zur fehlenden Datei fehlt: \(store.problem ?? "-")")
check(store.text(.field("art")) == "Hafen", "Eingabe nach dem Entfernen der Datei verloren")
write(moleText, to: moleFile)
check(await store.flush(), "Sichern nach der Rückkehr der Datei meldet keinen Erfolg: \(store.problem ?? "-")")
check(read(moleFile).contains("art: Hafen\n"), "zurückgekehrte Datei enthält die Eingabe nicht")
check(!store.hasUnsavedInput && store.problem == nil, "nach dem Sichern bleibt Eingabe oder Meldung")

// Datei gegen eine Verknüpfung getauscht: das Formular nennt den Grund
let beforeSwap = read(moleFile)
let secret = copy.appendingPathComponent("privat.md")
store.setText(.field("art"), "Kai")
do {
    try Data(beforeSwap.utf8).write(to: secret)
    try files.removeItem(at: copy.appendingPathComponent(moleFile))
    try files.createSymbolicLink(at: copy.appendingPathComponent(moleFile), withDestinationURL: secret)
} catch {
    fail("Datei nicht gegen eine Verknüpfung getauscht: \(error)")
}
check(!(await store.flush()), "Sichern durch eine Verknüpfung ging durch")
check((store.problem ?? "").contains("ist eine Verknüpfung"), "Grund zur Verknüpfung fehlt: \(store.problem ?? "-")")
check((store.problem ?? "").hasSuffix("Die Eingabe im Formular lässt sich nicht sichern."),
      "Hinweis zur Eingabe fehlt: \(store.problem ?? "-")")
check(store.text(.field("art")) == "Kai", "Eingabe nach dem Tausch der Datei verloren")
check(read("privat.md") == beforeSwap, "Ziel der Verknüpfung wurde geändert")

// Dasselbe mit einem zweiten Namen einer anderen Datei; der Eintrag ist wieder geöffnet
try? files.removeItem(at: copy.appendingPathComponent(moleFile))
write(beforeSwap, to: moleFile)
check(await store.flush(), "Sichern nach dem Zurücklegen der Datei meldet keinen Erfolg: \(store.problem ?? "-")")
store.setText(.field("art"), "Steg")
let foreign = beforeSwap + "Privat.\n"
write(foreign, to: "privat.md")
do {
    try files.removeItem(at: copy.appendingPathComponent(moleFile))
    try files.linkItem(at: secret, to: copy.appendingPathComponent(moleFile))
} catch {
    fail("Datei nicht gegen einen zweiten Namen getauscht: \(error)")
}
check(!(await store.flush()), "Sichern in eine Datei mit zweitem Namen ging durch")
check((store.problem ?? "").contains("zweiten Namen"), "Grund zum zweiten Namen fehlt: \(store.problem ?? "-")")
check(read("privat.md") == foreign, "Datei mit zweitem Namen wurde geändert")
try? files.removeItem(at: copy.appendingPathComponent(moleFile))
write(beforeSwap, to: moleFile)
check(await store.flush(), "Sichern nach der Rückkehr der Datei meldet keinen Erfolg: \(store.problem ?? "-")")

// Ohne Eingabe geht die Auswahl mit der Datei
try? files.removeItem(at: copy.appendingPathComponent(moleFile))
await store.refresh()
check(store.selection == nil && store.draft == nil, "Auswahl bleibt nach dem Entfernen der Datei ohne Eingabe")

// Fund: nach einer Änderung im Formular die richtige Zeile oder keine
let ada = "almanach/figuren/ada-fund.md"
write("""
    ---
    name: Ada Fund
    geburt: 1990-01-01
    ---

    Kurz.

    ## Verlauf

    - ab Band 1 | Beruf | Botin | Akte
    - am 2026-03-01 | Alter | 11 | Akte
    - ab Band 2 | Beruf | Lotsin | Akte

    """, to: ada)
await store.refresh()
let adaRef = EntryRef(kind: .figure, id: "ada-fund")
guard let adaFinding = try? reviewSeries(path: copy.path).findings.first(where: { $0.path == ada }),
      let adaLine = adaFinding.line
else { fail("kein Fund mit Zeile im Eintrag Ada Fund") }
// Der Anker geht wie in der App durch die Fundliste und zurück
let adaAnchor = adaFinding.anchor.map { FindingAnchor($0) }
check(adaAnchor != nil && adaAnchor?.core == adaFinding.anchor, "der Anker kommt verändert aus der Fundliste")
let adaMark = EntryFindingMark(
    ref: adaRef, path: ada, line: adaLine, anchor: adaAnchor?.core, message: adaFinding.message,
    excerpt: adaFinding.excerpt)
/// The text of the line the form would mark for the shown finding.
@MainActor
func markedLine() -> String? {
    guard let place = store.findingSectionLine else { return nil }
    let text = store.text(.section(place.title))
    return EntryFindingPlace.range(ofLine: place.index, in: text).map { String(text[$0]) }
}
let ageLine = "- am 2026-03-01 | Alter | 11 | Akte"
await store.open(adaMark)
check(store.draft == nil && !store.findingLineIsLost, "Hinweis, solange die Datei noch lädt")
await settle("Eintrag mit Fund offen") { store.draft != nil }
check(!store.findingLineIsLost, "Hinweis im unveränderten Eintrag")
check(store.findingLine == adaLine && markedLine() == ageLine, "Fund im unveränderten Eintrag: \(markedLine() ?? "-")")
// Die erste Änderung ergänzt `aliases`, dazu eine Zeile im Text davor und im Verlauf
store.setText(.field("art"), "Botin")
check(await store.flush(), "Feld nicht gesichert: \(store.problem ?? "-")")
await store.open(adaMark)
check((store.findingLine ?? 0) > adaLine && markedLine() == ageLine, "Fund nach einer Zeile mehr: \(markedLine() ?? "-")")
let longHistory = store.text(.section("Verlauf"))
store.setText(.section("Verlauf"), "- ab Band 1 | Ort | Hafen | Akte\n" + longHistory)
check(markedLine() == nil, "mit ungesicherter Eingabe ist eine Zeile markiert")
check(await store.flush(), "Verlauf nicht gesichert: \(store.problem ?? "-")")
check(markedLine() == ageLine, "Fund nach einer Zeile mehr im Verlauf: \(markedLine() ?? "-")")
store.setText(.section("Verlauf"), "\(ageLine)\n- ab Band 2 | Beruf | Lotsin | Akte")
check(await store.flush(), "Verlauf nicht gesichert: \(store.problem ?? "-")")
await store.open(adaMark)
check(markedLine() == ageLine, "Fund nach Zeilen weniger: \(markedLine() ?? "-")")
// Dieselbe Zeile zweimal oder gar nicht: keine statt einer falschen
store.setText(.section("Verlauf"), "\(ageLine)\n- ab Band 2 | Beruf | Lotsin | Akte\n\(ageLine)")
check(await store.flush(), "Verlauf nicht gesichert: \(store.problem ?? "-")")
await store.open(adaMark)
check(store.findingLine == nil && markedLine() == nil, "doppelte Zeile markiert: \(markedLine() ?? "-")")
check(store.findingLineIsLost, "kein Hinweis bei doppelter Zeile")
store.setText(.section("Verlauf"), "- am 2026-03-01 | Alter | 36 | Akte\n- ab Band 2 | Beruf | Lotsin | Akte")
check(await store.flush(), "Verlauf nicht gesichert: \(store.problem ?? "-")")
await store.open(adaMark)
check(store.findingLine == nil && markedLine() == nil, "geänderte Zeile markiert: \(markedLine() ?? "-")")
check(store.findingLineIsLost, "kein Hinweis bei geänderter Zeile")
store.setText(.field("art"), "Lotsin")
check(!store.findingLineIsLost, "Hinweis trotz ungesicherter Eingabe")
check(await store.flush(), "Feld nicht gesichert: \(store.problem ?? "-")")
store.closeFindingMark()
check(!store.findingLineIsLost, "Hinweis ohne Fund")

// Schreibverlauf: vom Mac in den Reihenordner, über den echten Kern
let localLog = copy.appendingPathComponent("mac/schreibverlauf.json")
try? files.createDirectory(at: localLog.deletingLastPathComponent(), withIntermediateDirectories: true)
write(#"{"version":1,"reihen":{"\#(WritingLogStore.key(copy.path))":{"days":{"2026-12-20":300}}}}"#, to: "mac/schreibverlauf.json")
let logStore = WritingLogStore(file: localLog, folder: .core)
logStore.add(12, on: "2026-12-21", forSeriesAt: copy.path)
await logStore.settle(forSeriesAt: copy.path).value
let logFolder = copy.appendingPathComponent("schreibverlauf")
let logFiles = (try? files.contentsOfDirectory(atPath: logFolder.path)) ?? []
check(logFiles.count == 1 && logFiles[0].count == 36 && logFiles[0].hasSuffix(".yml"), "Dateien des Schreibverlaufs: \(logFiles)")
let logText = read("schreibverlauf/\(logFiles[0])")
check(logText.contains("\"2026-12-20\": 300\n") && logText.contains("\"2026-12-21\": 12\n"), "Tage fehlen: \(logText)")
check(!logText.contains(ProcessInfo.processInfo.hostName) && !logText.contains(NSUserName()), "die Datei nennt Rechner oder Benutzer")
let otherMac = WritingLogStore(file: copy.appendingPathComponent("anderer-mac/schreibverlauf.json"), folder: .core)
otherMac.add(8, on: "2026-12-21", forSeriesAt: copy.path)
await otherMac.settle(forSeriesAt: copy.path).value
check(otherMac.log(forSeriesAt: copy.path).days == ["2026-12-20": 300, "2026-12-21": 20], "beide Geräte zählen zusammen")
check(read("schreibverlauf/\(logFiles[0])") == logText, "ein Gerät hat die Datei des anderen geändert")
await logStore.settle(forSeriesAt: copy.path).value
check(logStore.log(forSeriesAt: copy.path).days == ["2026-12-20": 300, "2026-12-21": 20], "das erste Gerät zählt das zweite mit")
// Eine zweite Reihe am selben Mac verrät ihn nicht
let secondSeries = copy.appendingPathComponent("zweite-reihe")
try? files.createDirectory(at: secondSeries, withIntermediateDirectories: true)
write("titel: Zweite\n", to: "zweite-reihe/reihe.yml")
logStore.add(3, on: "2026-12-21", forSeriesAt: secondSeries.path)
await logStore.settle(forSeriesAt: secondSeries.path).value
logStore.add(4, on: "2026-12-21", forSeriesAt: secondSeries.path)
await logStore.settle(forSeriesAt: secondSeries.path).value
let secondFiles = (try? files.contentsOfDirectory(atPath: secondSeries.appendingPathComponent("schreibverlauf").path)) ?? []
check(secondFiles.count == 1 && secondFiles != logFiles, "Dateien der zweiten Reihe: \(secondFiles)")
check(logStore.log(forSeriesAt: secondSeries.path).days == ["2026-12-21": 7], "die zweite Reihe zählt für sich")
let firstID = logFiles[0].dropLast(4)
check(!secondFiles.contains { read("zweite-reihe/schreibverlauf/\($0)").contains(firstID) }, "die zweite Reihe nennt die Kennung der ersten")
write("version: 2\n", to: "schreibverlauf/\(logFiles[0])")
logStore.add(5, on: "2026-12-21", forSeriesAt: copy.path)
await logStore.settle(forSeriesAt: copy.path).value
check(read("schreibverlauf/\(logFiles[0])") == "version: 2\n", "eine unverstandene Datei wurde überschrieben")
check(logStore.log(forSeriesAt: copy.path).words(on: "2026-12-21") == 13, "die Wörter bleiben auf dem Mac")

try? files.removeItem(at: copy)
print("almanac-store ok: \(checks) Prüfungen")
