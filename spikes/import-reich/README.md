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
- `--aus`: Zielordner, ohne Angabe `ausgabe/` in diesem Spike.
- `--ersetzen`: leert einen nicht leeren Zielordner. Das geht nur bei einem Ordner, den das Werkzeug selbst angelegt hat (Datei `.import-reich`).

Die Quellen werden nur gelesen. Zielordner und Quellordner dürfen sich nicht überschneiden.

**Achtung:** Die Ausgabe enthält die Texte vollständig. Sie gehört nicht ins Repo. Nur `ausgabe/` ist in `.gitignore` eingetragen, ein anderer Ordner innerhalb des Repos ist es nicht.

## Ausgabe

```
ausgabe/
  auswertung.md             Zahlen, Füllgrad, Widersprüche, Listen mit Fundstelle
  almanach/<typ>/<kennung>.md
```

Der Lauf endet mit Fehler, wenn die Prüfsumme einer Quelle nicht stimmt: Jeder Eintrag ist umgewandelt oder als nicht übernommen gezählt, und jede Zeile mit Inhalt ist zugeordnet.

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
| `src/eintrag.rs` | Eintragstypen, Figurenfelder, Datumsangaben, Markdown mit Front Matter |
| `src/abgleich.rs` | CSV, Vergleichsdateien, Widersprüche, Wiki-Links, Schreiben, Auswertung |
