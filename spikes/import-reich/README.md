# Spike: import-reich

Überführt die Figurendatei, die Figuren-CSV und das Lexikon des Heiligen Formularischen Reichs probeweise in Almanach-Einträge mit festen Formularen und zählt Lücken, Widersprüche und Nacharbeit (Issue #4). Ergebnis: `docs/spikes/import-reich.md`. Wegwerfcode, kein Teil des späteren Kerns.

## Aufruf

Im Ordner `spikes/import-reich`:

```sh
cargo run -- --quelle <Worldbuilding-Ordner> \
  [--vergleich <Datei>]... \
  [--aus <Ordner>] [--ersetzen]
```

- `--quelle`: Ordner mit `Figuren.md`, `HFR-Figuren.csv` und `Lexikon.md`. Fehlt eine Datei, endet der Lauf mit Fehler, ohne etwas zu schreiben.
- `--vergleich`: weitere Markdown-Dateien, die nur nach Name, Alter und Geburt durchsucht werden.
- `--aus`: Zielordner, ohne Angabe `ausgabe/` in diesem Spike. Er muss im Ordner des Spikes oder im temporären Ordner des Systems (`TMPDIR`) liegen und darf kein `..` enthalten.
- `--ersetzen`: leert einen nicht leeren Zielordner. Das geht nur bei einem Ordner, den das Werkzeug selbst angelegt hat (Datei `.import-reich`), und entfernt dort auch alles, was später dazugelegt wurde. Ein schon vorhandener leerer Ordner wird beschrieben, bekommt aber keine Marke und wird nie geleert.

Die Quellen werden nur gelesen. Zielordner und Quellordner dürfen sich nicht überschneiden. Für Wiki-Links liest das Werkzeug zusätzlich die Namen (nicht den Inhalt) der Markdown-Dateien im Ordner über der Quelle. Es läuft auf macOS und Linux.

**Achtung:** Die Ausgabe enthält die Texte vollständig. Sie gehört nicht ins Repo. Das Werkzeug legt deshalb in jeden Zielordner eine `.gitignore`, die alles darin ausschließt.

## Ausgabe

```
ausgabe/
  auswertung.md             Zahlen, Füllgrad, Widersprüche, Listen mit Fundstelle
  almanach/<typ>/<kennung>.md
```

Der Lauf endet mit Fehler, wenn die Prüfsumme einer Quelle nicht stimmt: Die Zahl der Einträge wird unabhängig vom Zerleger aus den Rohzeilen gezählt und muss "umgewandelt plus nicht übernommen" ergeben, und in Figurendatei und Lexikon ist jede Zeile mit Inhalt zugeordnet.

## Prüfen

`scripts/check.sh` prüft den Spike nicht. Im Ordner des Spikes:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Die Tests verwenden nur erfundene Kurzbeispiele.

## Dateien

| Datei | Inhalt |
|---|---|
| `src/main.rs` | Aufruf, Schutz des Zielordners, Ablauf |
| `src/quellen.rs` | zerlegt die drei Quellen, Zuordnung Kategorie zu Typ |
| `src/zaehlung.rs` | zählt die Einträge unabhängig vom Zerleger für die Prüfsumme |
| `src/eintrag.rs` | Eintragstypen, Figurenfelder, Datumsangaben, Markdown mit Front Matter |
| `src/abgleich.rs` | CSV, Vergleichsdateien, Widersprüche, Wiki-Links, Schreiben, Auswertung |
