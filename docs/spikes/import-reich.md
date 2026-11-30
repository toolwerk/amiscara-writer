# Spike: Import des Reichs in feste Formulare

Stand: 2026-11-30. Issue #4, Meilenstein M0 Spikes. Werkzeug: `spikes/import-reich`.

## Ergebnis

Die drei Dateien lassen sich vollständig in feste Formulare überführen. Der Bau des Almanachs kann beginnen, mit diesen Anpassungen:

- Als Pflichtfeld trägt nur der Name. Jedes weitere Feld, das heute Pflicht wäre, erzeugt Lücken in zweistelliger Zahl (Geburtsdatum bei 70 von 91 Figuren).
- Die Figurendatei ist die Hauptquelle. Die CSV ist eine abgeleitete Kopie und hat im Lauf kein einziges Feld und keinen Text ergänzt.
- Aus dem Lexikon entstehen die meisten Einträge, aber ohne Formularfelder: Name, Kürzel und Freitext. 72 von 380 brauchen eine Entscheidung zum Typ.
- Für Gegenstand und Strang liefern die drei Dateien keinen einzigen Eintrag, für Ereignis fünf.
- Das Werkzeug findet Widersprüche nur zwischen Feldern und festen Angaben. Widersprüche im Fließtext bleiben unentdeckt.

## Bezug

`docs/konzept.md` (Abschnitte "Was das Heilige Formularische Reich zeigt", "Datenmodell", Entscheidungen 4 und 5) und `docs/umsetzungsplan.md` (M0, M3). Der Spike verwendet die acht Typen aus dem Umsetzungsplan. Konzept-Entscheidung 4 nennt sechs; ohne Begriff und Regel ließe sich der größte Teil des Lexikons nicht zuordnen.

## Umgebung und Vorgehen

- macOS, `cargo` 1.99.1, Aufruf siehe `spikes/import-reich/README.md`.
- Importiert: Figurendatei (1147 Zeilen), Figuren-CSV (49 Datenzeilen, 9 Spalten), Lexikon (1366 Zeilen).
- Nur zum Abgleich gelesen: das Planungsdokument zum Buchprogramm und die Datenbank-Ausfuhr des früheren Schreibprogramms. Dabei wurden 49 Angaben zu Alter oder Geburt geprüft (12 und 37).
- Die Quellen werden nur gelesen. Der umgewandelte Almanach (471 Dateien) liegt in einem Ordner, den git ignoriert.
- Geprüft am Lauf: Die Zahl der Einträge je Quelle wird unabhängig vom Zerleger aus den Rohzeilen gezählt und stimmt mit "umgewandelt plus nicht übernommen" überein. In Figurendatei und Lexikon ist jede Zeile mit Inhalt einem Eintrag, dem Abgleich, den nicht übernommenen Punkten oder einem Textblock zugeordnet. Das Front Matter aller 471 Dateien lässt sich als YAML lesen. Alle 706 Zeilen Freitext stehen wortgleich in den Quellen.

## Quellen in Zahlen

| Quelle | Einträge | umgewandelt | nicht übernommen | Textblöcke ohne Eintrag |
|---|---|---|---|---|
| Figurendatei | 91 | 91 | 0 | 1 |
| Figuren-CSV | 49 | 49 (alle zu vorhandenen Figuren) | 0 | 0 |
| Lexikon | 405 | 380 | 25 | 6 |

- Figurendatei: 75 Figuren mit eigener Überschrift, 16 aus zwei Sammelabsätzen (Stand "entwurf").
- Nicht übernommen im Lexikon: 18 Punkte der Figuren-Schnellreferenz (nur Abgleich) und 7 offene Punkte (Notizen, keine Einträge).
- Die Textblöcke sind Vorbemerkungen zu Dateien und Abschnitten.

### Einträge je Typ

| Typ | Einträge | Herkunft |
|---|---|---|
| Figur | 91 | Figurendatei, ergänzt aus der CSV |
| Ort | 21 | Lexikon |
| Gegenstand | 0 | keine Quelle |
| Gruppe | 127 | Lexikon |
| Begriff | 199 | Lexikon |
| Ereignis | 5 | Lexikon |
| Regel | 28 | Lexikon |
| Strang | 0 | keine Quelle |

## Vorschlag für die Zuordnung

### Figurendatei

| In der Quelle | Formular | Anzahl |
|---|---|---|
| Überschrift, Teil vor dem Strich | `name` | 75 |
| Überschrift, Teil nach dem Strich oder Komma in der Klammer | `rolle` | 59 |
| Überschrift, "geb." hinter dem Namen | `geburtsname` | 1 |
| Überschrift, Lebensdaten, Geburts- oder Todesjahr in Klammern | `geburt`, `tod` | 9 |
| Übergeordnete Überschrift | `quelle_abschnitt` | alle |
| Feld Rasse | `art` | 65 |
| Feld Beruf | `beruf` | 63 |
| Feld Wohnort | `wohnort` | 46 |
| Feld Herkunft | `herkunft` | 2 |
| Feld Alter (51) oder Alter in der Überschrift (4); steht beides da, zusätzlich `alter_ueberschrift` | `alter_angabe` im Wortlaut, daraus `geburt` | 55 |
| Feld "Rolle in Buch N" | Zeile unter `## Verlauf`, Zeitpunkt `Buch N` | 50 Zeilen bei 42 Figuren |
| Fetter Name im Sammelabsatz | eigene Figur, Absatzteil als Freitext | 16 |
| alle übrigen Felder und Fließtext | Freitext, wortgleich | alle |

125 Feldzeilen mit 41 verschiedenen Namen haben keinen Platz im Formular. Häufiger als einmal:

| Feld | Anzahl | Vorschlag |
|---|---|---|
| Eigenarten | 52 | eigenes Formularfeld, Nachbar von Aussehen und Stimme |
| Familie | 8 | Beziehungen |
| Status | 7 | `tod` bzw. Verlaufszeile |
| Hintergrund | 6 | Freitext |
| Motivation | 6 | Freitext |
| Besonderheit | 5 | Freitext |
| Entwicklung | 4 | Verlauf (von Hand) |
| Aussehen im Bild | 2 | Aussehen |
| Vermächtnis | 2 | Freitext |
| Rolle in der Geschichte | 2 | Freitext |

Die restlichen 31 Namen kommen je einmal vor und bleiben Freitext.

### Figuren-CSV

| Spalte | gefüllt | Ziel | Befund |
|---|---|---|---|
| Namen | 49 | Zuordnung zur Figur | alle 49 passen, keine Abweichung |
| Typ | 49 | `art` | keine Abweichung zum Feld Rasse |
| Alter | 36 | `alter_angabe`, `geburt` | 33 gleich, 1 anders formuliert, 2 Zellen mit angehängtem Fließtext |
| Ziele_und_Motivation | 6 | Freitext | steht schon in der Figurendatei |
| Eigenschaften | 36 | Freitext | steht schon in der Figurendatei |
| Geschichte | 47 | Freitext | 46 stehen schon dort, 1 weicht ab |
| Entwicklung | 4 | Freitext | steht schon in der Figurendatei |
| Aussehen | 0 | Aussehen | leer |
| Konflikt | 43 | `rolle` | keine Abweichung zur Überschrift |

26 der 75 Figuren mit eigener Überschrift und alle 16 Figuren aus Sammelabsätzen fehlen in der CSV.

### Lexikon

| Kategorie | Typ | Einträge | Merker |
|---|---|---|---|
| Ämter und Behörden | Gruppe | 120 | |
| Formulare und Aktenzeichen | Begriff | 31 | |
| Gesetze und Verordnungen | Regel | 16 | |
| Orte und Geografie | Ort | 21 | |
| Völker und Wesen | Begriff | 18 | |
| Magie | Regel | 12 | |
| Religion und Kulte | Gruppe | 7 | |
| Wirtschaft | Begriff | 15 | |
| Begriffe und Fachsprache | Begriff | 34 | |
| Kultur und Volksüberlieferung | Begriff | 14 | |
| Reichsenergiewesen | Begriff | 15 | |
| Reichsfeiertage und Termine | Ereignis | 5 | `kalender` |
| Abschnitte zur Welt einzelner Bücher (3) | Begriff | 37 | `typ_pruefen` |
| Nachtragsabschnitt | Begriff | 35 | `typ_pruefen` |
| Figuren-Schnellreferenz | nur Abgleich | 18 | nicht übernommen |
| Offene Punkte | keiner | 7 | nicht übernommen |

- Ein Kürzel vor der Überschrift oder in Klammern wird Alias (85 Einträge). Eine Reihe von Kürzeln vor einer Überschrift ergibt mehrere Aliase.
- Im Nachtragsabschnitt ist jeder Absatz mit fettem Anfang ein eigener Eintrag.
- Die abgesetzten Abschnitte mischen Orte, Personen, Gruppen, Regeln und Ereignisse. Eine Zuordnung nach Kategorie reicht dort nicht.

## Pflichtfelder je Typ

Füllgrad nach dem Import. "Pflicht" ist der Vorschlag für #8.

| Typ | Feld | gefüllt | Vorschlag |
|---|---|---|---|
| Figur | `name` | 91 von 91 | Pflicht |
| Figur | `art` | 65 von 91 (65 von 75 mit Überschrift) | empfohlen, Lücke anzeigen |
| Figur | `beruf` | 63 von 91 | empfohlen |
| Figur | `rolle` | 59 von 91 | optional |
| Figur | `alter_angabe` | 55 von 91 | optional, Übergang bis zum Geburtsdatum |
| Figur | `wohnort` | 46 von 91 | optional |
| Figur | `geburt` | 21 von 91 (1 mit Tag) | empfohlen, ungefähre Angaben zulassen |
| Figur | `herkunft` | 2 von 91 | optional |
| Ort | `name` | 21 von 21 | Pflicht |
| Ort | übergeordneter Ort | 0 von 21 | optional, von Hand |
| Ort | Art des Orts | nur als Zusatz der Überschrift (8 von 21) | optional |
| Gruppe | `name` | 127 von 127 | Pflicht |
| Gruppe | Kürzel | 34 von 127 | optional |
| Gruppe | Sitz | 5 von 127 im Fließtext erkennbar benannt | optional |
| Begriff | `name` | 199 von 199 | Pflicht |
| Regel | `name` | 28 von 28 | Pflicht |
| Regel | Jahr | 2 von 28 im Text | optional |
| Ereignis | `name` | 5 von 5 | Pflicht |
| Ereignis | Datum | 3 von 5 mit Tag und Monat in der Überschrift | optional, solange Regeln und "veränderlich" nicht darstellbar sind |
| Gegenstand, Strang | alle | keine Daten | an anderen Quellen prüfen |

## Lücken

| Alter und Geburt der 91 Figuren | Anzahl |
|---|---|
| Geburtsdatum mit Tag | 1 |
| nur Geburtsjahr | 20 |
| kein Geburtsdatum, Alter mit Bezugsjahr | 18 |
| kein Geburtsdatum, Alter ohne Bezugsjahr | 23 |
| keine Altersangabe | 29 |

- Ein Alter ohne Bezugsjahr lässt sich nicht in ein Geburtsdatum umrechnen. Beispiel: Brunhilde. Teils steht daneben nur eine Buchnummer.
- Ohne `art` sind 26 Figuren (die 16 aus Sammelabsätzen und die 10 aus dem Abschnitt mit reinem Fließtext), ohne `beruf` 28, ohne `wohnort` 45.
- 6 Figuren aus Sammelabsätzen haben keinen Eigennamen, nur eine Beschreibung.
- 4 Einträge meinen mehrere Figuren: 1 Überschrift mit zwei Figuren und 3 Einträge aus Sammelabsätzen (Paare und Gruppen).
- Für 2 Figuren ohne Altersangabe in Feld oder Überschrift nennt eine andere Quelle ein Alter, das nicht ins Formular kommt: Fafnir (Figuren-Schnellreferenz) und Eisenmut (Planungsdokument).
- 5 Punkte der Figuren-Schnellreferenz treffen keine Figur. 4 davon haben kein Profil (3 Personen und 1 Adelshaus) und gingen bei einem reinen Import verloren. 1 meint eine vorhandene Figur unter anderem Namen.
- Die Beschreibungen unter den Unterüberschriften der Schnellreferenz werden nicht übernommen, auch die zu vorhandenen Figuren. Ob sie mehr enthalten als die Figurendatei, ist vor einem echten Import zu prüfen.
- Gegenstände und weitere Orte führt die Datenbank-Ausfuhr in eigenen Listen (laut ihrem Kopf 14 Gegenstände und 26 Orte). Sie wurden nicht importiert.

## Widersprüche

### Vom Werkzeug gefunden

| Figur | Gegenstand | Quellen |
|---|---|---|
| Bernadette | Geburtsdatum | Figurendatei: geboren am 7. Mai 1991, 35 Jahre in Buch 1. Planungsdokument zum Buchprogramm: geboren 1994, 31 Jahre. CSV und Datenbank-Ausfuhr folgen der Figurendatei. |
| Lassgrund | Jahr des Amtsantritts | Figurendatei: 2026. CSV (Spalte Geschichte): 2025. |

Den alten Wert zu Bernadette nennt außerhalb der gelesenen Dateien auch ein Konsistenzprotokoll (von Hand nachgesehen).

### Abweichungen, bei denen der Zeitpunkt offen ist

| Figur | Figurendatei | Andere Quelle | Einschätzung |
|---|---|---|---|
| Brunhilde | 53 Jahre | Figuren-Schnellreferenz: 52 | prüfen |
| Brunhilde | 53 Jahre | Planungsdokument, späteres Buch: 54 | vermutlich Zeitverlauf |
| Adalbert | 88 Jahre | Figuren-Schnellreferenz: 67 | Widerspruch wahrscheinlich |
| Reinmar | 65 Jahre, Stand Buch 7 | Figuren-Schnellreferenz: 47 | vermutlich Zeitverlauf |

Dazu führt ein Verweis der Schnellreferenz auf eine Überschrift, die es nicht gibt.

### Beim Lesen aufgefallen, vom Werkzeug nicht erkannt

- Hildegunde: Figurendatei und Lexikon nennen eine verschiedene Zahl von Berufsjahren (41 und 42) und ein anderes Amt.
- Brunhilde: Zwei Angaben im Fließtext der Figurendatei ergeben rechnerisch verschiedene Geburtsjahre (etwa 1971 und 1973).

Das ist die Grenze eines Imports ohne Prüflauf. Solche Brüche gehören zu V1.1 Prüfen.

## Nacharbeit

| Art | Anzahl |
|---|---|
| Widersprüche entscheiden | 2 |
| Abweichungen und von Hand gefundene Brüche prüfen | 6 |
| Geburtsdatum festlegen | 70 Figuren |
| `art` nachtragen | 26 Figuren |
| `beruf` nachtragen | 28 Figuren |
| Entwürfe ausarbeiten oder verwerfen (davon 6 ohne Eigennamen) | 16 Figuren |
| Einträge mit mehreren Figuren aufteilen oder als Gruppe führen | 4 |
| Profil für Einträge anlegen, die nur in der Schnellreferenz stehen | 4 |
| Typ festlegen (`typ_pruefen`) | 72 Einträge |
| Zusatz aus der Überschrift vom Namen trennen (5 Begriffe, 8 Orte, 1 Gruppe) | 14 Einträge |
| Namensgleiche Lexikoneinträge zusammenführen oder unterscheiden (1 Fall: gleiches Kürzel) | 4 |
| Figur, die zugleich Lexikoneintrag ist, zusammenführen oder bewusst trennen | 3 |
| Wiki-Links ohne passenden Eintrag reparieren | 10 von 60 |
| Feldwerte mit Zeitangabe in Verlaufszeilen umwandeln (33 Beruf, 4 Wohnort, 2 Art) | 39 |
| Übernommene Verlaufszeilen kürzen und prüfen | 50 |
| Felder ohne Formularplatz entscheiden | 41 Namen, 125 Zeilen |

Von den 60 Wiki-Links treffen 32 einen Eintrag, 18 zeigen auf Dateien außerhalb des Imports und 10 laufen ins Leere. Ursachen sind Zusätze in der Überschrift, abweichende Wortformen, Verweise auf eine ganze Datei oder Kategorie und Ziele, die es nicht als Eintrag gibt oder die nur in der Schnellreferenz stehen.

Die Datei `auswertung.md` im Ausgabeordner nennt jeden Fall mit Fundstelle.

## Empfehlungen

### #8 Schema für Front Matter

- Pflicht je Typ nur `name` (der Typ folgt aus `typ`). Empfohlene Felder zeigen eine Lücke an, ohne das Laden zu verhindern.
- `geburt` nimmt Datum oder Jahr und ein Kennzeichen "ungefähr". Daneben bleibt ein Feld für die Altersangabe im Wortlaut.
- Vorsehen: `aliase`, `rolle`, `tod`, `quelle`, `stand` (mindestens `entwurf` und `importiert`), `typ_pruefen`, `kategorie`, bei Ort ein Zusatz zur Art, bei Ereignis ein Datum, das auch "veränderlich" oder eine Regel sein kann.
- Eigenarten als Formularfeld aufnehmen; mehrzeilige Prosa gehört in den Freitext oder in benannte Abschnitte, nicht ins Front Matter.
- Namensgleichheit über Typen hinweg zulassen, Kennungen je Typ eindeutig machen.
- Den Ordner für Begriffe festlegen (Datenmodell im Konzept: `lexikon/`, Spike: `begriffe/`) und Konzept-Entscheidung 4 an die acht Typen angleichen.

### #13 Testreihe

- Erfundene oder freigegebene Ausschnitte verwenden, die diese Fälle abdecken: Überschrift mit Rolle und Lebensdaten, Sammelabsatz, Doppel-Überschrift, Feld mit Zeitangabe, "Rolle in Buch N", mehrzeilige CSV-Zelle, Zelle mit angehängtem Text, Widerspruch zwischen zwei Quellen, Namensgleichheit, Wiki-Link ohne Ziel.
- Der Ausgabeordner des Spikes ist keine Vorlage für die Testreihe, er enthält die Texte vollständig.

### #29 Importassistent

- Zuordnung auf drei Ebenen anbieten: Abschnitt zu Typ, Feldname zu Formularfeld, CSV-Spalte zu Formularfeld.
- Vorschau mit Zahlen je Quelle: Einträge, nicht Übernommenes, Zeilen ohne Zuordnung. Letztere müssen null sein.
- Eine abgeleitete Kopie erkennen (alle Texte schon vorhanden) und als solche melden.
- Nie überschreiben; jeden Widerspruch mit beiden Quellen und Fundstelle zeigen.
- Sammelabsätze als Entwürfe vorschlagen, nicht stillschweigend anlegen.
- Wiki-Links beim Import auf die neuen Einträge umschreiben oder als offene Liste führen.
- Verweislisten wie die Schnellreferenz prüfen und Einträge ohne Profil anbieten.

### #1 Zustände und Weltkalender

- Die 50 Zeilen aus "Rolle in Buch N" sind echtes Material für den Verlauf. Ihr Zeitpunkt ist ein Buch, kein Datum: `ab` muss beides tragen oder auf ein Datum je Buch abbilden.
- Die Werte sind ganze Absätze. Die Syntax braucht eine Regel für lange Werte und für das Trennzeichen `|` im Wert (Wiki-Links können es enthalten; in diesen 50 Zeilen kam es nicht vor).
- Das Issue nennt vier Spalten (`ab | Aussage | Wert | Quelle`), das Konzept zeigt drei. Der Spike schreibt drei; die Quelle fehlt noch.
- Testfälle: Alter mit Bezugsjahr, ohne Bezugsjahr, mit mehreren Zeitpunkten, ungefähres Geburtsjahr, biologisches und kalendarisches Alter.
- 39 Feldwerte tragen eine Zeitangabe im selben Satz und eignen sich als Prüfmenge für das Umschreiben von Hand.

## Grenzen des Spikes

- Namen werden nur in ihrer vollen Schreibweise (mit und ohne Titel) in den Vergleichsdateien gefunden. Andere Schreibweisen und Vornamen allein bleiben unbemerkt.
- Alter und Geburt werden nur aus Feldern, Überschriften und der Angabe direkt hinter einem Namen gelesen, nicht aus dem Fließtext.
- Eine Figur, die auch im Lexikon steht, wird nur am Namen erkannt (voll oder als längere Kurzform vom Anfang).
- Mehrere Figuren in einem Eintrag werden nur am Namen erkannt ("und", "Ehepaar", "die beiden", "die zwei", "die drei"). Die 4 Fälle sind von Hand gegen die Namen der Einträge geprüft, andere Formen blieben in neuen Daten unbemerkt.
- In der Figuren-Schnellreferenz werden nur Alterswerte verglichen, keine Geburtsangaben.
- Die Zahlen zu Sitz, Jahr und Datum beruhen auf einfachen Textmustern.
- Gelesen wurde der Stand der Dateien am 2026-11-30.
