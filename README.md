# Amiscara Writer

**Schreibwerkzeug für Autoren von Büchern und Buchreihen.** Intern reines Markdown, mit gemeinsamer Almanach für die ganze Reihe (Figuren, Orte, Zeit, Handlungsstränge), Konsistenzprüfung über alle Bände, KI-Vorschlägen und MCP-Schnittstelle.

> Stand: Kern aus Amiscara Edit als `writer-*`-Crates übernommen. Die Mac-App öffnet eine Reihe, zeigt die Gliederung, ohne gewähltes Kapitel die Reihenübersicht und sonst das gewählte Kapitel beschreibbar in der Editor-Fläche, darunter die Statistik, daneben die Fundliste der Prüfungen. Editor-Fläche in [`editor/`](editor/README.md). Maßgeblich ist [`docs/konzept.md`](docs/konzept.md).

Abgrenzung: Amiscara Edit ist ein Markdown-Editor für Entwickler. Writer baut auf demselben Kern auf, denkt aber in Reihe, Band, Kapitel und Szene.

## Entwickeln

`./setup.sh` prüft auf einem neuen Rechner die Werkzeuge, auf Macs mit Apple Silicon auch Xcode, xcodegen und das passende Rust-Ziel, installiert die Abhängigkeiten der Editor-Fläche und baut und testet den Rust-Kern.

Vor jedem PR prüft `scripts/check.sh` Workflows, Format, die Proben der Prüfskripte, Clippy, Tests, auf Macs mit Apple Silicon die Swift-Anbindung (Bau und Probelauf, braucht das volle Xcode) und die Mac-App (Projekt mit xcodegen erzeugen, Bau mit xcodebuild) und die Editor-Fläche und bricht beim ersten Fehler ab.

`scripts/pruefskript-proben.sh` führt die Proben auch einzeln aus: zur Workflow-Prüfung und zu den Versionsgrenzen für Rust und Node. Sie arbeiten auf Kopien in einem temporären Ordner mit Attrappen statt der Werkzeuge, installieren nichts und ändern das Repo nicht. Neue Proben gehören in diese Datei, aufgerufen werden sie über ihren Namen.

Die Swift-Anbindung der Mac-App baut `scripts/build-ffi.sh [debug|release]` aus `crates/writer-ffi` als XCFramework samt Swift-Bindings nach `apps/AmiscaraWriter/Generated/` (nicht eingecheckt). `scripts/ffi-smoke.sh` lädt danach die Testreihe aus Swift.

`scripts/leistung.sh` misst, ob Writer bei einer großen Reihe flüssig bleibt: Es erzeugt eine Messreihe und vergleicht Öffnen, Blätter, Prüflauf, Schnappschuss und Tippen mit festen Grenzen. Es gehört nicht zu `scripts/check.sh`, weil Zeiten auf einem beschäftigten Rechner schwanken. Grenzen und Messwerte: [`docs/leistung.md`](docs/leistung.md).

## Mac-App

Die Mac-App liegt in `apps/AmiscaraWriter/` (SwiftUI, macOS 27, Apple Silicon). Das Xcode-Projekt entsteht mit xcodegen aus `project.yml` und wird nicht eingecheckt; fehlt die Swift-Anbindung, baut xcodegen sie beim Erzeugen mit. Der Bau der App braucht Node wie die Editor-Fläche (unten): `scripts/build-editor.sh` baut die Fläche und der Bau legt sie ins App-Paket nach `Contents/Resources/Editor`.

```sh
(cd apps/AmiscaraWriter && xcodegen generate)
xcodebuild -project apps/AmiscaraWriter/AmiscaraWriter.xcodeproj -scheme AmiscaraWriter -derivedDataPath target/xcode build
open target/xcode/Build/Products/Debug/AmiscaraWriter.app
```

Die App öffnet einen Reihenordner (mit `reihe.yml`) über "Ablage > Reihe öffnen …" in einem eigenen Fenster und zeigt Reihe, Bände und Kapitel als Baum. Das gewählte Kapitel steht rechts in der Editor-Fläche, mit den Typografie-Regeln der Reihe; es sichert sich selbst und merkt Änderungen von außen. "Neu laden" (⌘R) liest Gliederung, Regeln, Kapitel und Almanach neu, "Sichern" (⌘S) sichert das Kapitel und das Formular des Almanachs. Kapitel lassen sich in der Gliederung an eine andere Stelle ziehen, auch in einen anderen Band, Szenen ebenso, auch in ein anderes Kapitel. Das Kontextmenü bewegt sie eine Stelle nach oben oder unten, ein Kapitel mit "In Band verschieben" auch in einen anderen Band; Dateinamen, `kapitel` und die Quellen im Almanach folgen, "Bearbeiten > Umordnen rückgängig" (⌥⌘Z) nimmt es zurück. Regeln: [`docs/format.md`](docs/format.md), Abschnitt "Umordnen". Die Adresse `amiscara-writer://open?path=<Reihenordner>` öffnet eine Reihe von außen, etwa `open "amiscara-writer://open?path=$PWD/testdaten/reich"`. Einen bekannten Ordner (unter "Zuletzt geöffnet" oder offen) öffnet sie direkt, jeden anderen erst nach einer Rückfrage; solche Ordner merkt sich die App nicht für den nächsten Start, bis man sie selbst öffnet. Der Umschalter "Schreiben | Almanach" in der Symbolleiste (⌘1, ⌘2) zeigt den Almanach: links die Einträge eines Typs mit Suche und Filter, rechts das Formular des gewählten Eintrags mit seinen Beziehungen und Auftritten; das Formular sichert ein Feld, sobald man es verlässt. "Ablage > Dateien importieren …" macht aus vorhandenen Markdown- und CSV-Dateien Einträge im Almanach: Dateien wählen, Abschnitte, Feldnamen und Spalten zuordnen, Vorschau mit Widersprüchen ansehen, dann anlegen; vorhandene Einträge bleiben unverändert ([`docs/format.md`](docs/format.md), Abschnitt "Import"). Signiert wird bisher nur lokal.

Text, der sich nicht in die Kapiteldatei schreiben ließ (Konflikt, fehlende Datei, gescheitertes Sichern), hält die App bis zur Entscheidung als Notkopie auf dem Mac unter `~/Library/Application Support/AmiscaraWriter/wiederherstellung/`. Nach einem Absturz bietet das Fenster der Reihe ihn beim nächsten Öffnen an. Ist der Reihenordner umbenannt, verschoben oder gelöscht, nennt ihn das Startfenster: "Sichern unter …" legt ihn an einen Ort nach Wahl, "Verwerfen …" löscht ihn nach Rückfrage, "Später" blendet ihn bis zum nächsten Start aus. Eine Notkopie ohne Reihe löscht die App nie von allein.

Solange kein Kapitel gewählt ist, steht rechts die Reihenübersicht: die Bände als Karten mit Status, Wortzahl (mit Ziel-Umfang als Anteil), Erzählzeitraum (`erzaehlzeit` der `band.yml`, wie geschrieben) und Zahl der Kapitel, darunter die fünf zuletzt bearbeiteten Kapitel nach dem Änderungsdatum ihrer Dateien (auch ein Abgleich oder ein anderes Werkzeug, das die Datei neu schreibt, zählt deshalb als Bearbeitung; Umordnen in Writer nicht, dafür merkt sich die App auf diesem Mac das Datum von vorher, auf anderen Geräten gelten umnummerierte Kapitel als bearbeitet), daneben der Stand des Tagesziels. Ein Klick auf eine Karte öffnet das zuletzt bearbeitete Kapitel des Bandes, ein Klick auf eine Zeile das Kapitel. Zurück führen "Übersicht" oben in der Gliederung und "Ablage > Reihenübersicht" (⌘0); das offene Kapitel wird vorher gesichert.

Unter dem Editor steht die Statistik: die Wörter des Kapitels und seines Bandes (ohne Front Matter, Werkstatt und Kommentare), dazu die in dieser Sitzung und heute geschriebenen. "Statistik" öffnet die Ziele und den Verlauf der letzten 14 Tage. Das Tagesziel steht als `tagesziel_woerter` in der `reihe.yml`, der Ziel-Umfang als `ziel_woerter` in der `band.yml`; der Verlauf liegt im Reihenordner unter `schreibverlauf/`, je Gerät in einer eigenen Datei, und zählt alle Geräte zusammen. Was sich dort nicht schreiben lässt, hält die App auf dem Mac fest (`~/Library/Application Support/AmiscaraWriter/schreibverlauf.json`) und trägt es nach; der Verlauf früherer Versionen wird beim Öffnen der Reihe übernommen. Regeln: [`docs/format.md`](docs/format.md), Abschnitte "Wortzahl und Ziele" und "Schreibverlauf".

"Darstellung > Zeitstrahl" (⇧⌘T) zeigt die Kapitel, die Szenen mit eigenen Angaben und die Ereignisse der Reihe auf Spuren je Figur und Strang, nach erzählter Zeit oder in der Erscheinungsreihenfolge; ein Klick öffnet das Kapitel oder springt an den Anfang der Szene. Regeln: [`docs/format.md`](docs/format.md), Abschnitt "Zeitstrahl".

"Darstellung > Figurenverlauf" (⇧⌘L) zeigt für eine Figur eine Linie durch alle Bände: ihre Auftritte als Punkte und je Band, was aus ihrem Verlauf zu Beginn des Bandes gilt und was sich im Band ändert; ein Klick auf einen Auftritt öffnet das Kapitel. Regeln: [`docs/format.md`](docs/format.md), Abschnitt "Figurenverlauf".

Rechts lässt sich die Fundliste einblenden (Knopf in der Symbolleiste oder "Darstellung > Fundliste ein- oder ausblenden", ⌃⌘L). Oben sind Umfang (offenes Kapitel, Band oder ganze Reihe) und Prüfungen wählbar. "Prüfen" (⌃⌘P) prüft mit dieser Auswahl und zeigt jeden Fund mit Herkunft, Fundstelle und Vorschlag. "Annehmen" schreibt den Vorschlag in die Datei, "Verwerfen" blendet den Fund aus, solange das Fenster offen ist, "Gewollt" merkt ihn in `pruefung/gewollt.yml` im Reihenordner. Ein Klick auf die Fundstelle öffnet das Kapitel an der Zeile; Zeilen mit offenen Funden sind im Text markiert. Nach Änderungen am Text stimmen Zeilen und Markierungen erst nach erneutem Prüfen wieder. Regeln und Datei: [`docs/format.md`](docs/format.md), Abschnitt "Fundliste und gewollte Funde".

## Editor-Fläche

Die Schreibfläche für Kapitel ist eine Webkomponente in `editor/`. Welche Node-Versionen sie braucht, steht unter `engines` in `editor/package.json`:

```sh
cd editor && npm ci && npm run build && npm test
```

Entwickeln, Einbinden und die Brücke zur Mac-App beschreibt [`editor/README.md`](editor/README.md).

## Befehl

`amiscara-writer` arbeitet im Terminal und in Skripten an Reihenordnern (`crates/writer-cli`):

```sh
cargo install --path crates/writer-cli
amiscara-writer --help
```

`amiscara-writer oeffnen <reihe>` zeigt Bände, Kapitel, Wörter und alle Meldungen einer Reihe. `amiscara-writer export manuskript <reihe> <band> <ziel.rtf>` schreibt das Manuskript eines Bandes, `amiscara-writer export ebook <reihe> <band> <ziel.epub>` ein E-Book.

`amiscara-writer index <reihe>` findet, wo Einträge des Almanachs in den Kapiteln vorkommen, und baut den Index dazu neu auf. Er liegt im Cache-Ordner des Benutzers, nie in der Reihe.

`amiscara-writer umwandeln <ordner>` macht aus einem vorhandenen Buch-Repo mit eigenem Aufbau einen Reihenordner. Der Befehl zeigt zuerst nur, was er ändern würde, und wandelt erst mit `--ausfuehren` um. Regeln und Exit-Codes: [`docs/format.md`](docs/format.md), Abschnitt "Befehl".

## Logo und App-Icon

Vorlage, Icon-Dateien und Farben liegen in [`design/icon/`](design/icon/README.md). `scripts/icon.sh` baut sie auf dem Mac neu.

## Lizenz

[MIT](LICENSE), © 2026 Frank Neumann-Staude

Von der MIT-Lizenz ausgenommen sind die Testdaten in `testdaten/reich/` ([Rechte-Notiz](testdaten/reich/RECHTE.md)) und `spikes/zustaende-kalender/daten/` ([Rechte-Notiz](spikes/zustaende-kalender/daten/RECHTE.md)).
