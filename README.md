# Amiscara Writer

**Schreibwerkzeug für Autoren von Büchern und Buchreihen.** Intern reines Markdown, mit gemeinsamer Almanach für die ganze Reihe (Figuren, Orte, Zeit, Handlungsstränge), Konsistenzprüfung über alle Bände, KI-Vorschlägen und MCP-Schnittstelle.

> Stand: Kern aus Amiscara Edit als `writer-*`-Crates übernommen, noch ohne Mac-App. Editor-Fläche in [`editor/`](editor/README.md). Maßgeblich ist [`docs/konzept.md`](docs/konzept.md).

Abgrenzung: Amiscara Edit ist ein Markdown-Editor für Entwickler. Writer baut auf demselben Kern auf, denkt aber in Reihe, Band, Kapitel und Szene.

## Entwickeln

`./setup.sh` prüft auf einem neuen Rechner die Werkzeuge, auf Macs mit Apple Silicon auch Xcode und das passende Rust-Ziel, installiert die Abhängigkeiten der Editor-Fläche und baut und testet den Rust-Kern.

Vor jedem PR prüft `scripts/check.sh` Workflows, Format, Clippy, Tests, auf Macs mit Apple Silicon die Swift-Anbindung (Bau und Probelauf, braucht das volle Xcode) und die Editor-Fläche und bricht beim ersten Fehler ab.

Die Swift-Anbindung der Mac-App baut `scripts/build-ffi.sh [debug|release]` aus `crates/writer-ffi` als XCFramework samt Swift-Bindings nach `apps/AmiscaraWriter/Generated/` (nicht eingecheckt). `scripts/ffi-smoke.sh` lädt danach die Testreihe aus Swift.

## Editor-Fläche

Die Schreibfläche für Kapitel ist eine Webkomponente in `editor/`. Sie braucht Node 22 ab 22.12, Node 24 oder Node ab 26:

```sh
cd editor && npm ci && npm run build && npm test
```

Entwickeln, Einbinden und die Brücke zur Mac-App beschreibt [`editor/README.md`](editor/README.md).

## Logo und App-Icon

Vorlage, Icon-Dateien und Farben liegen in [`design/icon/`](design/icon/README.md). `scripts/icon.sh` baut sie auf dem Mac neu.

## Lizenz

[MIT](LICENSE), © 2026 Frank Neumann-Staude

Von der MIT-Lizenz ausgenommen sind die Testdaten in `testdaten/reich/` ([Rechte-Notiz](testdaten/reich/RECHTE.md)) und `spikes/zustaende-kalender/daten/` ([Rechte-Notiz](spikes/zustaende-kalender/daten/RECHTE.md)).
