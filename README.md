# Amiscara Writer

**Schreibwerkzeug für Autoren von Büchern und Buchreihen.** Intern reines Markdown, mit gemeinsamer Almanach für die ganze Reihe (Figuren, Orte, Zeit, Handlungsstränge), Konsistenzprüfung über alle Bände, KI-Vorschlägen und MCP-Schnittstelle.

> Stand: Rust-Gerüst angelegt, noch ohne Funktionen. Maßgeblich ist [`docs/konzept.md`](docs/konzept.md).

Abgrenzung: Amiscara Edit ist ein Markdown-Editor für Entwickler. Writer baut auf demselben Kern auf, denkt aber in Reihe, Band, Kapitel und Szene.

## Entwickeln

`./setup.sh` prüft auf einem neuen Rechner die Werkzeuge und baut und testet den Rust-Kern.

Vor jedem PR prüft `scripts/check.sh` Workflows, Format, Clippy und Tests und bricht beim ersten Fehler ab.

## Lizenz

[MIT](LICENSE), © 2026 Frank Neumann-Staude
