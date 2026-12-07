// Prüft die Regeln der App ohne AppKit, derzeit das Öffnen von Reihen über
// Adressen von außen (ExternalOpen). Aufruf über scripts/app-logic-test.sh.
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

if failures > 0 {
    FileHandle.standardError.write(Data("app-logic: \(failures) von \(checks) Prüfungen fehlgeschlagen\n".utf8))
    exit(1)
}
print("app-logic ok: \(checks) Prüfungen")
