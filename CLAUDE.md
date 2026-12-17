# Amiscara Writer - Projektregeln

## Zweck

Schreibwerkzeug für Autoren von Büchern und Buchreihen, siehe `docs/konzept.md`. Abgrenzung zu Amiscara Edit (Markdown-Editor für Entwickler): Writer kennt Reihe, Band, Kapitel, Szene und einen bandübergreifenden Almanach (Figuren, Orte, Zeit, Handlungsstränge). Grundlage und Regeln wie bei den anderen Amiscara-Werkzeugen (Rust-Kern, MCP, KI-Vorschläge).

## Stand

Kern aus Amiscara Edit als `writer-*`-Crates übernommen. Mac-App in `apps/AmiscaraWriter/` (SwiftUI, macOS 27, Projekt über xcodegen) öffnet eine Reihe, zeigt die Gliederung, ohne gewähltes Kapitel die Reihenübersicht (Bände als Karten, zuletzt bearbeitete Kapitel, Tagesziel) und das gewählte Kapitel beschreibbar in der Editor-Fläche (sichert sich selbst, merkt Änderungen von außen, legt bei Konflikten die andere Fassung unter `werkstatt/konflikte` ab) und legt Schnappschüsse und benannte Fassungen von Kapitel, Band oder Reihe unter `fassungen/` an, vergleicht sie, stellt sie nach einem Schnappschuss des aktuellen Stands wieder her und löscht sie nach Rückfrage (Kern in `writer-versions`) und zeigt unter dem Editor die Statistik (Wörter von Kapitel und Band, Sitzung und Tag, Tagesziel in `reihe.yml`, Ziel-Umfang in `band.yml`, Verlauf je Tag auf dem Mac unter Application Support) und ordnet Kapitel im Band und Szenen im Kapitel per Ziehen in der Gliederung um, auch Szenen in ein anderes Kapitel (Dateinamen und `kapitel` folgen, Kern in `writer-model`, Modul `reorder`, Regeln in `docs/format.md`, Abschnitt "Umordnen") und zeigt den Zeitstrahl der Reihe als Blatt (Kapitel und Ereignisse auf Spuren je Figur und Strang, erzählte Zeit oder Erscheinungsreihenfolge, Klick öffnet das Kapitel; Kern in `writer-model`, Modul `timeline`, Regeln in `docs/format.md`, Abschnitt "Zeitstrahl") und den Figurenverlauf als Blatt (je Figur eine Linie durch alle Bände mit Auftritten und dem Stand je Band; Kern in `writer-model`, Modul `course`, Regeln in `docs/format.md`, Abschnitt "Figurenverlauf") und im zweiten Bildschirm den Almanach (Liste je Typ mit Suche und Filter, Formular je Eintragstyp mit Beziehungen und Auftritten, legt Einträge an und ändert sie Feld für Feld) und daneben die Fundliste der Prüfungen mit Annehmen, Verwerfen und "Gewollt" (gemerkt in `pruefung/gewollt.yml` der Reihe), Funde des offenen Kapitels sind im Text markiert, ein Klick auf einen Fund in einem Almanach-Eintrag öffnet den Eintrag im Almanach-Bildschirm mit dem Fund über dem Formular und der markierten Zeile; die App importiert vorhandene Markdown- und CSV-Dateien als neue Einträge in den Almanach (Blatt mit Dateien, Zuordnung und Vorschau; Kern in `writer-model`, Modul `import`, Regeln in `docs/format.md`, Abschnitt "Import"), hält Text, der sich nicht in die Kapiteldatei schreiben lässt (Konflikt, fehlende Datei, gescheitertes Sichern), als Notkopie auf dem Mac unter Application Support (`wiederherstellung/`) und bietet ihn nach einem Absturz beim nächsten Öffnen der Reihe als Kopie für `werkstatt/konflikte` an und hat ein Fenster "Einstellungen" (Schreiben und Ordner in den Voreinstellungen der App, Typografie und Kalenderdatei je Reihe in der `reihe.yml`, Kern in `writer-model`, Modul `setting`); der Bau der App braucht Node. Editor-Fläche in `editor/` (`cd editor && npm ci && npm run build && npm test`). Der Kern exportiert das Manuskript eines Bands oder Kapitels als RTF (`crates/writer-export`, Normseite und Standardmanuskript, siehe `docs/format.md`, Abschnitt "Manuskript-Export") und einen Band als E-Book (EPUB 3 mit Inhaltsverzeichnis und Fußnoten je Kapitel, Abschnitt "E-Book-Export"); in Befehl und App ist der Export noch nicht eingebaut. Das Repo `toolwerk/amiscara-writer` ist privat und steht unter MIT, ausgenommen die Testdaten aus dem Reich (siehe `RECHTE.md` in den Datenordnern). Konzept: `docs/konzept.md`. Erstfall und Testdaten: das Heilige Formularische Reich (Repo `~/dev/Bücher/heiliges-formularisches-reich`, Vault `03 Bereiche/HFR Buchreihe`).

## Regeln

- Fremde Produkte werden nirgends als Vorbild oder Quelle genannt: nicht in Dateien, Issues, Kommentaren, PRs oder Commit-Messages.
- Dateien der Autoren bleiben reines Markdown, Indizes sind abgeleitet.
- Texte ohne Gedankenstriche (—), stattdessen Bindestrich.
- Commit-Messages auf Englisch.

## Bauen und Testen

- Einrichtung: `./setup.sh` (prüft die Werkzeuge, auch Node, auf Macs mit Apple Silicon zusätzlich Xcode, xcodegen und das Rust-Ziel, installiert die Editor-Abhängigkeiten, baut und testet den Kern; `--git-identitaet` setzt Name und E-Mail des Maintainers im Repo, nur für ihn).
- Vor jedem PR Pflicht: `scripts/check.sh`. Es prüft nacheinander Workflows, Format, Clippy und Tests des Rust-Kerns (Clippy und Tests auch mit `--all-features`), auf Macs mit Apple Silicon die Swift-Anbindung (Bau und Probelauf, braucht das volle Xcode), die Regeln der Mac-App (`scripts/app-logic-test.sh`) und die Mac-App (Projekt mit xcodegen erzeugen, Bau mit xcodebuild) und die Editor-Fläche und bricht beim ersten Fehler ab.
- Teststrategie: Tests liegen im Crate oder unter `crates/<crate>/tests/`, gezielt mit `cargo test -p <crate>`. Swift-Anbindung: `scripts/build-ffi.sh debug && scripts/ffi-smoke.sh`. Regeln der Mac-App ohne AppKit (z. B. `Series/ExternalOpen.swift`, `Series/WritingStats.swift`, `Series/OutlineReorder.swift`, `Series/Timeline.swift`, `Series/FigureCourse.swift`, `Series/Recovery.swift`, `Settings/SettingsRules.swift`, `Series/ImportRules.swift`, `Series/SerialWork.swift`): `scripts/app-logic-test.sh`. Editor-Fläche: `npm --prefix editor test`.
- Mac-App: `(cd apps/AmiscaraWriter && xcodegen generate)`, dann `xcodebuild -project apps/AmiscaraWriter/AmiscaraWriter.xcodeproj -scheme AmiscaraWriter -derivedDataPath target/xcode build`. Xcode-Projekt nur über xcodegen (`project.yml`), `.xcodeproj` wird nicht eingecheckt.
- Arbeitsbereiche: `apps/`, `crates/`, `editor/`, `scripts/`, `docs/`, `testdaten/`, `design/` (Logo und Icon, erzeugt mit `scripts/icon.sh`), `spikes/` (eigener Cargo-Workspace je Spike, eigener Testlauf im Spike-Ordner, nicht Teil von `scripts/check.sh`).
- Workflows starten nur von Hand (`workflow_dispatch`); jeden anderen Auslöser lehnt `scripts/check.sh` ab.

## Issues

Ein Issue pro Aufgabe, kein Sammel-Issue. Aufgaben und Meilensteine stehen in `docs/umsetzungsplan.md`.

- Labels: `scripts/labels.sh` (Art: `feature`, `bug`, `docs`, `chore`, `spike`; Bereich: `core`, `editor`, `apple`, `desktop`, `ai`, `mcp`, `release`, `almanach`, `zeit`, `pruefen`, `annotate`, `ausgabe`).
- Meilensteine wie im Plan: `M0 Spikes`, `M1 Fundament`, `M2 Schreiben`, `M3 Almanach`, `M4 Zeit`, `M5 Alltagsreife`, `V1.1 Prüfen`, `V1.2 Duden`, `V1.3 Annotate`, `V1.4 KI und Agenten`, `V1.5 Ausgabe`, `V1.6 Planung`, `V2 Desktop`. Label `desktop` nur in V2.
- Jedes Issue: kurzer Titel im Imperativ, Body mit Bezug auf Konzept und Plan, Akzeptanzkriterien als Checkliste, Abhängigkeiten als "Hängt ab von #n".
- Offene Fragen als Issues mit Label `docs` und dem Wort "Entscheidung" im Titel.
- Neue Issues dem Maintainer zuweisen (`--assignee staude`).
- Keine Aufwands- oder Zeitschätzungen in Plänen und Issues.
