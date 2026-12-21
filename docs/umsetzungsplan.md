# Amiscara Writer: Umsetzungsplan (Entwurf 0.1)

Stand: 2026-11-21. Grundlage ist `docs/konzept.md`. Der Plan legt Meilensteine und Aufgaben fest. Aus jeder Aufgabe wird ein GitHub-Issue, das dem Meilenstein zugeordnet ist. Zeit- oder Aufwandsschätzungen stehen bewusst nicht im Plan.

## 1. Grundsätze

- **Mac zuerst.** Windows und Linux folgen nach V1. Kern, Datenformat und Editor-Fläche bleiben plattformneutral, kein Issue vor V2 darf von der Desktop-Hülle abhängen.
- **Spikes vor dem Bau.** Die vier unsicheren Teile (Zustände und Weltkalender, Erwähnungs-Erkennung, Anker-Zuordnung, Import des Reichs) werden zuerst mit echten Daten gemessen. Ergebnis ist je ein Bericht in `docs/spikes/`, der den Bau des Teils freigibt oder ändert.
- **Reines Markdown.** Dateien der Autoren bleiben lesbar, Indizes sind abgeleitet und aus den Dateien neu erzeugbar.
- **Kern kopieren, später auslagern.** Writer übernimmt die benötigten Teile aus Amiscara Edit (Dokumente, Arbeitsbereich, Vorschlagsschicht, KI-Anbieter, MCP-Server) als eigene Kopie. Ein gemeinsamer Kern entsteht erst, wenn Edit und Writer stabil sind (Entscheidung mit Termin, siehe 8).
- **Echte Testdaten.** Das Heilige Formularische Reich (9 Bände, rund 40 Almanach-Dateien) ist der Dauertest. Ein bereinigter Ausschnitt liegt als Testreihe im Repo, der volle Bestand bleibt außerhalb.
- **Keine Builds über GitHub Actions.** Prüfungen laufen lokal mit `scripts/check.sh` vor jedem PR. Workflows für Releases starten nur von Hand.
- **Fremde Produkte** werden nirgends genannt (Dateien, Issues, Kommentare, PRs, Commit-Messages).

## 2. Technik

- Rust-Workspace, Edition 2024, Workspace-Lints wie in Amiscara Edit.
- Neue Crates: `writer-model` (Typen, Front-Matter-Schema), `writer-index` (Erwähnungen, Zustände, Zeit, SQLite-Cache), `writer-check` (Prüfungen), `writer-export`, `writer-annotate`, `writer-cli`, `writer-ffi` (nur UniFFI-Hülle).
- Aus Edit kopiert: `edit-core`, `edit-markdown`, `edit-workspace`, `edit-suggest`, `edit-ai` und `edit-mcp` (vollständig, mit Rechten pro Ordner, Protokoll und Werkzeugen). Umbenannt in `writer-*`, Herkunft im Crate vermerkt.
- Mac: SwiftUI, Kern über UniFFI, Xcode-Projekt nur über xcodegen. Editor-Fläche: CodeMirror 6 als Webkomponente.
- Name und Kennungen: App "Amiscara Writer", Bundle-ID `net.staude.amiscara.writer`, URL-Schema `amiscara-writer://`, Befehl `amiscara-writer`.

## 3. Labels

Art: `feature`, `bug`, `docs`, `chore`, `spike`.
Bereich: `core`, `editor`, `apple`, `desktop`, `ai`, `mcp`, `release`, dazu für Writer `almanach`, `zeit`, `pruefen`, `annotate`, `ausgabe`.
Angelegt über `scripts/labels.sh` (wie in Edit).

## 4. Überblick

| Meilenstein | Inhalt | Ergebnis |
|---|---|---|
| M0 Spikes | Vier Untersuchungen mit echten Daten | Berichte, die den Bau freigeben |
| M1 Fundament | Gerüst, Kern, Hüllen, Reihenformat | Mac-App öffnet eine Reihe und zeigt die Gliederung |
| M2 Schreiben | Editor, Szenen, Ziele, Übersicht | Man schreibt ein Kapitel in einer Reihe |
| M3 Almanach | Feste Formulare, Verknüpfung, Erwähnungen, Import | Das Reich liegt im Almanach, Karteikarte beim Schreiben |
| M4 Zeit | Weltkalender, Verlauf, Zustände, Zeitstrahl | Stand einer Figur zum Datum, Zeitstrahl über die Reihe |
| M5 Alltagsreife | Fassungen, Einstellungen, Release | Der Maintainer schreibt damit im Alltag |
| V1.1 Prüfen | Konsistenz, Zeit, Stil, Fundliste | Prüflauf über einen Band |
| V1.2 Duden | Prüfung über die Duden-API | Rechtschreibung mit eigenem Schlüssel |
| V1.3 Annotate | Probelese-Rückweg, Quellen, Links | Anmerkungen kommen als Funde zurück |
| V1.4 KI und Agenten | Vorschläge, Aktionen, MCP, Befehl | Agenten arbeiten im Almanach mit |
| V1.5 Ausgabe | Manuskript, EPUB, PDF, Anhänge, Ketten | Fertige Bände aus der Reihe |
| V1.6 Planung | Register, Raster, Handlungsstränge | Plot-Tafel und offene Fäden |
| V2 Desktop | Windows und Linux, Karten | Plattformen und Karten |

Die ersten Meilensteine M1 bis M5 ergeben die erste nutzbare Version (MVP) mit Schreiben, Almanach und Zeitstrahl.

## 5. MVP

### M0 Spikes

Je ein Issue, Label `spike`, Bericht in `docs/spikes/`.

- Zustände und Weltkalender: Verlauf-Zeilen parsen, frei definierbaren Kalender rechnen, "Stand zum Datum" abfragen, Alter berechnen. Messung mit den Daten der Figuren im Reich.
- Erwähnungs-Erkennung: Namen und Aliase im Text finden, deutsche Beugung, Doppeldeutigkeiten ("Stempel"), Trefferquote und Fehlalarme über einen Band.
- Anker-Zuordnung für Annotate: Anmerkungen aus einem Probedruck-PDF über Anker-Karte und Zitat auf Manuskriptstellen abbilden, Quote *genau*, *verschoben*, *verwaist*.
- Import des Reichs: `Figuren.md`, `HFR-Figuren.csv` und Lexikon in feste Formulare überführen, Lücken und Aufwand sichtbar machen, Vorschlag für die Zuordnung.

**Fertig, wenn** alle vier Berichte vorliegen und der Plan für M3 und M4 danach bestätigt oder angepasst ist.

### M1 Fundament

- Workspace, `Cargo.toml`, Lints, `scripts/check.sh`, `setup.sh`, `scripts/labels.sh`, Release-Gerüst.
- Kern-Teile aus Edit als `writer-*` übernehmen, Tests laufen lassen.
- Schema für `reihe.yml`, `band.yml` und die Front Matter der Kapitel und Almanach-Einträge (`writer-model`).
- Reihenordner laden, prüfen, Fehler verständlich melden.
- UniFFI-Hülle und Mac-App-Gerüst (xcodegen), Hauptfenster mit Gliederung.
- Editor-Fläche (CodeMirror 6) als Webkomponente, Brücke zur Hülle.
- Testreihe aus dem Reich (bereinigter Ausschnitt) im Repo.
- Logo und Mac-App-Icon mit Erzeuger (`design/icon/`, `scripts/icon.sh`).

**Fertig, wenn** die Mac-App eine Reihe öffnet und die Gliederung aus Band und Kapiteln zeigt.

### M2 Schreiben

- Editor für Fließtext: Absatzsatz, Kursiv, Zitate, Fußnoten, einstellbare Typografie-Regeln.
- Szenen als Abschnitte in der Kapiteldatei, Szenenwechsel, Gliederung mit Umordnen per Ziehen (Dateinamen und Front Matter folgen).
- Werkstatt-Abschnitte und Kommentare, die nie in den Export gehen.
- Schreibmodi (Fokus, Schreibmaschine), Ziele und Statistik (Sitzung, Tag, Kapitel, Band).
- Reihenübersicht (Bände, Status, Wortzahl, Tagesziel).
- Speichern, Dateibeobachter, Konflikte beim Sync über Dateien.

**Fertig, wenn** man ein Kapitel in einer Reihe schreibt, umordnet und die Statistik stimmt.

### M3 Almanach

- Eintragstypen mit festen Formularen (Pflicht ist nur der Name, empfohlene Felder melden Lücken): Figur, Ort, Gegenstand, Gruppe, Begriff, Ereignis, Regel, Strang.
- Almanach-Bildschirm mit Liste, Suche, Filter und Formular, Verknüpfungen und Rückverweise (Wiki-Links).
- Einträge aus dem Formular anlegen und ändern.
- Erwähnungsindex (`writer-index`): Namen und Aliase erkennen, Auftritte je Band und Kapitel.
- Im Editor: Markierung erkannter Namen, Hover-Karteikarte, "Neu im Almanach anlegen" für unbekannte Namen.
- Import-Assistent: vorhandene Markdown- und CSV-Dateien zuordnen (Reich als Erstfall).
- Personenregister als Vorschau.

**Fertig, wenn** das Reich im Almanach liegt und beim Schreiben die Karteikarte der Figur erscheint.

### M4 Zeit

- Weltkalender: Monate, Wochentage, Jahreszählung, Schaltregeln, Feiertage, frei definierbar.
- Verlauf-Zeilen im Eintrag (`ab | Aussage | Wert | Quelle`), Abfrage "Stand zum Datum".
- Ereignisse mit Datum, Beteiligten und Quelle.
- Zeitstrahl mit Spuren je Figur und Strang, Umschalter erzählte Zeit und Erscheinungsreihenfolge, Sprung zur Szene.
- Karteikarte zeigt den Stand zum Datum der Szene, Alter wird berechnet.
- Figurenverlauf über die Bände.

**Fertig, wenn** Writer "Wie alt ist Bernadette in Kapitel 8?" aus den Daten beantwortet und der Zeitstrahl die Reihe zeigt.

### M5 Alltagsreife

- Schnappschüsse und benannte Fassungen, Vergleich zweier Fassungen.
- Einstellungen (Schreiben, Almanach-Typen, Ordner).
- Fehlerfälle, leere Zustände, Wiederherstellung, Leistung bei großen Reihen (8 Bände, über 1 Mio. Zeichen Almanach).
- Release: signieren, notarisieren, Sparkle-Feed, `scripts/release.sh`.
- Befehl `amiscara-writer` mit den ersten Unterbefehlen (öffnen, Export als Manuskript und E-Book). Den Erwähnungsindex baut `amiscara-writer index` neu auf (#26).

**Fertig, wenn** der Maintainer das Reich damit im Alltag pflegt.

## 6. V1

### V1.1 Prüfen

Konsistenz (Zustände, Alter, Aufträge), Zeit (Reihenfolge, Abstände), Namen und Aliase, Stilregeln aus dem Regelwerk der Reihe, Fundliste mit Annehmen, Verwerfen, "gewollt", Markierung im Text.

### V1.2 Duden

Anschluss der Duden-API mit eigenem Schlüssel im Schlüsselbund, Prüfumfang, Ausnahmeliste aus dem Almanach, Kontingentanzeige, Datenschutz-Abfrage, lokaler Grundcheck ohne Netz.

### V1.3 Annotate

Export des Probedruck-PDFs mit Anker-Karte, Import aus W3C-JSON und Markdown, Fundart "Leseranmerkung", Bündelung mehrerer Leser, Recherche-Quellen im Almanach, Links in beide Richtungen, Protokoll der Sichtung.

### V1.4 KI und Agenten

Vorschlagsschicht mit KI-Anbietern, Aktionen als Markdown-Dateien, Almanach aus Text pflegen, Regeln pro Ordner, MCP-Server und Werkzeuge, Befehl `amiscara-writer` vollständig.

### V1.5 Ausgabe

Manuskript, EPUB, Druck-PDF, Anhänge aus dem Almanach, Anbindung bestehender Ketten, Lektoratsfassung.

### V1.6 Planung

Szenenraster als Tafel, Handlungsstränge mit offenen Fäden, Register für Orte und Begriffe, Wissensstand "wer weiß wann was".

## 7. V2

Windows und Linux (Tauri 2 mit Svelte 5), Karten mit Markierungen auf Orte.

## 8. Entscheidungen mit Termin

| Frage | Bis |
|---|---|
| Gemeinsamen Kern mit Edit auslagern (neues Repo)? | Ende M5 |
| Datenschutz und Rechte für Leseranmerkungen (Daten Dritter) | vor V1.3 |
| Duden-API: Bedingungen, Kontingent, Kosten | vor V1.2 |
| Weltkalender: Syntax für eigene Kalender | nach Spike Zustände |
| Anker-Karte: Format und Versionierung mit Annotate abstimmen | vor V1.3 |

## 9. Risiken

| Bereich | Risiko | Gegenmaßnahme |
|---|---|---|
| Technik | Erwähnungs-Erkennung liefert zu viele Fehlalarme (deutsche Beugung, Alltagswörter) | Spike, Bestätigung durch den Autor, Ausnahmeliste je Reihe |
| Technik | Zustandsmodell wird zu schwer von Hand zu pflegen | Spike, Zeilenformat nah am Lesetext, Assistent beim Eintragen |
| Technik | Kopierter Kern driftet von Edit weg | Herkunft vermerken, Entscheidung zur Auslagerung mit Termin |
| Produkt | Feste Formulare passen nicht auf vorhandene Dateien | Import mit Zuordnung, Spike Import des Reichs |
| Schnittstelle | Annotate-Format ändert sich | Eigenes versioniertes Crate `writer-annotate` |
| Recht | Duden-Bedingungen oder Kontingent schränken die Prüfung ein | Klären vor V1.2, lokaler Grundcheck bleibt |
