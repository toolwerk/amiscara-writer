# Amiscara Writer - Konzept (Entwurf 0.1)

Stand: 2026-11-21. Ideenphase, nichts ist entschieden. Offene Punkte stehen am Ende.

## Ziel

Amiscara Writer ist ein Schreibwerkzeug für Autoren, die Bücher und Buchreihen schreiben. Es ist nicht Amiscara Edit mit anderem Namen: Edit ist ein Markdown-Editor für Entwickler, Writer denkt in Büchern, Kapiteln, Szenen, Figuren, Orten und Zeit.

Der Kern ist die **Reihe**. Ein Roman besteht aus Kapiteln, eine Reihe aus mehreren Romanen, die sich eine Welt, Figuren und eine Chronologie teilen. Diese gemeinsame Ebene (der "Almanach") ist bandübergreifend und gehört der Reihe, nicht einem Band.

Intern bleibt alles reines Markdown im Dateisystem. Wie die anderen Amiscara-Werkzeuge hat Writer einen MCP-Server, einen Befehl und KI-Vorschläge, die man im Text annimmt oder ablehnt.

## Abgrenzung

| | Amiscara Edit | Amiscara Writer |
|---|---|---|
| Zielgruppe | Entwickler, Technik-Autoren | Romanautoren, Buchreihen |
| Einheit | Datei, Ordner | Reihe, Band, Kapitel, Szene |
| Zusatzwissen | Front Matter, Links | Figuren, Orte, Gegenstände, Zeit, Handlungsstränge |
| Prüfung | Rechtschreibung | Duden-Prüfung, Konsistenz über Bände, Stil, Lesbarkeit, Leseranmerkungen |
| Ausgabe | HTML, PDF | Manuskript, E-Book, Druck-PDF |

Gemeinsam genutzt werden sollen der Rust-Kern für Markdown, Arbeitsbereich, Vorschlagsschicht, KI-Anbieter und MCP-Gerüst. Writer baut darauf auf und fügt ein Fachmodell hinzu. Ob Writer ein eigenes Programm oder ein Modus von Edit wird, ist offen (Entscheidung 1).

## Was das Heilige Formularische Reich zeigt

Das Reich ist der Prüfstein. Aus dem Vault und dem Repo lässt sich ablesen, was ein Autor dort heute von Hand pflegt:

- **Worldbuilding in rund 40 Dateien**: Hauptdokument, Lexikon (ca. 115 KB), Figuren (ca. 120 KB), Gesetzeszitate, Module je Themenfeld (Energie, Medizin, Verkehr, Hexenwesen ...), Lieder und Volksüberlieferung, popkulturelle Anspielungen, Design-System. Alles frei geschriebenes Markdown, verbunden über Wiki-Links.
- **Figuren doppelt geführt**: als Prosa in `Figuren.md`, als Tabelle in `HFR-Figuren.csv`, dazu eine Datenbank für ein früher genutztes Schreibprogramm. Drei Quellen derselben Wahrheit.
- **Ein echter Widerspruch**: Bernadette von Aktenberg ist im Buchprogramm 31 und 1994 geboren, in der Figurendatei 35 und am 7. Mai 1991 geboren. Genau solche Brüche soll Writer finden, bevor sie im Druck stehen. Für die Bücher gibt es dafür heute handgeschriebene "Konsistenz-Check Buch 3 zu Buch 4"-Protokolle.
- **Pro Band**: Szenenraster (Kapitel, Zusammenfassung, Szenen, Konfliktlinie, Stilnotizen, Marker für Fußnote und Cameo), Manuskript-Dateien mit Front Matter, Bilder, Umschlag, Probedruck.
- **Figuren über Bände**: Bernadette ist in Band 1 POV und wird in Band 4 Widerstandskämpferin, Finn und Brunhilde tragen Band 2. Jede Figur hat eine Entwicklung über die Reihe.
- **Zeit**: Band 1 spielt 2026, Band 2 im April 2027 (zehn Monate danach), Band 4 2029, dazu Vergangenheits-Bücher (V9). Die Reihenfolge des Erscheinens ist nicht die Reihenfolge der erzählten Zeit.
- **Stimme**: Voice-Sheets je Figur (Satzbau, Lieblingswendungen, Vermeidetes, Anrede), ein Stilregelwerk, ein Lektorat-Regelwerk, Anti-Tropes.
- **Werkstatt im Text**: Abschnitt `## Werkstatt` am Ende eines Kapitels, der nicht in den Druck geht.

Writer soll all das als erste Klasse kennen, statt es als lose Notizen zu behandeln.

## Datenmodell

Alles liegt als Markdown mit Front Matter in einem Reihenordner. Schema je Typ, Verknüpfung über Kennungen und Wiki-Links. Die Felder aller Dateien beschreibt [`format.md`](format.md).

```
reihe/
  reihe.yml                 Titel, Sprache, Stil, Erzählzeit-Kalender
  almanach/
    figuren/bernadette.md
    orte/aktenberg.md
    gegenstaende/ring.md
    gruppen/reichsfinanzamt.md
    regeln/magiesystem.md   Regeln der Welt, Gesetze, Logik
    lexikon/…               Begriffe, Ämter, Kürzel
    zeit/kalender.md        Zeitrechnung (zum Beispiel "n.A.")
    ereignisse/…            Ereignisse mit Datum
    straenge/…              Handlungsstränge über Bände
  baende/
    01-steuerpruefung/
      band.yml              Titel, Status, Erzählzeitraum, Ziel-Umfang
      raster.md             Szenenraster
      manuskript/
        00-prolog.md
        01-kapitel.md       Szenen als Abschnitte oder eigene Dateien
      werkstatt/            Notizen, Lektoratsprotokolle
        konflikte/          Fassungen, die Writer bei einem Konflikt beiseitelegt
  ausgabe/                  Vorlagen für Export
  fassungen/                Schnappschüsse und benannte Fassungen, je ein Ordner mit Kopien
```

### Eintragstypen

- **Figur**: Name, Aliase, Rolle, Geburt (als Datum im Weltkalender), Eigenschaften, Aussehen, Stimme (Voice-Sheet), Beziehungen (zu anderen Figuren mit Art und Zeitraum), Entwicklung als Zustände pro Band.
- **Ort**: Hierarchie (Kontinent, Region, Stadt, Gebäude), Karte optional, Zustände über die Zeit.
- **Gegenstand, Gruppe, Begriff**: ähnlich, mit Besitzern und Mitgliedern über die Zeit.
- **Ereignis**: Datum oder Zeitraum, Beteiligte, Ort, Quelle (in welchem Band und Kapitel erzählt oder erwähnt).
- **Regel**: Regeln der Welt, Gesetze und Logik, mit dem Zeitpunkt, ab dem sie gelten.
- **Strang**: ein Handlungsfaden über mehrere Bände, mit Aufhängern, Hinweisen und Auflösung.
- **Szene**: Kapitel, POV-Figur, Ort, Erzählzeit, Beteiligte, Funktion, Stand (Skizze, Rohfassung, überarbeitet, final).

Jeder Almanach-Eintrag hat unter dem Front Matter einen Freitext. Aussehen, Stimme und Eigenarten einer Figur und bei allen Typen der Verlauf stehen darin als benannte Abschnitte.

### Der Kernbegriff: Zustand über Zeit

Eine Figur "ist" nicht 35. Sie hat in einem Weltkalender ein Geburtsdatum, und das Alter ergibt sich aus dem Datum einer Szene. Ebenso Beruf, Besitz, Wohnort, Beziehung, Wissen: jede Aussage über eine Figur gilt ab einem Zeitpunkt (oder in einem Band) und kann sich ändern. Dadurch kann Writer beantworten: "Was weiß Brunhilde am Ende von Band 3 über die Aktenlöschung?" und "Wie alt ist Bernadette in Kapitel 8?".

Technisch: Aussagen als Zeilen mit `ab:`/`bis:` im Front Matter oder in einem Abschnitt der Figurendatei, die der Kern in eine Abfragetabelle liest. Die Datei bleibt lesbar und von Hand editierbar.

### Erwähnungen

Writer erkennt Namen und Aliase im Manuskript (Wortliste aus dem Almanach) und führt einen Index: wo kommt wer vor, wann zum ersten Mal, wann zuletzt. Das ist die Grundlage für Personenregister, Cameo-Planung und Konsistenzprüfung. Eindeutige Treffer zählen von selbst: bei über tausend Figuren-Erwähnungen je Band wäre es nicht zu leisten, jede zu bestätigen (`docs/spikes/erwaehnungen.md`). Mehrdeutige Namen und Namen in Wörtern mit Bindestrich sind Vorschläge, die der Autor bestätigt (#339). Wörter wie "Stempel" nimmt eine Ausnahmeliste je Reihe aus. Regeln: `docs/format.md`, Abschnitt "Erwähnungen".

## Funktionen

### 1. Schreiben

- Editor mit Fokus auf Fließtext: Absatzsatz, Kapitel- und Szenenwechsel, Fußnoten, Kursiv, Zitate, Gedankenstrich-Regeln einstellbar.
- Gliederung links als Baum aus Reihe, Band, Kapitel, Szene mit Umordnen per Ziehen (ändert Dateinamen und Front Matter).
- Schreibmodi: Fokus, Schreibmaschine, Absatz- oder Satz-Hervorhebung.
- Ziele und Statistik: Wörter pro Sitzung, Tag, Kapitel, Band, Ziel-Umfang, Verlauf.
- Werkstatt-Abschnitte und Kommentare, die nie in den Export gehen.
- Schnellsuche und Sprung in den Almanach per Tastenkürzel, ohne den Text zu verlassen; Hover zeigt die Karteikarte einer Figur.

### 2. Almanach (Worldbuilding)

- Eintragstypen wie oben, feste Formulare (Pflicht ist nur der Name, fehlende empfohlene Felder meldet Writer als Lücke), dazu ein Freitextfeld für Prosa.
- Verknüpfungen und Rückverweise: "Wo wird dieser Ort erwähnt?".
- Module: ein Eintrag kann zu einem Themenmodul gehören (Energie, Medizin, Verkehr), wie die Module im Reich.
- Weltkalender mit eigener Zeitrechnung, Wochentagen, Monaten, Feiertagen.
- Karten: Bild mit Markierungen, die auf Orte verweisen (später).
- Import vorhandener Markdown- und CSV-Dateien mit Zuordnung der Spalten (das Reich als Erstfall).

### 3. Zeit und Handlung

- **Zeitstrahl über die Reihe**: Ereignisse und Szenen auf einer Achse, zwei Sichten: erzählte Zeit und Erscheinungsreihenfolge. Spalten pro Figur oder Strang.
- **Raster/Plot-Tafel**: Szenenraster als Tafel mit Kapiteln als Spalten und Strängen als Zeilen, Karten verschiebbar.
- **Handlungsstränge**: Aufhänger, Hinweis, Auflösung markieren, offene Fäden anzeigen ("in Band 2 angelegt, in keinem Band aufgelöst").
- **Figurenverlauf**: pro Figur eine Linie durch alle Bände mit Zuständen und Auftritten.
- **Wissensstand**: wer weiß wann was; ein Leser-Wissensstand daneben, damit Enthüllungen stimmen.

### 4. Register und Übersichten

- Personenregister bandübergreifend, mit Auftritten je Band und Kapitel und Lebensdaten.
- Orts-, Gegenstands- und Begriffsregister, auch als Anhang für Bücher (Glossar, Personenverzeichnis, Karte).
- "Was habe ich lange nicht erwähnt?" für Nebenfiguren.

### 5. Prüfen (Konsistenz und Lektorat)

Deterministische Prüfungen, die ohne KI laufen:

- Widersprüche in Zuständen (Alter und Lebenszeit zwischen Almanach und Text). Merkmale wie Beruf oder Haarfarbe werden im Text nicht markiert und nicht geprüft.
- Figur taucht auf, bevor sie geboren ist, oder nach ihrem Tod; Ort besucht, bevor er gegründet wurde.
- Namensvarianten und Schreibweisen, Aliase, die nicht im Almanach stehen.
- Zeit: Szenen, deren Reihenfolge der Chronologie widerspricht, unmögliche Abstände ("zehn Monate später" gegen das Datum).
- Stil: Wortwiederholungen, Füllwörter, Satzlänge, Lesbarkeit pro Absatz, Dialogquote, Adjektivketten; Regeln aus einem eigenen Regelwerk des Autors (zum Beispiel "keine Gedankenstriche").
- **Rechtschreibung, Grammatik, Zeichensetzung und Stil über die Duden-API** (siehe unten).
- Typografie: Anführungszeichen, Gedankenstrich-Regel, Leerzeichen, nach Einstellung der Reihe.

KI-gestützte Prüfungen als Vorschläge:

- "Konsistenz-Check Band 3 zu Band 4": die KI bekommt den Almanach und die Szenen, die Figuren betreffen, und liefert Funde mit Fundstelle. Heute schreibt der Autor dafür Protokolle von Hand.
- Stimmenprüfung: passt ein Dialog zum Voice-Sheet der Figur?
- Lektorat nach eigenem Regelwerk.

Funde erscheinen als Liste und als Markierung im Text. Jeder Fund ist Vorschlag und lässt sich verwerfen, "gewollt" markieren (das merkt sich Writer) oder beheben.

#### Duden-Prüfung

Die Rechtschreibprüfung läuft über die Duden-Korrektur-API. Der Autor trägt seinen eigenen API-Schlüssel ein, Writer liefert keinen mit.

- **Schlüssel**: in den Einstellungen, abgelegt im Schlüsselbund des Systems, nie in der Reihe, nie in einer Datei des Autors und nie im Protokoll.
- **Prüfumfang**: Szene, Kapitel, Band oder Auswahl. Beim Tippen nicht, sondern auf Knopfdruck oder beim Abschluss eines Kapitels, damit Kontingent und Datenschutz kontrollierbar bleiben.
- **Funde** erscheinen wie alle Prüfungen als Markierung im Text und als Liste, mit Vorschlag des Dienstes. Annehmen, verwerfen oder "gewollt" (merkt sich Writer).
- **Eigene Wörter**: Namen, Orte, Ämter und erfundene Begriffe aus dem Almanach (Namen, Aliase, Lexikon) gehen als Ausnahmeliste mit, damit das Reich nicht jede Behörde als Tippfehler meldet. Ergänzend eine Liste je Reihe von Hand.
- **Nur Text raus**: Es geht der zu prüfende Textabschnitt an den Dienst, nicht der Almanach und keine Dateinamen. Die Regeln pro Ordner der KI gelten auch hier: In einer Reihe oder einem Band mit "Keine KI" oder "Nur lokal" ist die Duden-Prüfung aus, sofern der Autor sie nicht ausdrücklich erlaubt. Beim ersten Gebrauch zeigt Writer, was gesendet wird.
- **Kontingent und Kosten**: Writer zählt gesendete Zeichen mit und zeigt sie an. Große Läufe (ganzer Band) fragen vorher.
- **Ohne Netz oder Schlüssel**: Writer bleibt voll benutzbar, die Duden-Prüfung ist dann nur nicht verfügbar. Ein einfacher lokaler Grundcheck (Doppelwörter, Leerzeichen, Typografie) läuft immer.
- **Als Werkzeug**: Befehl `amiscara-writer pruefen --duden` und MCP-Werkzeug `check_spelling`, ebenfalls nur mit erlaubtem Schlüssel und als Fundliste, nie als stilles Ändern.

### 6. KI

Wie bei Edit: Vorschläge, die man im Text annimmt oder ablehnt, nie stilles Überschreiben. Writer-spezifisch:

- Die KI sieht auf Wunsch den Almanach, nicht nur den offenen Text. Kontext wird aus Erwähnungen zusammengestellt: in einer Szene mit Bernadette und Goldgrip gehen deren Karteikarten, der Ort und die jüngsten Zustände mit.
- Aktionen als Markdown-Dateien (wie in Edit): "Szene auf Stimme prüfen", "Dialog straffen", "Almanach-Eintrag aus Kapitel ergänzen", "Zusammenfassung schreiben".
- **Almanach aus Text pflegen**: Die KI schlägt vor, neue Festlegungen aus einem Kapitel in den Almanach zu übernehmen (neuer Name, Datum, Amt), der Autor bestätigt. Das ist im Reich heute eine feste Arbeitsregel ("jede neue Festlegung hinterlegen").
- Autor entscheidet je Reihe, was an welchen Anbieter geht; Reihe oder Band kann "Keine KI" oder "Nur lokal" sein.
- Ausdrücklich nicht Ziel: Text schreiben lassen. Writer ist ein Werkzeug für Autoren, die selbst schreiben.

### 7. Export und Veröffentlichung

- Manuskript-Export (Normseite, Standardmanuskript) für Verlage und Lektorat.
- E-Book (EPUB), Druck-PDF mit Satzvorlagen; Anhänge (Personenregister, Glossar, Karte) aus dem Almanach.
- Fußnoten, Kapitelinitialen, Zierelemente über Vorlagen.
- Bestehende Ketten anbindbar (das Reich setzt heute mit einem eigenen Python- und LaTeX-Ablauf, Writer soll solche Abläufe aufrufen können, bevor es einen eigenen Satz gibt).
- Lektoratsfassung und Probelese: Export als PDF für Amiscara Annotate, Import der Anmerkungen von Lesern und Lektor (siehe 10. Austausch mit Amiscara Annotate).

### 8. Versionen und Fassungen

- Schnappschüsse pro Kapitel, Band und Reihe, Vergleich zweier Fassungen.
- Fassungen nebeneinander (Rohfassung, Probelese, Lektorat), benannt.
- Eine Fassung ist ein Ordner unter `fassungen/` im Reihenordner mit unveränderten Kopien der Dateien ihres Umfangs (Aufbau in `format.md`, Abschnitt "Fassungen"). So wandert sie mit Sync und Datensicherung mit und bleibt ohne Writer lesbar.
- Dateien bleiben reines Markdown; Verlauf liegt außerhalb der Dateien wie in Edit. Git ist optional nutzbar, aber Pflicht ist es nicht (Autoren sind keine Entwickler).

### 9. MCP und Befehl

Wie bei den anderen Amiscara-Werkzeugen, aber mit Fachwerkzeugen:

- `list_series`, `list_books`, `read_chapter`, `read_scene`
- `get_entity`, `search_almanac`, `list_mentions` (Auftritte einer Figur)
- `get_state_at` (Zustand einer Figur zu einem Datum oder in einem Band)
- `timeline` (Ereignisse in einem Zeitraum)
- `check_consistency` (Prüflauf für Band oder Kapitel, Funde als Liste)
- `suggest_edit`, `suggest_almanac_entry` (immer als Vorschlag)

Damit kann ein Agent wie Claude Code beim Schreiben, Lektorieren oder Pflegen des Almanachs helfen, ohne selbst Dateien zu überschreiben. Rechte pro Ordner und Protokoll wie in Edit. Befehl `amiscara-writer` für Skripte (Prüflauf, Export, Register erzeugen).

### 10. Austausch mit Amiscara Annotate

Amiscara Annotate liest und markiert PDFs und legt die Markierungen als offenes Format (W3C Web Annotation, JSON) neben das PDF. Writer tauscht mit Annotate über Dateien im gemeinsamen Ordner aus. Es braucht keinen Server und kein Konto. Die Schnittstelle liegt in einem eigenen Crate (`writer-annotate`) und ist versioniert, weil beide Werkzeuge noch in der Konzeptphase sind.

#### Probelese-Rückweg (Export und Import)

**Export aus Writer.**

- Writer erzeugt das Probedruck-PDF (Band oder Kapitel, benannte Fassung) und legt es in die Bibliothek von Annotate.
- Dazu schreibt Writer eine **Anker-Karte** neben das PDF: je Seite und Absatz die Zuordnung zu Band, Kapitel, Szene und Absatz, mit Textprüfsumme und Fassungsname. Im Manuskript stehen dafür keine IDs, die Datei bleibt reines Markdown.
- Kapitel erscheinen als PDF-Gliederung. Die Farbpalette mit Bedeutung ("Rot = Widerspruch", "Gelb = Stil", "Blau = Frage", "Grün = gefällt") legt Writer als Vorschlag für die Bibliothek an.

**Import in Writer.**

- Quelle ist bevorzugt das W3C-JSON neben dem PDF, ersatzweise der Markdown-Export von Annotate (zum Beispiel wenn ein Leser nur eine Datei schickt).
- **Zuordnung** in drei Stufen: erst über die Anker-Karte (Seite und Position), dann über Zitat und Text davor und danach gegen den aktuellen Manuskripttext. Ergebnis je Anmerkung: *genau*, *verschoben* (Text hat sich seit dem Export geändert, Stelle trotzdem gefunden) oder *verwaist* (nicht zuordenbar, bleibt als Fund ohne Stelle erhalten).
- Anmerkungen erscheinen im Bildschirm "Prüfen" als eigene Fundart **Leseranmerkung** mit Zitat, Notiz, Leser, Farbbedeutung, Tags und Fassung. Aktionen: annehmen (wird eine Aufgabe in der Werkstatt), verwerfen, "gewollt", in den Almanach übernehmen.
- Mehrere Leser: Filter je Leser. Markieren mehrere dieselbe Stelle, bündelt Writer sie zu einem Fund mit Häufung ("3 von 4 Lesern").
- Freihand-Randnotizen und gescannte Seiten kommen als Bildausschnitt am passenden Absatz, mit Texterkennung, sofern Annotate sie liefert.
- Writer schreibt ein Protokoll der Sichtung (was angenommen, verworfen oder zurückgestellt wurde) in den Werkstatt-Ordner des Bandes. Das ersetzt die heutigen von Hand geführten "Rückmeldung - Triage"-Notizen.

#### Recherche-Quellen im Almanach

- Ein Almanach-Eintrag kann **Quellen** tragen: Verweis auf ein PDF in der Annotate-Bibliothek, dazu Auszüge (Zitat, Notiz, Seite) mit Rücksprung-Link.
- Die PDFs werden nicht in die Reihe kopiert, die Bibliothek bleibt ihre Besitzerin. Der Eintrag hält nur Verweis und Auszug.
- Auszüge lassen sich aus Annotate nach Writer ziehen (Auswahl in Annotate, "An Almanach-Eintrag senden") und umgekehrt aus dem Eintrag heraus öffnen.

#### Rücksprung-Links in beide Richtungen

- Writer schreibt Links `amiscara-annotate://open?...` auf Stelle und Annotation in Almanach-Einträge, Anmerkungen und Fundstellen.
- Writer bekommt ein eigenes Adressschema `amiscara-writer://open?...` auf Szene oder Almanach-Eintrag. Annotate nutzt es für Notizen, die auf eine Figur oder einen Ort zeigen.

#### Regeln

- Anmerkungen von Lesern sind Daten Dritter. Eine KI-Auswertung (zum Beispiel "Rückmeldungen zusammenfassen") läuft nur mit Zustimmung des Autors und folgt den Regeln pro Ordner der KI.
- Rechte-Flags des PDFs, die Annotate beachtet, gelten auch beim Import von Zitaten aus Recherche-PDFs.
- Befehl und MCP: `amiscara-writer annotate-export` und `annotate-import`, MCP-Werkzeug `list_reader_notes` (nur lesen). Neue Anmerkungen aus einem Agenten bleiben Vorschläge.

### 11. Nicht-funktionale Ziele

- Dateien bleiben lesbar und portabel: Wer Writer verlässt, behält ein Verzeichnis voller Markdown. Kein eigenes Datenformat, keine Datenbank als Wahrheit; Indizes sind abgeleitet und werden neu aufgebaut.
- Große Reihen: 8 Bände und über 1 Mio. Zeichen Almanach müssen flüssig bleiben (Index im Hintergrund).
- Offline und lokal zuerst. Sync über Dateien (Nextcloud, iCloud), Konflikte pro Datei verständlich.
- Deutsch zuerst (Oberfläche, Typografie, Prüfungen), weitere Sprachen später.
- Plattformen wie Edit: erst Mac, dann Windows und Linux.

## Bildschirme und Abläufe

Mac-App, ein Hauptfenster pro Reihe. Alles andere öffnet als Blatt oder eigenes Fenster.

### Kernbildschirme (Mockups zuerst)

1. **Reihenübersicht**: Start einer Reihe. Bände als Karten mit Status, Wortzahl, Erzählzeitraum. Daneben offene Funde, zuletzt bearbeitete Kapitel, Tagesziel.
2. **Schreiben**: links Gliederung (Reihe, Band, Kapitel, Szene), Mitte Editor, rechts Karteikarte der Figur oder des Ortes unter dem Cursor. Namen aus dem Almanach sind dezent markiert, ein unbekannter Name bietet "Neu im Almanach anlegen".
3. **Almanach**: Liste je Typ mit Suche und Filter, rechts das Formular des Eintrags. Bei Figuren der Abschnitt "Verlauf" als Tabelle mit Datum, Aussage und Quelle (Band, Kapitel).
4. **Zeitstrahl**: Achse über die Reihe, Spuren je Figur oder Strang, Umschalter erzählte Zeit und Erscheinungsreihenfolge. Klick auf ein Ereignis springt zur Szene.
5. **Prüfen**: Fundliste mit Herkunft (Konsistenz, Stil, Duden, Leseranmerkung), Fundstelle im Text, Vorschlag, Aktionen annehmen, verwerfen, gewollt.

### Weitere Bildschirme (später)

- Szenenraster als Tafel, Handlungsstränge und offene Fäden.
- Register (Personen, Orte, Begriffe) als Vorschau.
- Import-Assistent (Dateien des Autors zuordnen), Erststart.
- Einstellungen: Schreiben, Almanach-Typen, KI, Duden-Schlüssel und Ausnahmeliste, Ordnerregeln, Export, Annotate-Bibliothek.
- Import-Blatt für Leseranmerkungen (Quelle wählen, Zuordnung genau, verschoben, verwaist) und Export-Blatt für Annotate.
- Export-Blatt, Schnappschüsse und Fassungsvergleich, Protokoll der Agenten.

### Abläufe

- **Neue Reihe**: Ordner wählen oder anlegen, Kalender wählen, optional vorhandene Dateien importieren und Spalten zuordnen.
- **Schreiben mit Almanach**: tippen, Name wird erkannt (oder nicht), Karteikarte zeigt Stand der Figur zum Datum der Szene, neuer Name wird mit einem Tastendruck als Entwurf im Almanach angelegt.
- **Verlauf pflegen**: im Eintrag eine Zeile ergänzen, Datum im Weltkalender wählen, Quelle per Sprung zur Szene setzen.
- **Prüflauf**: Umfang wählen, Läufe starten (lokal, Duden, KI), Funde sichten, Rest als "gewollt" markieren.
- **Export**: Ziel (Manuskript, EPUB, PDF, bestehende Kette), Band wählen, Anhänge aus dem Almanach zuschalten.

## Mockups (Entwurf)

Skizzen der fünf Kernbildschirme, mit Daten aus dem Heiligen Formularischen Reich. Sie klären Aufbau und Bedienung, nicht die Gestaltung. Die klickbare Fassung liegt in `docs/mockups/index.html`.

### 1. Reihenübersicht

![Reihenübersicht: Bände als Karten mit Status und Wortzahl, rechts Tagesziel, offene Funde und offene Fäden](mockups/s1-reihenuebersicht.png){width=100%}

### 2. Schreiben

![Schreiben: Gliederung links, Editor mit erkannten Namen und Hover-Karte, rechts Karteikarte, neuer Name und Altersfund](mockups/s2-schreiben.png){width=100%}

Die Hover-Karte zeigt den Stand der Figur zum Datum der Szene. Ein unbekannter Name wird mit einem Klick als Entwurf im Almanach angelegt. Widersprüche stehen als Fund direkt neben dem Text.

### 3. Almanach

![Almanach: Typen und Liste links, Formular der Figur mit Verlauf, Beziehungen und Auftritten](mockups/s3-almanach.png){width=100%}

### 4. Zeitstrahl

![Zeitstrahl: Spuren je Figur, Handlungsstrang und Weltereignisse über die Bände](mockups/s4-zeitstrahl.png){width=100%}

### 5. Prüfen

![Prüfen: Läufe und Umfang links, Fundliste mit Konsistenz, Stil und Duden, rechts der einzelne Fund mit Aktionen](mockups/s5-pruefen.png){width=100%}

Nicht gezeigt sind Fehlerfälle, leere Zustände und die Dialoge für Import, Einstellungen und Export.

## Architektur (Vorschlag)

- Gemeinsamer Kern mit Edit (Dokumente, Arbeitsbereich, Vorschläge, KI, MCP).
- Neue Crates: `writer-model` (Typen, Front-Matter-Schema), `writer-index` (Erwähnungen, Zustände, Zeit), `writer-check` (Prüfungen), `writer-export`, `writer-mcp`, `writer-cli`.
- Mac-App in SwiftUI über UniFFI, Editor-Fläche auf CodeMirror 6 wie in Edit, erweitert um Erwähnungs-Markierung, Fußnoten und Karteikarten-Hover.
- Index in einer lokalen Datenbank (SQLite) als Cache, immer aus den Dateien neu erzeugbar.

## Phasen (grob, ohne Aufwandsangaben)

Die Duden-Prüfung kommt mit Phase 4 (Prüfen). Der Anschluss der API ist unabhängig vom Almanach und kann früher vorgezogen werden.

1. **Fundament**: Reihenordner, Schema, Gliederung, Editor, Almanach-Einträge, Import des Reichs als Testdaten.
2. **Almanach und Register**: Verknüpfungen, Erwähnungsindex, Personenregister, Hover-Karteikarten.
3. **Zeit**: Weltkalender, Zustände, Zeitstrahl, Figurenverlauf, Raster.
4. **Prüfen**: deterministische Prüfungen, Stilregeln, Fundliste.
5. **KI und MCP**: Vorschläge, Aktionen, Almanach aus Text, Werkzeuge für Agenten.
6. **Ausgabe**: Manuskript, EPUB, Druck-PDF, Anhänge, Austausch mit Annotate (Probelese-Rückweg).
7. **Windows und Linux.**

## Entschieden (2026-11-21)

1. Name der bandübergreifenden Sammlung: **Almanach** (Anspielung auf den Sport-Almanach aus Zurück in die Zukunft). Im Reich heißt ein Band "Der Reichsalmanach", dort ist der Begriff schon belegt, das ist bei den Testdaten zu beachten.
2. **Eigenes Programm** mit gemeinsamem Kern mit Edit.
3. **Szenen als Abschnitte** in der Kapiteldatei.
4. **Feste Formulare je Eintragstyp** (Figur, Ort, Gegenstand, Gruppe, Begriff, Ereignis, Regel, Strang). Pflicht ist nur der Name; fehlen empfohlene Felder, meldet Writer eine Lücke und lädt den Eintrag trotzdem. Der Import bestehender Dateien (zum Beispiel Figuren.md und CSV) braucht eine Zuordnung und Nacharbeit. Prosa bleibt als Freitextfeld je Eintrag erhalten.
5. **Zustände über Zeit** als Zeilenliste im Abschnitt "Verlauf" der Eintragsdatei, zum Beispiel `ab 2027-04 | Beruf | Fundbüro-Obersachbearbeiterin`. Der Kern liest sie ein.
6. **Weltkalender frei definierbar**: Monate, Wochentage, Jahreszählung, Schaltregeln und Feiertage selbst festlegen, Alter und Abstände bleiben berechenbar.
7. **Satz über bestehende Ketten** (zum Beispiel Python und LaTeX) anbinden. EPUB und einfaches PDF kommen selbst.
8. **Ein Autor je Reihe**. Lektor und Probeleser über Export und Anmerkungs-Import mit Amiscara Annotate, Sync über Dateien.
9. **Karten später**, nicht in der ersten Version.
10. **Struktur**: Markdown mit Front Matter, dazu kleine `reihe.yml` und `band.yml`.
11. **Obsidian**: Wiki-Links und Front Matter bleiben lesbar, der Reihenordner lässt sich in einem Vault öffnen. Obsidian-Plugins, Einbettungen und Callouts sind kein Ziel.
12. **Austausch mit Amiscara Annotate**: Probelese-Rückweg, Recherche-Quellen im Almanach, Rücksprung-Links in beide Richtungen und Lektorat mit Handnotizen. Import aus W3C-JSON und ersatzweise Markdown-Export. Anzeige als Fundart "Leseranmerkung" im Bildschirm "Prüfen".

## Entschieden (2026-12-21)

Einzelheiten zum Format stehen in [`format.md`](format.md), was davon noch nicht umgesetzt ist, dort als vorgemerkt.

1. **Angaben je Szene** als eine Kommentarzeile direkt am Szenenanfang, zum Beispiel `<!-- perspektive: Bernadette; ort: Hafen -->` (#143, Umsetzung #287).
2. **Schreibverlauf** im Reihenordner, je Gerät eine eigene Datei, beim Anzeigen zusammengezählt (#177, Umsetzung #288).
3. **Umordnen zählt nicht als Bearbeitung**: Umnummerierte Dateien bekommen ein neues Änderungsdatum, damit der Abgleich sicher bleibt; Writer merkt sich auf dem Mac das alte und zeigt es in der Reihenübersicht, bis die Datei wieder geändert wird. Auf anderen Geräten gelten sie als bearbeitet (#204, umgesetzt mit #289).
4. **Sichern über eine Verknüpfung** lehnt der Kern selbst ab (#209).
5. **Zusätzliches Feld `aliases`** mit Name und anderen Namen für andere Markdown-Programme; Dateinamen und Links bleiben (#151, umgesetzt mit #290).
6. **Keine Markierung von Merkmalen** im Text (#163).
7. **Import**: ein zweiter Schalter je Abschnitt für beschriftete Absätze im Text eines Eintrags, anfangs aus (#265).
8. **Notkopien**, deren Reihenordner fehlt oder verschoben wurde, bietet Writer zum Sichern oder Verwerfen an (Umsetzung #291).
9. **Umfang und Prüfungen eines Laufs** wählt der Autor oben in der Fundliste neben dem Text, nicht in einer eigenen Spalte links wie im Entwurf (#212).

## Offene Entscheidungen

Keine. Das Konzept ist für die nächste Runde (Zuschnitt der ersten Version, Meilensteine) bereit.
