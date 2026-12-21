# Spike: Erwähnungs-Erkennung

Stand: 2026-12-16. Issue #2, Meilenstein M0 Spikes. Werkzeug: `spikes/erwaehnungen`.

**Vorläufig:** Alle Zahlen beruhen auf einer Vergleichsliste, die ein KI-Agent erstellt hat. Die Stichprobe (100 Urteile) und ein Kapitel auf Übersehenes hat Claude, also ebenfalls eine KI, vorgesichtet; die unklaren Fälle entscheidet der Maintainer, das steht noch aus. Abschnitt "Stichprobe" wird vor dem Merge ergänzt.

## Ergebnis

Eine Erkennung aus Namen und Aliasen trägt den Erwähnungsindex (#26), aber nicht so, wie die Einträge heute aussehen und nicht ohne Bestätigung. Der Bau kann beginnen, mit diesen Änderungen:

- **Namensteile sind Pflicht.** Figuren werden fast nie mit vollem Namen genannt. Nur mit Name und Alias (S0, S1) findet die Erkennung 3,5 % der Figuren-Erwähnungen, mit Namensteilen (S2) 99,9 %.
- **Titel sind keine Namensteile.** Magister, Magistra und Doktor erzeugen in S2 1135 der 1593 Fehlalarme (71 %) und keinen einzigen Treffer. Ohne sie steigt die Genauigkeit in S2 von 49,3 % auf 77,2 %, bei gleicher Trefferquote.
- **Gleiche Namen in mehreren Einträgen brauchen eine Bestätigung.** In S2 nennen 217 Treffer mehrere Einträge, nur bei 94 ist der gemeinte dabei. Aktenberg allein (drei Figuren und ein Brettspiel tragen den Namen, die Hauptstadt wird so nicht erkannt) erzeugt 243 Fehlalarme. Von 71 Treffern in S2 meinen 27 die Hauptstadt, 41 eine Figur.
- **Zusammensetzungen nur als Vorschlag.** S3 bringt 72 Treffer mehr und 201 Fehlalarme mehr. Automatisch in den Index gehören sie nicht.
- **Ortsnamen müssen sauber im Eintrag stehen.** Orte heißen im Almanach z. B. "Aktenberg - Hauptstadt". So findet keine Stufe mehr als 5,2 % der Orts-Erwähnungen. Der Teil vor dem Strich gehört als Name oder Alias in den Eintrag.
- **Die Erwähnung im Index sollte eine Stufe tragen.** Name und Alias genau: sicher. Namensteil eines einzigen Eintrags: sicher. Mehrere Einträge oder Zusammensetzung: Vorschlag zur Bestätigung.

## Bezug

`docs/konzept.md` (Almanach, Erwähnungen) und `docs/umsetzungsplan.md` (M0, Risiko "Erwähnungs-Erkennung liefert zu viele Fehlalarme": Spike, Bestätigung durch den Autor, Ausnahmeliste je Reihe).

## Umgebung und Vorgehen

- macOS, `cargo` 1.99.1, Aufruf siehe `spikes/erwaehnungen/README.md`.
- Band: Band 1 des Reichs, 12 Kapiteldateien, 40774 Wörter gezählt. Alle 12 Dateien haben am Ende einen Abschnitt für Anmerkungen oder Werkstatt; diese 440 Zeilen sind ausgeschlossen. Wiki-Links im gezählten Text: 0.
- Almanach: Lauf von `spikes/import-reich` über den Worldbuilding-Ordner der Reihe, Stand der Dateien vom 2026-12-13, 474 Einträge. Zwei davon sind Abschnittsüberschriften der Figurendatei, die der Import für Figuren hält (Nachträge und erste Auftritte, beide mit Datum im Namen). Sie sind für die Messung entfernt, es bleiben 472. Mit genau diesen 472 Einträgen entsteht dieselbe Kandidatenliste wie beim ersten Lauf am 2026-12-01; die Vergleichsliste von damals gilt deshalb unverändert.
- Die Quellen werden nur gelesen.
- Kandidaten: jede Stelle, die S3 ohne Rücksicht auf Groß- und Kleinschreibung findet, mit allen passenden Einträgen. 2079 Kandidaten.
- Vergleichsliste: Ein KI-Agent hat jeden Kandidaten mit seiner Textumgebung beurteilt (Eintrag oder keiner, dazu die Art) und Erwähnungen ohne Kandidat nachgetragen (153). Er hat breiter gesucht als die geprüfte Erkennung und nach dem Zusammenhang geurteilt. Die Vergleichsliste nennt 1818 Erwähnungen.
- Gemessen wird jede Stufe mit Groß- und Kleinschreibung gegen die Vergleichsliste. Ein Fehlalarm ist eine falsche Zeile im Index: Nennt ein Treffer mehrere Einträge, zählt jeder nicht gemeinte einzeln.

### Urteile der Vergleichsliste

| Art | mit Eintrag | ohne Eintrag |
|---|---|---|
| Name | 1513 | 0 |
| Zusammensetzung | 79 | 50 |
| Ableitung | 6 | 1 |
| Alltagswort | 0 | 185 |
| anderer Eintrag oder nicht im Almanach | 67 | 95 |
| innerhalb einer längeren Erwähnung | 83 | 0 |

## Zahlen je Stufe

| Stufe | Treffer | Fehlalarme | Stellen mit Fehlalarm | Übersehen | Trefferquote | Genauigkeit |
|---|---|---|---|---|---|---|
| S0 Name und Alias genau | 263 | 115 | 115 | 1555 | 14,5 % | 69,6 % |
| S1 plus Endungen | 296 | 121 | 121 | 1522 | 16,3 % | 71,0 % |
| S2 plus Namensteile | 1548 | 1593 | 342 | 270 | 85,1 % | 49,3 % |
| S3 plus Zusammensetzung und Ableitung | 1620 | 1794 | 482 | 198 | 89,1 % | 47,5 % |

S2 ohne Titel als Namensteil (gerechnet: die Fehlalarme der Wortformen Magister, Magistra und Doktor abgezogen; keiner der 64 Kandidaten mit diesen Wortformen allein meint laut Vergleichsliste einen Eintrag): 1548 Treffer, 458 Fehlalarme, Genauigkeit 77,2 %.

Nur durch Zusammensetzung oder Ableitung (Unterschied S3 zu S2): 72 Treffer, 201 Fehlalarme.

## Zahlen je Typ

Erwähnungen laut Vergleichsliste: Figur 1299, Ort 154, Gruppe 107, Begriff 245, Regel 13, Ereignis 0. Gegenstand und Strang haben keine Einträge.

| Typ | Stufe | Treffer | Fehlalarme | Übersehen | Trefferquote | Genauigkeit |
|---|---|---|---|---|---|---|
| Figur | S0 | 44 | 0 | 1255 | 3,4 % | 100,0 % |
| Figur | S1 | 46 | 2 | 1253 | 3,5 % | 95,8 % |
| Figur | S2 | 1298 | 1474 | 1 | 99,9 % | 46,8 % |
| Figur | S3 | 1299 | 1573 | 0 | 100,0 % | 45,2 % |
| Ort | S0 bis S3 | 8 | 0 | 146 | 5,2 % | 100,0 % |
| Gruppe | S0 | 54 | 72 | 53 | 50,5 % | 42,9 % |
| Gruppe | S1, S2 | 64 | 74 | 43 | 59,8 % | 46,4 % |
| Gruppe | S3 | 91 | 98 | 16 | 85,0 % | 48,1 % |
| Begriff | S0 | 151 | 37 | 94 | 61,6 % | 80,3 % |
| Begriff | S1, S2 | 172 | 38 | 73 | 70,2 % | 81,9 % |
| Begriff | S3 | 216 | 116 | 29 | 88,2 % | 65,1 % |
| Regel | S0 bis S3 | 6 | 0 | 7 | 46,2 % | 100,0 % |
| Ereignis | S0 | 0 | 6 | 0 | - | 0,0 % |
| Ereignis | S1 bis S3 | 0 | 7 | 0 | - | 0,0 % |

Namensteile gibt es nur bei Figuren; für die übrigen Typen sind S1 und S2 gleich.

### Woran die Typen scheitern

- **Figur:** Die Namen im Almanach sind vollständig mit Titel ("Magister Doktor ..."), Aliase fehlen fast überall. Im Text stehen Vorname, Familienname oder Anrede mit Familienname.
- **Ort:** 21 Orte, die meisten mit einer Beschreibung im Namen ("Bescheidingen - Herzogtum", "Antragsburg - Freie Reichsstadt"). Von 146 übersehenen Orts-Erwähnungen findet nicht einmal die Kandidatensuche 103: 70 reine Ortsnamen, 26 Ableitungen wie "Bescheidinger", 7 Zusammensetzungen. Davon entfallen 102 auf Bescheidingen (53) und Antragsburg (49).
- **Gruppe und Begriff:** Ausgeschriebene Namen mit Artikel oder Beugung im Inneren ("des Obersten Reichsamts") und Kurzformen ohne Alias. Bei Begriffen sind viele Einträge zugleich Alltagswörter.
- **Ereignis:** Der Band erwähnt laut Vergleichsliste kein Ereignis des Almanachs. Alle Fehlalarme kommen von "Stempelfest", das an diesen Stellen nicht den Eintrag meint.

## Doppeldeutigkeiten

Die Beispielsätze sind für diesen Bericht neu geschrieben und stammen nicht aus dem Band.

### Titel und Anrede als Namensteil

- Gezählt: Magister 720, Magistra 220, Doktor 195 Fehlalarme in S2; 64 Stellen, an denen das Wort allein steht, keine davon meint einen Eintrag.
- Beispiel: "Der Magister reichte ihr den Antrag zurück." Gemeint ist irgendein Magister, die Erkennung nennt jede Figur mit diesem Titel.
- Behandlung: Eine Liste von Titeln und Anreden je Reihe, die nie allein als Namensteil zählen. Titel plus Familienname bleibt eine Erwähnung.

### Gleicher Name in mehreren Einträgen

- Gezählt: 217 Treffer in S2 nennen mehrere Einträge, bei 94 ist der gemeinte dabei. Häufigste Formen: Aktenberg 71, Konrad 50, Magister 40, Habenwill 15, Doktor 13, Magistra 11, Konrads 7, Reichsformulardirektion 7, Aktenbergs 2, Eberhard 1; die Titel sind oben gezählt. Im Almanach teilen sich 25 Formen mehrere Einträge, z. B. Aktenberg (drei Figuren und ein Brettspiel), Konrad (zwei Figuren), Aktenstille (Begriff und Regel), Amt der Ämter (Gruppe und Ort), RP (Reichspolizei und Reichspost).
- Sonderfall Aktenberg: Der Ort heißt im Almanach "Aktenberg - Hauptstadt" und wird deshalb nie als "Aktenberg" erkannt. Stellen, die die Stadt meinen, schreibt die Erkennung den vier anderen Einträgen zu (108 der 243 Fehlalarme); an den übrigen Stellen ist eine der Figuren gemeint, die Doppeldeutigkeit unter ihnen bleibt. Hier hilft zuerst der saubere Ortsname (siehe "Woran die Typen scheitern"), danach bleibt die Doppeldeutigkeit zwischen Ort und Figuren.
- Beispiel: "In Aktenberg regnete es seit Tagen." (der Ort) neben "Frau Aktenberg sah von der Akte auf." (eine Figur).
- Behandlung: Vorrang nach Zusammenhang, wenn er eindeutig ist (Präposition vor einem Ort, Anrede vor einer Figur, im selben Kapitel zuvor voll genannter Eintrag). Sonst Vorschlag mit allen Einträgen zur Bestätigung; die Entscheidung des Autors wird je Stelle gemerkt.

### Alltagswort als Name oder Namensteil

- Gezählt: 185 Kandidaten sind Alltagswörter. Häufig: "gefunden" (Familienname Funden), Stempel 16, Menschen 12, Mantel 12, Augen 13, "einfach" in mehreren Formen (Familienname Einfach), Drachen 3, Steuern 2.
- Beispiel: "Sie drückte den Stempel fest auf das Blatt." Gemeint ist das Werkzeug, nicht der Begriff "Stempel" im Almanach.
- Behandlung: Ausnahmeliste je Reihe ("dieses Wort nie automatisch"); Begriffe, die zugleich Alltagswörter sind, nur kleingeschrieben ausschließen oder nur als Vorschlag führen. Ableitungen aus Familiennamen ("gefunden", "einfacher") gehören nie in den Index.

### Zusammensetzungen und Ableitungen

- Gezählt: 136 Kandidaten sind Zusammensetzung oder Ableitung, 85 davon meinen einen Eintrag. S3 bringt 72 Treffer und 201 Fehlalarme. Treffer z. B. Reichsstempel, Drachenhöhle, Reichsbahn-Hauptbahnhof; Fehlalarme z. B. Stempelfels und Stempelblick (eigene Namen, die nicht im Almanach stehen), Lichtschutt-Akte und Aktenberg-Mitte (gemeint ist der Ort, erkannt werden die Figuren, 24 Fehlalarme).
- Beispiel: "Hinter dem Stempelwerk begann die Altstadt." Das Wort enthält "Stempel", meint aber ein Gebäude.
- Behandlung: Zusammensetzungen mit Bindestrich, deren Teil ein Ort ist, als Vorschlag für den Ort; alle übrigen nur auf Anfrage ("verwandte Wörter zeigen"), nicht im Index.

### Name eines Eintrags, gemeint ist etwas anderes

- Gezählt: 162 Kandidaten (67 meinen einen anderen Eintrag, 95 etwas, das nicht im Almanach steht). Häufig: Lichtschutt 34 (laut Vergleichsliste keiner der Einträge mit diesem Namen), Helga 9, Stempelfest 6.
- Beispiel: "Die Familie Krummfeder wohnte seit jeher am Markt." Steht im Almanach nur eine Figur mit dem Familiennamen Krummfeder, nennt die Erkennung sie, obwohl die Familie gemeint ist.
- Behandlung: wie bei gleichen Namen. Häufige Namen ohne passenden Eintrag deuten auf fehlende Einträge.

### Mögliche fehlende Einträge

Großgeschriebene Wörter ohne Kandidat, ohne Satzanfänge und Alltagswörter: Klementine 44, Antragsburg 37 (vorhanden, aber nur mit Beschreibung im Namen), Reichsfinanzprüferin 36. Eine Rolle wie "Reichsfinanzprüferin" taugt als Alias, wenn sie im Band nur eine Figur bezeichnet.

## Grenzen der Vergleichsliste

- Die Vergleichsliste stammt von einem KI-Agenten. Sie ist bisher nicht von einem Menschen bestätigt, eine Stichprobe hat eine KI vorgesichtet (siehe "Stichprobe"). Die Zahlen oben gelten unter dieser Einschränkung.
- Erwähnungen ohne Kandidat (153) kennt die Liste nur, soweit der Agent sie beim Lesen der Umgebungen und beim Durchsuchen nachgetragen hat. Die Stichprobe zieht nur aus den Urteilen zu Kandidaten; die Zusatzzeilen prüft sie nicht, und das gelesene Kapitel deckt nur Übersehenes auf. An ihnen hängen 103 der 146 übersehenen Orts-Erwähnungen. Erwähnungen durch Pronomen und Umschreibungen ("der alte Mann") zählen bewusst nicht als Erwähnung.
- Die Urteile hängen am Almanach: Ändert sich ein Name oder kommt ein Eintrag dazu, der an einer Stelle passt, passt die Kandidatenliste nicht mehr, und das Werkzeug bricht ab, bis Kandidaten und Urteile nachgezogen sind.

## Stichprobe

Gezogen mit Seed 20261201: 100 Urteile und Kapitel 7 zum Lesen auf Übersehenes. In Kapitel 7 nennt die Vergleichsliste 126 Erwähnungen.

Wer gesichtet hat: Nach der Entscheidung des Maintainers vom 2026-12-21 sichtet Claude (KI) die Stichprobe und das Kapitel vor, mit dem Zusammenhang im Text und dem Almanach; der Maintainer entscheidet nur die unklaren Fälle. Die übrigen Urteile hat kein Mensch geprüft. Claude sah dabei das Urteil der Vergleichsliste, die Prüfung ist also nicht blind, und eine KI prüft hier die Arbeit einer KI: Gemeinsame Fehler können unentdeckt bleiben.

Die Vorsichtung ist erledigt, die Entscheidung der unklaren Fälle steht aus. Das Ergebnis (Fehlerquote der Urteile, Anteil übersehener Erwähnungen im Kapitel) folgt danach mit `messen` ohne `--vorlaeufig`.

## Ort der Ausgabe

Kandidaten, Vergleichsliste, Stichprobe und Auswertung enthalten Text aus dem Band und liegen nur lokal unter `~/Library/Application Support/net.staude.amiscara.writer/spikes/erwaehnungen/` auf dem Mac des Autors, nicht im Repo. Der Ordner übersteht das Aufräumen des Worktrees. Der Almanach für den Lauf wird aus dem Worldbuilding-Ordner neu erzeugt (`spikes/import-reich`, siehe README des Spikes); die beiden Überschriften-Figuren sind danach zu entfernen.

Dieser Bericht enthält nur Zahlen, Namen und Wortformen. Er ist mit `pruefe-text` gegen den Band geprüft: keine Folge von sechs Wörtern aus dem Band.

## Empfehlungen

### #26 Erwähnungsindex

- Namensformen je Eintrag: Name, Aliase, bei Figuren Vorname und Familienname einzeln (Partikel wie "von" und "zu" abtrennen), Endungen wie in S1. Titel und Anreden aus einer Liste je Reihe nie allein.
- Jede Erwähnung trägt ihre Sicherheit: genau (Name, Alias), Namensteil eines einzigen Eintrags, mehrdeutig, Zusammensetzung. Nur die ersten beiden gehen ohne Bestätigung in den Index.
- Mehrdeutige Stellen mit allen Einträgen als Vorschlag; die Bestätigung des Autors wird je Stelle gespeichert und übersteht Änderungen im Text, solange die Stelle zu finden ist.
- Ausnahmeliste je Reihe für Wörter, die nie oder nur bestätigt als Erwähnung gelten (Stempel, Menschen, Mantel).
- Zusammensetzungen nicht im Index, nur als Hilfe beim Suchen.
- Abschnitte für Anmerkungen und Werkstatt am Kapitelende und Kommentare nicht mitzählen. Dafür gibt es im Kern schon die Regel `writer_model::workshop` (`manuscript_text`, `read_workshop`; `docs/format.md`, Abschnitt "Werkstatt und Kommentare"); der Index nutzt sie und baut keine eigene. Der Spike hat sie vereinfacht nachgebaut: Er achtet auf Groß- und Kleinschreibung der Überschrift und kennt keine Kommentare. In Band 1 kommen keine Kommentare vor.
- Prüfmenge für die Tests: neu geschriebene Sätze zu jeder Art oben, nicht der Band.

### Almanach und Import (#29 Importassistent)

Der Importassistent ist inzwischen gebaut. Er kann den Zusatz nach dem Strich in ein Feld legen (`docs/format.md`, Abschnitt "Import"); die Punkte gelten für die Zuordnung beim Import des Reichs und für `spikes/import-reich`, aus dem der Almanach dieser Messung stammt.

- Orte: Beschreibung nach dem Strich nicht in den Namen, sondern in ein eigenes Feld; der reine Ortsname wird Name oder Alias.
- Figuren: Rufnamen und Rollen als Aliase anbieten, wenn sie im Band nur eine Figur bezeichnen.
- Der Import erkennt neue Abschnittsüberschriften der Figurendatei (mit Datum) als Figuren. Ein künftiger Import muss Überschriften ohne Figurenprofil melden statt sie anzulegen.

### #25 Wiki-Links und #13 Testreihe

- Band 1 enthält keine Wiki-Links im Text; Erwähnungen entstehen dort nur aus der Erkennung. Verknüpfung und Erwähnung bleiben getrennte Quellen der Rückverweise.
- Eine Testreihe zur Erkennung braucht die Fälle oben: Titel allein, gleicher Familienname bei Ort und Figur, Alltagswort als Begriff, Zusammensetzung mit Bindestrich, Anmerkungen am Kapitelende.

## Grenzen des Spikes

- Gemessen an einem Band. Spätere Bände haben mehr Figuren und damit mehr gleiche Namen.
- Die Erkennung kennt keine Satzstruktur. Pronomen, Umschreibungen und Anreden ohne Namen bleiben außen vor.
- Die Zahl "S2 ohne Titel" ist aus der Messung abgeleitet, nicht in einem eigenen Lauf gemessen.
- Gelesen wurde der Worldbuilding-Ordner im Stand vom 2026-12-13 und der Band, der seit dem ersten Lauf unverändert ist. Die Urteile stammen vom 2026-12-01 und passen zur selben Kandidatenliste.
