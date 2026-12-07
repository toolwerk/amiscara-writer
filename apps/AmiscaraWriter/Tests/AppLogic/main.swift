// Prüft die Regeln der App ohne AppKit: das Öffnen von Reihen über Adressen
// von außen (ExternalOpen), die Auswahl in der Gliederung (OutlineSelection)
// das Lesen einer Kapiteldatei (ChapterText) und das Startfenster beim Start
// von außen (StartWindowGate). Aufruf über scripts/app-logic-test.sh.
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

// Kapiteldatei lesen: genau ein Byte Order Mark fällt weg, wie im Kern
let bom: [UInt8] = [0xEF, 0xBB, 0xBF]
check((try? ChapterText.decode(Data(Array("A\r\nB".utf8)))) == "A\r\nB", "Text ohne Byte Order Mark soll bleiben")
check((try? ChapterText.decode(Data(bom + Array("A".utf8)))) == "A", "ein Byte Order Mark soll wegfallen")
check((try? ChapterText.decode(Data(bom + bom + Array("A".utf8)))) == "\u{FEFF}A",
      "ein zweites Byte Order Mark soll Text bleiben")
check((try? ChapterText.decode(Data([0xFF, 0x41]))) == nil, "ungültiges UTF-8 soll ein Fehler sein")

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

if failures > 0 {
    FileHandle.standardError.write(Data("app-logic: \(failures) von \(checks) Prüfungen fehlgeschlagen\n".utf8))
    exit(1)
}
print("app-logic ok: \(checks) Prüfungen")
