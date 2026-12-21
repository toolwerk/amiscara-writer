# Spike: erwaehnungen

Misst an einem Band des Heiligen Formularischen Reichs, wie gut eine Erkennung aus Namen und Aliasen der Almanach-Einträge die Erwähnungen im Manuskript findet, in vier Stufen und je Eintragstyp (Issue #2). Ergebnis: `docs/spikes/erwaehnungen.md`. Wegwerfcode, kein Teil des späteren Kerns.

## Stufen

Die Stufen bauen aufeinander auf und achten auf Groß- und Kleinschreibung.

| Stufe | findet |
|---|---|
| S0 | Name und Alias genau |
| S1 | dazu die Endungen `s`, `es`, `n`, `en`, `e` und `'` am letzten Wort |
| S2 | dazu einzelne Namensteile von Figuren: jedes großgeschriebene Wort ab drei Buchstaben aus Name und Alias außer "von", "zu" usw., also auch Titel wie "Magister" |
| S3 | dazu Zusammensetzung und Ableitung: ein Name ab vier Buchstaben am Anfang oder Ende eines längeren Worts |

Passt eine Stelle zu mehreren Einträgen, führt die Erkennung alle und zählt die Stelle als mehrdeutig.

## Aufruf

Im Ordner `spikes/erwaehnungen`:

```sh
cargo run -- kandidaten  --almanach <ordner> --band <ordner> [--aus <ordner>] [--ersetzen]
cargo run -- stichprobe  --almanach <ordner> --band <ordner> --seed <zahl> [--n 100] [--aus <ordner>] [--ersetzen]
cargo run -- messen      --almanach <ordner> --band <ordner> [--vorlaeufig] [--aus <ordner>] [--ersetzen]
cargo run -- pruefe-text --band <ordner> [--band <ordner>]... <datei>...
```

- `--almanach`: Ordner mit je einem Unterordner pro Eintragstyp (`figuren`, `orte`, ...), wie ihn `spikes/import-reich` schreibt. `begriffe` gilt als Ordner der Begriffe. Unbekannte Ordner werden gemeldet und übersprungen.
- `--band`: Ordner `manuskript` eines Bands. Das Werkzeug liest die Markdown-Dateien darin nach Dateinamen, überspringt Front Matter und alles ab einer Überschrift `## Anmerkungen` oder `## Werkstatt` bis zum Dateiende. Wörter in Wiki-Links zählt es getrennt und lässt sie aus der Erkennung.
- `--aus`: Zielordner. Ohne Angabe `~/Library/Application Support/net.staude.amiscara.writer/spikes/erwaehnungen/`. Erlaubt sind dieser Ordner, `ausgabe/` in diesem Spike und Ordner im temporären Ordner des Systems; `..` ist nicht erlaubt. Ziel und Quellen dürfen sich nicht überschneiden.
- `--ersetzen`: überschreibt Dateien, die der Befehl schreibt. Ohne die Option bricht der Befehl ab, wenn eine davon schon da ist. Ein nicht leerer Ordner, den das Werkzeug nicht selbst angelegt hat (Datei `.erwaehnungen`), wird nie beschrieben.
- `--vorlaeufig`: `messen` rechnet auch, wenn in der Stichprobe noch Urteile ohne Antwort stehen, und schreibt das in die Auswertung.

Almanach und Band werden nur gelesen.

**Achtung:** Kandidaten, Vergleichsliste, Stichprobe und Auswertung enthalten Wortformen und Textumgebungen aus dem Band. Sie gehören nicht ins Repo. Das Werkzeug legt deshalb in jeden Zielordner eine `.gitignore`, die alles darin ausschließt.

## Ablauf

1. Almanach erzeugen: `spikes/import-reich` mit `--aus` in einen Ordner unter `TMPDIR` laufen lassen. Seit dem Stand der Figurendatei vom 2026-12-13 legt der Import zwei Abschnittsüberschriften als Figuren an (Dateien `figuren/erste-auftritte-in-der-pentalogie-2026-12-13.md` und `figuren/nachtraege-aus-der-neufassung-von-buch-5-2026-12-12.md`). Beide vor dem nächsten Schritt löschen, sonst passt die Vergleichsliste des Spikes nicht mehr.
2. `kandidaten`: schreibt `kandidaten.tsv` (jede Stelle, die S3 ohne Rücksicht auf Schreibweise findet, mit Umgebung) und `grossschreibung.tsv` (großgeschriebene Wörter ohne Kandidat) und legt einmalig `vergleich-zusatz.tsv` mit Kopfzeile an.
3. Vergleichsliste: Je Kandidat ein Urteil in `vergleich.tsv` (`id`, Eintrag als `<typ>/<kennung>` oder `keine`, Art `name`, `zusammensetzung`, `ableitung`, `alltagswort`, `anderer-eintrag` oder `innen` für ein Wort innerhalb einer längeren Erwähnung). Erwähnungen ohne Kandidat kommen in `vergleich-zusatz.tsv`. Im Spike hat ein Agent geurteilt.
4. `stichprobe`: zieht mit festem Seed Urteile für die Prüfung von Hand (`stichprobe.md`, je Urteil `Stimmt: ja` oder `nein`) und ein Kapitel zum Lesen (`uebersehen.tsv`, je übersehene Erwähnung eine Zeile). **Hier anhalten**, bis beide Dateien ausgefüllt sind. Im Spike hat Claude gesichtet und der Maintainer drei Zweifelsfälle entschieden. Eine Zeile in `uebersehen.tsv` steht für genau eine Stelle; die Wortform steht dort wie im Text als ganzes Wort (oder mehrere), der Eintrag als `<typ>/<kennung>` oder frei.
5. `messen`: rechnet je Stufe und Typ Treffer, Fehlalarme, Übersehene, Trefferquote und Genauigkeit gegen Vergleichsliste und Zusatz und die Fehlerquote der Vergleichsliste aus Stichprobe und gelesenem Kapitel; schreibt `auswertung.md`. Eine Zeile aus `uebersehen.tsv` gilt als übersehen, wenn ihre Wortform in der Zeile an einer Stelle steht, die keine Erwähnung desselben Eintrags in der Vergleichsliste abdeckt; ein freier Eintrag wird mit allen verglichen. Steht die Wortform nicht (so oft) in der Zeile oder ist die Kennung unbekannt, bricht `messen` ab. Fehlt eine Eingabe, endet der Befehl mit dem Pfad und Exit 1. `stichprobe` und `messen` brechen ab, wenn `kandidaten.tsv` nicht mehr zu Almanach und Band passt. **Achtung:** Nach `kandidaten --ersetzen` fällt das nicht mehr auf. Die Urteile in `vergleich.tsv` hängen nur an der laufenden Nummer; bei gleicher Anzahl rechnet `messen` ohne Meldung mit den alten Urteilen weiter. Deshalb vorher nachziehen.
6. `pruefe-text`: endet mit Exit 1 und Datei und Zeile, wenn eine Folge von sechs Wörtern aus dem Band in einer der Dateien steht. Damit wird der Bericht vor dem Commit geprüft.
7. Fehler der Vergleichsliste berichtigen: erst `messen` gegen die ungeänderte Liste (nur dieser Lauf nennt die Fehlerquote), `auswertung.md` und die Listen sichern, dann `vergleich.tsv` und `vergleich-zusatz.tsv` ändern und `messen --ersetzen` für die Zahlen je Stufe. Im Spike liegt der erste Lauf als `auswertung-vor-berichtigung.md` im Zielordner.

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
| `src/main.rs` | Aufruf, Almanach lesen, Schutz des Zielordners, Befehle |
| `src/text.rs` | Kapiteldateien in Wörter zerlegen, Ausschluss der Anmerkungen, Wortfolgen für `pruefe-text` |
| `src/erkennung.rs` | Namensformen und die vier Stufen |
| `src/vergleich.rs` | Kandidaten, Vergleichsliste, Stichprobe, Messung, Auswertung |
