# Amiscara Writer - Formatreferenz

Diese Referenz beschreibt die Dateien einer Reihe so, dass ein Autor sie von Hand anlegen kann. Alle Dateien sind reines Markdown oder YAML. Writer liest sie, schreibt aber nichts hinein, was der Autor nicht selbst sieht. Hintergrund und Begriffe stehen in [`konzept.md`](konzept.md), Abschnitt "Datenmodell".

Feldnamen und Werte sind deutsch und ohne Umlaute geschrieben (`ueberarbeitung`, `gegenstaende`). Datumsangaben stehen im Kalender der Reihe, zum Beispiel `1488-04-01`. Welche Formen Writer versteht und wie ein eigener Kalender aussieht, steht unter "Kalender".

## Aufbau des Reihenordners

```
meine-reihe/
  reihe.yml
  almanach/
    figuren/       eine Datei je Figur, zum Beispiel merle-fanholt.md
    orte/
    gegenstaende/
    gruppen/
    lexikon/       Begriffe, Ämter, Kürzel
    ereignisse/
    regeln/        Regeln der Welt, Gesetze, Logik
    straenge/      Handlungsstränge über mehrere Bände
    zeit/          Kalender der Reihe
  baende/
    01-erster-band/
      band.yml
      manuskript/
        00-prolog.md
        01-kapitel.md
  fassungen/       Schnappschüsse und benannte Fassungen, legt Writer an
  pruefung/
    gewollt.yml    Funde, die als gewollt markiert sind; legt Writer bei Bedarf an
    erwaehnungen.yml  welcher Eintrag an einer Stelle gemeint ist; legt Writer bei Bedarf an
  schreibverlauf/  Wörter je Tag, je Gerät eine Datei, legt Writer an
```

Bände liegen nur unter `baende/`, jeder mit einer `band.yml`. Die Reihenfolge der Bände und Kapitel ergibt sich aus den Ordner- und Dateinamen.

### Was Writer lädt

Beim Laden liest Writer den Reihenordner und schreibt nichts hinein: Er legt keine Datei an und ändert keine. So bleiben die Dateien eines Reihenordners, der zugleich ein Obsidian-Vault ist, unverändert. Einzige Ausnahme ist der Schreibverlauf: Hat die Mac-App noch geschriebene Wörter nachzutragen, schreibt sie nach dem Öffnen die Datei dieses Geräts unter `schreibverlauf/` (siehe "Schreibverlauf").

Geladen werden:

- `reihe.yml`,
- jeder Unterordner von `baende/` als Band, mit seiner `band.yml` und den Markdown-Dateien direkt in `manuskript/` als Kapitel,
- die Markdown-Dateien direkt in den Typ-Ordnern unter `almanach/` als Einträge,
- die Kalenderdatei, die `kalender` in `reihe.yml` nennt.

Eine Markdown-Datei ist eine Datei mit der Endung `.md`, Groß- oder Kleinschreibung egal. Alle Ordner dürfen fehlen. Pflicht ist nur `reihe.yml`.

Ohne Meldung übergeht Writer:

- Dateien und Ordner, deren Name mit einem Punkt beginnt, zum Beispiel `.obsidian`,
- in den Typ-Ordnern und in `manuskript/` Dateien ohne die Endung `.md`, zum Beispiel Bilder,
- alles Weitere direkt im Reihenordner, zum Beispiel `ausgabe/`, `fassungen/` und `schreibverlauf/`,
- im Ordner eines Bandes alles außer `band.yml` und `manuskript/`,
- Dateien direkt in `baende/` und Dateien ohne die Endung `.md` direkt in `almanach/`,
- `almanach/zeit/` beim Laden der Einträge: Er hält keine Einträge. Den Kalender liest Writer aus der Datei, die `kalender` nennt, wo immer sie im Reihenordner liegt.

Verknüpfungen (symbolischen Links) innerhalb des Reihenordners folgt Writer nicht, er meldet sie an den Stellen, die er sonst lesen würde. Der Reihenordner selbst darf eine Verknüpfung sein.

Beim Lesen einer Datei der Reihe (Laden, Prüfungen, Liste der gewollten Funde, Export) öffnet Writer auf Mac und Linux jeden Ordner auf dem Weg und die Datei selbst Schritt für Schritt vom Reihenordner aus, folgt dabei keiner Verknüpfung und prüft an der schon geöffneten Datei, ob sie eine gewöhnliche Datei ist. Tauscht jemand mit Schreibrecht im Reihenordner (etwa in einem geteilten Ordner) eine Datei oder einen Ordner während des Ladens gegen eine Verknüpfung oder eine Pipe, liest Writer sie nicht und wartet auch nicht an der Pipe. Auf anderen Systemen fehlen die nötigen Systemaufrufe; dort prüft Writer jeden Teil des Wegs unmittelbar vor dem Öffnen, ein Tausch genau dazwischen fällt dann nicht auf.

Eine Datei der Reihe mit einem zweiten Namen (einer harten Verknüpfung) liest Writer nicht: Der andere Name kann außerhalb der Reihe liegen, etwa bei einer privaten Datei, die jemand mit Schreibrecht im Reihenordner an die Stelle eines Kapitels gesetzt hat. Das gilt überall, wo Writer eine Datei der Reihe liest: beim Laden, im Editor, im Formular des Almanachs, bei den Prüfungen und der Fundliste, beim Umordnen, bei Fassungen und beim Export. Writer prüft die Zahl der Namen an der schon geöffneten Datei und meldet "Zweiter Name einer Datei (harte Verknüpfung), Writer liest sie nicht." bzw. im Editor und im Formular "Die Datei hat einen zweiten Namen (eine harte Verknüpfung), Writer liest sie nicht." Wer eine Datei absichtlich unter zwei Namen führt, etwa in zwei Reihen, legt stattdessen eine Kopie ab. Sichern bleibt möglich: Writer ersetzt die Datei wie unten beschrieben durch eine neue und trennt damit nur den Namen in der Reihe ab, die andere Datei bleibt unverändert. Die Prüfung gibt es auf dem Mac, unter Linux und anderen Unix-Systemen, unter Windows nicht.

Beim Schreiben aus der Fundliste (Vorschlag annehmen, Fund als gewollt merken) geht Writer genauso vor: Er öffnet die Ordner auf dem Weg vom Reihenordner aus, ohne einer Verknüpfung zu folgen. Beim Annehmen eines Vorschlags prüft er den Text, wie er gerade ist, ändert nur die eine Stelle und schreibt nur, wenn die Datei unmittelbar vor dem Schreiben noch so lautet; Zeilenenden und Byte-Order-Mark bleiben Byte für Byte erhalten. Die Liste der gewollten Funde schreibt Writer jedes Mal ganz neu. Wie er eine Datei dabei ersetzt, steht weiter unten bei "Ersetzt Writer eine vorhandene Datei". Liegt an der Stelle der Datei oder eines Ordners eine Verknüpfung, eine Pipe oder ein Ordner, schreibt Writer nichts. Auf anderen Systemen prüft Writer auch hier jeden Teil unmittelbar vor dem Schreiben; ein Tausch genau dazwischen fällt dort nicht auf.

Fassungen (anlegen, auflisten, vergleichen, wiederherstellen, löschen, siehe "Fassungen") und Konfliktkopien in `werkstatt/konflikte` eines Bandes erreicht Writer auf dieselbe Weise: Er öffnet den Reihenordner bzw. den Ordner des Bandes einmal und öffnet und legt von dort jeden Ordner und jede Datei an, ohne einer Verknüpfung zu folgen; Art und Größe einer Datei prüft er an der schon geöffneten Datei. Tauscht ein anderes Programm währenddessen einen Ordner gegen eine Verknüpfung, schreibt Writer weiter in den Ordner, den er geöffnet hat, und nichts landet außerhalb. Auf anderen Systemen prüft er jeden Teil unmittelbar vor dem Zugriff.

Das Kapitel im Editor hält Writer genauso: Beim Öffnen öffnet er den Ordner des Kapitels einmal und liest, sichert und legt die Kapiteldatei danach nur noch in diesem Ordner an, auch beim Neuladen, bei "Meine Fassung behalten" und beim Wiederanlegen einer verschwundenen Datei. Den Ordner des Bandes hält er dabei mit offen und legt Konfliktkopien des offenen Kapitels nur dort an, solange der Band noch an seinem Platz liegt; ist er verschoben, etwa in den Papierkorb, oder gegen eine Verknüpfung getauscht, legt Writer keine Kopie an und sagt das. Ist der Ordner des Kapitels oder ein Ordner darüber inzwischen verschoben, umbenannt oder gegen eine Verknüpfung getauscht, auch gegen eine, die zurück zu ihm führt, gilt das Kapitel als verschwunden, und Writer schreibt das Kapitel nicht an den neuen Ort. "Fassung von außen übernehmen" legt erst dann eine Kopie des Editortexts an, wenn sich die Datei lesen lässt. Liegt an der Stelle der Kapiteldatei eine Verknüpfung, eine Pipe, eine Datei mit einem zweiten Namen oder etwas anderes als eine gewöhnliche Datei, gilt das als Änderung von außen; Writer liest und schreibt nicht hindurch und bleibt nicht hängen. "Meine Fassung behalten" und "Fassung von außen übernehmen" legen dann keine Konfliktkopie an und nennen den Grund, so landet der Inhalt einer fremden Datei nie in `werkstatt/konflikte`. Eine Kapiteldatei über 4 MB öffnet der Editor nicht und liest sie auch später nicht ein.

Einen Almanach-Eintrag im Formular hält Writer wie das Kapitel: Er öffnet `almanach/` und den Ordner des Typs vom Reihenordner aus einmal, ohne einer Verknüpfung zu folgen, und liest, sichert und legt die Datei des Eintrags nur noch in diesem Ordner an. Ist einer der Ordner oder die Datei eine Verknüpfung, hat die Datei einen zweiten Namen oder ist sie keine gewöhnliche Datei, öffnet das Formular den Eintrag nicht und nennt den Grund. Wird der Ordner oder die Datei erst danach getauscht oder verschoben, gilt das als Änderung von außen: Writer schreibt nichts, auch nicht in das Ziel einer Verknüpfung, liest den Eintrag neu und nennt den Grund, wenn das nicht mehr geht. Liegt im selben Ordner inzwischen eine andere gewöhnliche Datei, die genau so lautet wie der gelesene Eintrag, fällt der Tausch nicht auf: Writer ersetzt sie wie unten beschrieben durch eine neue. Hat sie einen zweiten Namen, bleibt die Datei unter dem anderen Namen dabei unverändert.

Ersetzt Writer eine vorhandene Datei, beim Sichern im Editor, beim Schreiben aus der Fundliste, beim Umordnen und beim Wiederherstellen einer Fassung, geht er immer gleich vor (das Umordnen prüft vorher zusätzlich, ob es im Ordner Dateien anlegen darf, siehe "Umordnen"): Der neue Inhalt kommt in eine Hilfsdatei `.<dateiname>.<zufall>.amiscara-tmp` daneben, die dann an die Stelle der Datei tritt. Rechte ohne Setuid-, Setgid- und Sticky-Bit, Gruppe und erweiterte Attribute bleiben, eine neue Datei bekommt die Rechte `rw-r--r--`, eine schreibgeschützte Datei bleibt unverändert, und darf Writer im Ordner keine Datei anlegen, schreibt er direkt in die Datei, außer sie hat noch einen zweiten Namen (eine harte Verknüpfung), der außerhalb liegen kann; dann schreibt er nichts.

### Reihenfolge

Bände stehen in der Reihenfolge ihrer Ordnernamen, Kapitel in der Reihenfolge ihrer Dateinamen. Einträge stehen nach Typ in der Reihenfolge der Tabelle unter "Typen und ihre Felder", je Typ nach Dateinamen. Es ist dieselbe Reihenfolge wie im Dateibaum: Ziffern im Namen zählen als Zahl (`2-ankunft` vor `10-abschied`), Groß- und Kleinschreibung spielt keine Rolle (`anhang` vor `Prolog`). Alles andere wird Zeichen für Zeichen nach dem Zeichencode verglichen. Verglichen wird der ganze Name samt Endung, deshalb steht `kapitel-2.md` vor `kapitel.md`. Sind zwei Namen so gleich, entscheidet die Schreibweise: `01` steht vor `1`, `Anhang` vor `anhang`.

### Größengrenzen

| Was | Höchstens | Wenn größer |
|---|---|---|
| `reihe.yml` und `band.yml` | 64 KB | Fehler, Writer liest die Datei nicht |
| Front Matter eines Kapitels oder Eintrags | 64 KB | Fehler, das Front Matter gilt als nicht lesbar |
| Markdown-Datei eines Kapitels, Eintrags oder Kalenders | 4 MB | Fehler, Writer liest die Datei nicht |
| Front Matter eines Kalenders | 64 KB | Fehler, Writer rechnet ohne Kalender |
| Alle Dateien einer Reihe zusammen | 256 MB | Fehler an jeder Datei, die nicht mehr in den Rest passt; alles andere bleibt geladen |
| Zeilen mit `- ` oder `* ` im Verlauf eines Eintrags | 1000 | Hinweis, Writer liest die übrigen nicht |
| Tabellenzellen in einem Markdown-Text | 100.000 | Writer liest die Tabellen dieses Texts als gewöhnlichen Text; beim Laden der Reihe ein Hinweis an der Datei |
| Datei eines Geräts im Schreibverlauf | 64 KB | Writer zählt sie nicht mit und überschreibt sie nicht |
| Dateien im Schreibverlauf | 200 | Writer zählt die übrigen nicht mit |
| Tage in der Datei eines Geräts | 400 | Die ältesten fallen weg, wenn neue dazukommen, die neuen selbst nie |
| Szenen eines Kapitels, die einzeln auf dem Zeitstrahl stehen | 50 | Das Kapitel bleibt ein Eintrag |
| Name, Fundstelle und Datum einer Szene auf dem Zeitstrahl, je Text | 200 Zeichen | Der Text endet mit `…`, die Nummer der Szene bleibt |
| Titel eines Bandes oder Kapitels im Personenregister | 200 Zeichen | Der Titel endet mit `…` |
| Plätze einzelner Szenen auf den Spuren des Zeitstrahls, in der ganzen Reihe zusammen | 100.000 | Ein Kapitel, das darüber ginge, bleibt ein Eintrag |
| Zeichen in einem Datum | 500 | Das Datum ist nicht lesbar; wo Writer es beim Laden prüft, ein Hinweis |
| Zeilenumbrüche und ASCII-Satzzeichen in einem Markdown-Text, zusammen | 100.000 | Writer liest den Text als einfachen Text; beim Laden der Reihe ein Hinweis an der Datei |

Ein KB sind 1024 Byte.

Die Tabellenzellen zählt Writer vor jedem Lesen nach oben geschätzt: Jede Zeile, die die Trennzeile einer Tabelle sein kann (nur `|`, `-`, `:` und Leerraum samt vertikalem Tabulator und Seitenvorschub, mit mindestens einem `-`, aber nicht nur `-` und Leerzeichen, wie die Linie unter einer Überschrift), zählt so viele Spalten, wie sie `|` hat, plus eins, mal ihre Zeilen bis zur nächsten Leerzeile plus zwei. Eine Leerzeile in einem Zitat (nur `>`) zählt als Leerzeile. Die Grenze gilt für jeden Text, den Writer liest, auch im Editor, in den Prüfungen und im Export; der Manuskripttext eines Kapitels ohne Werkstatt zählt dort für sich. Der Hinweis nennt die Zeile der Trennzeile, mit der die Zählung die Grenze überschreitet. Breite Tabellen mit vielen kurzen Zeilen kosten sonst beim Lesen ein Vielfaches ihrer Größe an Arbeitsspeicher.

Ebenso zählt Writer vor jedem Lesen die Zeilenumbrüche (`\n`, `\r\n` oder ein einzelnes `\r`, je einer) und die ASCII-Satzzeichen eines Texts, also alle Zeichen wie `*`, `_`, `-`, `#`, `[`, `>`, `|`, `.`, `,` und `!`; dazu zählt jedes `w` direkt hinter einem `w`, denn dort könnte eine Adresse mit `www.` beginnen. Alles, was Markdown auszeichnet, beginnt mit einer Zeile oder einem dieser Zeichen, und jedes davon kann beim Lesen einige hundert Byte Arbeitsspeicher kosten: 4 MB kurzer Zeilen oder eine Zeile aus `*a* *a* ...` bänden sonst über 1 GB. Bis zur Grenze bindet das Lesen eines Texts höchstens rund 75 MB; gewöhnlicher Text hat etwa ein solches Zeichen je 16 Byte und erreicht die Grenze erst bei rund 1,6 MB. Über der Grenze liest der Kern den Text als einfachen Text, auch für Gliederung, Prüfungen und Export (die Editor-Fläche zeigt weiter Überschriften und Auszeichnung, denn sie liest mit eigenem Parser): Das Front Matter bleibt gültig, aber der Text hat keine Überschriften, Szenen, Links, Fußnoten, Tabellen oder Kommentare, die Prüfungen von Stil und Text finden darin keine Absätze und melden nichts, das Formatieren ändert ihn nicht, und beim Umbenennen eines Eintrags bleiben die Links darin unverändert. Der Manuskripttext eines Kapitels lässt auch dann Kommentare `<!-- -->` und die Werkstatt weg: Ein Kommentar reicht vom `<!--` bis zum nächsten `-->` oder bis zum Ende des Manuskripts vor der Werkstatt, wo immer er steht, auch in Code und mitten im Satz. Die Werkstatt beginnt an derselben Überschrift wie unter der Grenze (Ebene 2, der sichtbare Text beginnt mit "Werkstatt" oder "Anmerkungen", davor steht ein Absatz), `## Zurück in die Werkstatt` beginnt also keine; Writer liest das Kapitel dafür stückweise als Markdown. Abweichungen gibt es nur in zwei seltenen Fällen: Steht am Anfang der Überschrift ein Verweis oder eine Fußnote (`## [Werkstatt]`), zählt der Text dahinter, auch wenn die Definition fehlt. Und einen einzelnen Absatz, eine Liste, Fußnote oder Tabelle mit mehr als 20.000 Zeilenumbrüchen und Satzzeichen liest Writer nicht als Ganzes: Ein solcher Absatz, der mit einem der beiden Wörter beginnt, gilt als Überschrift der Werkstatt, und die Zeilen direkt hinter einem Stück davon liest Writer als neuen Block, sodass die Werkstatt dort an einer anderen Stelle beginnen kann. Ebenso bleibt in einem Eintrag verborgen, was zwischen `<!--` und `-->` steht, etwa ein auskommentierter Verlauf; Codeblöcke sucht Writer dort nicht. Der Export setzt den übrigen Text als einen einzigen Absatz, die Zeilen getrennt durch Leerzeichen, auch wenn der Manuskripttext allein unter der Grenze läge: Fußnoten und Verweise, deren Definitionen in der Werkstatt stehen, bleiben dann so stehen, wie sie geschrieben sind. Der Hinweis nennt die Zeile des Zeichens, mit dem die Zählung die Grenze überschreitet; über dieser Grenze entfällt der Hinweis zu den Tabellenzellen.

## Meldungen

Writer meldet Probleme mit Zeile und, wo es um ein Feld geht, mit dem Feld, zum Beispiel "Zeile 3, Feld `titel`: Pflichtfeld fehlt oder ist leer." Die Zeile zählt in der ganzen Datei, bei Kapiteln und Einträgen also samt der Zeile `---` am Anfang. Bei unlesbarem YAML nennt die Meldung die Zeile des Fehlers; das Feld nennt sie nur, wenn der Fehler im Wert eines Feldes liegt, etwa bei einem Doppelpunkt ohne Anführungszeichen. Ein Tabulator wird in seiner eigenen Zeile gemeldet, ohne Feld. Werte und Feldnamen aus der Datei zeigt eine Meldung höchstens 40 Zeichen lang, ohne Zeilenumbrüche und ohne unsichtbare Zeichen. Unsichtbare Zeichen sind Steuerzeichen, Zeilen- und Absatztrenner und alle Zeichen, die Unicode als standardmäßig ignorierbar führt, etwa der weiche Trennstrich, Zeichen ohne Breite, Richtungszeichen, Füllzeichen, Variantenwähler und Tag-Zeichen, sowie die Zeichen für Interlinearanmerkungen. Zu einer Datei meldet Writer höchstens 100 Fehler und Hinweise, danach einen Hinweis, dass weitere ausgelassen sind. Ist unter den ausgelassenen Meldungen ein Fehler, ist dieser letzte Eintrag selbst ein Fehler ("Weitere Meldungen zu dieser Datei werden ausgelassen, darunter Fehler."), damit die Datei weiter als fehlerhaft gilt.

Ein Byte Order Mark am Anfang einer Datei überliest Writer.

- **Fehler**: Die Datei oder ein Feld ist falsch. Ein falsches Feld bleibt leer. Fehlt ein Pflichtfeld oder ist das YAML nicht lesbar, lädt Writer die Datei nicht. Ausnahme sind Kapitel: Sie bleiben immer offen, auch mit unlesbarem Front Matter.
- **Hinweis**: Etwas fehlt, ist unbekannt oder wird nicht geladen. Fehlt ein Feld oder ist es unbekannt, lädt Writer die Datei trotzdem und rechnet so, als stünde das Feld nicht da.

Fehler sind:

- YAML-Angaben über 64 KB ("YAML ist nicht lesbar: Die Angaben sind größer als 64 KB."),
- unlesbares YAML, zum Beispiel ein Wert mit Doppelpunkt und Leerzeichen ohne Anführungszeichen (`randnotiz: Kielwasser: tief` statt `randnotiz: "Kielwasser: tief"`), ein Tabulator in der Einrückung, ein Tabulator zwischen Doppelpunkt und Wert (die Meldung nennt ihn als Ursache), ein nicht geschlossenes Anführungszeichen oder eine Zeile, die mit `%` beginnt (YAML-Angaben wie `%TAG` werden nicht unterstützt; als Zeilenende zählen `\n`, `\r\n` und ein einzelnes `\r`),
- eine oberste Ebene, die nicht aus Feldern der Form `name: wert` besteht,
- ein fehlendes oder leeres Pflichtfeld,
- bei Almanach-Einträgen ein Front Matter, das Writer nicht erkennt; statt des fehlenden `name` nennt die Meldung die Ursache, zum Beispiel "Writer erkennt kein Front Matter. Es fehlt die schließende Zeile `---`.",
- ein Wert der falschen Art, zum Beispiel eine Liste, wo Text stehen soll, oder `90.000`, `-3`, `+90000` oder `"90000"`, wo eine ganze Zahl ab 0 ohne Punkt, Komma, Vorzeichen und Anführungszeichen stehen soll (`90000`; bei einer Zahl in Anführungszeichen nennt die Meldung die Anführungszeichen als Ursache); ein Pflichtfeld oder empfohlenes Feld mit Wert der falschen Art meldet nur diesen Fehler, nicht zusätzlich "fehlt",
- ein Feld, das doppelt steht (es gilt das erste),
- ein Verweis mit `*` auf einen Anker (wird nicht unterstützt, der Wert bleibt leer); ein Anker mit `&` allein ist erlaubt und wird übergangen,
- ein `kalender`, der aus dem Reihenordner führen könnte: `/` oder `~` am Anfang, `..`, `\`, `:` oder unsichtbare Zeichen (der Wert bleibt leer),
- bei Almanach-Einträgen ein `typ`, der nicht zum Ordner passt (es gilt der Ordner).

Hinweise sind:

- ein unbekanntes Feld in `reihe.yml` und `band.yml` (in Kapiteln und Einträgen bleiben eigene Felder ohne Meldung erhalten),
- ein unbekannter Wert in Feldern mit fester Auswahl,
- eine Lücke: ein empfohlenes Feld fehlt,
- ein Abschnitt eines Eintrags, der doppelt steht (der zweite bleibt im Freitext),
- ein zweites YAML-Dokument hinter einer Zeile `---` ("Nur das erste YAML-Dokument wird gelesen, der Rest nach `---` nicht."),
- eine Zeile im Verlauf, die Writer nicht lesen kann oder die einer früheren widerspricht (siehe "Verlauf"),
- bei Ereignissen ein Datum, Name oder eine Quelle, mit denen Writer nichts anfangen kann (siehe "Ereignisse"),
- eine Markdown-Datei mit mehr als 100.000 Tabellenzellen ("Die Datei hat mehr als 100.000 Tabellenzellen, Writer liest ihre Tabellen als Text.", siehe "Größengrenzen"),
- eine Markdown-Datei mit mehr als 100.000 Zeilenumbrüchen und Satzzeichen ("Die Datei hat mehr als 100.000 Zeilenumbrüche und Satzzeichen, Writer liest sie als einfachen Text.", siehe "Größengrenzen").

Eine Zahl in einem Textfeld gilt als Text, so wie sie geschrieben ist (`kapitel: 9.5`). Wo eine Liste erwartet wird, darf auch ein einzelner Text stehen. Wahrheitswerte sind nur `true` und `false`.

### Meldungen beim Laden des Reihenordners

Beim Laden des Reihenordners steht vor jeder Meldung der Pfad ab dem Reihenordner, mit `/`. Meldungen zu einer ganzen Datei oder zu einem Ordner nennen keine Zeile:

```
baende/01-erster-band/band.yml: Zeile 2, Feld `titel`: Pflichtfeld fehlt oder ist leer.
baende/02-zweiter-band/band.yml: Die Datei `band.yml` fehlt, der Band erscheint nur mit seinem Ordnernamen.
```

Die Meldungen sind nach Pfad und dann nach Zeile geordnet. Der Hinweis, dass weitere Meldungen zu einer Datei ausgelassen sind, steht am Ende dieser Datei.

Gar nicht lädt Writer einen Ordner in drei Fällen:

| Meldung | Ursache |
|---|---|
| "Unter diesem Pfad liegt kein Ordner." | Den Ordner gibt es nicht, oder der Pfad zeigt auf eine Datei. |
| "Kein Reihenordner: Die Datei `reihe.yml` fehlt." | Direkt im Ordner liegt keine Datei `reihe.yml`. |
| "Der Reihenordner ist nicht lesbar: ..." | Der Ordner lässt sich nicht öffnen, die Meldung nennt den Grund. |

Fehler beim Laden sind außerdem:

| Meldung | Ursache |
|---|---|
| "Die Datei `band.yml` fehlt, der Band erscheint nur mit seinem Ordnernamen." | Ein Ordner unter `baende/` hat keine `band.yml`. |
| "Die Datei ist größer als 64 KB, Writer liest sie nicht." | `reihe.yml` oder `band.yml` ist zu groß. |
| "Die Datei ist größer als 4 MB, Writer liest sie nicht." | Ein Kapitel, Eintrag oder die Kalenderdatei ist zu groß. |
| "Die Reihe ist zusammen größer als 256 MB, Writer liest diese Datei nicht mehr." | Alle Dateien der Reihe zusammen sind zu groß. Writer liest `reihe.yml`, den Kalender, die Bände und dann den Almanach; eine Datei, die nicht mehr in den Rest passt, liest er nicht. |
| "Die Kalenderdatei fehlt, Writer rechnet ohne Kalender." | Unter dem Pfad aus `kalender` in `reihe.yml` liegt nichts, oder ein Teil des Pfades ist kein Ordner. |
| "Die Datei ist kein gültiges UTF-8, Writer liest sie nicht." | Die Datei ist in einer anderen Zeichenkodierung gespeichert oder keine Textdatei. |
| "Die Datei ist nicht lesbar: ..." | Die Datei lässt sich nicht öffnen oder lesen, die Meldung nennt den Grund. |
| "Der Ordner ist nicht lesbar: ..." | Ein Ordner im Reihenordner lässt sich nicht öffnen. |
| "Nicht lesbar: ..." | Writer kann nicht feststellen, was an diesem Pfad liegt. |
| "Keine gewöhnliche Datei, Writer liest sie nicht." | An der Stelle liegt etwas anderes als eine Datei, etwa eine Pipe, oder statt `band.yml` ein Ordner. |
| "Zweiter Name einer Datei (harte Verknüpfung), Writer liest sie nicht." | Die Datei hat noch einen zweiten Namen, der außerhalb der Reihe liegen kann (siehe "Was Writer lädt"). Ein Kapitel bleibt dann in der Gliederung, ohne Angaben aus dem Front Matter. |
| "Verknüpfung, Writer folgt ihr nicht." | Nur bei `reihe.yml`, `band.yml` und der Kalenderdatei ein Fehler, weil die Angaben dann fehlen; bei der Kalenderdatei auch, wenn ein Ordner auf dem Weg zu ihr eine Verknüpfung ist. |
| "Ein anderer Eintrag hat denselben Dateinamen ohne Endung, die Datei wird nicht geladen." | Zwei Einträge eines Typs unterscheiden sich nur in der Schreibweise der Endung, zum Beispiel `mole.md` und `mole.MD`. Es gilt die erste in der Reihenfolge, hier `mole.MD`. |

Fehlt die Kalenderdatei, ist sie nicht lesbar oder hat sie einen Fehler, rechnet Writer ohne Kalender: Er prüft keine Erzählzeiten und rechnet keine Daten, auch nicht gregorianisch. Dasselbe gilt, wenn `reihe.yml` nicht lesbar ist oder ihr `kalender` abgelehnt wird.

Ein Kapitel, dessen Datei Writer nicht liest, bleibt in der Gliederung, ohne Angaben aus dem Front Matter. Ein Band ohne lesbare `band.yml` bleibt mit seinem Ordnernamen und seinen Kapiteln in der Gliederung. Ein Eintrag, dessen Datei Writer nicht liest, fehlt. Ist `reihe.yml` nicht lesbar, lädt Writer Bände und Einträge trotzdem.

Hinweise beim Laden sind außerdem:

| Meldung | Ursache |
|---|---|
| "Verknüpfung, Writer folgt ihr nicht." | `almanach/`, `baende/` oder `manuskript/` ist eine Verknüpfung, oder in `baende/`, `almanach/`, `manuskript/` oder einem Typ-Ordner liegt eine. |
| "Unbekannter Ordner, sein Inhalt wird nicht geladen." | Ein Ordner unter `almanach/` gehört zu keinem Typ, zum Beispiel `Figuren/` statt `figuren/`. |
| "Die Datei liegt in keinem Typ-Ordner und wird nicht geladen." | Eine Markdown-Datei liegt direkt in `almanach/`. |
| "Unterordner, sein Inhalt wird nicht geladen." | In einem Typ-Ordner oder in `manuskript/` liegt ein Ordner. |
| "Der Name ist kein gültiges UTF-8, wird nicht geladen." | Der Datei- oder Ordnername ist in einer anderen Zeichenkodierung gespeichert. |
| "Feld `erzaehlzeit.beginn`: ..." (ebenso `erzaehlzeit.ende`) | Der Kalender kann die Erzählzeit eines Bandes oder Kapitels nicht lesen, die Meldung nennt den Grund. Sie nennt keine Zeile. |
| "Feld `datum`: ..." (ebenso `ende`) in einem Kapitel | Der Kalender kann das Datum in der Kommentarzeile einer Szene nicht lesen (siehe "Szenen"), die Meldung nennt den Grund und die Zeile. |
| "Der Verweis [[Name]] passt zu mehreren Einträgen: ... Writer zählt ihn bei keinem." | Ein Verweis im Text eines Kapitels oder Eintrags führt zu mehr als einem Eintrag, siehe "Verweise". Die Meldung nennt die Zeile und die passenden Einträge als `<typ-ordner>/<kennung>`, höchstens fünf, dazu wie viele es außerdem sind. |

## reihe.yml

```yaml
titel: Die Chroniken von Muschelhafen
sprache: de
kalender: almanach/zeit/kalender.md
typografie:
  anfuehrungszeichen: deutsch
  gedankenstrich: halbgeviert
tagesziel_woerter: 1000
```

| Feld | Pflicht | Inhalt | Ohne Angabe |
|---|---|---|---|
| `titel` | ja | Titel der Reihe | Fehler |
| `sprache` | nein | Sprachkennung, zum Beispiel `de` oder `de-AT` | `de` |
| `kalender` | nein | Pfad zur Kalenderdatei, relativ zum Reihenordner und in ihm, zum Beispiel `almanach/zeit/kalender.md`; Leerraum am Rand fällt weg | gregorianischer Kalender |
| `typografie` | nein | Regeln des Editors, siehe unten | alles `aus` |
| `stil` | nein | Stilregeln der Reihe, siehe "Stilregeln" | keine Stilprüfung |
| `erwaehnungen` | nein | Anreden und Ausnahmen beim Erkennen von Namen, siehe "Erwähnungen" | nur die mitgelieferten Anreden |
| `tagesziel_woerter` | nein | Tagesziel in Wörtern als ganze Zahl ab 0, siehe "Wortzahl und Ziele" | kein Tagesziel |

`typografie` hat zwei Felder. Ein unbekannter Wert ergibt einen Hinweis, dann gilt `aus`.

| Feld | Werte | Ohne Angabe |
|---|---|---|
| `anfuehrungszeichen` | `deutsch` („…“ und ‚…‘), `franzoesisch` (»…« und ›…‹), `schweizerisch` («…» und ‹…›), `aus` | `aus` |
| `gedankenstrich` | `halbgeviert` (Halbgeviertstrich), `geviert` (Geviertstrich), `aus` | `aus` |

Beim Tippen wandelt die Schreibfläche nach diesen Regeln um. Was schon im Text steht, bleibt dabei, wie es ist; die Prüfung der Typografie meldet es (siehe "Typografie prüfen").

### Einstellungen in Writer

Typografie und Kalenderdatei gehören zur Reihe und stehen deshalb in der `reihe.yml`. Beide lassen sich in den Einstellungen von Writer setzen (Reiter "Typografie" und "Kalender", für eine offene Reihe). Writer ändert dabei nur die Zeilen der betroffenen Felder: Er ersetzt den Wert, ein Kommentar dahinter bleibt stehen. Fehlt `typografie`, hängt er den Block am Ende der Datei an; eine Regel, die fehlt und `aus` sein soll, schreibt er nicht. Die Kalenderdatei wählt man im Reihenordner; "Gregorianisch rechnen" entfernt die Zeile `kalender`, auch eine, die nicht gilt (der Reiter zeigt das an). Einen Pfad, den `kalender` nicht annimmt (außerhalb des Reihenordners, mit `:`, `\`, unsichtbaren Zeichen, mit `~` oder einem Leerzeichen am Anfang oder einem Leerzeichen am Ende), lehnt Writer ab und nennt den Grund. Steht ein Feld doppelt in der Datei, ist `typografie` in geschweiften Klammern geschrieben, reicht ein Wert über mehrere Zeilen, hat die Datei gemischte Zeilenenden oder fehlt ihr der Titel, ändert Writer nichts und meldet das; der Wert lässt sich dann von Hand eintragen.

Alle anderen Einstellungen gelten für den Rechner und liegen in den Voreinstellungen der App, nie im Reihenordner: die Schreibmodi (Fokus, Schreibmaschine), die Liste der bekannten Reihenordner und ob Writer beim Start die zuletzt offenen Reihen wieder öffnet.

### Stilregeln

`stil` ist das Regelwerk der Reihe für die Stilprüfung (siehe "Stil prüfen"). Jede Regel ist aus, solange sie nicht gesetzt ist.

```yaml
stil:
  wortwiederholung: 30
  fuellwoerter: [standard, quasi]
  satzlaenge: 40
  dialogquote:
    min: 10
    max: 60
  regeln:
    - name: Keine Gedankenstriche
      verboten: ["\u2014", "\u2013"]
      hinweis: Bindestrich schreiben.
    - name: Kein Zufall
      verboten: [plötzlich, auf einmal]
```

| Feld | Inhalt | Grenzen |
|---|---|---|
| `wortwiederholung` | Abstand in Wörtern: Steht dasselbe Wort innerhalb dieses Abstands noch einmal, ist das ein Fund | 1 bis 1000; `0` heißt aus |
| `fuellwoerter` | Liste einzelner Wörter (siehe "Stil prüfen", "Wort"), Groß- und Kleinschreibung egal. Der Eintrag `standard` steht für die mitgelieferte deutsche Liste | höchstens 500 Wörter, die mitgelieferten eingerechnet |
| `satzlaenge` | Höchstzahl der Wörter eines Satzes | 1 bis 1000; `0` heißt aus |
| `dialogquote` | `min` und `max`: Anteil der Wörter in Anführungszeichen je Kapitel in Prozent. Eines der beiden genügt | je 0 bis 100, `min` nicht über `max` |
| `regeln` | Eigene Regeln, jede mit `name` (Pflicht), `verboten` (Pflicht, ein Text oder eine Liste) und `hinweis` (frei, steht im Fund) | höchstens 20 Regeln, je Regel 10 Einträge in `verboten`, je Eintrag 100 Zeichen und 8 Wörter |

- Ein Wert über der Grenze ist ein Fehler, das Feld gilt dann als nicht gesetzt. Liegt `min` über `max`, prüft Writer die Dialogquote nicht. Bei zu vielen Füllwörtern, Regeln oder Einträgen nimmt Writer die ersten und gibt einen Hinweis.
- Ein Eintrag in `fuellwoerter`, der kein einzelnes Wort ist (etwa `ein bisschen`), zählt nicht und ergibt einen Hinweis. Mehrere Wörter und Zeichen gehören in eine Regel.
- Eine Regel ohne `name` oder ohne Eintrag in `verboten` ist ein Fehler, Writer wendet sie nicht an. Leere Einträge und doppelte fallen weg, ein Eintrag mit mehr als 100 Zeichen, mit mehr als 8 Wörtern oder mit Steuerzeichen wie Tabulator oder Zeilenumbruch zählt nicht und ergibt einen Hinweis.
- `verboten` steht wie geschrieben, Leerzeichen am Rand zählen mit. Zeichen, die sich schlecht tippen lassen, schreibt man in doppelten Anführungszeichen mit ihrem Code: `"\u2014"` ist der Geviertstrich, `"\u2013"` der Halbgeviertstrich.
- Die Stilregeln hängen nicht an `typografie`: Eine eigene Regel meldet, was in `verboten` steht, was auch immer `typografie` sagt. Zeichen, die nicht zu `typografie` passen, meldet die Prüfung der Typografie von selbst.

Die mitgelieferte Liste der Füllwörter: eigentlich, irgendwie, irgendwo, sozusagen, quasi, gewissermaßen, ziemlich, einigermaßen, durchaus, regelrecht, geradezu, förmlich, letztlich, letztendlich, schlichtweg, nämlich, übrigens, überhaupt, bekanntlich, offenbar, offensichtlich, selbstverständlich, natürlich, sicherlich, wohl, halt, einfach, wirklich, tatsächlich, relativ, vergleichsweise, ungefähr, womöglich, grundsätzlich.

## band.yml

```yaml
band: 1
titel: Das Nebelhorn
status: in-schreibung
erzaehlzeit:
  beginn: 1488-04-01
  ende: 1488-06-30
ziel_woerter: 90000
```

| Feld | Pflicht | Inhalt |
|---|---|---|
| `band` | nein | Anzeige der Bandnummer, Zahl oder Text (`1`, `Q4`) |
| `titel` | ja | Titel des Bandes |
| `status` | nein | `idee`, `planung`, `in-schreibung`, `rohfassung`, `ueberarbeitung` oder `abgeschlossen`; ein anderer Wert bleibt erhalten und ergibt einen Hinweis |
| `erzaehlzeit` | nein | `beginn` und `ende` als Datum im Kalender der Reihe |
| `ziel_woerter` | nein | Ziel-Umfang in Wörtern als ganze Zahl ab 0, siehe "Wortzahl und Ziele" |

## Kapitel

Ein Kapitel ist eine Markdown-Datei unter `manuskript/`. Das Front Matter steht zwischen zwei Zeilen `---` am Anfang. Es ist ganz freiwillig: Ein Kapitel ohne Front Matter ist gültig. Hinter der ersten Zeile `---` darf nichts stehen, hinter der schließenden stören Leerzeichen und Tabulatoren nicht; das gilt auch für Almanach-Einträge und ebenso für Gliederung, Prüfregeln und Formatieren.

```markdown
---
titel: Die Flutmarke
kapitel: 3
stand: rohfassung
pov: Merle Fanholt
erzaehlzeit:
  beginn: 1488-04-02
  ende: 1488-04-03
---
# Die Flutmarke
```

| Feld | Inhalt |
|---|---|
| `titel` | Titel des Kapitels |
| `kapitel` | Anzeige der Kapitelnummer, Zahl oder Text (`3`, `9.5`, `Epilog`) |
| `stand` | `skizze`, `rohfassung`, `ueberarbeitet` oder `final`; ein anderer Wert ergibt einen Hinweis |
| `pov` | Erzählperspektive, Text |
| `erzaehlzeit` | `beginn` und `ende` als Datum im Kalender der Reihe |

Alle anderen Felder (`tags`, `date`, `status` und eigene) bleiben erhalten und werden ohne Meldung übergangen. Der Stand heißt `stand` und nicht `status`, damit ein vorhandenes `status` nicht anders gelesen wird. Angaben je Szene stehen im Text, siehe "Szenen".

### Szenen

Ein Kapitel besteht aus Szenen. Writer liest sie aus dem Text und schreibt dabei nichts in die Datei. Nur das Umordnen ändert die Datei, siehe "Umordnen".

```markdown
# Die Flutmarke

Die erste Szene beginnt hier.

---

Die zweite Szene beginnt hier.

## Werkstatt

- Notizen, die keine Szene sind.
```

- Ein Szenenwechsel ist eine Trennlinie auf einer eigenen Zeile: `---`, `***` oder `___`. Trennlinien in Zitaten und Listen und die Zeilen des Front Matter zählen nicht. Überschriften teilen keine Szenen.
- Vor der Trennlinie muss eine Leerzeile stehen. Steht `---` direkt unter einer Textzeile, macht Markdown diese Zeile zur Überschrift, und es gibt dort keinen Szenenwechsel.
- Ein Teil ohne eigenen Absatz Fließtext ist keine Szene und zählt nicht mit. So wird der Kopf eines Kapitels aus Titel, Untertitel und Motto vor der ersten Trennlinie keine eigene Szene; doppelte Trennlinien und eine Trennlinie am Ende ergeben keine leere Szene.
- Die Werkstatt (siehe "Werkstatt und Kommentare") beendet die Szenen des Kapitels. Was danach folgt, ist keine Szene.
- Szenen werden ab 1 gezählt. Die Gliederung zeigt eine Szene mit Nummer und ihren ersten Worten (höchstens etwa 60 Zeichen) unter dem Kapitel, aber nur bei Kapiteln mit mehr als einer Szene. Ein Klick setzt den Cursor an den Anfang ihres ersten Absatzes.

**Angaben je Szene.** Wer eine Szene erzählt, wo und wann sie spielt, steht in einer Kommentarzeile direkt am Anfang der Szene. Sie ist freiwillig; ohne sie hat die Szene keine eigenen Angaben:

```markdown
---

<!-- perspektive: Bernadette; ort: Hafen; datum: 1488-04-02 -->
Am Kai war es still.
```

| Schlüssel | Inhalt |
|---|---|
| `perspektive` | Erzählperspektive der Szene, Text wie `pov` im Kapitel |
| `ort` | Ort der Szene, Text |
| `datum` | wann die Szene spielt oder beginnt, eine der Datumsformen des Kalenders (siehe "Datumsformen") |
| `ende` | wann sie endet, wenn sie länger dauert; Tag, Monat oder Jahr in `ende` gehört noch dazu |

- Alles steht auf einer Zeile zwischen `<!--` und `-->`, je Angabe `schlüssel: wert`, dazwischen ein Semikolon. Jede Angabe darf fehlen, die Reihenfolge ist egal. Ein Wert kann kein Semikolon enthalten. Steht ein Schlüssel doppelt, zählt der erste. Steht nur eins von `datum` und `ende` da, gilt es allein.
- Gewöhnliche Kommentare am Szenenanfang bleiben Kommentare. Als Angaben liest Writer eine Zeile nur, wenn sie allein auf ihrer Zeile steht, jeder Teil zwischen den Semikolons die Form `schlüssel: wert` mit einem einzigen Wort als Schlüssel hat und mindestens einer der vier Schlüssel vorkommt, kleingeschrieben wie oben. `<!-- Ort: noch prüfen -->` und `<!-- ort: Hafen; bitte noch prüfen -->` sind also Notizen. Eine Notiz ergibt nie eine Meldung. Eigene Schlüssel neben den vier bekannten (`stimmung: düster`) übergeht Writer ebenfalls ohne Meldung.
- Einen Wert in `datum` oder `ende` ohne eine einzige Ziffer (`datum: noch offen`) liest Writer nicht als Datum, das Feld bleibt leer. Kann der Kalender ein Datum nicht lesen, meldet Writer das beim Laden mit der Zeile. Ein `ende` vor dem `datum` macht das Datum der Szene unlesbar, wie bei einem Kapitel.
- Am Anfang der Szene heißt: vor allem anderen in ihr, auch vor einer Überschrift. In der ersten Szene eines Kapitels muss die Zeile direkt vor dem ersten Absatz stehen, denn was darüber steht (Titel, Untertitel, Motto), gehört zum Kopf des Kapitels. Gewöhnliche Kommentare dürfen davor und dahinter stehen; stehen mehrere Zeilen mit Angaben da, zählt die erste.

Die Zeile wandert beim Umordnen mit ihrer Szene mit, zählt nicht zur Wortzahl und geht wie jeder Kommentar nie in den Export. Eine Liste im Front Matter des Kapitels gibt es nicht, weil Writer sie bei jedem Umordnen umschreiben müsste.

### Umordnen

In der Gliederung lassen sich Kapitel innerhalb ihres Bandes an eine andere Stelle und in einen anderen Band ziehen, Szenen innerhalb ihres Kapitels und in ein anderes Kapitel, auch eines anderen Bandes. Writer ändert dabei so wenig wie möglich.

**Kapitel.** Die Nummern am Anfang der Dateinamen bleiben an ihrem Platz, der Rest der Namen wandert mit den Kapiteln:

```
vorher             "Abschied" vor "Ankunft" gezogen
00-prolog.md       00-prolog.md
01-ankunft.md      01-abschied.md
02-flutmarke.md    02-ankunft.md
03-abschied.md     03-flutmarke.md
```

- Eine Nummer ist die Ziffernfolge am Anfang des Dateinamens, so wie sie geschrieben ist (`01`, `1`, `010`). Ein Kapitel ohne Nummer am Anfang lässt sich nicht verschieben, und kein anderes über es hinweg; es bleibt aber an seinem Platz, wenn sich davor oder dahinter etwas ändert.
- Im Front Matter ändert Writer nur das Feld `kapitel`, und nur dort, wo eine ganze Zahl steht: Diese Zahlen bleiben in ihrer Folge und gehen in der neuen Reihenfolge an die Kapitel, die eine solche Zahl hatten. Werte wie `Prolog` oder `9.5` und Kapitel ohne das Feld bleiben, wie sie sind. Writer ersetzt nur die Ziffern in der einen Zeile; Anführungszeichen, Leerzeichen und ein Kommentar dahinter bleiben stehen.
- Steht `kapitel` doppelt oder reicht sein Wert über mehrere Zeilen, tragen zwei Kapitel dieselbe Nummer im Dateinamen oder liegt am neuen Namen schon etwas anderes, ordnet Writer nichts um und sagt warum.
- Quellen im Almanach wie `Band 1, Kapitel 3` oder `Band 1, 3` (siehe "Ereignisse") finden ihr Kapitel über `kapitel`. Ändert sich diese Zahl, zieht Writer die Quelle mit, in Einträgen jeder Art: Aus `Band 1, Kapitel 3` wird `Band 1, Kapitel 1`, wenn das Kapitel jetzt die 1 trägt. Writer ändert nur das Feld `quelle` und darin nur die Ziffern des Kapitels; freier Text, `Band 1, Prolog`, Quellen anderer Bände, der Verlauf und der Text des Eintrags bleiben, wie sie sind.
- Was Writer nicht sicher anpassen kann, lässt er stehen, ordnet trotzdem um und nennt die Einträge danach: eine Quelle in ungewöhnlicher Schreibweise (etwa mit `\x20` statt eines Leerzeichens oder über mehrere Zeilen), einen Eintrag, den Writer wegen eines Fehlers nicht liest, und eine Quelle, deren Zahl danach zu einem anderen Kapitel führt, weil zwei Kapitel dieselbe tragen. Dateien im Almanach, die Writer gar nicht erst öffnet (Verknüpfungen, Dateien mit einem zweiten Namen oder über 4 MB), nennt er dabei nicht; darauf weist er beim Laden hin.

**Kapitel in einen anderen Band.** Ein Kapitel lässt sich zwischen die Kapitel eines anderen Bandes ziehen oder auf die Zeile des Bandes, dann steht es an seinem Ende. Im Kontextmenü eines Kapitels bringt "In Band verschieben" es ebenfalls ans Ende des gewählten Bandes. Das Ende ist die Stelle hinter dem letzten Kapitel mit einer Nummer im Dateinamen, also vor einem `anhang.md`. In beiden Bänden gelten die Regeln von oben:

```
vorher                      "Abschied" vor "Sturm" gezogen
01-erster-band/             01-erster-band/
  00-prolog.md                00-prolog.md
  01-ankunft.md               01-ankunft.md
  02-abschied.md              02-flutmarke.md
  03-flutmarke.md
02-zweiter-band/            02-zweiter-band/
  01-ebbe.md                  01-ebbe.md
  02-sturm.md                 02-abschied.md
                              03-sturm.md
```

- Im alten Band rücken die Kapitel dahinter nach, die Nummern der Dateinamen bleiben an ihren Plätzen, und die letzte wird frei. Im neuen Band kommt die Nummer nach der letzten dazu, geschrieben wie diese (`02` ergibt `03`, `9` ergibt `10`). In einem Band ohne Kapitel behält das Kapitel seinen Dateinamen.
- In beiden Bänden rücken nur Kapitel mit einer Nummer am Anfang des Dateinamens nach. Eines ohne (etwa `anhang.md` am Ende) behält Namen und Platz, und die neue Nummer folgt auf die letzte vergebene: Hinter `01-ebbe.md` und `02-sturm.md` kommt `03-abschied.md`, danach steht weiter `anhang.md`. Hinter `anhang.md` lässt sich kein Kapitel ablegen; Writer verschiebt dann nichts und nennt die Datei. Hat der neue Band nur Kapitel ohne Nummer, behält das Kapitel seinen Dateinamen und steht dort, wo dieser es einordnet. Ein Kapitel ohne Nummer lässt sich nur in einen Band ohne Kapitel verschieben.
- Trägt das Kapitel in `kapitel` eine ganze Zahl, fällt im alten Band die höchste weg, und im neuen kommt die nächste nach der höchsten dazu. In dieser Folge zählt auch die Zahl eines Kapitels mit, dessen Dateiname keine Nummer hat. Steht dort noch keine ganze Zahl, behält das Kapitel seine. Werte wie `Prolog` wandern unverändert mit, und die Zahlen beider Bände bleiben dann, wie sie sind.
- Liegt im neuen Band am neuen Namen schon etwas anderes, auch nur mit anderer Groß- und Kleinschreibung auf einem Laufwerk, das sie nicht unterscheidet, verschiebt Writer nichts und nennt den Namen. Das gilt auch, wenn der neue Band nicht mehr die Kapitel hat, die die Gliederung zeigt; Writer lädt sie dann neu.
- Quellen im Almanach folgen mit Band und Kapitel: Aus `Band 1, Kapitel 2` wird `Band 2, Kapitel 2`, aus `Band 1, Prolog` wird `Band 2, Prolog`. Hat der neue Band kein Feld `band`, gibt es keine Quelle, die zum Kapitel führt; Writer lässt sie stehen und nennt die Einträge.
- Ein als gewollt gemerkter Fund hängt am Dateinamen und erscheint für ein verschobenes Kapitel wieder als offen (siehe "Fundliste und gewollte Funde").

**Szenen.** Die Texte der Szenen tauschen in der Kapiteldatei die Plätze. Zeigt die Gliederung nicht mehr die Szenen, die in der Datei stehen, etwa weil seit dem Laden eine dazukam, verschiebt Writer nichts und lädt die Gliederung neu. Was vor dem ersten Absatz des Kapitels steht (Titel, Untertitel, Motto, gewöhnliche Kommentare), die Trennlinien, Teile ohne eigenen Absatz und die Werkstatt bleiben an ihrer Stelle. Fußnoten, die in einer Szene stehen, wandern mit ihr, ebenso die Kommentarzeile mit ihren Angaben (siehe "Szenen"), auch bei der ersten Szene. Leerzeichen und Tabulatoren am Anfang der ersten Zeile einer Szene wandern mit ihr, im Kapitel und in ein anderes Kapitel; die nachrückende Szene behält ihre eigenen. Eine Szene, die mit einer Überschrift, einem Zitat, einer Liste, einem eingerückten Codeblock (vier Leerzeichen oder ein Tabulator) oder einem gewöhnlichen Kommentar beginnt, kann nicht die erste des Kapitels werden: Ihr Anfang zählte dort zum Kopf des Kapitels. Steht die Zeile mit den Angaben der ersten Szene direkt unter einem Motto, braucht sie davor eine Leerzeile, sonst rutschte der Text der nachrückenden Szene ins Motto und Writer verschiebt nichts.

**Szenen in ein anderes Kapitel.** Eine Szene lässt sich zwischen die Szenen eines anderen Kapitels ziehen oder auf die Zeile eines Kapitels, dann steht sie an seinem Ende (vor der Werkstatt). Writer schreibt dabei beide Kapiteldateien und nimmt nur den Text der Szene mit:

- Im alten Kapitel fällt mit der Szene eine Trennlinie weg, die davor, bei der ersten Szene die danach. Im neuen Kapitel kommt eine dazu, geschrieben wie die erste Trennlinie, die das Kapitel schon hat, sonst `---`. Kopf, Werkstatt und die übrigen Trennlinien beider Kapitel bleiben, wie sie sind.
- Die einzige Szene eines Kapitels lässt sich nicht hinausziehen; ein Kapitel ohne Szene entsteht so nie.
- Hat das neue Kapitel noch keine Szene, aber direkt vor der Stelle schon eine Zeile mit Angaben, verschiebt Writer nichts und nennt den Grund: Die Zeile gälte sonst für die verschobene Szene.
- Fußnoten, die in der Szene stehen, wandern mit. Eine Fußnote, die außerhalb der Szene steht (etwa gesammelt am Ende des Kapitels) und nur von dieser Szene benutzt wird, wandert ebenfalls mit und steht danach am Ende der Szene. Benutzt noch anderer Text des alten Kapitels eine Fußnote der Szene, verschiebt Writer nichts und nennt die Fußnote. Steht in der Szene die Fußnote eines anderen Teils des Kapitels, die sie selbst nicht benutzt (etwa am Kapitelende gesammelt, also in der letzten Szene), bleibt sie im alten Kapitel. Am Ende des neuen Kapitels kommt die Szene vor die dort gesammelten Fußnoten. Eine Fußnote, auf die nichts verweist, bleibt im alten Kapitel. Zeigte ein Verweis danach auf eine andere Fußnote oder auf keine, verschiebt Writer nichts. Stand eine mitgenommene Fußnote ohne Leerzeile direkt über einer Trennlinie oder anderem Text, lässt Writer dort eine Leerzeile stehen; sonst würde der Absatz davor über `---` zur Überschrift. Ebenso trennt in der verschobenen Szene eine Leerzeile die Absätze, zwischen denen die Fußnote eines anderen Teils stand.
- Trägt eine Fußnote der Szene einen Namen, den das neue Kapitel schon verwendet (`[^1]` in beiden), bekommt sie in der verschobenen Szene einen freien Namen: eine Zahl die nächste nach der größten verwendeten, ein anderer Name den Zusatz `-2`, `-3` und so weiter.
- Was zu einer Szene gehört, wandert nur mit, wenn es innerhalb ihres Textes steht, wie die Kommentarzeile mit ihren Angaben.
- Writer sichert zuerst das neue Kapitel, dann das alte. Scheitert das zweite, schreibt er das erste zurück. Bricht der Rechner dazwischen ab, steht die Szene höchstens in beiden Kapiteln, nie in keinem. Zeigt die Gliederung in einem der beiden Kapitel nicht mehr die Szenen, die in der Datei stehen, verschiebt Writer nichts. Danach wählt die Gliederung die Szene in ihrem neuen Kapitel.

**Sicherheit.** Writer plant das Umordnen ganz, bevor er etwas schreibt, und folgt dabei keiner Verknüpfung. Den Ordner `manuskript` jedes beteiligten Bandes öffnet er dafür einmal und liest, schreibt und benennt danach nur noch in dem geöffneten Ordner; tauscht ein anderes Programm währenddessen einen Ordner oder eine Datei gegen eine Verknüpfung, eine Pipe oder eine sehr große Datei, schreibt Writer auf dem Mac und unter Linux nicht an einen anderen Ort und bleibt nicht hängen. Eine Datei, die sich inzwischen von außen geändert hat, überschreibt er nicht; eine Lücke bleibt: Schreibt ein anderes Programm genau zwischen Writers Vergleich und dem Ersetzen in eine Kapiteldatei, geht diese fremde Änderung verloren. Beim Umbenennen ersetzt er keine vorhandene Datei. Auf Laufwerken, die das nicht in einem Schritt können (etwa Netzlaufwerke über SMB oder exFAT), prüft er den Namen unmittelbar davor; legt genau dazwischen ein anderes Programm dort eine Datei an, wird sie ersetzt. Lassen sich im Ordner `manuskript` oder im Ordner eines Eintrags, dessen Quelle sich ändert, keine Dateien anlegen, ordnet Writer nichts um. Vor dem Umordnen von Kapiteln sichert er auch ein offenes Formular des Almanachs; geht das nicht, ordnet er nicht um. Scheitert ein Schritt, nimmt er die Schritte davor zurück. Bricht der Rechner mittendrin ab, liegt jede Datei mit ihrem ganzen Text unter ihrem alten oder ihrem neuen Namen; Writer schreibt erst die Einträge im Almanach, dann die Kapitel, deshalb können Quellen dann schon die neue Zahl nennen und die Kapitel noch die alte tragen. Ein Kapitel auf dem Weg in einen anderen Band liegt dabei immer in genau einem der beiden Ordner; Writer macht im neuen Band erst Platz, verschiebt dann das Kapitel und lässt zuletzt den alten Band nachrücken. Tauschen zwei Kapitel ihre Namen (`01-kapitel.md` und `02-kapitel.md`), trägt eines dazwischen kurz einen Namen mit `.umordnen.md` am Ende; eine solche Datei bleibt ein Kapitel in der Gliederung und lässt sich von Hand zurückbenennen. Wie bei jedem Sichern bekommt eine Datei mit gemischten Zeilenenden dabei einheitliche; das betrifft nur Kapitel, deren `kapitel` sich ändert, Einträge, deren Quelle sich ändert, und das Kapitel einer verschobenen Szene. Das Tagesziel in `reihe.yml` und den Ziel-Umfang in `band.yml` sichert Writer auf demselben Weg.

**Rückgängig.** "Umordnen rückgängig" im Menü Bearbeiten (⌥⌘Z) nimmt die Schritte einzeln zurück, den neuesten zuerst, höchstens die letzten 50 und nur, bis das Fenster geschlossen wird. Dieselbe Reihenfolge wie vorher ergibt dieselben Dateinamen, dieselben Werte von `kapitel`, dieselben Quellen im Almanach und denselben Text, Zeichen für Zeichen; Quellen, die Writer beim Umordnen nicht anpassen konnte, lässt er auch dabei stehen; nur einheitlich gewordene Zeilenenden bleiben. Ein Kapitel, das in einen anderen Band gewandert ist, bekommt wie alle Kapitel der beiden Bände genau den Dateinamen und den Wert von `kapitel` zurück, den es vorher hatte, auch bei Lücken in den Nummern; was seitdem im Text dazukam, bleibt. Eine Quelle, die vorher zu keinem Kapitel führte und erst durch das Verschieben eines gefunden hat (etwa `Band 2, Kapitel 3`, solange Band 2 zwei Kapitel hatte), lässt Writer dabei stehen. Hat einer der beiden Bände seitdem andere Kapitel oder trägt ein Kapitel, dessen `kapitel` sich beim Verschieben geändert hat, inzwischen einen anderen Wert, lässt sich der Schritt nicht mehr zurücknehmen; dann fallen auch die älteren Schritte in diesen Bänden weg, weil ihre Dateinamen jetzt andere Kapitel meinen. Eine Szene, die in ein anderes Kapitel gewandert ist, nimmt Writer zurück, indem er beide Dateien wieder genau so schreibt wie vorher, zuerst das alte Kapitel, dann das neue. Hat sich das Kapitel einer verschobenen Szene seitdem geändert (bei einer Szene in einem anderen Kapitel: eines der beiden) oder ist seine Datei nicht mehr da, lässt sich dieser Schritt nicht mehr zurücknehmen und Writer schreibt nichts; Writer sagt das, und der nächste Aufruf nimmt den Schritt davor.

**Änderungsdatum.** Eine Kapiteldatei, deren `kapitel` sich beim Umordnen ändert, bekommt ein neues Änderungsdatum, damit ein Abgleich nach "zuletzt geändert gewinnt" die neue Nummer überträgt; eine nur umbenannte behält ihres. Als Bearbeitung zählt Umordnen trotzdem nicht: Die Mac-App merkt sich das Datum von vorher (`~/Library/Application Support/AmiscaraWriter/umnummeriert.json`) und zeigt es in der Reihenübersicht unter "Zuletzt bearbeitet" und auf der Karte des Bandes, auch nach mehrfachem Umordnen, nach "Umordnen rückgängig" und in einem anderen Band. Das gilt, solange die Datei genau das Datum vom Umordnen trägt; danach zählt jede Änderung, auch von außen. Wer eine Szene verschiebt, bearbeitet damit ihre Kapitel. Umnummerierte Kapitel gelten als bearbeitet auf anderen Geräten, nach dem Verschieben oder Umbenennen des Reihenordners und wenn ein Umordnen mittendrin scheiterte und Writer seine Schritte zurücknahm.

### Werkstatt und Kommentare

Notizen, Lektoratsvermerke und Kommentare dürfen im Kapitel stehen. Sie gehören zur Werkstatt und nicht zum Manuskript: Sie gehen nie in Druck, Export oder Wortzahl.

```markdown
Die zweite Szene beginnt hier. <!-- Name prüfen -->

<!--
Diese Passage kürzen?
-->

## Anmerkungen zum Kapitel

- Stil-Check am Ende.
```

- Die Werkstatt beginnt genau dort, wo die Szenen enden: bei der ersten Überschrift der zweiten Ebene, die mit `Werkstatt` oder `Anmerkungen` beginnt (groß oder klein, auch kursiv oder mit Zusatz wie `## Werkstatt-Anmerkungen (intern)`), wenn vorher schon ein Absatz Fließtext steht. Sie reicht bis zum Dateiende. Vor dem ersten Absatz beginnt eine solche Überschrift keine Werkstatt, ebenso wenig in Zitaten, Listen, Code oder Kommentaren.
- Ein Kommentar ist `<!-- ... -->`, als eigener Block, der mit `<!--` beginnt, oder mitten im Satz. In anderem HTML, etwa zwischen `<div>` und `</div>`, bleibt er Teil dieses HTML. Er reicht bis einschließlich zum nächsten `-->`; Text dahinter auf derselben Zeile ist wieder Manuskript. In Code bleibt `<!--` Text. Für Kapitel über der Grenze für Zeilenumbrüche und Satzzeichen gelten einfachere Regeln, siehe Abschnitt "Größengrenzen".
- Fehlt bei einem Kommentar auf eigenen Zeilen das `-->`, reicht er bis zum Ende seines Blocks: bis zum Dateiende oder, in einem Listenpunkt, Zitat oder einer Fußnote, bis zu dessen oder deren Ende. Alles darin, auch Überschriften, ist Kommentar. Mitten im Satz ohne `-->` ist `<!--` dagegen Text.
- Beginnt hinter dem `-->` eines Kommentars auf eigenen Zeilen auf derselben Zeile ein weiterer Kommentar, reicht er bis zu seinem eigenen `-->`, auch auf späteren Zeilen. In einer Fußnote endet er spätestens am Ende dieser Fußnote oder vor einer Fußnote, die in ihr steht: Ein `-->` in der nächsten Fußnote bleibt Text, denn jede Fußnote wird für sich behalten oder weggelassen.
- Kommentare gelten auch in einer Fußnote, auf die nichts verweist, und mehrere Kommentare direkt hintereinander mitten im Satz sind je einer.
- Der Editor zeigt die Werkstatt ab ihrer Überschrift zurückgenommen, mit einer Linie links der Spalte, Kommentare gedämpft. Beides bleibt bearbeitbar.
- Export und Statistik nehmen nur den Manuskripttext: das Kapitel ohne Front Matter, Werkstatt und Kommentare. Alles andere bleibt Zeichen für Zeichen gleich, bis auf die Zeilen der Kommentare (nächster Punkt).
- Beim Herausschneiden eines Kommentars bleibt der Rest so stehen, dass Markdown ihn liest wie im Kapitel: Absätze, Überschriften, Trenner und Listen bleiben, was sie waren. Dafür gilt für die Zeile des Kommentars:
  - Ein Kommentar auf eigenen Zeilen hinterlässt eine Leerzeile, denn er trennt den Absatz davor vom Text danach. Nur wenn direkt ein Listenpunkt folgt, fallen seine Zeilen ganz weg, damit die Liste eng bleibt: am Ende eines Listenpunkts vor dem nächsten oder vor einer Liste im selben Listenpunkt. Steht er in einem Listenpunkt zwischen zwei Absätzen, bleibt die Leerzeile, und die Liste bekommt Abstände. Für Listen gelten dazu die Regeln unter "Listen an ihren Rändern" weiter unten.
  - Text, der hinter dem `-->` eines solchen Kommentars auf derselben Zeile steht, wird ein eigener Block: Vor ihm steht eine Leerzeile, wenn im selben Zitat oder Listenpunkt schon etwas vor dem Kommentar steht, und hinter ihm ebenfalls, außer es folgt direkt ein Listenpunkt. Aus `Letzter Satz.`, `<!-- x --> y` und `---` auf drei Zeilen werden so zwei Absätze und ein Szenentrenner, keine Überschrift.
  - Füllt ein Kommentar mitten in einem Absatz seine Zeilen allein, etwa eingerückt auf einer Folgezeile, fallen diese Zeilen samt Zeilenumbruch weg. Eine leere Zeile würde den Absatz teilen.
  - Steht ein Kommentar mitten im Absatz am Zeilenende, fallen auch die Leerzeichen vor ihm weg. Zwei Leerzeichen am Zeilenende wären sonst ein harter Zeilenumbruch.
  - Sonst fallen nur die Zeichen des Kommentars weg.
  - Der Rest einer Zeile bleibt Text, wenn er im Kapitel Text war. Sähe er nach dem Schnitt wie der Anfang einer Überschrift, eines Trenners, einer Liste, eines Zitats oder eines Code-Blocks aus, setzt Writer im Manuskripttext einen Rückstrich davor: Aus `--- <!-- x -->` wird `\---`, aus `#<!-- x --> Titel` wird `\# Titel`, aus `1986<!-- x -->. Jahr` wird `1986\. Jahr`. Markdown liest das Zeichen dann als Text, in Druck und Export steht der Rückstrich nicht. Das gilt auch für Text hinter dem `-->` eines Kommentars auf eigenen Zeilen: Aus `<!-- x --> # Titel` wird ein Absatz `# Titel`, keine Überschrift. Ebenso für Text hinter dem `-->` eines Kommentars, der auf der Schlusszeile eines Kommentars auf eigenen Zeilen beginnt und auf einer späteren Zeile endet: Er bleibt ein eigener Absatz wie im Kapitel, getrennt vom Rest der ersten Zeile, ohne die Leerzeichen davor, und sähe er wie der Anfang eines Blocks aus (auch eines HTML-Blocks oder Kommentars), steht ein Rückstrich davor. Aus `<!-- a --> 1986 <!-- b`, `c -->. Jahr` werden die Absätze `1986` und `. Jahr`, keine nummerierte Liste. Steht hinter dem `-->` nichts mehr, wird die nächste Zeile des Absatzes seine erste: Aus `<!-- x --><!-- a`, `b -->`, `---` wird `\---`, ein Absatz statt einer Überschrift oder eines Trenners.
  - Eine Zeile `--- <!-- Szenenwechsel -->` ist deshalb kein Szenentrenner, weder im Kapitel noch im Manuskripttext. Soll an einem Trenner eine Notiz stehen, gehört der Kommentar auf eine eigene Zeile.
  - Steht auf einer eingerückten Folgezeile eines Absatzes ein `>` als Text vor dem Kommentar, bleibt es stehen.
  - Listen an ihren Rändern bleiben, was sie im Kapitel waren, soweit Markdown das ohne den Kommentar schreiben kann:
    - Ein Kommentar, der zwischen zwei Listenpunkten nicht in den ersten Punkt eingerückt ist, trennt zwei Listen, auch in einem Zitat oder Listenpunkt. Im Manuskripttext schreibt Writer die zweite Liste mit dem anderen Listenzeichen, denn nur so liest Markdown zwei Listen: Aus `- a`, `<!-- x -->`, `- b` wird `- a`, Leerzeile, `* b`; aus `1. a`, `<!-- x -->`, `1. b` wird `1. a`, Leerzeile, `1) b`. Beide Listen bleiben eng, und eine nummerierte Liste beginnt wieder bei ihrer eigenen Zahl. Stehen die beiden Listen in einem Listenpunkt, fällt auch die Leerzeile weg (`  1. a`, `  1) b`), damit die Liste dieses Punkts keine Abstände bekommt; nur eine zweite Liste, die weiter eingerückt ist als die erste, behält sie. Im Druck sieht man das Listenzeichen nicht. Unterscheiden sich die Listen ohnehin (`-` und `*`, Punkte und Nummern), bleibt alles stehen. Folgt direkt hinter der zweiten Liste schon eine mit dem anderen Zeichen (`1.` und `1)`), bleibt nur die Leerzeile, und die beiden ersten werden eine Liste mit Abständen. Ein Listenzeichen, das einen Punkt zum Trenner machte (aus `- **` würde `* **`), kommt nicht in Frage; dann nimmt Writer das nächste freie.
    - Steht am Ende eines Listenpunkts einer inneren Liste eine Leerzeile vor dem Kommentar und folgt ein Punkt der äußeren Liste (`  - b`, Leerzeile, `    <!-- x -->`, `- c`), fällt die Leerzeile mit dem Kommentar weg. Beide Listen sind dann eng: Die innere hatte ihre Abstände nur durch den Kommentar, die äußere bekommt keine. Folgt ein Punkt derselben Liste, bleibt die Leerzeile, und die Liste behält ihre Abstände.
    - Beginnt ein Listenpunkt mit einem Kommentar und folgt darin ein Absatz (`- <!-- x -->`, Leerzeile, `  text`), rückt der Absatz an das Listenzeichen: `- text`. Er bleibt so im Listenpunkt. Sähe er dort wie ein Trenner oder ein Aufgabenkästchen aus (`--`, `[ ] t`), setzt Writer einen Rückstrich davor: `- \--`, `- \[ ] t`. Abstände, die die Liste nur durch die Leerzeile hinter dem Kommentar hatte, entfallen.
    - Bleibt vom ersten Punkt einer Liste direkt unter einem Absatz nur das Listenzeichen (`Eins`, darunter `- <!-- x -->`), setzt Writer eine Leerzeile davor. Sonst würde das Zeichen den Absatz zur Überschrift unterstreichen oder keine Liste mehr beginnen. Steht die Liste in einem Listenpunkt, bekommt dessen Liste dadurch Abstände.
    - Mehrere Kommentare auf eigenen Zeilen direkt hintereinander, auch mit Leerzeilen dazwischen, gelten bei diesen Regeln wie einer. Steht zwischen ihnen eine Fußnote oder ein Linkziel (`[name]: adresse`), endet die Reihe dort, und die Definition bleibt stehen. Ebenso rückt ein Absatz nicht an das Listenzeichen, wenn vor ihm eine solche Definition steht.
- Fußnoten (`[^1]: …`) und Linkziele (`[name]: adresse`), die in der Werkstatt oder dahinter stehen, aber im Text davor benutzt werden, bleiben Teil des Manuskripttexts; ebenso, was eine so behaltene Fußnote benutzt. Sie folgen an seinem Ende: Fußnoten wie geschrieben, ohne Kommentare, Linkziele neu geschrieben als `[name]: <adresse> "Titel"`. Als Linkziel zählt nur, was Markdown als solches liest, nicht etwa eine Zeile `[name]: …` mitten in einem Absatz oder in Code. Steht ein Linkziel schon vor der Werkstatt, gilt dieses. Was nur die Werkstatt benutzt, fällt weg.

### Manuskript-Export

Für Verlag und Lektorat schreibt Writer das Manuskript eines Bands oder eines einzelnen Kapitels als bearbeitbare Textdatei (RTF). Hinein geht nur der Manuskripttext (siehe "Werkstatt und Kommentare"): kein Front Matter, keine Werkstatt, keine Kommentare.

- Ein Band enthält ein Titelblatt (Titel des Bands, darunter Titel der Reihe mit Bandnummer und, falls angegeben, der Name des Autors) und danach alle Kapitel in der Reihenfolge ihrer Dateinamen, unabhängig vom `stand`. Jedes Kapitel beginnt auf einer neuen Seite; je nach Programm steht über seiner Überschrift eine Leerzeile mehr. Ein einzelnes Kapitel hat kein Titelblatt. Ein Kapitel ohne Manuskripttext und ohne `titel` fehlt im Band; hat es einen `titel`, steht er allein auf seiner Seite. Ein `titel`, der keinen Text zeigt (nur Leer- oder Steuerzeichen), zählt dabei und als Überschrift nicht.
- Beginnt ein Kapitel nicht mit einer Überschrift der ersten Ebene, steht sein `titel` aus dem Front Matter als Überschrift darüber.
- Es gibt zwei Layouts, beide auf A4 in dicktengleicher Schrift mit 12 Punkt, linksbündig und ohne Silbentrennung:
  - **Normseite**: 30 Zeilen zu höchstens 60 Zeichen je Seite, anderthalbzeilig. Szenenwechsel als zentriertes `***`.
  - **Standardmanuskript**: zweizeilig, Ränder rundum 2,54 cm. Szenenwechsel als zentriertes `#`.
- Die Kopfzeile jeder Seite außer dem Titelblatt nennt rechts Autor, Titel und Seitenzahl, ohne Angabe eines Autors nur Titel und Seitenzahl. Der Name des Autors steht nicht in der Reihe, er wird beim Export angegeben.
- Ein Absatz, der auf einen Absatz folgt, beginnt mit einem Einzug von fünf Zeichen. Ohne Einzug beginnt der erste Absatz eines Kapitels und der nach einer Überschrift, einem Szenenwechsel, einem Zitat, einer Liste, Code oder einer Tabelle, ebenso jeder Absatz in Zitaten, Listen und Fußnoten.
- Kursiv, fett und durchgestrichen bleiben erhalten. Fußnoten werden Fußnoten am Seitenfuß, jede an der ersten Stelle, die auf sie verweist; weitere Verweise auf dieselbe Fußnote und eine Fußnote in einer Fußnote entfallen. Verweise `[[Name]]` und Links erscheinen als ihr Text, Bilder, Einbettungen und HTML entfallen. Zitate und Listen sind eingerückt, höchstens sechs Stufen tief, Tabellen stehen zeilenweise mit Tabulatoren zwischen den Zellen.
- Der Text steht im Manuskript, wie er in der Datei steht. Die Regeln unter `typografie` wirken beim Tippen, nicht beim Export.
- Lässt sich ein Kapitel nicht lesen, entsteht kein Manuskript, sondern eine Meldung mit der Datei und dem Grund. Ebenso, wenn das Kapitel oder alle Kapitel des Bands keinen Manuskripttext haben oder die Kapitel eines Bands zusammen größer als 256 MB sind.
- Die Datei braucht eine Textverarbeitung, die Fußnoten und Seitenränder aus RTF liest. Ein Programm, das nur einen Teil von RTF liest, zeigt den Text, aber unter Umständen keine Fußnoten und keine Kopfzeile.

In der App exportiert "Ablage > Exportieren …" das Manuskript: Band wählen, Ziel "Manuskript (RTF)", für das gewählte Kapitel auf Wunsch nur dieses, Layout und Name des Autors. Den Namen behält die App auf dem Mac für den nächsten Export. Writer sichert vorher das offene Kapitel, erzeugt die Datei und fragt erst dann nach dem Speicherort, vorgeschlagen ist der Name des Bandordners, bei einem Kapitel dazu der Name seiner Datei. Eine Meldung steht im Blatt, eine Datei entsteht dann nicht.

Ohne App schreibt der Befehl die Datei (siehe "Befehl"):

```bash
amiscara-writer export manuskript <reihe> <band> <ziel.rtf> [--kapitel <datei>] [--layout normseite|standard] [--autor <name>]
```

### E-Book-Export

Zum Lesen und Weitergeben schreibt Writer einen Band als E-Book (EPUB 3). Hinein geht wie beim Manuskript nur der Manuskripttext (siehe "Werkstatt und Kommentare"): kein Front Matter, keine Werkstatt, keine Kommentare.

- Das E-Book enthält eine Titelseite (Titel des Bands, darunter Titel der Reihe mit Bandnummer und, falls angegeben, der Name des Autors) und danach alle Kapitel in der Reihenfolge ihrer Dateinamen, unabhängig vom `stand`, jedes in einer eigenen Datei. Ein Kapitel ohne Manuskripttext und ohne `titel` fehlt; hat es einen `titel`, steht er allein in seinem Kapitel. Ein `titel`, der keinen Text zeigt, zählt dabei und als Überschrift nicht, wie im Manuskript. Ein E-Book eines einzelnen Kapitels gibt es nicht.
- Beginnt ein Kapitel nicht mit einer Überschrift der ersten Ebene, steht sein `titel` aus dem Front Matter als Überschrift darüber.
- Das Inhaltsverzeichnis hat einen Eintrag je Kapitel: den Text der Überschrift der ersten Ebene, mit der das Kapitel beginnt, sonst seinen `titel`, sonst "Kapitel" mit seiner laufenden Nummer im E-Book. Eine Überschrift weiter unten im Kapitel zählt dafür nicht, ebenso wenig eine, die keinen Text zeigt. Ein Eintrag ist höchstens 200 Zeichen lang. Zwischenüberschriften stehen nicht im Verzeichnis. Für ältere Lesegeräte liegt das Verzeichnis zusätzlich in der Form von EPUB 2 bei.
- Fußnoten stehen am Ende ihres Kapitels und werden in jedem Kapitel ab 1 gezählt. Die Zahl im Text führt zur Fußnote, die Zahl an der Fußnote zurück. Wie im Manuskript steht jede Fußnote an der ersten Stelle, die auf sie verweist; weitere Verweise auf dieselbe Fußnote und eine Fußnote in einer Fußnote entfallen.
- Kursiv, fett und durchgestrichen bleiben erhalten. Ein Szenenwechsel ist ein zentriertes `* * *`. Zitate, Listen, Code und Tabellen bleiben, was sie sind; die erste Zeile einer Tabelle ist ihr Kopf. Verweise `[[Name]]` und Links erscheinen als ihr Text, Bilder, Einbettungen und HTML entfallen. Ein Titelbild hat das E-Book nicht.
- Der Text steht im E-Book, wie er in der Datei steht. Die Regeln unter `typografie` wirken beim Tippen, nicht beim Export. Steuerzeichen, die ein E-Book nicht enthalten darf, fallen weg.
- Über das Buch sagt das E-Book: Titel des Bands, Sprache der Reihe (`sprache`; ist sie keine Sprachangabe aus Buchstaben, Ziffern und Bindestrichen, gilt `de`), den Autor, falls angegeben, die Reihe und, wenn `band` eine Zahl ist, die Nummer in der Reihe. Der Name des Autors steht nicht in der Reihe, er wird beim Export angegeben.
- Die Kennung des E-Books ergibt sich aus dem Titel der Reihe und dem Ordner des Bands. Sie bleibt bei jedem Export desselben Bands gleich, damit ein Leseprogramm einen neuen Export als neue Fassung desselben Buchs erkennt. Wer die Reihe oder den Ordner umbenennt, bekommt eine neue Kennung. Als Änderungsdatum trägt das E-Book den Zeitpunkt des Exports.
- Die Dateien im E-Book heißen `chapter-001.xhtml`, `chapter-002.xhtml` und so weiter. Namen von Kapiteldateien und Ordnern der Reihe stehen nicht im E-Book.
- Lässt sich ein Kapitel nicht lesen, entsteht kein E-Book, sondern eine Meldung mit der Datei und dem Grund. Ebenso, wenn alle Kapitel des Bands keinen Manuskripttext haben, die Kapitel zusammen größer als 256 MB sind oder die Dateien des E-Books zusammen größer als 512 MB würden.

In der App exportiert "Ablage > Exportieren …" mit dem Ziel "E-Book (EPUB)" den gewählten Band, mit dem Namen des Autors wie beim Manuskript; vorgeschlagen ist der Name des Bandordners.

Ohne App schreibt der Befehl die Datei (siehe "Befehl"):

```bash
amiscara-writer export ebook <reihe> <band> <ziel.epub> [--autor <name>]
```

### Wortzahl und Ziele

Writer zählt die Wörter des Manuskripttexts, also ohne Front Matter, Werkstatt und Kommentare.

- Ein Wort ist eine Zeichenfolge zwischen Leerraum (Leerzeichen, Tabulator, Zeilenumbruch), die mindestens einen Buchstaben oder eine Ziffer enthält. `Robben-Volk`, `1488` und `„Nein“,` zählen je einmal.
- Satzzeichen für sich zählen nicht: ein Strich zwischen Leerzeichen, eine Trennlinie, das `#` einer Überschrift. Der Text der Überschrift zählt.
- Fußnotenmarken wie `[^1]` zählen nicht, der Text der Fußnote zählt.
- Die Wortzahl eines Bandes ist die Summe seiner Kapitel.

Der Ziel-Umfang eines Bandes steht als `ziel_woerter` in seiner `band.yml`, das Tagesziel als `tagesziel_woerter` in der `reihe.yml`. Beide lassen sich in Writer einstellen. Writer ändert dabei nur die eine Zeile des Felds: Er ersetzt die Zahl, hängt die Zeile am Ende der Datei an, wenn sie fehlt, und entfernt sie, wenn das Ziel geleert wird. Ein Kommentar hinter der Zahl bleibt stehen. Steht das Feld doppelt in der Datei, reicht sein Wert über mehrere Zeilen, ist die Datei als eine Tabelle in geschweiften Klammern geschrieben oder hat sie gemischte Zeilenenden, ändert Writer nichts und meldet das; der Wert lässt sich dann von Hand eintragen.

### Schreibverlauf

Wie viele Wörter an einem Tag dazugekommen sind, steht im Ordner `schreibverlauf/` der Reihe, je Gerät in einer eigenen Datei. Writer schreibt nur die Datei des eigenen Geräts und zählt für Tageswert, Tagesziel und Verlauf alle zusammen. So wandert der Verlauf mit der Reihe, ohne dass sich zwei Geräte beim Abgleich überschreiben.

```yaml
# schreibverlauf/3f9c0a7be1d24c5f8a6b7c8d9e0f1a2b.yml
version: 1
geraet: "3f9c0a7be1d24c5f8a6b7c8d9e0f1a2b"
buchung: "a1b2c3d4e5f60718293a4b5c6d7e8f90"
tage:
  "2026-12-20": 512
  "2026-12-21": -40
```

| Feld | Bedeutung |
|---|---|
| `version` | immer `1` |
| `geraet` | Kennung des Geräts in dieser Reihe, dieselbe wie im Dateinamen |
| `buchung` | Kennung des letzten Eintragens, damit Writer nach einem Absturz nichts doppelt zählt |
| `tage` | Wörter je Tag (`JJJJ-MM-TT` in Ortszeit): dazugekommene minus gestrichene, auch negativ |

- Die Kennung sind 32 zufällige Zeichen `0-9a-f`. Writer würfelt sie für jede Reihe auf jedem Gerät neu aus; sie enthält weder Namen noch andere Angaben. An den Kennungen ist also nicht zu erkennen, dass zwei Reihen am selben Gerät geschrieben wurden.
- Liegt im Reihenordner keine Datei mit der bisherigen Kennung mehr, etwa weil dort inzwischen eine andere Reihe liegt, nimmt Writer für alles, was noch einzutragen ist, eine neue Kennung. Auch nach dem Verschieben oder Umbenennen des Reihenordners schreibt er unter einer neuen weiter; die bisherige Datei zählt mit.
- Die erste Fassung mit Schreibverlauf im Reihenordner nahm auf einem Gerät für alle Reihen dieselbe Kennung. Solche Dateien bleiben liegen und zählen weiter mit, neue Wörter kommen in eine Datei mit eigener Kennung. Nur was beim Umstieg schon unterwegs war, trägt Writer noch in die vorhandene Datei ein, damit es nicht doppelt zählt. Wer eine solche Reihe weitergibt und die gemeinsame Kennung nicht zeigen will, öffnet die Reihe einmal in der neuen Fassung, beendet Writer auf allen Geräten und ersetzt dann die Kennung im Dateinamen und im Feld `geraet` durch dieselben 32 neuen Zeichen `0-9a-f`. In Konfliktkopien, Sicherungen oder einem Git-Verlauf der Reihe kann die alte Kennung noch stehen.
- Es zählt nur eine Datei, deren Name genau eine Kennung mit der Endung `.yml` ist und deren `geraet` dieselbe nennt. Eine Konfliktkopie, die ein Abgleich daneben legt, heißt anders und zählt deshalb nicht doppelt.
- Eine Datei, die Writer nicht versteht (anderes Feld, andere Version, zu groß, Verknüpfung, zweiter Name) oder gerade nicht lesen kann, übergeht er ohne Meldung und überschreibt sie nie; ihr Anteil fehlt dann in der Anzeige. Ist es die des eigenen Geräts, bleiben neue Wörter auf dem Mac und zählen dort mit.
- Wer den Reihenordner mit anderen teilt, teilt auch den Verlauf. Löscht man den Ordner `schreibverlauf/`, sind die bisherigen Tage weg; mit den nächsten Wörtern legt Writer ihn wieder an.

Die Mac-App schreibt jede Änderung zuerst auf den Mac (`~/Library/Application Support/AmiscaraWriter/schreibverlauf.json`) und trägt sie dann in den Reihenordner ein. Lässt sich dort nicht schreiben oder keine Datei anlegen, bleiben die Wörter auf dem Mac, zählen dort weiter mit und werden nachgetragen: beim nächsten Sichern, beim Öffnen oder Neuladen der Reihe und wenn die App wieder in den Vordergrund kommt. Dann liest sie auch, was andere Geräte geschrieben haben. Der Verlauf früherer Versionen, der nur auf dem Mac lag, kommt beim ersten Öffnen einer Reihe auf demselben Weg in ihren Ordner; vorher legt die App daneben die Kopie `schreibverlauf-vor-uebernahme.json` ab und löscht sie nie.

Zwei Grenzen, wenn Daten eines Macs auf einem zweiten liegen: Wird ein Mac mit allen Daten auf einen zweiten übertragen und an beiden weitergeschrieben, haben beide in jeder Reihe dieselbe Kennung und schreiben dieselbe Datei. Dann kann der Abgleich Wörter des einen verwerfen. Abhilfe: auf einem der beiden jede Reihe öffnen, damit nichts mehr nachzutragen ist, die App beenden und in der `schreibverlauf.json` den Inhalt von `geraete` löschen (`"geraete": {}`), sobald `buchungen` dort leer ist; das nächste Eintragen legt je Reihe eine neue Kennung an. Wurde schon vor der Übernahme übertragen (oder ein Mac aus einer Sicherung von davor zurückgespielt), trägt jeder denselben alten Verlauf unter einer eigenen Kennung ein, und die alten Tage zählen doppelt. Abhilfe: in einer der beiden Dateien unter `schreibverlauf/` diese Tage löschen.

## Almanach-Einträge

Ein Eintrag ist eine Markdown-Datei im Ordner seines Typs. Der Dateiname ohne `.md` ist die Kennung des Eintrags und innerhalb des Typs eindeutig. Unter dem Front Matter steht der Freitext zum Eintrag, siehe "Prosa und Abschnitte".

```markdown
---
name: Merle Fanholt
aliase: [Merle, die Fanholt]
aliases: [Merle Fanholt, Merle, die Fanholt]
art: Robbenvolk
beruf: Leuchtturmwärterin
geburt: 1170-03-01
stand: entwurf
---
Merle hütet das Leuchtfeuer.
```

### Felder aller Typen

| Feld | Pflicht | Inhalt |
|---|---|---|
| `name` | ja | Name des Eintrags; leer zählt als fehlend |
| `aliase` | nein | Liste anderer Namen |
| `aliases` | nein | Name und andere Namen für andere Markdown-Programme; Writer schreibt das Feld, liest es aber nicht |
| `stand` | nein | `entwurf`, `importiert` oder `fertig`; ein anderer Wert ergibt einen Hinweis |
| `quelle` | nein | Liste, wo der Eintrag erzählt oder erwähnt wird |
| `kategorie` | nein | Text |
| `modul` | nein | Themenmodul, zu dem der Eintrag gehört |
| `typ_pruefen` | nein | `true`, wenn der Typ noch zu prüfen ist, etwa nach einem Import; ohne Angabe `false` |
| `typ` | nein | Typ des Eintrags; muss zum Ordner passen, sonst Fehler |

Andere Felder bleiben erhalten und werden ohne Meldung übergangen.

Das Feld `aliases` lässt andere Markdown-Programme Verweise per Name auflösen (siehe "Verweise"):

- Writer schreibt es in jeden neuen Eintrag, aus dem Formular und aus dem Import. Vorhandene Einträge bekommen es erst, wenn der Autor sie im Formular ändert, gleich an welcher Stelle. Beim Laden schreibt Writer nichts, und er stellt nie mehrere Einträge auf einmal um. Auch ein angenommener Vorschlag aus der Fundliste und das Umordnen ergänzen das Feld nicht.
- Es enthält zuerst `name`, dann die Werte aus `aliase`. Ändern sich diese beiden, folgt es mit derselben Änderung, und ein Name, den der Eintrag nicht mehr trägt, fällt heraus.
- Eigene Werte des Autors in `aliases` bleiben und stehen dahinter. Für Writer sind sie keine Namen des Eintrags; wer sie dort braucht, trägt sie in `aliase` ein.
- Sind alle Namen schon enthalten, ändert Writer das Feld nicht, auch nicht die Reihenfolge.
- Ließe sich das Feld nicht ohne Verlust ändern, bleibt es stehen und Writer sichert nur die eigentliche Änderung: bei einem Kommentar in einer mehrzeiligen Liste, mehreren Namen mit Komma ohne Klammern (`aliases: Merle, die Fanholt`) oder einem Wert, der keine Liste von Texten ist. Dasselbe gilt, wenn es ein Zeichen eines Namens in der Kodierung der Datei nicht gibt.
- Namen, die ein anderes Programm für eine Zahl, ein Datum oder `true` und `false` halten könnte, stehen in Anführungszeichen, etwa `"007"` oder `"yes"`.
- Wer die Zeile löscht, bekommt sie mit der nächsten Änderung im Formular wieder.

### Typen und ihre Felder

Alle Felder sind Text, außer `beteiligte` (Liste). In `wohnort`, `herkunft`, `liegt_in`, `sitz`, `ort` und `beteiligte` steht der Name eines Eintrags, in `beteiligte` je Listenpunkt einer. Bei Ereignissen sucht Writer den Eintrag zu `ort` und `beteiligte` (siehe "Ereignisse"), bei den anderen Feldern prüft er noch nicht, ob es ihn gibt.

| Typ | `typ` | Ordner | Weitere Felder | Empfohlen |
|---|---|---|---|---|
| Figur | `figur` | `figuren/` | `rolle`, `art`, `beruf`, `wohnort`, `herkunft`, `geburtsname`, `geburt`, `tod`, `alter_angabe` | `art`, `beruf`, `geburt` |
| Ort | `ort` | `orte/` | `art`, `liegt_in` | `art` |
| Gegenstand | `gegenstand` | `gegenstaende/` | `art` | `art` |
| Gruppe | `gruppe` | `gruppen/` | `sitz` | |
| Begriff | `begriff` | `lexikon/` | keine | |
| Ereignis | `ereignis` | `ereignisse/` | `datum`, `ende`, `ort`, `beteiligte` | `datum` |
| Regel | `regel` | `regeln/` | `gilt_ab` | |
| Strang | `strang` | `straenge/` | keine | |

Pflicht ist bei allen Typen nur `name`. Fehlt ein empfohlenes Feld, meldet Writer eine Lücke als Hinweis und lädt den Eintrag trotzdem. `alter_angabe` hält ein erzähltes Alter fest, solange es kein Geburtsdatum gibt.

### Prosa und Abschnitte

Alles unter dem Front Matter ist Freitext. Einige Abschnitte mit einer Überschrift `##` gehören zum Formular des Typs, Writer führt sie getrennt vom übrigen Freitext:

| Typ | Abschnitte |
|---|---|
| Figur | `Aussehen`, `Stimme`, `Eigenarten`, `Verlauf` |
| alle anderen Typen | `Verlauf` |

```markdown
---
name: Merle Fanholt
art: Robbenvolk
beruf: Leuchtturmwärterin
geburt: 1170-03-01
---
Merle hütet das Leuchtfeuer.

## Aussehen

Graues Haar, die Hände rau vom Salz.

## Stimme

Leise, in kurzen Sätzen.

## Eigenarten

Zählt die Wellen, bevor sie antwortet.

## Verlauf

- ab 1170-03-01 | geboren | Nebelmoor | Kirchenbuch
- ab 1488 | Beruf | Leuchtturmwärterin
- ab um März 1488 bis 1490 | Nebenamt | Lotsin | Hafenbuch, Blatt 3
- am Band 1 | Alter | um die dreißig
```

- Alle Abschnitte sind freiwillig, die Reihenfolge ist frei. Groß- und Kleinschreibung der Namen spielt keine Rolle.
- Ein Abschnitt reicht bis zur nächsten Überschrift mit `#` oder `##`. Tiefere Überschriften (`###`) gehören dazu.
- Eine Überschrift beginnt mit `#` oder `##` und einem Leerzeichen, davor höchstens drei Leerzeichen. Unterstrichene Überschriften zählen nicht, Zeilen in Codeblöcken (drei Backticks oder Tilden) auch nicht.
- Überschriften in auskommentierten Blöcken zählen nicht. Ein solcher Block beginnt mit einer Zeile, die mit `<!--` anfängt, davor höchstens drei Leerzeichen, und reicht bis zur Zeile mit `-->`, ohne `-->` bis zum Ende der Datei. Er darf auch in einem Listenpunkt oder Zitat beginnen, etwa `- <!--` oder eingerückt unter einem Listenpunkt; dann zählen die Leerzeichen ab dessen Text, und der Kommentar reicht ebenfalls bis zur Zeile mit `-->`, auch über das Ende des Listenpunkts oder Zitats hinaus. Was sichtbar auskommentiert ist, zählt so nie als Abschnitt oder Verlauf-Zeile. Ein Codeblock in einem Listenpunkt oder Zitat endet dagegen spätestens mit diesem. Ein Kommentar mitten in einer Zeile oder in einem Codeblock verbirgt nichts. Wo ein Kommentar oder Codeblock mit Zaun beginnt, entscheidet Writer wie für die Gliederung; andere HTML-Blöcke und eingerückte Codeblöcke verbergen hier nichts. So bleibt ein auskommentierter alter Abschnitt Freitext oder Teil des Abschnitts, in dem er steht, und der echte Abschnitt gleichen Namens gilt. Dieselbe Regel gilt beim Ändern.
- Ein Abschnitt, den das Formular des Typs nicht kennt, zum Beispiel `## Sagen` oder `## Aussehen` bei einem Ort, bleibt samt Überschrift im Freitext.
- Steht ein Abschnitt doppelt, gilt der erste. Der zweite bleibt im Freitext, Writer meldet dazu einen Hinweis.
- Leerzeilen am Anfang und Ende des Freitexts und der Abschnitte fallen weg.

### Verlauf

Im Abschnitt `Verlauf` hält eine Zeile fest, was ab wann gilt:

```markdown
- ab <Datum> | Aussage | Wert | Quelle
- ab <Datum> bis <Datum> | Aussage | Wert | Quelle
- am <Datum> | Aussage | Wert | Quelle
```

- Eine Zeile beginnt mit `- ` oder `* `, dann `ab` oder `am`. Datum, Aussage, Wert und Quelle trennt `|`, Leerzeichen um die Teile zählen nicht. Die Quelle ist freiwillig, etwa Datei und Abschnitt oder Band und Kapitel.
- Das Datum steht in einer der Datumsformen des Kalenders der Reihe (siehe "Datumsformen"), auch `um 1488` oder `Band 2`.
- `ab` hält einen Zustand fest. Er gilt bis zur nächsten Zeile mit derselben Aussage oder bis zum Datum nach `bis`; der Tag, Monat oder das Jahr nach `bis` gehört noch dazu. Je Aussage gilt ein Wert zur Zeit, eine spätere Zeile löst die frühere ab. Groß- und Kleinschreibung der Aussage spielt keine Rolle.
- `am` hält eine Angabe zu einem Zeitpunkt fest, etwa ein Alter. Sie zählt nicht zum Stand und hat kein `bis`.
- Was nicht mit `- ` oder `* ` beginnt, ist Freitext und bleibt ohne Meldung stehen, zum Beispiel ein Satz oder eine nummerierte Liste. Ebenso zählen Zeilen in einem auskommentierten Block und in einem Codeblock nicht; es gilt dieselbe Regel wie für Überschriften (siehe "Prosa und Abschnitte"). Ein Kommentar hinter einer Verlauf-Zeile gehört zu ihrem letzten Teil.

Das Formular des Almanachs zeigt die Zeilen mit `- ` oder `* ` als Tabelle mit Datum, Aussage, Wert und Quelle; ob ein Datum zum Kalender passt, meldet dort die Prüfung, nicht die Tabelle. Eine Zeile, deren Teile sich nicht trennen lassen, steht mit Warnzeichen und ganzem Text darin. Angelegt und geändert wird eine Zeile in den Feldern unter der Tabelle. Writer schreibt dabei nur diese Zeile, in der Form `- ab <Datum> bis <Datum> | Aussage | Wert | Quelle`: Ein leeres `bis` und eine leere Quelle fallen weg, nach `am` steht nie ein `bis`. Ein Teil mit `|` oder Zeilenumbruch und ein Datum mit ` bis ` lassen sich in den Feldern nicht übernehmen. Bei einer Zeile, deren Teile sich nicht trennen lassen, gibt es ein Feld für die ganze Zeile; es darf nicht leer sein und nicht mit `<!--`, drei Backticks oder `~~~` beginnen, weil das die folgenden Zeilen verbergen würde. Eine neue Zeile kommt hinter die letzte Zeile der Tabelle; endet der Abschnitt ohne Tabellenzeile in einem offenen Kommentar oder Codeblock, schreibt Writer sie nicht und verweist auf den Text des Abschnitts. Freitext und alle übrigen Zeilen bleiben unverändert und sind unter der Tabelle als Text des Abschnitts zu bearbeiten.

Aus den Zeilen mit `ab` nennt Writer den Stand eines Eintrags zu einem Datum oder zu `Band <n>`, dem Beginn der Erzählzeit des Bandes: je Aussage den Wert, der dann gilt. Ist ein Datum ungenau, etwa `2024-07` oder `um 1984`, und fällt der gefragte Zeitpunkt in diese Unschärfe, heißt der Wert "unsicher". Hat der jüngste Wert dann vielleicht noch nicht begonnen, nennt Writer auch den vorigen, beide als unsicher. Zwei Daten mit demselben `Band <n>` gelten als derselbe Zeitpunkt.

Hinweise zum Verlauf meldet Writer beim Laden mit Datei und Zeile, ohne Kalender gar nicht:

| Meldung | Ursache |
|---|---|
| "Die Verlauf-Zeile ist nicht lesbar und zählt nicht: ..." | Die Zeile beginnt nicht mit `ab` oder `am`, hat zu wenige oder zu viele Teile, ein leeres Datum, eine leere Aussage oder einen leeren Wert, ein Datum, das der Kalender nicht lesen kann, ein `bis` nach `am` oder ein Ende vor dem Beginn. Die Meldung nennt den Grund, die übrigen Zeilen gelten weiter. |
| "Widerspruch: `Aussage` ab `Datum` steht schon in Zeile n." (bei `am`-Zeilen "am") | Zwei Zeilen derselben Art (`ab` oder `am`) haben dieselbe Aussage und denselben Beginn. Verglichen wird das gelesene Datum mit seiner Genauigkeit: `Band 2` und `2027-04` sind gleich, wenn in der `erzaehlzeit` des Bandes `beginn: 2027-04` steht, bei `beginn: 2027-04-15` nicht. Zwei verschiedene Bände sind nie gleich. Beide Zeilen bleiben stehen. |
| "Der Verlauf hat mehr als 1000 Zeilen, Writer liest die übrigen nicht." | Der Verlauf hat mehr als 1000 Zeilen mit `- ` oder `* `. |

Mehrere Werte einer Aussage zur gleichen Zeit, etwa Wissen oder Besitz, kennt Writer noch nicht.

### Ereignisse

Ein Ereignis hält fest, was wann und wo geschieht, wer dabei ist und wo davon erzählt wird. Pflicht ist nur `name`; fehlt `datum`, meldet Writer wie oben eine Lücke.

```markdown
---
name: Sturmflut
datum: 1488-04-02
ende: 1488-04-03
ort: Mole
beteiligte: [Merle Fanholt, Hafenmeister]
quelle: ["Band 1, Prolog", "Band 1, Kapitel 3"]
---
Das Wasser steht bis zur zweiten Stufe.
```

**Datum und Zeitraum.** `datum` allein nennt den Zeitpunkt. Mit `ende` ist das Ereignis ein Zeitraum, der Tag, Monat oder das Jahr in `ende` gehört noch dazu. Beide stehen in einer der Datumsformen des Kalenders (siehe "Datumsformen"), auch `um 1488` oder `Band 2`.

**Ort und Beteiligte.** In `ort` und je Listenpunkt von `beteiligte` steht, wie in einem Verweis, Kennung, Name, Alias oder Pfad eines Eintrags, aber ohne die Klammern `[[` und `]]` (siehe "Verweise"). Ein Name, zu dem es keinen Eintrag gibt, bleibt ohne Meldung offen. Rückverweise entstehen daraus nicht.

**Quelle.** Writer findet Band und Kapitel in diesen Formen:

| Quelle | führt zu |
|---|---|
| `Band 2` | dem Band mit `band: 2` |
| `Band 2, Kapitel 1` | dem Kapitel mit `kapitel: 1` in diesem Band |
| `Band 1, Prolog` | dem Kapitel mit `kapitel: Prolog`, Groß- und Kleinschreibung egal |

Eine Quelle in der Liste steht in Anführungszeichen, wenn sie ein Komma enthält. Jede andere Schreibweise, etwa `Hafenbuch, Blatt 3`, bleibt freier Text. Beim Umordnen von Kapiteln zieht Writer die Zahl des Kapitels in der Quelle mit, beim Verschieben in einen anderen Band auch die des Bandes (siehe "Umordnen"). Ein Band ohne `band` in seiner `band.yml` ist so nicht zu finden.

Hinweise zu Ereignissen meldet Writer beim Laden mit Datei und Feld, ohne Zeile. Das Ereignis lädt trotzdem. Ohne Kalender prüft Writer `datum` und `ende` nicht.

| Meldung | Ursache |
|---|---|
| "Feld `datum`: ..." (ebenso `ende`) | Der Kalender kann das Datum nicht lesen, die Meldung nennt den Grund. Ohne lesbares `datum` zählt auch `ende` nicht, und Writer prüft es nicht. |
| "Feld `ende`: Ohne `datum` zählt das Ende nicht." | Es gibt ein `ende`, aber kein `datum`. |
| "Feld `ende`: Das Ende liegt vor dem Datum." | Das ganze `ende` liegt vor `datum`; das Ende zählt dann nicht. |
| "Feld `ort`: `Name` passt zu mehreren Einträgen: ... Writer ordnet keinen zu." (ebenso `beteiligte`) | Ein Name passt zu mehr als einem Eintrag. Ein Pfad wie `figuren/konrad` macht ihn eindeutig. |
| "Feld `quelle`: `Band 3` führt zu keinem Band oder Kapitel der Reihe." | Eine Quelle beginnt mit `Band`, aber den Band oder das Kapitel gibt es nicht, oder sie hat eine andere Form als oben. Diesen Hinweis gibt es nur bei Ereignissen. |

### Zeitstrahl

Der Zeitstrahl zeigt die Kapitel aller Bände, wo Szenen eigene Angaben haben die Szenen, und die Ereignisse des Almanachs auf Spuren, eine je Figur und eine je Strang. Im Reihenordner ändert er nichts; vor dem Anzeigen bringt er den Index der Erwähnungen im Cache-Ordner auf den Stand der Dateien (siehe "Erwähnungen"), beim ersten Öffnen einer Reihe für alle Kapitel, danach nur für geänderte. Ist der Index noch leer, etwa beim ersten Öffnen oder nach einer neuen Version der Erkennung, zeigt die App den Zeitstrahl sofort ohne Erwähnungen, darunter "Erwähnungen werden ergänzt …", und reicht sie nach, sobald der Index fertig ist. Baut gerade ein anderes Programm den Index auf, etwa `amiscara-writer index` oder ein früheres Öffnen, erscheint der Zeitstrahl ebenso sofort, mit den Erwähnungen des letzten fertigen Stands und "Erwähnungen werden ergänzt …", und lädt nach, sobald der Index frei ist. Nach einer Änderung im Almanach oder einer Entscheidung über einen Vorschlag (siehe "Vorschläge entscheiden") baut Writer den Index ganz neu auf; auch dann erscheint der Zeitstrahl sofort, mit den Erwähnungen des letzten Stands und "Erwähnungen werden ergänzt …", und reicht die neuen nach, sobald der Index fertig ist. Erwähnungen eines Eintrags, den es nicht mehr gibt, fallen dabei weg (#382). In der Mac-App öffnet ihn "Darstellung > Zeitstrahl" (⇧⌘T), ein Klick auf einen Eintrag öffnet das Kapitel, in dem er erzählt wird, bei einer Szene an ihrem Anfang.

**Szenen.** Sagt mindestens eine Szene eines Kapitels, aus wessen Sicht oder wann sie spielt (`perspektive`, `datum` oder `ende` in ihrer Kommentarzeile, siehe "Szenen"), stehen alle Szenen dieses Kapitels einzeln auf dem Zeitstrahl, mit der Nummer hinter dem Namen des Kapitels. Eine Szene ohne eigene Perspektive oder ohne eigenes Datum übernimmt die Angabe des Kapitels. Ein Klick auf eine Szene springt an ihren Anfang. Ein `ort` allein teilt ein Kapitel nicht. Ein Kapitel mit nur einer Szene bleibt ein Eintrag; nennt sie Perspektive oder Datum, gelten sie für den Eintrag. Ein Kapitel mit mehr als 50 Szenen bleibt ebenfalls ein Eintrag, auf dem Datum des Kapitels und den Spuren aller seiner Szenen (siehe "Größengrenzen"). Alle anderen Kapitel stehen als ein Eintrag da.

**Spuren.** Es zählt, was ausdrücklich geschrieben steht, und dazu jede sichere Erwähnung aus dem Index (siehe "Erwähnungen"): ein Name, ein Alias oder ein Namensteil, der genau einen Eintrag meint, und ein Vorschlag, den der Autor für einen Eintrag bestätigt hat. Andere Vorschläge des Index, also mehrdeutige Namen und Namen in Wörtern mit Bindestrich, zählen nicht.

| Eintrag | liegt auf der Spur einer Figur | liegt auf der Spur eines Strangs |
|---|---|---|
| Kapitel | `pov` nennt die Figur (wie ein Verweis gelesen), ein Verweis `[[Name]]` im Kapitel führt zu ihr, ihre `quelle` nennt das Kapitel (`Band 1, Kapitel 2`), oder das Kapitel erwähnt sie sicher | ein Verweis im Kapitel führt zum Strang, seine `quelle` nennt das Kapitel, oder das Kapitel erwähnt ihn sicher |
| Szene | ihre `perspektive` nennt die Figur, ohne eigene das `pov` des Kapitels, ein Verweis in der Szene führt zu ihr, oder die Szene erwähnt sie sicher | ein Verweis in der Szene führt zum Strang, oder die Szene erwähnt ihn sicher |
| Ereignis | die Figur steht in `beteiligte` | der Text des Ereignisses verweist auf den Strang, oder der Text des Strangs auf das Ereignis |

Was das ganze Kapitel meint, zählt für jede seiner Szenen: eine `quelle`, die das Kapitel nennt, und ein Verweis außerhalb der Szenen, etwa in der Werkstatt. Ein Verweis in einer Fußnote zählt dort, wo ihre Definition steht: Fußnoten, die am Ende der letzten Szene gesammelt stehen, gehören zu ihr; hinter einer eigenen Trennlinie oder in der Werkstatt zählen sie für jede Szene. Führt eine `perspektive` zu keiner Figur, gibt sie der Szene keine Spur, wie `pov`. Eine `quelle`, die nur einen Band nennt, legt kein Kapitel auf eine Spur. Ein mehrdeutiger Name zählt für keine Spur. Eine Erwähnung zählt wie ein Verweis an derselben Zeile: in einer einzeln stehenden Szene nur für sie, außerhalb der Szenen für jede. Ausdrückliche Angabe und Erwähnung derselben Figur ergeben einen Eintrag auf ihrer Spur, in der gewohnten Form. Liegt ein Eintrag nur durch Erwähnungen auf einer Spur, zeigt die App ihn dort gestrichelt und blasser, und der Zeiger nennt "Nur erwähnt, ohne Angabe im Kapitel". Lässt sich der Index nicht öffnen oder schreiben, zeigt der Zeitstrahl alles ohne Erwähnungen und nennt den Grund unter dem Zeitstrahl ("Erwähnungen fehlen: ..."). Was zu keiner Figur und keinem Strang gehört, liegt auf der letzten Spur "Ohne Spur". Die Spuren stehen in der Reihenfolge der Dateinamen, erst Figuren, dann Stränge; eine Spur ohne Eintrag fehlt.

**Erzählte Zeit.** Ein Kapitel steht auf seiner `erzaehlzeit`, ohne eigene auf der seines Bandes. Eine Szene steht auf ihrem eigenen Datum, ohne eigenes dort, wo das Kapitel stünde; kann der Kalender ihr Datum nicht lesen, hat sie keins. Ein Ereignis steht von `datum` bis `ende`. Über der Achse stehen die Jahre, bei vielen Jahren nur jedes n-te. Ein Eintrag ohne lesbares Datum steht nicht auf dieser Achse, ebenso jeder Eintrag einer Reihe ohne lesbaren Kalender; die App nennt ihre Zahl unter dem Zeitstrahl.

**Erscheinungsreihenfolge.** Jedes Kapitel hat einen Platz, in der Reihenfolge der Bände und Kapitel der Gliederung. Stehen seine Szenen einzeln da, teilen sie sich diesen Platz zu gleichen Teilen. Ein Ereignis steht beim Kapitel seiner ersten `quelle`, die zu einem Kapitel führt; nennt keine ein Kapitel, beim ersten Kapitel des Bandes der ersten `quelle`, die zu einem Band mit Kapiteln führt. Ein Band ohne Kapitel hat keinen Platz. Ein Ereignis ohne Quelle mit Platz steht nicht auf dieser Achse, und ein Klick darauf führt nirgends hin; springen kann die App nur zu einem Kapitel oder einer Szene.

### Figurenverlauf

Der Figurenverlauf zeigt für eine Figur eine Linie durch alle Bände der Reihe: in welchen Kapiteln sie auftritt und was in jedem Band für sie gilt. Er liest nur und ändert nichts. In der Mac-App öffnet ihn "Darstellung > Figurenverlauf" (⇧⌘L); links stehen alle Figuren des Almanachs, auch solche ohne Auftritt. Gezeigt wird zuerst die erste Figur mit einem Auftritt; Writer liest immer nur den Verlauf der gewählten Figur. Ein Klick auf einen Auftritt öffnet das Kapitel.

**Auftritte.** Ein Auftritt ist, was im Zeitstrahl auf der Spur der Figur liegt (siehe "Zeitstrahl"): ein Kapitel über `pov`, die `perspektive` einer seiner Szenen, einen Verweis `[[Name]]` oder die `quelle` der Figur, ein Ereignis über `beteiligte`. Der Figurenverlauf zählt Kapitel, keine Szenen: Ein Kapitel ist ein Auftritt, auch wenn seine Szenen einzeln auf dem Zeitstrahl stehen. Hat ein Kapitel nur eine Szene mit eigener `perspektive`, gilt sie statt `pov`. Wie auf dem Zeitstrahl ist auch ein Kapitel ein Auftritt, das die Figur nur sicher erwähnt (siehe "Erwähnungen"): mit Name, Alias, einem Namensteil, den nur sie trägt, oder einem Vorschlag, den der Autor für sie bestätigt hat; andere Vorschläge zählen nicht. Die App zeigt ein solches Kapitel auf der Linie und in der Liste gestrichelt und blasser als echte Auftritte, der Zeiger nennt "Nur erwähnt, ohne Angabe im Kapitel", und die Zeile unter dem Namen nennt, wie viele Auftritte nur erwähnt sind. Ein Kapitel mit Angabe und Erwähnung ist ein gewöhnlicher Auftritt. Vor dem Anzeigen bringt der Figurenverlauf den Index der Erwähnungen auf den Stand der Dateien, wie das Personenregister; lässt sich der Index nicht nutzen, zeigt er die Auftritte ohne Erwähnungen und nennt den Grund darunter ("Erwähnungen fehlen: ..."). Ist der Index noch leer, etwa beim ersten Öffnen, baut gerade ein anderes Programm ihn auf oder muss Writer ihn nach einer Änderung im Almanach oder einer Entscheidung ganz neu aufbauen, erscheint der Figurenverlauf wie der Zeitstrahl sofort mit den Erwähnungen des letzten Stands, darunter "Erwähnungen werden ergänzt …", und lädt nach, sobald der Index fertig ist (#382). Die Bände stehen in der Reihenfolge der Gliederung, die Auftritte eines Bandes in der Reihenfolge seiner Kapitel. Ein Ereignis steht in dem Band, den seine Quelle nennt, hinter dem Kapitel, das es erzählt; nennt die Quelle nur den Band, hinter dem ersten Kapitel. Ein Ereignis, dessen Quellen keinen Band der Reihe nennen, steht unter "Ohne Band".

**Stand je Band.** Unter jedem Band steht, was zu seinem Beginn für die Figur gilt: der Stand zum Datum `Band <n>` nach den Zeilen `ab` im Verlauf der Figur (siehe "Verlauf"). Ein Band ohne `band` rechnet mit seiner ganzen `erzaehlzeit`. Haben zwei Bände dieselbe Nummer, meint `Band <n>` wie überall den ersten; der zweite rechnet wie ein Band ohne `band`. Ein Stand, der nicht sicher gilt, ist gekennzeichnet, etwa wenn eine Zeile im selben Monat beginnt wie der Band. "Wechsel" steht an einem Stand, den der Band davor so nicht hatte, weil die Aussage dort fehlte oder einen anderen Wert trug; verglichen wird mit dem letzten Band davor, für den Writer einen Stand kennt.

Unter "Im Band" stehen die Zeilen `ab` und `am`, deren Datum ganz in der `erzaehlzeit` des Bandes liegt und die nicht schon zum Stand zu Beginn gehören. Ein Datum `Band <n>` oder `Ende Band <n>` gehört nur zu diesem Band, auch wenn ein anderer Band zur selben Zeit spielt. Überschneiden sich die Erzählzeiten zweier Bände, steht eine Zeile mit einem Datum im Kalender bei beiden. Zeilen, deren Datum in keinen Band fällt, zeigt der Figurenverlauf nur über den Stand, den sie bewirken.

Ohne lesbaren Kalender und für einen Band ohne lesbare `erzaehlzeit` kennt Writer keinen Stand; die Auftritte bleiben.

### Personenregister

Das Personenregister zeigt alle Figuren des Almanachs mit ihren Lebensdaten und, je Band, den Kapiteln, in denen sie vorkommen. Es liest nur und ändert im Reihenordner nichts; die App sichert vorher nur das offene Kapitel und das Formular des Almanachs, damit zählt, was gerade getippt wurde. In der Mac-App öffnet es "Darstellung > Personenregister" (⇧⌘R); vor dem Anzeigen bringt es den Index der Erwähnungen auf den Stand der Dateien, wie der Zeitstrahl. Ist der Index noch leer, etwa beim ersten Öffnen, baut gerade ein anderes Programm ihn auf oder muss Writer ihn nach einer Änderung im Almanach oder einer Entscheidung ganz neu aufbauen, erscheint das Register sofort mit den Erwähnungen des letzten Stands, darunter "Erwähnungen werden ergänzt …", und lädt nach, sobald der Index fertig ist. Ein Klick auf ein Kapitel öffnet es.

**Was zählt.** Ein Kapitel steht bei einer Figur, wenn es sie mindestens einmal sicher erwähnt (siehe "Erwähnungen"): mit Name, Alias, einem Namensteil, den nur sie trägt, einem Verweis `[[Name]]` oder einem Vorschlag, den der Autor für sie bestätigt hat (siehe "Erwähnungen", "Vorschläge entscheiden"). Die Zahl hinter dem Kapitel nennt diese Stellen. Andere Vorschläge des Index, also mehrdeutige Namen und Namen in Wörtern mit Bindestrich, zählen nicht. Anders als im Figurenverlauf zählen `pov`, `perspektive` und `quelle` allein nicht; das Register beruht nur auf dem Text.

**Aufbau.** Die Figuren stehen nach ihrem Namen, wie er im Almanach steht, nicht nach dem Nachnamen; Groß- und Kleinschreibung und Akzente zählen nicht: `ä`, `ö` und `ü` stehen wie `a`, `o` und `u`, `é` wie `e`, `ß` wie `ss`. Bei gleichem Namen entscheidet der Dateiname. Die App gruppiert sie unter ihrem ersten Buchstaben, ohne Akzente (`ß` unter S); ein Name, der nicht mit einem Buchstaben beginnt, steht unter "#". Auch eine Figur ohne Erwähnung steht im Register, mit "keine Erwähnung". Hinter dem Namen stehen die Lebensdaten aus `geburt` und `tod`, wie sie geschrieben sind (`* 1921, † 2003`); fehlt eines, steht nur das andere, fehlen beide, steht nichts. Je Band mit einer Erwähnung folgt eine Zeile mit `Band <n>` (ohne `band` der Name des Ordners) und dem Titel, dahinter die Kapitel in der Reihenfolge der Gliederung, mit ihrem Titel, ohne Titel mit `Kapitel <n>` oder dem Dateinamen. Titel von Band und Kapitel enden nach 200 Zeichen mit `…`. Ein Suchfeld behält die Figuren, deren Name den Suchtext enthält, ohne Rücksicht auf Groß- und Kleinschreibung und Akzente.

Lässt sich der Index nicht nutzen, etwa weil er sich nicht öffnen oder schreiben lässt, zeigt das Register alle Figuren ohne Kapitel und nennt den Grund darunter ("Erwähnungen fehlen: ...").

### Konsistenz prüfen

Die Prüfung der Konsistenz vergleicht Alter und Lebenszeit der Figuren mit ihrem Verlauf, mit den Kapiteln und mit den Ereignissen. Sie ändert nichts und liefert Funde mit Datei und, wo es eine gibt, Zeile. Ohne lesbaren Kalender liefert sie keine Funde.

- **Nur sichere Widersprüche.** Liegt ein Datum ganz oder teilweise in der Unschärfe von `geburt` oder `tod`, gibt es keinen Fund. Bei `geburt: 1939` ergibt ein Kapitel im Mai 1939 also keinen Fund, eines 1938 schon. Zwei Daten mit demselben `Band <n>` gelten als derselbe Zeitpunkt.
- **Altersangaben.** Geprüft werden die Zeilen `am <Datum> | Alter | <Zahl>` im Verlauf, Groß- und Kleinschreibung von `Alter` egal. Ein Wert, der keine ganze Zahl ist, bleibt ohne Fund. Mit `geburt` muss das Alter zur Geburt passen. Ohne `geburt` vergleicht Writer die Altersangaben untereinander: Lassen sie keine gemeinsame Geburt zu, gibt es einen Fund je Figur an der ersten Altersangabe, der alle beteiligten Zeilen nennt. Welche Angabe falsch ist, entscheidet der Autor.
- **Vorkommen in Kapiteln.** Als Vorkommen einer Figur zählt ein Verweis `[[Name]]` im Kapitel (siehe "Verweise"), auch in einem Werkstatt-Abschnitt. Namen ohne Verweis prüft Writer noch nicht. Je Kapitel und Figur gibt es höchstens einen Fund, an der Zeile des ersten Verweises.
- **Datum eines Kapitels.** Es ist die `erzaehlzeit` des Kapitels von `beginn` bis `ende`; fehlt eins, gilt das andere allein. Hat das Kapitel keine `erzaehlzeit`, gilt die des Bandes. Ist sie nicht lesbar oder fehlt sie ganz, prüft Writer das Kapitel nicht; das Laden meldet unlesbare Daten. Nicht lesbar ist eine `erzaehlzeit` auch dann, wenn nur eine der beiden Angaben nicht lesbar ist, wenn `erzaehlzeit` ein einzelner Wert oder eine Liste ist, wenn ein YAML-Fehler in ihrer Zeile das Front Matter unlesbar macht, wenn das Ende vor dem Beginn liegt oder wenn ein Band auf `Band <n>` verweist.
- **Merkmale im Text.** Merkmale wie Beruf oder Haarfarbe vergleicht Writer nicht mit dem Text der Kapitel. Eine Schreibweise, um sie im Text zu markieren, gibt es bewusst nicht (#163).
- **Ereignisse.** Eine Figur in `beteiligte` muss während ihres Lebens am Ereignis teilnehmen, von `datum` bis `ende`. Ein Ereignis ohne lesbares `datum` prüft Writer nicht.

| Fund | Art | Ursache |
|---|---|---|
| "Die Altersangabe 31 passt nicht zur Geburt (1991-05-07): Writer rechnet hier mit einem Alter von 34 bis 35." | `alter` | Das Alter passt nicht zu `geburt` am Datum der Zeile. |
| "Die Altersangabe liegt vor der Geburt (Geburt: ...)." | `alter` | Das Datum der Zeile liegt sicher vor `geburt`. |
| "Die Altersangaben in den Zeilen 16, 17 und 18 lassen keine gemeinsame Geburt zu." | `alter` | Die Figur hat keine `geburt`, und ihre Altersangaben widersprechen sich. |
| "Die Altersangabe liegt nach dem Tod (Tod: ...)." | `lebenszeit` | Das Datum der Zeile liegt sicher nach `tod`. |
| "Das Kapitel spielt vor der Geburt von Name (Geburt: ...)." (ebenso "nach dem Tod") | `lebenszeit` | Das Kapitel verweist auf die Figur und spielt sicher vor ihrer Geburt oder nach ihrem Tod. |
| "Das Ereignis liegt vor der Geburt von Name (Geburt: ...)." (ebenso "nach dem Tod") | `lebenszeit` | Die Figur steht in `beteiligte`, das Ereignis liegt sicher vor ihrer Geburt oder nach ihrem Tod. Der Fund nennt keine Zeile. |
| "Der Tod liegt vor der Geburt." | `lebenszeit` | `tod` liegt ganz vor `geburt`. Kapitel und Ereignisse prüft Writer für diese Figur dann nicht. |
| "Feld `geburt`: ... Writer prüft ohne diese Angabe." (ebenso `tod`) | `lebenszeit` | Der Kalender kann das Datum nicht lesen; die Prüfung rechnet ohne es. |

Die Art eines Funds bleibt gleich, auch wenn sich sein Text ändert. Die Hinweise beim Laden, etwa "Widerspruch" im Verlauf, bleiben daneben bestehen. Namen und Daten stehen im Fund wie in den Meldungen beim Laden: Steuerzeichen und Zeilenumbrüche werden zu Leerzeichen, nach 40 Zeichen ist gekürzt. Nach 1000 Funden hört die Prüfung auf.

### Zeit prüfen

Die Prüfung der Zeit vergleicht die `erzaehlzeit` der Kapitel mit der des Bandes und mit der des vorigen Kapitels, das Datum der Szenen mit der `erzaehlzeit` ihres Kapitels und mit dem letzten Datum davor, und beides mit einem Zeitsprung am Anfang des Textes. Sie ändert nichts und liefert Funde in derselben Form wie die Prüfung der Konsistenz. Ohne lesbaren Kalender liefert sie keine Funde.

- **Nur sichere Widersprüche.** Überschneiden sich zwei ungenaue Daten auch nur an einem Tag, gibt es keinen Fund: Nach einem Kapitel vom 20. Mai darf eines mit `2026-05` stehen. Hat der Band nur `beginn` oder nur `ende`, ist die andere Seite offen; für die Szenen eines Kapitels gilt das ebenso. Zwei Daten mit demselben `Band <n>` gelten als derselbe Zeitpunkt.
- **Welche Kapitel zählen.** Nur Kapitel mit eigener, lesbarer `erzaehlzeit` (siehe "Konsistenz prüfen", "Datum eines Kapitels"); die des Bandes springt hier nicht ein. Ein Kapitel ohne sie prüft Writer nicht, und für die Reihenfolge zählt dann das letzte Kapitel davor, das eine hat.
- **Welche Szenen zählen.** Nur Szenen mit eigenem, lesbarem Datum in ihrer Kommentarzeile (siehe "Szenen"). Verglichen wird mit der letzten Stelle davor im selben Band, die ein Datum hat, auch im vorigen Kapitel: mit einer Szene, oder mit dem ganzen Kapitel, wenn darin keine Szene ein Datum trägt. Auch ein Kapitel vergleicht Writer mit der letzten datierten Szene davor. Hat das Kapitel einer Szene keine lesbare `erzaehlzeit`, muss die Szene in die des Bandes passen.
- **Nur innerhalb eines Bandes.** Bände vergleicht Writer nicht miteinander: Eine Vorgeschichte darf später erscheinen.
- **Rückblenden.** Ein Kapitel oder eine Szene, die absichtlich vor dem Text davor spielt, merkt der Autor in der Fundliste als "Gewollt". Spielt schon das Kapitel vor dem Text davor, gibt es dafür nur den Fund am Kapitel, keinen zweiten an seiner ersten Szene mit Datum.
- **Zeitsprung.** Er zählt nur ganz am Anfang des ersten Absatzes eines Kapitels oder einer Szene mit Datum, im Fließtext (siehe "Stil prüfen", "Was geprüft wird") und nur in der Form `<Anzahl> <Einheit> später` oder `<Anzahl> <Einheit> danach`, Groß- und Kleinschreibung egal, etwa "Zehn Monate später". Die Anzahl ist eine Zahl von 1 bis 999 in Ziffern oder eines der Wörter ein, eine, einen, zwei bis zwölf, zwanzig, dreißig (auch dreissig) und hundert; die Einheit ist Tag, Woche, Monat oder Jahr, auch in der Mehrzahl. Hervorhebung davor stört nicht, ein Anführungszeichen schon: Das ist Rede. Folgt "als" ("Zwei Tage später als geplant"), ist es kein Zeitsprung.
- **Spielraum.** Verglichen wird mit dem Abstand in Tagen zur Szene unmittelbar davor. Am Anfang eines Kapitels ist das die letzte Szene des vorigen; trägt im vorigen Kapitel keine Szene ein Datum, zählt dessen `erzaehlzeit`. Hat die erste Szene des Kapitels selbst kein Datum, zählt für diesen Zeitsprung am Kapitelanfang die `erzaehlzeit` ihres Kapitels; für den Abstand zur zweiten Szene zählt sie nicht. Fehlt ein lesbares Datum auf einer der beiden Seiten, prüft Writer den Zeitsprung nicht. Nach einer Rückblende darf der Zeitsprung auch von dem spätesten Datum davor aus zählen: Spielen drei Szenen am 20. Mai, 1. Mai und 21. Mai, passt "Einen Tag später" am Anfang der dritten. Eine Einheit mehr oder weniger ist erlaubt: "Drei Tage später" passt zu 2 bis 4 Tagen, "Zehn Monate später" zu neun bis elf Monaten. Wie lang Wochen, Monate und Jahre sind, sagt der Kalender der Reihe; bei verschieden langen Monaten und Jahren gilt nach unten die kürzeste, nach oben die längste Dauer, dazu bei Monaten nach oben die Zusatz- und Schalttage, die dazwischen liegen können. Ohne Woche im Kalender rechnet Writer mit sieben Tagen. Spielt das Kapitel oder die Szene sicher vor dem Text davor, gibt es nur den Fund zur Reihenfolge.

| Fund | Art | Ursache |
|---|---|---|
| "Das Kapitel spielt vor dem vorigen Kapitel 01-ankunft.md (2026-05-20)." | `chronologie` | Die `erzaehlzeit` endet sicher vor der des letzten Kapitels davor, das eine hat. Der Fund nennt keine Zeile. |
| "Das Kapitel spielt vor der vorigen Szene mit Datum in 01-ankunft.md (2026-05-25)." | `chronologie` | Die `erzaehlzeit` endet sicher vor dem Datum der letzten Szene davor, die eins hat. Der Fund nennt keine Zeile. |
| "Die Szene spielt vor der vorigen Szene mit Datum (2026-05-20)." (im vorigen Kapitel "... mit Datum in 01-ankunft.md (2026-05-20).", ebenso "vor dem vorigen Kapitel 01-ankunft.md (2026-05-20).") | `chronologie` | Das Datum der Szene endet sicher vor dem letzten Datum davor. Der Fund steht an ihrer Kommentarzeile. |
| "Das Kapitel spielt außerhalb der Erzählzeit des Bandes (2026-01 bis 2027-12)." | `erzaehlzeit` | Die `erzaehlzeit` des Kapitels liegt ganz vor oder ganz nach der des Bandes. Der Fund nennt keine Zeile. |
| "Die Szene spielt außerhalb der Erzählzeit des Kapitels (2026-05)." (ohne `erzaehlzeit` im Kapitel "... des Bandes (2026-01 bis 2027-12).") | `erzaehlzeit` | Das Datum der Szene liegt ganz vor oder ganz nach dieser Erzählzeit. Der Fund steht an ihrer Kommentarzeile. |
| "Der Text sagt „Zehn Monate später“, zwischen dem vorigen Kapitel und diesem liegen 61 Tage." (bei Szenen "zwischen der vorigen Szene und dieser", am Kapitelanfang auch "zwischen dem vorigen Kapitel und dieser Szene" oder "zwischen der vorigen Szene und diesem Kapitel") | `zeitsprung` | Der Zeitsprung passt auch mit Spielraum nicht zum Abstand der Daten. |

Die Funde stehen nach Datei und Zeile, die ohne Zeile zuerst. Mehr als 1000 liefert die Prüfung nicht.

### Stil prüfen

Die Stilprüfung wendet die Stilregeln aus `reihe.yml` (siehe "Stilregeln") auf die Kapitel an. Sie läuft ohne KI, ändert nichts und liefert Funde mit Datei und Zeile, in derselben Form wie die Prüfung der Konsistenz. Ohne Stilregeln und ohne lesbare `reihe.yml` liefert sie keine Funde.

- **Was geprüft wird.** Nur der Fließtext: die Absätze eines Kapitels bis zur Werkstatt. Front Matter, Überschriften, Zitate, Listen, Tabellen, Code, Kommentare, Fußnotentexte und die Werkstatt prüft Writer nicht. Im Absatz zählen nicht mit: Code in Backticks, das Ziel eines Links (`[Text](ziel)`), HTML-Tags, eingebettete Dateien (`![[bild.png]]`) und Fußnotenmarken wie `[^1]`. Bei einem Verweis mit Anzeigetext (`[[Ziel|Text]]`) zählt nur der Anzeigetext. Code, Linkziel, Tag und Verweis erkennt Writer nur, wenn sie nach höchstens 200 Byte enden.
- **Wort.** Eine Folge aus Buchstaben, Ziffern und Kombinationszeichen, die mit einem Buchstaben oder einer Ziffer beginnt. Ein Kombinationszeichen gehört zu dem Wort, in dem es steht, und ist allein kein Wort (etwa hinter einem Emoji): Ein Umlaut, der als Buchstabe plus Pünktchen gespeichert ist (`u` und U+0308), zerreißt das Wort nicht. Ein Bindestrich oder Apostroph zwischen zwei Buchstaben gehört dazu (`Robben-Volk` ist ein Wort), ebenso Punkt oder Komma zwischen zwei Ziffern (`2,5`). Regelwerk und Prüfung zählen die Wörter eines Eintrags auf dieselbe Weise.
- **Vergleich.** Writer vergleicht Wörter aus Text, Füllwörtern, eigenen Regeln und Namen in zusammengesetzter Form (Unicode NFC) und ohne Rücksicht auf Groß- und Kleinschreibung: `für` mit zusammengesetztem `ü` und `für` aus `u` plus Pünktchen sind dasselbe Wort. Die Kleinschreibung folgt keiner Sprache: Ein Eintrag `İ` (großes I mit Punkt) findet nur `İ`, nicht jedes `i`, und ein Eintrag `i` findet nicht den Anfang von `İstanbul`. Das griechische Sigma gilt in beiden Formen (`σ` und `ς`) als derselbe Buchstabe. Angeglichen wird nur für den Vergleich; die Dateien ändert Writer nicht, und die Funde stehen an der Zeile des Texts, wie er geschrieben ist.
- **Wortwiederholung.** Verglichen wird die Wortform ohne Rücksicht auf Groß- und Kleinschreibung, ab fünf Buchstaben und über Absätze hinweg im selben Kapitel. Gebeugte Formen gelten als verschiedene Wörter (`Haus` und `Häuser`). Die Wörter aus `name` und `aliase` der Almanach-Einträge sind keine Wiederholung, auch nicht gebeugt: Es gilt dieselbe Regel wie in der Prüfung der Namen (siehe "Namen prüfen", "Was als Name gilt"). "Goldener Hirsch" und "Goldenen Hirsch" nah beieinander ergeben also keinen Fund, ebenso wenig "Bernadettes". Weil Groß- und Kleinschreibung nicht zählt, gilt das auch für das gewöhnliche Wort "goldenen", solange ein Eintrag so heißt. Bei einem Wort mit Bindestrich oder Apostroph muss jeder Teil ein Name sein. Der Fund steht an der Wiederholung und nennt Abstand und Zeile des Vorkommens davor.
- **Füllwörter.** Jedes Vorkommen ist ein Fund.
- **Satzlänge.** Ein Satz endet an `.`, `!`, `?` oder `…` vor einem Leerraum, auch wenn schließende Anführungszeichen oder Klammern dazwischen stehen, und am Ende des Absatzes. Wörtliche Rede mit Begleitsatz (`„Komm!“, rief sie.`) ist ein Satz. Eine Abkürzung oder Ordnungszahl mit Punkt vor einem Leerraum (`z. B.`, `am 3. Mai`) beendet für Writer den Satz; Sätze werden dadurch nur kürzer gezählt, nie länger. Der Fund steht an der Zeile, in der der Satz beginnt.
- **Dialogquote.** Als Dialog zählen die Wörter zwischen „ und “, » und «, « und », “ und ” und zwischen zwei geraden `"`. Einfache Anführungszeichen zählen nicht. Ein Zeichen öffnet nur am Wortanfang, also nach Leerraum, Klammer, Strich oder Hervorhebung und nicht vor Leerraum: Das Zollzeichen in `15"` öffnet nichts, und Anführungszeichen mit Abstand zum Wort (`« Text »`) zählen nicht als Dialog. Fehlt das schließende Zeichen, endet der Dialog mit dem Absatz. Geht eine Rede über mehrere Absätze, zählt ein Absatz nur, wenn er selbst mit einem öffnenden Zeichen beginnt. Die Quote wird je Kapitel auf ganze Prozent gerundet; ein Kapitel ohne Fließtext ergibt keinen Fund. Der Fund nennt keine Zeile.
- **Eigene Regeln.** Jedes Vorkommen eines Eintrags aus `verboten` ist ein Fund. Beginnt und endet der Eintrag mit einem Wort (siehe "Wort"; ein Kombinationszeichen, das in keinem Wort steht, zählt nicht), sucht Writer ihn wie unter "Vergleich" beschrieben und nur als ganzes Wort oder ganze Wortfolge: `plötzlich` findet `Plötzlich` und `halb-plötzlich`, nicht `urplötzlich`. Ganzes Wort heißt hier: zwischen Zeichen, die nicht zu einem Wort gehören (siehe "Wort"), auch einem Kombinationszeichen, das in keinem Wort steht; der Eintrag `2` trifft deshalb auch in `2,5`. Bei einer Wortfolge muss zwischen den Wörtern stehen, was im Eintrag steht. Leerraum jeder Länge gilt dabei als ein Leerzeichen, auch ein Zeilenumbruch im Absatz, und die Zeichen einer Hervorhebung (`*`, `_`) und die eckigen Klammern eines Verweises zählen nicht: `auf einmal` findet auch `auf *einmal*` und `auf [[einmal]]`, nicht `auf, einmal`. Über einen Kommentar, Code, ein Verweisziel oder eine Absatzgrenze hinweg findet Writer keine Wortfolge. Nennt eine Regel denselben Eintrag in mehreren Schreibweisen (`Halt`, `halt`), gibt es je Stelle einen Fund. Jeder andere Eintrag, etwa ein Strich oder `...`, wird überall gefunden, genau wie geschrieben, ohne Angleichung an Form oder Groß- und Kleinschreibung. Muster mit Platzhaltern gibt es nicht.

| Fund | Art | Ursache |
|---|---|---|
| "„Wort“ steht schon 12 Wörter davor (Zeile 8)." | `wortwiederholung` | Dasselbe Wort steht innerhalb des Abstands aus `wortwiederholung` noch einmal. |
| "Füllwort „eigentlich“." | `fuellwort` | Das Wort steht in `fuellwoerter`. |
| "Der Satz hat 52 Wörter, das Regelwerk erlaubt höchstens 40." | `satzlaenge` | Der Satz ist länger als `satzlaenge`. |
| "Die Dialogquote liegt bei 4 %, das Regelwerk verlangt mindestens 10 %." (ebenso "erlaubt höchstens") | `dialogquote` | Der Anteil der Wörter in Anführungszeichen liegt unter `min` oder über `max`. Der Fund nennt keine Zeile. |
| "Regel „Name“: „Text“ gefunden." | `stilregel` | Ein Eintrag aus `verboten` einer eigenen Regel steht im Fließtext. Dahinter steht der `hinweis` der Regel, höchstens 200 Zeichen. |

Die Funde stehen nach Datei und Zeile, der Fund zum ganzen Kapitel zuerst. Namen und Texte stehen im Fund wie in den Meldungen beim Laden. Nach 1000 Funden hört die Prüfung auf und liest nicht weiter; im Kapitel, in dem das geschieht, können deshalb Funde zu Zeichen wie Strichen aus früheren Zeilen und der Fund zur Dialogquote fehlen. Ein Kapitel, das Writer beim Laden nicht lesen konnte, prüft sie nicht; das Laden hat es gemeldet.

### Namen prüfen

Die Prüfung der Namen findet Schreibweisen, die einem Namen aus dem Almanach fast gleichen: Wörter im Text und Verweise, die zu keinem Eintrag führen. Sie kennt nur `name` und `aliase` der Einträge, bei Verweisen auch die Kennung. Sie läuft ohne KI, ändert nichts und liefert Funde ohne Vorschlag, in derselben Form wie die anderen Prüfungen. Einen Namen, der im Almanach ganz fehlt, findet sie nicht.

- **Welche Wörter zählen.** Derselbe Fließtext wie in der Stilprüfung (siehe "Stil prüfen", "Was geprüft wird"), nur Wörter mit großem Anfangsbuchstaben. Verglichen wird mit jedem einzelnen Wort eines Namens oder Alias, das groß beginnt und 5 bis 60 Zeichen hat; "von" in "Bernadette von Aktenberg" zählt nicht. Anders als in der Stilprüfung trennen Bindestrich und Apostroph die Wörter: "Anna-Lena" sind zwei. Ein Verweis ohne Anzeigetext ergibt hier keinen Fund, für ihn gilt der Punkt "Verweise"; ein richtiger Name darin zählt aber mit, wenn Writer die Häufigkeit bestimmt.
- **Fast gleich** heißt: Genau ein Buchstabe fehlt, ist zu viel oder anders, oder zwei benachbarte sind vertauscht; der erste Buchstabe stimmt. Groß- und Kleinschreibung ist egal.
- **Was als Name gilt.** Ein Wort, das selbst in einem Namen oder Alias steht, ist kein Fund, auch wenn es einem anderen Namen gleicht. Dasselbe gilt für gebeugte Formen: mit den Endungen `s`, `es`, `n`, `en` und `ns` dahinter ("Bernadettes"), außer bei Figuren auch mit `e` ("Formulare"). Ein Beiwort im Namen darf die Endung wechseln (`e`, `en`, `er`, `es`, `em`): "Goldenen" gilt als "Goldener Hirsch". Als Beiwort zählt ein Wort hinter "der", "die", "das", "den", "dem" oder "des" ("Fafnir der Unversicherte") und, außer bei Figuren, jedes vor einem großgeschriebenen Wort ("Gasthaus zur alten Post"). Das gilt auch für kürzere Wörter als 5 Zeichen, und steht ein Wort in mehreren Einträgen, genügt es, wenn einer die Form zulässt. Ein Tippfehler, der so aussieht, fällt nicht auf.
- **Nur seltenere Wörter.** Ein Fund entsteht nur, wenn das Wort in der ganzen Reihe seltener vorkommt als der Name; die gebeugten Formen zählen für den Namen mit, kleingeschriebene Wörter nicht: "große" sagt nichts über "Große Halle". Steht der Name nirgends im Text, gibt es keinen Fund. Gezählt wird immer die ganze Reihe, auch wenn der Lauf nur ein Kapitel oder einen Band prüft.
- **Ein Fund je Kapitel und Schreibweise**, an der ersten Stelle. Passen mehrere Namen, nennt der Fund von denen, die häufiger vorkommen als das Wort, den ersten im Almanach.
- **Verweise.** Geprüft werden die Verweise in Kapiteln und Einträgen, zu denen es keinen Eintrag gibt, ohne die mit einem Pfad (`[[figuren/konrad]]`) und ohne die auf eine Kapiteldatei der Reihe. Der ganze Name im Verweis darf von einem Namen, einem Alias oder einer Kennung in einem Zeichen abweichen, ab 8 Zeichen in zwei; unter 3 und über 60 Zeichen vergleicht Writer nicht. Der nächste Name gewinnt, bei Gleichstand der erste im Almanach. Jede Stelle ist ein eigener Fund.

| Fund | Art | Ursache |
|---|---|---|
| "„Bernadete“ ist fast ein Name aus dem Almanach: Bernadette von Aktenberg (figuren/bernadette)." | `schreibweise` | Das Wort weicht in einem Buchstaben von einem Wort des Namens oder eines Alias ab und kommt seltener vor. |
| "Der Verweis „Bernadete“ führt zu keinem Eintrag. Ähnlich heißt Bernadette von Aktenberg (figuren/bernadette)." | `verweis` | Zum Verweis gibt es keinen Eintrag, aber einen mit fast gleichem Namen, Alias oder fast gleicher Kennung. |

Heißt etwas wirklich so, hilft "Gewollt" oder ein eigener Eintrag oder Alias im Almanach. Die Funde stehen nach Datei und Zeile; mehr als 1000 liefert die Prüfung nicht. Bei sehr großen Reihen begrenzt Writer den Aufwand: Es vergleicht Wörter mit den ersten 20 000 Namenswörtern und Verweise mit den ersten 200 000 Namen, kennt höchstens 200 000 Wörter aus Namen, merkt sich höchstens 100 000 ähnliche Schreibweisen und hört nach sehr vielen Vergleichen auf.

### Typografie prüfen

Die Prüfung der Typografie meldet Anführungszeichen und Striche, die nicht zu `typografie` in `reihe.yml` passen, etwa in Text, der vor der Einstellung entstand oder von woanders kommt. Sie läuft ohne KI, ändert nichts und liefert Funde mit Datei, Zeile und Spalte. Ein Feld, das auf `aus` steht oder fehlt, prüft sie nicht; ohne lesbare `reihe.yml` liefert sie keine Funde.

- **Was geprüft wird.** Derselbe Fließtext wie in der Stilprüfung, mit denselben Grenzen (siehe "Stil prüfen", "Was geprüft wird"). Anders als dort bleibt ein Verweis ohne Anzeigetext (`[[Ziel]]`, `[[Ziel#Abschnitt]]`) ganz außen vor, wenn er in seinem Absatz nach höchstens 200 Byte endet: Ein anderes Zeichen darin ließe ihn zu keinem Eintrag mehr führen. Der sichtbare Text eines Links und der Anzeigetext eines Verweises zählen mit. Ein Zeichen hinter einem Rückstrich (`\"`, `\-`) bleibt außen vor; zwei Rückstriche hintereinander sind ein geschriebener Rückstrich und nehmen nichts aus.
- **Jede Stelle ein Fund.** Der Fund nennt die Spalte: die Stelle des Zeichens in seiner Zeile, in Zeichen gezählt ab 1. Mehrere Funde in einer Zeile stehen in der Reihenfolge ihrer Spalten. Ein Byte-Order-Mark am Anfang der Datei zählt nicht als Zeichen.
- **Doppelte Anführungszeichen.** Geprüft werden `"`, „, “, ”, » und «. Ob ein Zeichen öffnet oder schließt, liest Writer an seiner Stellung ab: Es öffnet am Wortanfang, also am Anfang des Absatzes, nach Leerraum, nach `(`, `[`, `{`, `/`, nach einem Strich, nach einem öffnenden Anführungszeichen oder direkt hinter Code, einem Linkziel, einem HTML-Tag oder einem Kommentar, wenn danach kein Leerraum und keines der Satzzeichen `,` `.` `;` `:` `!` `?` `…` `)` `]` `}` folgt. Hinter einem Buchstaben, einer Ziffer oder einem anderen Zeichen schließt es, ebenso direkt hinter Code, Linkziel, Tag oder Kommentar, wenn Leerraum oder eines dieser Satzzeichen folgt. Die Zeichen einer Hervorhebung (`*`, `_`) zählen dabei nicht. Steht an der Stelle nicht das Zeichen der Reihe, ist das ein Fund mit Vorschlag. So wird in einer Reihe mit `deutsch` aus `"Komm"` der Vorschlag „ für das erste und “ für das zweite Zeichen, und in einer Reihe mit `franzoesisch` fällt auch die umgekehrte Richtung `«Komm»` auf.
- **Unklare Stellung.** Steht ein Zeichen dort, wo es öffnen könnte (etwa nach Leerraum, Klammer oder Strich), folgt aber Leerraum, eines der Satzzeichen oder das Ende des Absatzes, kann Writer nicht sagen, ob es öffnet oder schließt: `Er sagte " und schwieg`, `"Aber -" rief er`. Gehört es zu den Zeichen der Reihe, gibt es keinen Fund (`« Komm »` bei `schweizerisch`); sonst gibt es einen Fund ohne Vorschlag.
- **Zoll.** Ein gerades `"` direkt hinter einer Ziffer ist kein Fund, solange im Absatz keine Rede offen ist (`15"`).
- **Einfache Anführungszeichen.** Für ‚, ‘, › und ‹ gilt dasselbe mit den einfachen Zeichen der Reihe. Ein gerades `'` am Wortanfang bekommt den Vorschlag für das öffnende Zeichen, am Wortende das schließende, wenn im Absatz eine einfache Rede offen ist. Am Wortende hinter einem Satzzeichen ohne offene einfache Rede gibt es einen Fund ohne Vorschlag.
- **Apostroph.** Ein gerades `'` zwischen zwei Buchstaben oder hinter einem Buchstaben ohne offene einfache Rede ist ein Apostroph und bekommt den Vorschlag ’ (`geht's`, `Hans' Haus`), ebenso ein `'` vor einem Wort, dem der Anfang fehlt: `'s`, `'n`, `'ne`, `'nen`, `'nem`, `'ner`, `'nes`, `'rum`, `'ran`, `'rauf`, `'raus`, `'rein`, `'runter`, `'rüber`. Ist eine einfache Rede offen, liest Writer ein `'` am Wortende als ihr Ende, auch hinter einem Namen auf s; welches Zeichen stimmt, entscheidet der Autor beim Annehmen. Der Apostroph ’ selbst ist kein Fund, außer er steht am Wortende, während eine einfache Rede offen ist, und nicht hinter s, ß, x oder z (dort ist er der Apostroph eines Genitivs, `‚Hans’ Haus‘`). Ein `'` in einer Adresse (`https://…`, `www.…`, `mailto:…`) oder in einer Zeichenfolge ohne Leerraum von mehr als 200 Byte bleibt außen vor.
- **Bindestrich als Gedankenstrich.** Ein einzelner Bindestrich mit Leerzeichen davor und Leerraum oder Zeilenende dahinter (`kam - spät`) und ein doppelter Bindestrich (`--`) bekommen den Vorschlag für den Strich der Reihe. Am Anfang einer Zeile ist ein Bindestrich kein Fund, drei und mehr Bindestriche in Folge auch nicht, ebenso wenig der Bindestrich in `Ein- und Ausgang` oder vor einer Zahl (`-5`). Ein `--` in einer Adresse bleibt außen vor.
- **Der andere Gedankenstrich.** Bei `halbgeviert` ist jeder Geviertstrich ein Fund, außer in einer Adresse; einen Vorschlag gibt es nur, wenn auf beiden Seiten Leerraum oder der Rand des Absatzes steht, denn ohne Leerraum entscheidet der Autor, ob welcher hingehört. Bei `geviert` ist ein Halbgeviertstrich nur zwischen Leerraum ein Fund; ohne Leerraum ist er ein Bis-Strich (`10–12`) und bleibt.

| Fund | Art | Ursache |
|---|---|---|
| "Spalte 1: Anführungszeichen " statt „." | `anfuehrungszeichen` | An der Stelle steht nicht das Zeichen der Reihe. Der Vorschlag ist das Zeichen der Reihe. |
| "Spalte 10: Anführungszeichen " passt nicht zur Einstellung der Reihe." | `anfuehrungszeichen` | Das Zeichen gehört nicht zur Reihe, und seine Stellung ist unklar, oder ein gerades `'` steht hinter einem Satzzeichen, ohne dass eine einfache Rede offen ist. Kein Vorschlag. |
| "Spalte 8: Gerader Apostroph ' statt ’." | `anfuehrungszeichen` | Ein gerader Apostroph. |
| "Spalte 9: - statt Gedankenstrich –." (ebenso `--` und der andere Gedankenstrich) | `gedankenstrich` | Ein Bindestrich steht für einen Gedankenstrich, oder es steht der Strich, den die Reihe nicht schreibt. |
| "Spalte 21: Strich … passt nicht zur Einstellung der Reihe." | `gedankenstrich` | Ein Geviertstrich ohne Leerraum in einer Reihe mit `halbgeviert`. Kein Vorschlag. |

Die Funde stehen nach Datei, Zeile und Spalte. Nach 1000 Funden hört die Prüfung auf und liest nicht weiter. In der Fundliste stehen die Funde der Typografie hinter denen der anderen Prüfungen und teilen sich mit ihnen die Grenze von 1000: Ein alter Text kann mehr Stellen haben, als die Liste zeigt; sind Funde angenommen, rücken beim nächsten Lauf weitere nach.

### Fundliste und gewollte Funde

Die Fundliste zeigt die Funde aller Prüfungen: je Fund die Herkunft (die Prüfung: "Konsistenz", "Zeit", "Namen", "Stil", "Erwähnungen" oder "Typografie"), die Datei, die Zeile mit einem Ausschnitt und, wo es einen gibt, einen Vorschlag. Mit einem Fund kann der Autor dreierlei tun:

- **Annehmen** übernimmt den Vorschlag in die Datei. Einen Vorschlag haben zwei Arten von Funden. Die Altersangabe, die nicht zur Geburt passt, hat einen, wenn Writer genau ein Alter errechnet: Annehmen ersetzt dann die Zahl in der Zeile `am <Datum> | Alter | <Zahl>` des Verlaufs. Ein Fund der Typografie hat einen, wenn die Stellung des Zeichens klar ist: Annehmen ersetzt dann genau dieses eine Zeichen (bei `--` die beiden Bindestriche) durch das Zeichen der Reihe; andere Funde derselben Zeile bleiben offen, es gibt kein Annehmen für mehrere Stellen auf einmal. Alles andere in der Datei bleibt Zeichen für Zeichen gleich; nur eine Datei, die verschiedene Zeilenenden mischt, schreibt Writer dabei wie bei jedem Sichern einheitlich mit dem häufigsten. Steht in der Zeile inzwischen etwas anderes, schreibt Writer nichts und bittet, neu zu prüfen. Bei der Typografie prüft Writer das Kapitel dafür unmittelbar vor dem Schreiben neu und ersetzt nur, wenn die Prüfung denselben Vorschlag an derselben Zeile und Spalte noch einmal ergibt; das gilt auch, wenn sich inzwischen `typografie` in `reihe.yml` geändert hat. Ein offenes Kapitel sichert die App vorher; gelingt das nicht, schreibt sie nichts.
- **Verwerfen** blendet den Fund aus, solange das Fenster der Reihe offen ist. Writer merkt sich dabei nichts. Bei Funden der Prüfung "Erwähnungen" ist "Verwerfen" dagegen eine Entscheidung, die in der Reihe bleibt (siehe "Erwähnungen", "Vorschläge entscheiden").
- **Gewollt** merkt sich Writer in der Reihe: Der Fund gilt bei jeder weiteren Prüfung als erledigt, auch auf einem anderen Gerät.

Oben in der Fundliste wählt der Autor, was der nächste Lauf prüft: den Umfang (das offene Kapitel, einen Band oder die ganze Reihe) und die einzelnen Prüfungen. "Offenes Kapitel" folgt dem Kapitel, das gerade offen ist; ist keines mehr offen, gilt wieder die ganze Reihe. Bei Kapitel und Band zeigt die Liste nur Funde in deren Dateien; Funde in Almanach-Einträgen erscheinen nur bei der ganzen Reihe, auch wenn die Prüfungen den ganzen Almanach lesen. Ein neuer Lauf ersetzt die ganze Liste, Gewolltes bleibt gemerkt. Die Zeile "Letzter Lauf" nennt Umfang, Prüfungen und Uhrzeit des Laufs, dessen Funde die Liste zeigt; nach dem Annehmen eines Vorschlags wiederholt Writer genau diesen Lauf. Die Auswahl gilt, solange das Fenster der Reihe offen ist, und wird nicht in der Reihe gespeichert.

Ein Klick auf die Fundstelle führt zur Stelle: Ein Fund in einem Kapitel öffnet das Kapitel an seiner Zeile, ein Fund in einem Eintrag des Almanachs (eine Datei `almanach/<ordner>/<datei>.md` im Ordner einer Eintragsart) öffnet den Eintrag im Almanach-Bildschirm. Über seinem Formular steht dann der Fund mit Zeile und Meldung, bis der Autor ihn schließt, einen anderen Eintrag wählt oder den Vorschlag annimmt. Liegt die Zeile im Text eines Abschnitts wie `Verlauf`, ist sie dort markiert; liegt sie anderswo, etwa im Front Matter, oder steht im Formular noch ungesicherte Eingabe, markiert Writer keine Zeile. Hat sich der Eintrag seit der Prüfung geändert, sucht Writer die Zeile an ihrem Inhalt und nennt die, in der sie jetzt steht. Ist sie geändert oder gibt oder gab es sie mehrfach, markiert er keine und sagt das über dem Formular. Für alle anderen Dateien zeigt "Datei zeigen" die Datei im Finder.

Gewollte Funde stehen in `pruefung/gewollt.yml` im Reihenordner. Writer legt Ordner und Datei mit dem ersten gewollten Fund an und schreibt die Datei bei jeder Änderung neu; eigene Kommentare darin bleiben nicht erhalten. Beim Laden der Reihe übergeht Writer den Ordner.

```yaml
- art: "lebenszeit"
  datei: "baende/01-erster-band/manuskript/03-markt.md"
  fund: "Das Kapitel spielt nach dem Tod von Merle Fanholt (Tod: 1490-03-01)."
  stelle: "9c2f41d07be35a68"
```

| Feld | Pflicht | Bedeutung |
|---|---|---|
| `art` | ja | Art des Funds, wie in den Tabellen der Prüfungen |
| `datei` | ja | Datei des Funds, vom Reihenordner aus, mit `/` |
| `fund` | ja | Wortlaut des Funds |
| `stelle` | nein | Kennzahl der Zeile, aus ihrem Inhalt errechnet (ohne Leerraum am Rand); fehlt bei Funden ohne Zeile |

Ein Fund gilt als gewollt, wenn alle vier Angaben passen. Verschiebt sich die Zeile nur, bleibt er gewollt. Ändert sich ihr Inhalt, der Wortlaut des Funds oder der Name der Datei (etwa beim Umordnen der Kapitel), meldet Writer ihn wieder als offen; der alte Eintrag bleibt stehen und stört nicht. Zwei gleiche Funde in derselben Datei mit gleichem Zeileninhalt gelten als derselbe.

Die Datei darf höchstens 1 MB groß sein und 10 000 Einträge haben; was darüber hinausginge, merkt sich Writer nicht und sagt es. Sie ist eine schlichte Liste: Jeder Eintrag hat nur die vier Felder, jedes als Text, ohne Anker, Verweise (`&name`, `*name`) und weitere Ebenen. Kann Writer sie nicht lesen (kein YAML, keine solche Liste, ein Eintrag ohne `art`, `datei` und `fund` als Text oder mit einem anderen Feld, eine Verknüpfung), gelten alle Funde als offen, die Fundliste nennt den Grund, und Writer ändert die Datei nicht, bis sie wieder lesbar ist.

### Verweise

Im Text eines Kapitels oder Eintrags verweist `[[Name]]` auf einen Eintrag des Almanachs. Ein Anzeigetext steht hinter `|`, ein Abschnitt hinter `#`; beides zählt für die Auflösung nicht: `[[Bernadette von Aktenberg|Bernadette]]` und `[[Bernadette#Verlauf]]` verweisen auf denselben Eintrag wie `[[Bernadette von Aktenberg]]`. Verweise in Feldern des Front Matter, etwa in `wohnort`, und Einbettungen `![[...]]` zählen nicht.

Writer sucht den Eintrag in dieser Reihenfolge und nimmt die erste Stufe, die etwas findet:

1. Pfad, wenn im Verweis ein `/` steht: `[[figuren/bernadette]]` oder `[[almanach/figuren/bernadette]]`. Der Pfad muss genau Typ-Ordner und Kennung nennen, sonst führt der Verweis zu keinem Eintrag; Name und Alias prüft Writer dann nicht.
2. Kennung, also der Dateiname ohne `.md`: `[[bernadette]]`.
3. Name aus `name`: `[[Bernadette von Aktenberg]]`.
4. Alias aus `aliase`: `[[Bernadette]]`.

Groß- und Kleinschreibung spielen keine Rolle, ein `.md` am Ende auch nicht. Umlaute gelten als gleich, egal wie sie gespeichert sind.

Führt ein Verweis zu genau einem Eintrag, zählt er dort als Rückverweis: Zu jedem Eintrag kennt Writer die Kapitel und Einträge, die auf ihn verweisen, mit Zeile. Ein Eintrag, der auf sich selbst verweist, ist nicht sein eigener Rückverweis. Passen in der ersten Stufe mit Treffern mehrere Einträge, zum Beispiel zwei Einträge mit demselben Namen in `figuren/` und `lexikon/`, meldet Writer einen Hinweis mit Zeile und zählt den Verweis bei keinem; ein Pfad wie `[[figuren/konrad]]` macht ihn eindeutig. Ein Verweis, zu dem es keinen Eintrag gibt, etwa auf ein Kapitel oder eine Notiz, bleibt ohne Meldung offen; nur wenn er einem Namen aus dem Almanach fast gleicht, nennt ihn die Prüfung der Namen (siehe "Namen prüfen").

Writer ändert beim Laden keinen Verweis. Andere Markdown-Programme lösen Wiki-Links über den Dateinamen auf, viele auch über das Feld `aliases`, das Writer dafür schreibt (siehe "Felder aller Typen"). Dort führen dann auch `[[Bernadette von Aktenberg]]` und `[[Bernadette]]` zum Eintrag. Programme, die `aliases` nicht kennen, finden nur Verweise per Pfad oder Kennung. Wer die Dateien auch dort lesen will, schreibt die Kennung und setzt den Namen als Anzeigetext: `[[figuren/bernadette|Bernadette]]` oder `[[bernadette|Bernadette von Aktenberg]]`.

### Erwähnungen

Writer findet im Manuskript, wo Einträge des Almanachs vorkommen, auch ohne Verweis, und führt darüber einen Index: je Eintrag die Bände und Kapitel mit der Zahl der Stellen, die erste und die letzte. In der App nutzen ihn der Zeitstrahl, der Figurenverlauf und das Personenregister: Sie bringen den Index beim Öffnen auf den Stand; der Zeitstrahl zeigt die sicheren Erwähnungen auf den Spuren (siehe "Zeitstrahl"), der Figurenverlauf die Kapitel, die eine Figur nur erwähnen (siehe "Figurenverlauf"), das Register je Figur die Kapitel, die sie sicher erwähnen (siehe "Personenregister"). Neu aufbauen lässt sich der Index mit dem Befehl `amiscara-writer index` (siehe "Index neu aufbauen").

**Im Editor.** Die App markiert die erkannten Namen im offenen Kapitel nach denselben Regeln: eine Erwähnung dezent unterstrichen, ein Vorschlag gepunktet und blasser; Entscheidungen des Autors gelten dabei schon (siehe "Vorschläge entscheiden"). Erkannt wird der Text, wie er gerade im Editor steht, nicht die gespeicherte Datei, und zwar nach einer kurzen Tipp-Pause im Hintergrund; beim Tippen wandern die Markierungen mit, ein Name, in oder an dem getippt wird, verliert seine bis zur nächsten Pause. Fährt man mit der Maus über einen Namen, erscheint die Karteikarte des Eintrags, bei einem Vorschlag die aller möglichen Einträge. Rechts neben dem Text zeigt der Reiter "Karteikarte" die Karte des Namens, in oder an dem der Cursor steht; sie bleibt stehen, bis der Cursor an einen anderen Namen kommt oder ein anderes Kapitel öffnet. Die Karte zeigt für jeden Typ Name, Typ, "Entwurf" bei `stand: entwurf`, die ausgefüllten Felder ohne `stand`, `quelle`, `kategorie`, `modul` und `typ_pruefen` (Listen mit Komma) und den ersten Absatz des Textes, Verweise darin als ihr Text; Name, Werte und Text sind ab etwa 240 Zeichen am Wortende mit "…" gekürzt. Den Almanach liest die App dafür beim Öffnen der Reihe und nach jedem Neuladen, etwa nach Änderungen im Almanach-Bildschirm, im Hintergrund neu; bis dahin gelten die Namen von vorher. Die Markierung schreibt nichts, auch nicht in den Index.

**Stand zum Datum der Szene.** Jede Stelle zeigt auf ihrer Karte den Stand zum Datum ihrer Szene: das eigene Datum der Szene (`datum` und `ende` in der Kommentarzeile, Abschnitt "Szenen"), ohne eines die Erzählzeit des Kapitels, ohne sie die des Bandes, wie auf dem Zeitstrahl. Szenen und Erzählzeit des Kapitels liest die App dabei aus dem Text im Editor, auch ungesichert, die Erzählzeit des Bandes aus der `band.yml`. Ist das Datum einer Szene unlesbar, zeigt die Karte dort keinen Stand, statt still das Kapitel zu nehmen; ohne lesbaren Kalender gibt es keinen Stand. Die Karte zeigt dann "Stand am <Datum>" (ein Tag oder "<erster Tag> bis <letzter Tag>"), bei einer Figur mit lesbarer `geburt` das Alter und die Werte des Verlaufs zu diesem Datum nach der Regel von `state_at` (Abschnitt "Verlauf"), Werte, die zum Datum vielleicht noch nicht oder nicht mehr gelten, mit "(unsicher)". Das Alter rechnet nur mit `geburt` und `tod`, nicht mit `alter_angabe`: "verstorben", wenn `tod` sicher vor dem Datum liegt, "noch nicht geboren", wenn `geburt` sicher danach liegt (zwei Daten mit demselben `Band <n>` gelten als derselbe Zeitpunkt), sonst so scharf, wie beide Daten es erlauben, als "Alter 31", "Alter 31 oder 32" oder "Alter 31 bis 33". Ohne Alter und ohne Werte zum Datum, etwa bei einer Figur ohne Geburt und Verlauf oder bei einem Ort, bleibt die Karte wie oben, ohne diese Zeilen. Dieselbe Figur in zwei Szenen mit verschiedenen Daten zeigt je Stelle ihren eigenen Stand, beim Darüberfahren wie im Reiter "Karteikarte"; ein geändertes Datum gilt nach der nächsten Tipp-Pause.

**Neue Namen.** Im Editor markiert die App auch Namen, die der Almanach noch nicht kennt, gestrichelt in einer warmen Farbe. Ein Wort zählt als neuer Name, wenn alles zutrifft:

- Es beginnt groß, hat einen Kleinbuchstaben, keine Ziffer und mindestens zwei Buchstaben ("RFA" und "B2" zählen nicht).
- Es ist keine Erwähnung, steht in keinem Verweis und in keinem Wort mit Bindestrich, ist keine Anrede, keine Ausnahme der Reihe und nicht ignoriert (beides auch nicht mit angehängtem "s").
- Die Reihe benutzt es nie als gewöhnliches Wort: Keines ihrer gespeicherten Kapitel und auch der Text im Editor hat es kleingeschrieben oder hinter einem Begleiter, auch mit bis zu drei kleingeschriebenen Wörtern und Kommas dazwischen ("die alte, graue Flutmarke"). Begleiter sind Artikel ("der", "ein"), "kein", "mein", "dein", "sein", "ihr", "unser", "euer", "dieser", "jener", "jeder", "mancher", "solcher", "welcher", "alle", "viele", "wenige", "einige", "mehrere", "beide", "etliche" mit ihren Endungen, die Zahlen von "zwei" bis "zwölf", "hundert" und "tausend" und "im", "am", "zum", "zur", "vom", "beim", "ins", "ans", "aufs", "ums", "übers", "fürs".
- Am Anfang eines Satzes oder einer Zeile (auch hinter Anführungszeichen, Hervorhebung oder dem Zeichen einer Liste) zählt es nur, wenn eines davon zutrifft: Dasselbe Wort zählt im Text auch anderswo. Ein gespeichertes Kapitel der Reihe hat es groß mitten im Satz; hinter einer Anrede ("Dr. Hanne") zählt dort nicht als mitten im Satz. Oder es steht mit einem Leerzeichen vor einem Wort, das zählt, und dasselbe Paar steht anderswo, auch dort am Satzanfang: ein zweites Mal im Text oder in einem anderen gespeicherten Kapitel. Die gespeicherte Fassung des offenen Kapitels zählt für das Paar nicht, sonst bestätigte sich ein Satz nach dem Sichern selbst. So bietet "Hanne Quastenfels lachte." den ganzen Namen an, wenn ein anderes Kapitel "Gestern traf sie Hanne." oder "Hanne Quastenfels nickte." hat; "Gestern Quastenfels lachte." bietet nur "Quastenfels" an. Hinter der Abkürzung einer Anrede ("Dr. Kunz") geht der Satz im Text weiter.

Ein Wörterbuch gibt es dafür nicht. Feste Wendungen ohne Artikel ("nach Hause") erscheinen deshalb, solange die Reihe das Wort nie mit Begleiter benutzt, und ein Ort, der fast immer mit Artikel steht ("die Flutmarke"), erscheint nie; ihn legt man über die Auswahl an. Stehen neue Namen mit genau einem Leerzeichen hintereinander, sind sie ein Name aus höchstens vier Wörtern ("Hanne Quastenfels"); ein Name mit mehr als 200 Zeichen erscheint nicht. Ein einzelnes Wort auf "s" gilt ohne das "s", wenn der Text es auch so hat ("Hannes Hut" ist "Hanne"). Steht der Name irgendwo im Text direkt hinter "in", "nach" oder "aus", wird er zuerst als Ort angeboten, sonst als Figur. Welche Wörter die Kapitel gewöhnlich benutzen, welche sie groß mitten im Satz haben und welche Paare darin stehen, liest die App beim Öffnen der Reihe und nach jedem Neuladen im Hintergrund mit dem Almanach; höchstens je eine Million Wörter und 100.000 Paare.

Steht der Cursor in einem neuen Namen, zeigt der Reiter "Karteikarte" "Neuer Name" mit "Als Figur anlegen" und "Als Ort anlegen" (die angebotene Art zuerst), "Andere Art" für die übrigen Typen und bei einem einzelnen Wort "Ignorieren"; der Hinweis beim Darüberfahren nennt die Kürzel. Im Menü Bearbeiten legt "Als Figur im Almanach anlegen" (⌃⌘N) oder "Als Ort im Almanach anlegen" (⌃⌥⌘N) die Auswahl an (ohne Absatzwechsel, Leerraum einfach, außen ohne Anführungs- und Satzzeichen, höchstens 120 Zeichen), ohne Auswahl den neuen Namen am Cursor. Angelegt wird wie im Almanach-Bildschirm eine Datei mit `name` und `stand: entwurf` (siehe "Einträge anlegen und ändern"), ohne dass sich der Almanach-Bildschirm öffnet; gibt es die Datei schon, steht der Grund im Reiter. Danach liest die App den Almanach neu, der Name ist als bekannter markiert und die Karteikarte zeigt den Eintrag mit "Entwurf". Weiterschreiben geht währenddessen. "Ignorieren" trägt das Wort in `ignoriert` ein (siehe unten).

**Was gelesen wird.** Der Manuskripttext eines Kapitels: Absätze, Überschriften, Zitate, Listen, Tabellen und die Fußnoten, die er benutzt. Kopfdaten, Werkstatt, Kommentare, Code, Linkziele und eingebettete Dateien zählen nicht.

**Woran Writer einen Eintrag erkennt.** An `name` und `aliase`:

- Ein Artikel am Anfang des Namens und bei Figuren Anreden am Anfang dürfen fehlen: "Dr. Greta Tann" steht auch als "Greta Tann" im Text. ` / ` trennt zwei Namen. Ein Zusatz in Klammern darf fehlen; heißt ein anderer Eintrag genau so, gilt der andere.
- Gebeugt wird wie bei der Prüfung der Namen (siehe "Namen prüfen", "Was als Name gilt"), jedes Wort des Namens für sich: "des Goldenen Hirschs" ist "Goldener Hirsch".
- Was im Almanach groß beginnt, muss es auch im Text. Ein Kürzel aus Großbuchstaben gilt nur so geschrieben, höchstens mit `s` dahinter.
- Zwischen den Wörtern eines Namens muss stehen, was im Almanach dort steht. Ein Zeilenumbruch im Absatz und die Zeichen einer Hervorhebung stören nicht.
- Figuren erkennt Writer auch an einem Teil ihres Namens: an jedem großgeschriebenen Wort ab drei Buchstaben, ein Name mit Bindestrich zählt als ein Teil. Anreden zählen nicht, außer am Ende ("Anna König"), ebenso wenig "von" und Ähnliches und alles ab einem Artikel, "vom", "zum", "zur", "im" oder "am" ("Greta die Kühne"). Stehen mehrere Teile hintereinander, gelten nur die Figuren, die alle tragen.
- Es gilt der längste Name, der an einer Stelle passt. Von mehreren gilt der, der genau so geschrieben ist, vor einem gebeugten, und der Name einer Figur vor dem Namensteil einer anderen. Hinter einer großgeschriebenen Anrede ("Frau Tann", "Dr. Tann") steht eine Figur, wenn eine passt; hinter "in" ein Ort, wenn einer passt, und keine Figur.

**Erwähnung oder Vorschlag.** Nur was eindeutig ist, zählt als Auftritt:

| Stelle | Art |
|---|---|
| Verweis `[[…]]`, der zu genau einem Eintrag führt | Erwähnung |
| Name oder Alias genau eines Eintrags | Erwähnung |
| Namensteil, den nur eine Figur trägt | Erwähnung |
| Name, Namensteil oder Verweis, der zu mehreren Einträgen passt | Vorschlag mit allen Einträgen, höchstens 20 |
| Name als Teil eines Worts mit Bindestrich ("Greta-Akte", "AHW-12-7") | Vorschlag |

Zusammensetzungen ohne Bindestrich ("Stempelhalter") findet der Index nicht. Einen Vorschlag kann der Autor bestätigen oder verwerfen (siehe unten, "Vorschläge entscheiden"). Heißt ein Eintrag mit Beschreibung, etwa "Tannfurt - Hauptstadt", erkennt Writer "Tannfurt" nur, wenn das als Alias dabei steht.

**Regeln der Reihe.** Der Block `erwaehnungen` in der `reihe.yml`:

```yaml
erwaehnungen:
  anreden: [Archivrat, Archivrätin]
  ausnahmen: [Stempel, Mantel]
  ignoriert: [Quastenfels]
```

| Feld | Inhalt |
|---|---|
| `anreden` | Titel und Anreden, die allein nie eine Figur meinen, zusätzlich zu den mitgelieferten |
| `ausnahmen` | Wörter, die allein nie als Erwähnung oder Vorschlag zählen, auch gebeugt, und nie als neuer Name. In einem längeren Namen, hinter einer Anrede ("Frau Mantel") und als Verweis zählen sie weiter |
| `ignoriert` | Wörter, die nie als neuer Name angeboten werden, auch mit angehängtem "s". Als Erwähnung oder Vorschlag eines Eintrags zählen sie weiter, auch wenn der Eintrag erst später angelegt wird |

Alle drei Listen nehmen einzelne Wörter ohne Rücksicht auf Groß- und Kleinschreibung, ein Punkt am Ende ist erlaubt. Eine Anrede, die als Abkürzung im Text steht, schreibt man auch hier mit Punkt ("Ing."). Was kein einzelnes Wort ist, zählt nicht und ergibt einen Hinweis, ebenso mehr als 500 Wörter; dann gelten die ersten 500.

"Ignorieren" an einem neuen Namen ergänzt das Wort in `ignoriert` und ändert sonst nichts an der Datei, Zeichen für Zeichen, auch `ausnahmen` nicht: Ohne den Block hängt Writer `erwaehnungen:` mit `ignoriert: [Wort]` an, ohne das Feld kommt es in den Block. Eine Liste in Klammern bekommt `, Wort` vor der `]`, eine Liste aus Zeilen eine Zeile `- Wort` mit der Einrückung der letzten, ein einzelnes Wort wird zu `[Alt, Wort]`, ein leerer Wert (`~`, `null`) zu `[Wort]`. Steht das Wort schon darin, bleibt die Datei, wie sie ist. Ist der Block anders geschrieben (in Klammern `{…}`, über mehrere Zeilen in Klammern), ändert Writer nichts und sagt, dass das Wort von Hand eingetragen werden muss. Hat die Liste schon 500 Wörter, sagt Writer, dass zuerst eines heraus muss. Das Wort erscheint danach auf allen Geräten nie mehr als neuer Name; legt man einen Eintrag mit diesem Namen an, findet Writer es trotzdem als Erwähnung. Ältere Fassungen von Writer kennen `ignoriert` nicht: Sie melden einen Hinweis zum unbekannten Feld und bieten die Wörter weiter als neue Namen an.

Bis Writer `ignoriert` kannte, trug "Ignorieren" das Wort in `ausnahmen` ein. Dort zählt es auch nie als Erwähnung eines Eintrags. Writer verschiebt solche Wörter nicht selbst, weil es sie nicht von bewusst eingetragenen Ausnahmen unterscheiden kann. Wer ein Wort nur nicht als neuen Namen angeboten bekommen will, löscht es von Hand aus `ausnahmen` und trägt es unter `ignoriert` ein:

```yaml
# vorher
erwaehnungen:
  ausnahmen: [Stempel, Quastenfels]
# nachher
erwaehnungen:
  ausnahmen: [Stempel]
  ignoriert: [Quastenfels]
```

Die mitgelieferten Anreden: Herr, Frau, Fräulein, Doktor, Doktorin, Dr., Professor, Professorin, Prof., Magister, Magistra, Mag., Meister, Meisterin, Direktor, Direktorin, Kommissar, Kommissarin, Inspektor, Inspektorin, Hauptmann, Leutnant, Major, Oberst, General, Kapitän, Pater, Bruder, Schwester, Pfarrer, Pfarrerin, Bischof, Tante, Onkel, König, Königin, Kaiser, Kaiserin, Prinz, Prinzessin, Fürst, Fürstin, Herzog, Herzogin, Graf, Gräfin, Baron, Baronin, Freiherr, Freifrau, Ritter, Sir, Lady, Lord.

**Vorschläge entscheiden.** Der Autor sagt je Stelle, welcher Eintrag gemeint ist oder dass keiner gemeint ist, an zwei Orten:

- Im Editor zeigt der Reiter "Karteikarte" an einem gepunkteten Namen unter jedem möglichen Eintrag "Gemeint" und darunter "Keiner gemeint". An einer bestätigten Stelle steht "Bestätigt" mit "Entscheidung zurücknehmen"; danach ist sie wieder ein Vorschlag.
- In der Fundliste nennt die Prüfung "Erwähnungen" jeden Vorschlag im gewählten Umfang als Fund (Art `erwaehnung`) mit den möglichen Einträgen: "Bestätigen" wählt einen davon, "Verwerfen" merkt sich, dass keiner gemeint ist. Die App sichert vorher das offene Kapitel; steht die Stelle nicht mehr so in der Datei, schreibt Writer nichts und bittet, neu zu prüfen. Anders als bei anderen Funden ist "Verwerfen" hier eine Entscheidung, die in der Reihe bleibt; "Gewollt" gibt es für diese Funde nicht.

Eine bestätigte Stelle zählt danach als Erwähnung des gewählten Eintrags (im Index als eigene Stufe "bestätigt"), im Zeitstrahl, im Figurenverlauf, im Personenregister und im Editor, der sie wie eine Erwähnung durchgezogen unterstreicht. Eine verworfene zählt nirgends und ist im Editor nicht mehr markiert. Bestätigen geht nur mit einem der vorgeschlagenen Einträge. Der Editor übernimmt eine Entscheidung sofort, Zeitstrahl, Figurenverlauf und Personenregister beim nächsten Öffnen; dabei baut Writer den Index ganz neu auf, weil eine Entscheidung zu jedem Kapitel gehören kann. Sie erscheinen trotzdem sofort, mit den Erwähnungen von vor der Entscheidung und "Erwähnungen werden ergänzt …", und zeigen die Entscheidung, sobald der Index fertig ist.

Die Entscheidungen stehen in `pruefung/erwaehnungen.yml` im Reihenordner, neben den gewollten Funden; beim Laden der Reihe übergeht Writer den Ordner. Writer legt Ordner und Datei mit der ersten Entscheidung an und schreibt die Datei bei jeder Änderung neu; eigene Kommentare darin bleiben nicht erhalten.

```yaml
- wort: "Tann"
  stelle: "9c2f41d07be35a68"
  nr: 1
  gemeint: "figuren/jost-tann"
  datei: "baende/01-erster-band/manuskript/03-markt.md"
- wort: "Aktenberg"
  stelle: "40d1c2e9a7b35f08"
  nr: 2
  gemeint: "keiner"
```

| Feld | Pflicht | Bedeutung |
|---|---|---|
| `wort` | ja | Das Wort, wie es im Text steht |
| `stelle` | ja | Kennzahl der Zeile, aus ihrem Inhalt errechnet (ohne Leerraum am Rand), wie in `gewollt.yml` |
| `nr` | ja | Das wievielte Mal das Wort in der Zeile steht, ab 1; auch als Teil eines längeren Worts gezählt ("Tanne" zählt für "Tann") |
| `gemeint` | ja | Der gemeinte Eintrag als `<ordner>/<datei>` (Ordner des Typs, Dateiname ohne `.md`) oder `keiner` |
| `datei` | nein | Das Kapitel, in dem entschieden wurde; nur ein Hinweis für den Autor |

Writer erkennt eine Stelle an Zeile, Wort und Vorkommen wieder, nicht an der Datei: Beim Umordnen wandern Zeilen in andere Kapitel und Dateien bekommen neue Namen, die Entscheidung bleibt. Verschiebt sich die Zeile nur oder ändert sich der Text anderswo, bleibt sie ebenso. Ändert der Autor die Zeile selbst, ist die Stelle wieder ein Vorschlag. Zwei Zeilen mit gleichem Inhalt, auch in verschiedenen Kapiteln, teilen sich ihre Entscheidungen; steht dieselbe Stelle zweimal in der Datei, gilt die spätere.

Eine Entscheidung, die zu keiner Stelle mehr passt (die Zeile ist geändert oder fort, oder der gewählte Eintrag ist an der Stelle nicht mehr vorgeschlagen), ändert nichts und bleibt in der Datei. Die Prüfung "Erwähnungen" über die ganze Reihe nennt sie als Fund an `pruefung/erwaehnungen.yml` (Art `erwaehnung-ohne-stelle`) mit dem Wort und dem Kapitel aus `datei`; "Entfernen" nimmt sie aus der Datei. Lässt sich ein Kapitel nicht lesen, nennt die Prüfung keine solchen Funde.

Die Datei darf höchstens 1 MB groß sein und 10 000 Einträge haben; was darüber hinausginge, merkt sich Writer nicht und sagt es. Sie ist eine schlichte Liste wie `gewollt.yml`, jedes Feld als Text, `nr` als Zahl. Kann Writer sie nicht lesen (kein YAML, keine solche Liste, ein Eintrag ohne die Pflichtfelder, mit einem anderen Feld oder einem unbekannten Eintragsordner, eine Verknüpfung), gelten alle Stellen als Vorschläge, die Prüfung "Erwähnungen" über die ganze Reihe nennt den Grund, und Writer ändert die Datei nicht, bis sie wieder lesbar ist.

**Wo der Index liegt.** Der Index ist aus den Dateien abgeleitet, eine SQLite-Datei je Reihe, nie im Reihenordner: auf dem Mac unter `~/Library/Caches/net.staude.amiscara.writer/erwaehnungen/`, unter Linux unter `$XDG_CACHE_HOME/amiscara-writer/erwaehnungen/` (ohne die Variable `~/.cache/…`), unter Windows unter `%LOCALAPPDATA%\amiscara-writer\erwaehnungen\`. Er enthält Fundstellen und Kennungen, keinen Text aus dem Manuskript. Er lässt sich jederzeit löschen; eine beschädigte Datei oder eine aus einer anderen Version von Writer ersetzt Writer selbst. Lesen wartet nie auf einen laufenden Aufbau: Writer führt die Datei mit einem Protokoll der Änderungen, dafür liegen neben ihr zwei Hilfsdateien mit den Endungen `-wal` und `-shm`. Der Name der Datei hängt am Pfad des Reihenordners, nach einem Umzug entsteht deshalb eine neue, und die alte bleibt im Cache liegen.

### Einträge anlegen und ändern

Writer legt einen Eintrag als Entwurf an und ändert ihn Feld für Feld. Alles, was eine Änderung nicht berührt, bleibt Zeichen für Zeichen stehen: andere Felder, auch eigene, ihre Reihenfolge, Kommentarzeilen zwischen den Feldern und der Text darunter. Jede Änderung wird sofort gespeichert. Die Kodierung der Datei bleibt erhalten, ebenso ihre Zeilenenden, solange sie durchgehend dieselben sind. Mischt eine Datei verschiedene Zeilenenden, schreibt Writer beim Speichern alle Zeilen mit dem Zeilenende, das am häufigsten vorkommt, bei Gleichstand mit `\n`. Ein Zeichen, das es in der Kodierung der Datei nicht gibt, speichert Writer nicht und meldet das.

**Anlegen**

- Der Eintrag entsteht im Ordner seines Typs, zum Beispiel `almanach/gegenstaende/`, mit `name`, `aliases` und `stand: entwurf`. Fehlt der Ordner, legt Writer ihn an. Steht `almanach/` oder der Ordner des Typs anders geschrieben da, etwa `Orte/`, oder ist er eine Verknüpfung, legt Writer nichts an und meldet das, weil er Einträge dort nicht lädt.
- Den Dateinamen bildet Writer aus dem Namen: klein geschrieben, `ä`, `ö`, `ü` und `ß` als `ae`, `oe`, `ue` und `ss`, jedes andere Zeichen außer Buchstaben und Ziffern als Bindestrich, mehrere Bindestriche als einer, keiner am Anfang oder Ende, höchstens 80 Zeichen. Aus `Formular A38` wird `formular-a38.md`, aus `Reichszinnstraße` wird `reichszinnstrasse.md`. Bleibt nichts übrig, etwa bei `???`, legt Writer nichts an.
- Gibt es im Ordner schon eine Markdown-Datei mit diesem Namen, auch in anderer Groß- und Kleinschreibung, meldet Writer das und legt nichts an. Eine vorhandene Datei wird nie überschrieben.

```markdown
---
name: Formular A38
aliases: [Formular A38]
stand: entwurf
---
```

**Felder ändern**

- Writer ändert nur Felder des Formulars und führt `aliases` nach (siehe "Felder aller Typen"). `typ` und eigene Felder bleiben, wie sie sind.
- Ein geändertes Feld bleibt an seiner Stelle. Ein Kommentar hinter dem Feldnamen und Wert auf derselben Zeile, etwa `art: Robbenvolk # vorläufig` oder `beruf: | # Notiz`, bleibt stehen. Kommentarzeilen, die am Zeilenanfang beginnen, gehören zum nächsten Feld und bleiben ebenfalls. Nur Kommentare innerhalb eines mehrzeiligen Werts, etwa hinter einzelnen Listenpunkten oder hinter seiner letzten Zeile, fallen beim Ändern dieses Felds mit dem alten Wert weg. In einem Textblock mit `|` oder `>` ist eine Zeile mit `#` Text, kein Kommentar. Würde eine Änderung einen anderen Kommentar entfernen oder lässt sich nicht sicher sagen, ob hinter dem Feldnamen ein Kommentar steht, speichert Writer nichts und meldet das.
- Steht in einem Feld des Formulars ein Wert anderer Art, etwa eine Tabelle, wo das Formular Text erwartet, ändert Writer das Feld nicht und meldet das, statt den Wert zu überschreiben.
- Ein neues Feld kommt hinter das letzte vorhandene Feld, das im Formular davor steht, sonst vor das erste vorhandene, das im Formular danach steht, und vor die Kommentarzeilen direkt darüber. `aliases` zählt dabei wie ein Feld direkt hinter `aliase`.
- Ein geleertes Feld verschwindet samt seiner Zeilen und dem Kommentar dahinter. `name` lässt sich nicht leeren.
- Ein geänderter Name ändert nur die Felder `name` und `aliases`. Die Datei behält ihren Namen, er ist die Kennung des Eintrags. Verweise auf den alten Namen ändert Writer nicht mit.
- Werte schreibt Writer ohne Anführungszeichen, wo sie so gelesen werden wie eingegeben, sonst in doppelten Anführungszeichen, zum Beispiel `"Reichszinnstraße: Ost"` oder `"true"` als Text.
- Listen behalten ihre Form: eine Liste in eckigen Klammern bleibt in Klammern, eine Liste mit `-` je Zeile bleibt so. Eine neue Liste schreibt Writer in Klammern, `aliase: [Merle, die Fanholt]`. Leere Listenpunkte fallen weg.
- Bei `stand` nimmt Writer nur `entwurf`, `importiert` und `fertig` an, bei `typ_pruefen` nur `true` und `false`.

**Freitext und Abschnitte ändern**

- Ein geänderter Abschnitt behält seine Überschrift, darunter folgen eine Leerzeile und der neue Text. Ein fehlender Abschnitt kommt an die Stelle, die ihm das Formular gibt, mit der Schreibweise des Formulars. Ein geleerter Abschnitt verschwindet samt Überschrift.
- Steht der Freitext an einem Stück, ändert sich nur er. Steht er verteilt zwischen den Abschnitten, sammelt Writer ihn beim Ändern oben vor dem ersten Abschnitt; die Abschnitte behalten ihre Reihenfolge.
- Würde der neue Text etwas anderes verändern, zum Beispiel weil er eine Überschrift `## Verlauf` enthält und damit einen eigenen Abschnitt bildet oder weil er einen Kommentar `<!--` öffnet, der die folgenden Abschnitte verbergen würde, speichert Writer nichts und meldet das. Eine Überschrift in einem geschlossenen Kommentar bildet keinen Abschnitt.

**Änderungen von außen**

Hat sich die Datei geändert, seit Writer sie gelesen hat, oder ist sie gelöscht, schreibt Writer nichts und meldet das. Front Matter, das Writer nicht sicher ändern kann, etwa mit Feldnamen in Anführungszeichen oder als Tabelle in geschweiften Klammern, bleibt ebenfalls unverändert, Writer meldet das.

## Kalender

Der Kalender einer Reihe steht im Front Matter einer Markdown-Datei, meist `almanach/zeit/kalender.md`; `reihe.yml` nennt sie unter `kalender`. Ohne `kalender` rechnet Writer gregorianisch, ohne Jahreskürzel. Unter dem Front Matter darf beliebiger Text stehen.

```markdown
---
name: Kalender der Kanzlei
zaehlung: { kuerzel: n.A., erstes_jahr: 1 }
monate:
  - { name: Januar, tage: 30 }
  - { name: Februar, tage: 30 }
  # ... bis zum zwölften Monat
zusatztage:
  - { name: Abschlusstage, nach_monat: 12, anzahl: 5 }
schaltregel:
  teilbar:
    - { durch: 4, schalt: true }
    - { durch: 100, schalt: false }
  tag_am_ende_von_monat: 12
woche:
  tage:
    - { name: Bescheidstag, auch: [Montag] }
    - { name: Ruhetag, auch: [Sonntag] }
    # ... weitere Wochentage
  anker: { datum: 2026-01-01, tag: Bescheidstag }
feiertage:
  - { name: Steuertag, monat: 2, tag: letzter }
  - { name: Reichsweihnachten, monat: 12, tag: 24, dauer: 3 }
  - { name: Prüfsonntag, monat: 5, wochentag: Ruhetag, nummer: 2 }
  - { name: Aktenosten, daten: [2026-04-05, 2027-03-28] }
---
# Kalender der Kanzlei
```

| Feld | Pflicht | Inhalt |
|---|---|---|
| `name` | ja | Name des Kalenders |
| `zaehlung` | nein | `kuerzel` der Jahreszählung (zum Beispiel `n.A.`, ohne Angabe keines) und `erstes_jahr` (ohne Angabe `1`) |
| `monate` | ja | Liste der Monate in der Reihenfolge des Jahres, je mit `name` und `tage` |
| `zusatztage` | nein | Tage außerhalb der Monate: je Block `name`, `nach_monat` (Nummer des Monats, hinter dem er liegt) und `anzahl` |
| `schaltregel` | nein | `teilbar` als Liste aus `durch` und `schalt` (`true` oder `false`) und `tag_am_ende_von_monat` (Nummer des Monats, der im Schaltjahr einen Tag mehr hat); ohne Schaltregel gibt es keine Schaltjahre |
| `woche` | nein | `tage` als Liste der Wochentage, je mit `name` und auf Wunsch `auch` (andere Namen desselben Tages), und `anker`: ein `datum` und der Wochentag (`tag`, ein Name aus `name` oder `auch`) an diesem Datum; ohne Woche kennt Writer keine Wochentage |
| `feiertage` | nein | Liste der Feiertage, siehe unten |

Mehrere Blöcke Zusatztage hinter demselben Monat folgen in der Reihenfolge der Liste. Eine Schaltregel liest Writer so: Von den Regeln, deren `durch` die Jahreszahl teilt, entscheidet die letzte in der Liste; teilt keine, ist das Jahr kein Schaltjahr. Im gregorianischen Kalender heißt das: durch 4 ja, durch 100 nein, durch 400 wieder ja.

Jeder Feiertag hat einen `name` und genau eine dieser Formen:

| Form | Felder | Beispiel |
|---|---|---|
| fester Tag | `monat` und `tag` (Zahl oder `letzter`), auf Wunsch `dauer` in Tagen (ohne Angabe 1) | `{ name: Reichsweihnachten, monat: 12, tag: 24, dauer: 3 }` |
| Wochentag im Monat | `monat`, `wochentag` (Name oder ein Name aus `auch`) und `nummer` (1 bis 5 oder `letzter`) | `{ name: Prüfsonntag, monat: 5, wochentag: Ruhetag, nummer: 2 }` |
| Liste je Jahr | `daten` als Liste genauer Tage | `{ name: Aktenosten, daten: [2026-04-05, 2027-03-28] }` |

Ein mehrtägiger Feiertag darf über das Monats- und Jahresende reichen, im Jahr 1.000.000 endet er am letzten Tag des Kalenders. Ein Feiertag auf dem Schalttag gilt nur in Schaltjahren. Gibt es den n-ten Wochentag in einem Monat nicht, entfällt der Feiertag in diesem Jahr. Feiertage ohne festen Tag, etwa ein Fest nach dem Mond, stehen als Liste je Jahr.

### Grenzen

| Was | Erlaubt |
|---|---|
| Monate, Blöcke Zusatztage, Wochentage | je höchstens 1.000 |
| Tage eines Monats oder Blocks Zusatztage | 1 bis 100.000 |
| `durch` | 1 bis 10.000; das kleinste gemeinsame Vielfache aller `durch` höchstens 10.000 |
| `erstes_jahr` | 1 bis 1.000.000 |
| `dauer` eines Feiertags | 1 bis 366 Tage |
| Jahre, mit denen Writer rechnet | `erstes_jahr` bis 1.000.000 |

Jahre vor dem ersten Jahr der Zählung und die Umrechnung zwischen zwei Zählungen kennt Writer noch nicht.

### Meldungen zum Kalender

Fehler im Kalender meldet Writer wie bei den anderen Dateien mit Zeile und Feld; in Listen zählt das Feld ab 0, zum Beispiel `monate[2].tage` für den dritten Monat. Typische Fehler sind ein fehlender Monat, eine Zahl außerhalb der Grenzen, ein `anker`, der kein genauer Tag ist, ein Wochentag, den `woche.tage` nicht kennt, ein Feiertag mit Feldern aus zwei Formen und ein Datum unter `daten`, das es im Kalender nicht gibt. Unbekannte Felder ergeben einen Hinweis. Hat der Kalender einen Fehler, rechnet Writer ohne Kalender (siehe "Meldungen beim Laden des Reihenordners").

### Datumsformen

Ein Datum, etwa in `erzaehlzeit`, `geburt`, `datum` oder im Verlauf, steht in einer dieser Formen. Beim Laden prüft Writer bisher nur die `erzaehlzeit` von Bänden und Kapiteln, die Daten der Szenen und im Verlauf und `datum` und `ende` von Ereignissen.

| Form | Beispiel | Bedeutung |
|---|---|---|
| `JJJJ` | `1991` | das ganze Jahr |
| `JJJJ-MM` | `1991-05` | der ganze Monat |
| `JJJJ-MM-TT` | `1991-05-07` | ein Tag |
| `T. Monat JJJJ` | `7. Mai 1991` | ein Tag; statt des Monats auch der Name eines Blocks Zusatztage |
| `Monat JJJJ` | `Mai 1991` | der ganze Monat oder Block Zusatztage |
| `um` davor | `um 1991`, `um Mai 1991` | eine Einheit mehr nach beiden Seiten: ein Jahr, ein Monat (Zusatztage dazwischen zählen mit) oder ein Tag |
| `Band <n>` | `Band 2` | der Beginn der Erzählzeit des Bandes mit `band: 2` |
| `Ende Band <n>` | `Ende Band 1` | das Ende seiner Erzählzeit |

Hinter dem Jahr darf das Kürzel der Zählung stehen, zum Beispiel `1991 n.A.`. Monatsnamen sind unabhängig von Groß- und Kleinschreibung. Ein ungenaues Datum ist für Writer ein Zeitraum: `1991` reicht vom ersten bis zum letzten Tag des Jahres. Daraus folgen Alter und Abstände als kleinster und größter Wert, zum Beispiel "34 bis 35 Jahre". Ein Geburtstag am Schalttag zählt in Jahren ohne Schalttag am Folgetag. `Band <n>` und `Ende Band <n>` gelten als fester Zeitpunkt: Zwischen `Band 2` und `Band 2` liegen null Tage, auch wenn die Erzählzeit nur auf den Monat genau bekannt ist.

Ein Datum, das es nicht gibt (`2027-02-29`, `31. April 2027`, ein Jahr vor dem ersten Jahr der Zählung oder nach 1.000.000), ein unbekannter Monat und ein `Band <n>` ohne passenden Band oder ohne lesbare Erzählzeit ergeben eine Meldung mit Grund. In der `erzaehlzeit` eines Bandes darf kein `Band <n>` stehen, in der eines Kapitels und im Datum einer Szene schon. Ist die `erzaehlzeit` eines Bandes nicht lesbar, gelten `Band <n>` und `Ende Band <n>` auch nicht für die lesbare Angabe.

## Fassungen

Ein Schnappschuss hält fest, wie ein Kapitel, ein Band oder die ganze Reihe gerade aussieht. Writer legt ihn nur an, wenn der Autor es verlangt ("Ablage > Schnappschuss anlegen …"), und ändert dabei keine Datei des Autors. Eine benannte Fassung ist ein Schnappschuss mit Namen, zum Beispiel "Rohfassung", "Probelese" oder "Lektorat".

Jede Fassung ist ein Ordner unter `fassungen/` im Reihenordner:

```
meine-reihe/
  fassungen/
    2026-12-12-143000-rohfassung/
      fassung.yml
      reihe.yml
      almanach/
        figuren/merle-fanholt.md
      baende/
        01-erster-band/
          band.yml
          manuskript/
            00-prolog.md
            01-kapitel.md
```

Der Ordnername ist Datum und Uhrzeit in Ortszeit (`JJJJ-MM-TT-HHMMSS`), bei einer benannten Fassung gefolgt vom Namen in Kleinbuchstaben ohne Umlaute und Sonderzeichen. Gibt es den Namen schon, hängt Writer `-2`, `-3` und so weiter an. Die Dateien liegen im Ordner der Fassung unter demselben Pfad wie im Reihenordner und sind unveränderte Kopien. Eine Fassung lässt sich deshalb ohne Writer lesen, kopieren und löschen.

Was eine Fassung enthält, hängt vom Umfang ab:

| Umfang | Inhalt |
|---|---|
| Kapitel | die eine Kapiteldatei |
| Band | `band.yml` und die Markdown-Dateien direkt in `manuskript/` |
| Reihe | `reihe.yml`, jeder Band wie oben, dazu unter `almanach/` alle Dateien mit der Endung `.md`, `.yml` oder `.yaml`, auch in Unterordnern |

Nicht kopiert werden Bilder und andere Dateien, alles Übrige im Ordner eines Bandes (zum Beispiel `werkstatt/`), Dateien und Ordner, deren Name mit einem Punkt beginnt, und Verknüpfungen. Eine Kalenderdatei außerhalb von `almanach/` gehört nicht dazu.

`fassung.yml` beschreibt die Fassung:

```yaml
name: "Rohfassung"
umfang: band
band: "01-erster-band"
erstellt: "2026-12-12T14:30:00"
dateien: 3
```

| Feld | Bedeutung |
|---|---|
| `name` | Name der Fassung, höchstens 80 Zeichen; fehlt bei einem Schnappschuss ohne Namen |
| `umfang` | `reihe`, `band` oder `kapitel` |
| `band` | Ordnername des Bandes unter `baende/`, bei `band` und `kapitel` |
| `kapitel` | Dateiname des Kapitels in `manuskript/`, bei `kapitel` |
| `erstellt` | Datum und Uhrzeit in Ortszeit |
| `dateien` | Zahl der kopierten Dateien |

Writer liest aus `fassung.yml` nur diese einfache Form: je Zeile `feld: wert`, der Wert ohne oder in Anführungszeichen. Leere Zeilen und Zeilen, die mit `#` beginnen, sind erlaubt, ebenso ein Kommentar mit Leerzeichen und `#` hinter einem Wert, unbekannte Felder übergeht Writer. Listen, verschachtelte Angaben und mehrzeilige Werte liest er nicht.

Ein Ordner unter `fassungen/` ohne lesbare `fassung.yml` gilt nicht als Fassung, Writer übergeht ihn. Liegt auf dem Weg zu einer Datei eine Verknüpfung, im Reihenordner oder in einer Fassung, gilt die Datei als nicht vorhanden. Ist `fassungen` eine Verknüpfung, legt Writer dort nichts ab und liest dort nichts. Wie Writer die Ordner dabei öffnet, steht am Anfang dieser Beschreibung, bei den Verknüpfungen.

Einen Schnappschuss schreibt Writer erst vollständig in den Ordner `fassungen/.neu-<ordnername>` und benennt ihn am Ende um; erst dann steht er in der Liste. Bricht Writer dabei oder beim Löschen einer Fassung (`.weg-<ordnername>`, siehe unten) ab, kann ein solcher Ordner liegen bleiben. Beim nächsten Schnappschuss entfernt Writer Ordner `.neu-…` und `.weg-…` direkt unter `fassungen/`, wenn sie und alles darin seit 24 Stunden unverändert sind. Jüngere lässt er liegen, weil ein anderes Gerät dort noch schreiben kann, dessen Stand der Sync erst später bringt. Verknüpfungen und Dateien mit diesen Namen fasst er nicht an. Scheitert das Aufräumen, entsteht der Schnappschuss trotzdem. Scheitert der erste Schnappschuss einer Reihe, bleibt kein leerer Ordner `fassungen/` zurück.

Der Vergleich ("Ablage > Fassungen vergleichen …") stellt zwei Fassungen oder eine Fassung und den aktuellen Stand gegenüber. Verglichen wird der Umfang, den beide Seiten gemeinsam haben: ein Kapitel gegen seinen Band ergibt nur dieses Kapitel. Haben zwei Fassungen keinen gemeinsamen Umfang, zum Beispiel zwei verschiedene Bände, gibt es nichts zu vergleichen.

### Wiederherstellen und Löschen

Im Blatt "Fassungen vergleichen" lässt sich eine Fassung zurückholen, wenn sie mit dem aktuellen Stand verglichen wird: eine einzelne Datei oder alle Dateien der Fassung. Writer fragt vorher nach und geht dann so vor:

- Zuerst hält er den aktuellen Stand in einem Schnappschuss mit dem Namen "Vor Wiederherstellung" fest: bei einer Kapiteldatei das Kapitel, bei einer anderen Datei eines Bandes den Band, sonst den Umfang der Fassung. Gelingt das nicht, schreibt er nichts.
- Dann schreibt er die Dateien der Fassung an ihren Platz im Reihenordner. Dateien, die schon den Inhalt der Fassung haben, fasst er nicht an; sind alle gleich, entsteht auch kein Schnappschuss.
- Er löscht dabei keine Datei. Was es im Reihenordner gibt und in der Fassung nicht, bleibt liegen. Wurden Kapitel seit der Fassung umbenannt oder umgeordnet, liegen danach die alten neben den neuen Dateien.
- Liegt am Ziel oder auf dem Weg dorthin eine Verknüpfung, schreibt er nichts.
- Hat das offene Kapitel ungesicherten Text oder wartet es auf eine Entscheidung (Konflikt, fehlende Datei), überschreibt Writer es nicht und sagt das.

Jede Datei ersetzt Writer so, wie es im Abschnitt zu Verknüpfungen unter "Ersetzt Writer eine vorhandene Datei" steht. Eine schreibgeschützte Datei überschreibt er nicht; das Wiederherstellen bricht dort mit einer Meldung ab. Bricht er mittendrin ab, kann eine Hilfsdatei liegen bleiben; sie zählt nicht als Kapitel. Eine Datei `.<dateiname>.wiederherstellen` von einer älteren Version von Writer entfernt er beim nächsten Wiederherstellen.

Löschen entfernt nach Rückfrage den Ordner der Fassung endgültig, nicht in den Papierkorb. Writer löscht nur einen Ordner direkt unter `fassungen/`, den er als Fassung liest, folgt dabei keiner Verknüpfung und fasst außerhalb von `fassungen/` nichts an. Der Ordner heißt währenddessen `.weg-<ordnername>`.

## Import

"Ablage > Dateien importieren …" macht aus vorhandenen Markdown- und CSV-Dateien Einträge im Almanach. Der Assistent hat drei Schritte: Dateien wählen, zuordnen, Vorschau. Erst der Knopf am Ende der Vorschau schreibt, und er legt nur neue Dateien an. Die gewählten Dateien werden nur gelesen.

### Was Writer liest

| Datei | Einträge | Angaben |
|---|---|---|
| Markdown (jede Endung außer `.csv`) | Überschriften einer Ebene, die Ebene wählt man je Datei (Vorschlag: die mit den meisten Überschriften) | Zeilen der Form `**Name:** Wert` oder `**Name**: Wert`, auch als Listenpunkt |
| CSV (`.csv`) | jede Zeile unter der Kopfzeile | die Spalten |

- Ein Abschnitt ist die nächste Überschrift einer höheren Ebene über einem Eintrag. Je Abschnitt wählt man den Typ seiner Einträge oder "nicht übernehmen".
- Absätze und Listenpunkte, die mit einem fett gesetzten Namen beginnen (`**Ada** (Katze)`, `- **Jule Marten** verkauft Krabben`), kann man je Abschnitt als eigene Einträge wählen ("Absätze mit fettem Anfang als Einträge"). Der Schalter steht nur bei Abschnitten, die solche Absätze haben, ist anfangs aus und braucht einen Typ. Ein Abschnitt, der nur solche Absätze und keine Überschrift der Eintragsebene hat, steht deshalb auch in der Zuordnung. Gezählt werden Absätze, die frei im Abschnitt stehen, und Absätze im Text seiner Einträge; dort bleibt ein Absatz, der mit einer Beschriftung `**Name:**`, `**Name**:` oder `**Name** (…):` beginnt, Teil des Eintrags, auch wenn Text folgt oder der Wert erst in der nächsten Zeile steht, solange der Schalter für beschriftete Absätze (unten) aus ist. Ein Absatz endet an einer Leerzeile, an einem neuen Listenpunkt und an einer Überschrift; die Überschrift gehört nicht zum Absatz.
- Für beschriftete Absätze im Text eines Eintrags (`**Name:** Wert`, `**Name**:` oder `**Name** (…):`, auch Feldzeilen) gibt es je Abschnitt einen zweiten Schalter ("Beschriftete Absätze als Einträge"), der ebenso anfangs aus ist, einen Typ braucht und nur bei Abschnitten mit solchen Absätzen steht. Er ist eigens da, weil sich ein Feld einer Figur (`**Beruf:** Lotsin`) und ein Nachtrag (`**Hafenbuch:** Das Verzeichnis …`) an der Schreibweise allein nicht unterscheiden lassen: Der Autor entscheidet es je Abschnitt, und Felder von Figuren bleiben sonst unberührt. Ist er an, wird jeder solche Absatz ein Eintrag mit dem ganzen Absatz als Freitext, auch wenn darin weitere fette Wörter stehen. Er endet auch vor der nächsten Zeile, die mit einer Beschriftung beginnt. Eine Beschriftung ohne Text in derselben oder der nächsten Zeile, etwa vor einer Liste, bleibt beim Eintrag. Hat sie Text, gehört nur ihr Absatz zum neuen Eintrag: Eine Liste oder ein Codeblock darunter bleibt beim bisherigen. Eine Beschriftung, der in der Zuordnung ein Feld oder ein Abschnitt des Formulars zugeordnet ist, bleibt bei ihrem Eintrag; die Zahl am Schalter zählt sie mit und heißt deshalb "bis zu".
- Ein Absatz, der über den ersten Schalter gewählt ist, kann mehrere Einträge nennen: Ein fetter Name am Anfang, nach `·` oder nach einem Komma, das auf einen fetten Namen mit höchstens einer Klammer folgt (`**Ada** (Katze) · **Bo**, **Cy** (Hund)`), beginnt einen neuen Eintrag. Jeder bekommt seinen Teil des Absatzes wortgleich als Freitext, ohne das Trennzeichen dahinter und ohne das Zeichen des Listenpunkts. Der Name ist der fette Text ohne Doppelpunkt am Ende.
- Kommt ein Name (gleicher Typ, gleicher Dateiname) in einer Datei mehrmals vor, entsteht nur ein Eintrag: Ein Eintrag mit eigener Überschrift geht vor, auch wenn er weiter unten steht, sonst zählt der erste Absatz. Ein gewählter Absatz im Text eines Eintrags, der deshalb kein eigener Eintrag wird, bleibt wortgleich dort stehen, ebenso einer, aus dessen Namen sich kein Dateiname bilden lässt oder dessen Name länger als 200 Zeichen ist; die Vorschau nennt ihn als Hinweis am Eintrag. Nennt ein Absatz mehrere Einträge, bleibt nur der Teil, der keiner wird, als eigener Absatz.
- Besteht der Text einer Überschrift der Eintragsebene nur aus Absätzen, die über einen der beiden Schalter eigene Einträge werden, wird die Überschrift selbst kein Eintrag. Bleibt einer dieser Absätze stehen, wird sie einer, tritt aber hinter eine gleichnamige Überschrift mit eigenem Text zurück; "Nicht übernommen" nennt dann beide, die Überschrift und den Absatz.
- Eine Überschrift der Eintragsebene, die nur anderes sammelt, ist eine Sammelüberschrift und wird anfangs kein Eintrag. Das gilt für eine Überschrift mit einem Datum im Titel (`2026-12-12` oder `12.12.2026`; eine Jahreszahl allein wie in `(1921-2003)` zählt nicht, ebenso wenig zwei Daten mit Strich dazwischen wie die Lebensdaten `(12.03.1921-04.05.2003)`), unter der nach höchstens einem einleitenden Absatz mindestens zwei Listenpunkte oder Absätze mit fettem Anfang und sonst nichts stehen, und für eine Überschrift ohne Datum, unter der nur Listenpunkte und Absätze mit fettem Anfang stehen, die zusammen mindestens zwei Einträge fett nennen. Eine Beschriftung wie `**Beruf:** Lotsin` nennt keinen Eintrag, deshalb bleibt eine Figur aus Feldzeilen ein Eintrag. Steht unter der Überschrift eine tiefere Überschrift, ein Code-Block oder ein Kommentar, ist sie keine Sammelüberschrift. In der Zuordnung lässt sich eine Sammelüberschrift doch übernehmen und jede andere Überschrift der Eintragsebene ausnehmen. Die Absätze unter einer ausgenommenen Überschrift, die über einen der beiden Schalter eigene Einträge werden, bleiben Einträge; der übrige Text unter ihr wird nicht übernommen.
- Eine Feldzeile zählt nur, wenn ihr Wert mit der Zeile endet. Folgt direkt darunter weiterer Text, bleibt sie Freitext.
- Aus der Überschrift eines Eintrags lassen sich zwei Teile in ein Feld legen: der Zusatz nach ` - ` und die Klammer am Ende. Ohne Zuordnung bleiben sie im Namen; sind beide demselben Feld zugeordnet, füllt der Zusatz das Feld und die Klammer bleibt im Namen.
- Front Matter am Anfang einer Markdown-Datei überspringt Writer. Überschriften in Code-Blöcken und Kommentaren zählen nicht.
- CSV: Trennzeichen ist Komma, Semikolon oder Tabulator, je nachdem, was in der Kopfzeile am häufigsten steht. Zellen in Anführungszeichen dürfen das Trennzeichen und Zeilenumbrüche enthalten, `""` steht für ein Anführungszeichen. Genau eine Spalte ist der Name, alle Zeilen einer Datei haben denselben Typ.

### Zuordnung

| Ziel | Wirkung |
|---|---|
| Feld | Der Wert kommt ins Feld des Formulars, bei Listen (`aliase`, `beteiligte`) an Komma und Semikolon getrennt. Zur Wahl stehen die Felder der gewählten Typen außer `name`, `stand` und `typ_pruefen`. |
| Abschnitt | Der Wert kommt in den Abschnitt (`Aussehen`, `Stimme`, `Eigenarten`). `Verlauf` steht nicht zur Wahl, seine Zeilen haben eine eigene Form. |
| Freitext | Die Zeile bleibt wortgleich im Text des Eintrags; eine CSV-Zelle wird zum Absatz, der mit dem Spaltennamen beginnt. |
| nicht übernehmen | Der Abschnitt oder die Spalte entfällt. |

Je Abschnitt stehen außerdem seine Überschriften der Eintragsebene zur Wahl: Sammelüberschriften mit je einem Haken "übernehmen", der anfangs aus ist, die übrigen unter "Weitere Überschriften ausnehmen" mit einem Haken, der anfangs an ist. Eine Überschrift ohne Haken wird kein Eintrag.

Hat der Typ eines Eintrags das gewählte Feld nicht, ist das Feld schon belegt, ist der Wert länger als 1000 Zeichen oder lehnt das Feld ihn ab, bleibt er im Freitext. Bleibt ein zugeordneter Wert im Freitext, obwohl der Typ das Feld hat, steht das in der Vorschau als Hinweis am Eintrag (höchstens 20 Hinweise je Eintrag). Jeder neue Eintrag bekommt `aliases` (siehe "Felder aller Typen") und `stand: importiert`, ein Eintrag aus einem Absatz mit fettem Anfang, auch einem beschrifteten, `stand: entwurf` und dazu einen Hinweis in der Vorschau (nennt eine andere Datei ihn mit eigener Überschrift, gilt `importiert`), und als `kategorie` die Überschrift seines Abschnitts, wenn keine Zeile die Kategorie nennt. Die Kategorie zählt wie ein Feld: Steht derselbe Eintrag in zwei Dateien unter verschiedenen Abschnitten oder hat der vorhandene Eintrag eine andere Kategorie, ist das ein Widerspruch.

### Vorschau

Die Vorschau nennt je Datei, wie viele Einträge sie enthält und was aus ihnen wird, und führt fünf Listen:

- **Neu**: Einträge, die angelegt werden, jeder mit dem ganzen Text seiner Datei.
- **Schon vorhanden**: Im Almanach gibt es eine Datei mit diesem Namen. Sie bleibt, wie sie ist.
- **Widersprüche**: Zwei Stellen nennen für dasselbe Feld Verschiedenes. Es bleibt der Wert des Almanachs, sonst der Wert der zuerst gewählten Datei. Beide Werte stehen mit Datei und Zeile da.
- **Nicht übernommen**: Einträge aus Abschnitten ohne Typ, Zeilen ohne Namen, Text unter keiner Überschrift der Eintragsebene (Absätze mit fettem Anfang nur, solange sie nicht als Einträge gewählt sind), eine Überschrift, die nur über gewählten Absätzen mit fettem Anfang steht, eine Sammelüberschrift und eine in der Zuordnung ausgenommene Überschrift (mit ihrem Text, außer den Absätzen, die eigene Einträge werden), eine Überschrift, eine CSV-Zeile oder ein freier Absatz, deren Name im selben Typ schon ein anderer Eintrag der Datei hat (ein Absatz im Text eines Eintrags bleibt dort, siehe "Was Writer liest"), und Einträge, deren Text Writer als Abschnitt des Formulars lesen würde.
- **Verweise ohne Ziel**: Verweise `[[Name]]` im Text der neuen Einträge, die nach dem Import zu keinem Eintrag des Almanachs führen oder zu mehreren passen (siehe "Verweise"), mit Datei und Zeile der Fundstelle und dem Eintrag, der sie enthält. Gesucht wird unter den Einträgen, die die Reihe schon hat, und denen, die der Import anlegt. Solche Verweise bleiben im Text, wie sie sind, auch einer auf eine Notiz außerhalb des Imports oder auf eine der gewählten Dateien; sie halten den Import nicht auf. Verweise in Einträgen, die schon im Almanach stehen, prüft der Import nicht, er ändert diese Einträge ja nicht.

Nennen mehrere Dateien denselben Eintrag (gleicher Typ, gleicher Dateiname), führt Writer sie zusammen: Leere Felder werden gefüllt, Text kommt nur dazu, wenn er noch nicht dasteht. Als schon vorhanden gilt ein Text, der einem ganzen Absatz oder Abschnitt gleicht oder mit mindestens vier Wörtern Wort für Wort in einem steht; ein kurzer Wert wie `alt` kommt deshalb immer dazu. Bringt eine Datei nichts, was die Dateien vor ihr oder der Almanach nicht schon enthalten, nennt die Vorschau sie eine Kopie ("nichts Neues"). Eine Datei, aus der etwas nicht übernommen wird oder die einen Widerspruch bringt, ist keine Kopie, auch nicht beim zweiten Import derselben Dateien.

Nennt ein Verweis genau die ganze Überschrift eines importierten Eintrags, dessen Name kürzer ist als die Überschrift (der Zusatz nach dem Strich oder die Klammer ging in ein Feld), schreibt der Import ihn auf den neuen Namen um: aus `[[Merle Fanholt - Lotsin]]` wird `[[Merle Fanholt]]`. Groß- und Kleinschreibung zählen dabei nicht. Passt der neue Name zu mehreren Einträgen, steht der Pfad da (`[[figuren/merle-fanholt]]`). Abschnitt hinter `#` und Anzeigetext hinter `|` bleiben. Am Eintrag steht dazu ein Hinweis in der Vorschau. Nennen zwei Überschriften mit verschiedenen Einträgen denselben Wortlaut, schreibt der Import keinen dieser Verweise um. Andere Schreibweisen oder Wortformen errät er nicht.

"Bericht kopieren" legt die Zahlen und Listen als Text in die Zwischenablage. Writer schreibt keinen Bericht in den Reihenordner.

### Grenzen und Sicherheit

- Je Datei höchstens 4 MB, nur UTF-8. Je Import höchstens 20 Dateien und 5000 Einträge (Überschriften der Eintragsebene zählen auch in Abschnitten ohne Typ, Absätze mit fettem Anfang und beschriftete Absätze nur, wenn sie als Einträge gewählt sind, dann auch die, die in ihrem Eintrag bleiben), je Markdown-Datei höchstens 200 000 Zeilen und 500 Abschnitte, je CSV-Datei höchstens 10 000 Zeilen und 200 Spalten; ein Spaltenkopf wird nach 80 Zeichen abgeschnitten. Die Listen der Widersprüche, des nicht Übernommenen und der Verweise ohne Ziel zeigen je höchstens 2000 Zeilen und nennen die Gesamtzahl.
- Zwei Dateien mit demselben Namen nimmt ein Import nicht zusammen an, weil die Vorschau Fundstellen mit dem Dateinamen nennt.
- Ein Feldname mit Steuerzeichen oder Zeichen, die die Schreibrichtung ändern, gilt nicht als Feldzeile.
- Verknüpfungen folgt Writer nicht: Eine gewählte Datei, die eine Verknüpfung ist, lehnt er ab, und in einen Ordner `almanach` oder einen Typ-Ordner, der eine Verknüpfung ist, schreibt er nicht. Gegen ein Programm, das im selben Augenblick Ordner gegen Verknüpfungen tauscht, ist das kein Schutz.
- Ändert sich zwischen Vorschau und Anlegen eine gewählte Datei oder der Almanach, schreibt Writer nichts und verlangt eine neue Vorschau.
- Jede Datei entsteht ganz oder gar nicht: Writer schreibt sie zuerst unter einem Hilfsnamen (`.<dateiname>.<prozessnummer>-<versuch>.import`, zum Beispiel `.merle.4711-0.import`) und gibt ihr dann in einem Schritt ihren Namen. Bricht der Import ab, sind die schon angelegten Einträge vollständig; ein neuer Import führt sie als "schon vorhanden". Wird Writer mitten im Schreiben beendet, kann eine Hilfsdatei liegen bleiben; Writer liest sie nicht, man kann sie löschen. Nur auf Datenträgern ohne harte Verknüpfungen (zum Beispiel exFAT) legt Writer die Datei direkt an; dort kann ein Absturz im Augenblick des Schreibens eine unvollständige Datei hinterlassen.
- Wiki-Links in den Texten bleiben, wie sie sind, außer einem Verweis auf die ganze Überschrift eines Eintrags mit gekürztem Namen (siehe "Vorschau").

## Befehl

Der Befehl `amiscara-writer` arbeitet im Terminal und in Skripten an Reihenordnern. Er liegt im Repository und wird mit `cargo install --path crates/writer-cli` installiert. `amiscara-writer --help` nennt die Unterbefehle, `amiscara-writer <befehl> --help` ihre Angaben.

Ergebnisse stehen auf der Standardausgabe, Probleme und Fehler auf der Fehlerausgabe. Der Exit-Code ist für alle Unterbefehle gleich:

| Exit-Code | Bedeutung |
|---|---|
| 0 | Alles in Ordnung |
| 1 | Die Dateien haben ein Problem oder etwas ist gescheitert, die Meldungen nennen es |
| 2 | Falscher Aufruf: unbekannter Befehl, unbekannte oder fehlende Angabe |

### Reihe öffnen

`amiscara-writer oeffnen <reihe>` lädt einen Reihenordner, zeigt seinen Zustand und ändert nichts:

```
$ amiscara-writer oeffnen .
Die Küste
band-1  Flut  12 Kapitel  48210 Wörter
band-2  Ebbe  3 Kapitel  9120 Wörter
baende/band-2/band.yml:3:9: Hinweis: Unbekannter Wert `offen`, bekannt sind `idee`, `planung`, `in-schreibung`, `rohfassung`, `ueberarbeitung`, `abgeschlossen`. Der Wert bleibt so erhalten. (Feld `status`)
0 Fehler, 1 Hinweise
```

- Zuerst steht der Titel der Reihe; er fehlt, wenn `reihe.yml` nicht lesbar ist.
- Je Band folgt eine Zeile: Name des Ordners, Titel, Zahl der Kapitel und der Wörter (siehe "Wortzahl und Ziele"), getrennt durch zwei Leerzeichen. Ein Band ohne lesbare `band.yml` heißt `(ohne Titel)`.
- Dann folgt je Meldung eine Zeile `<pfad>:<zeile>:<spalte>: Fehler|Hinweis: <text>`, dahinter das Feld in Klammern, wenn der Text es nicht schon nennt. Was eine Meldung nicht kennt (Zeile, Spalte, Feld), fehlt. Die Meldungen sind die aus "Meldungen beim Laden des Reihenordners".
- Meldungen gehören hier zum Ergebnis und stehen auf der Standardausgabe. Der Exit-Code ist 1, sobald die Reihe einen Fehler hat; Hinweise allein ergeben 0. So prüft ein Skript, ob die Reihe ohne Fehler lädt. Eine Datei, die Writer übergeht (zum Beispiel eine Verknüpfung an der Stelle eines Kapitels), ist nur ein Hinweis.

### Exportieren

`amiscara-writer export manuskript` und `amiscara-writer export ebook` schreiben dieselben Dateien wie die App (siehe "Manuskript-Export" und "E-Book-Export"):

| Angabe | Bedeutung |
|---|---|
| `<reihe>` | Reihenordner |
| `<band>` | Name des Bandordners unter `baende/` |
| `<ziel>` | Datei, die entsteht, mit der Endung `.rtf` beim Manuskript und `.epub` beim E-Book |
| `--autor <name>` | Name des Autors, sonst steht keiner darin |
| `--kapitel <datei>` | nur beim Manuskript: allein das Kapitel mit diesem Dateinamen |
| `--layout <layout>` | nur beim Manuskript: `normseite` oder `standard`, sonst `normseite` |

- Eine vorhandene Datei am Ziel wird ersetzt. Damit eine vertauschte Angabe kein Kapitel überschreibt, ist ein Ziel mit anderer Endung ein falscher Aufruf. Liegt am Ziel eine Verknüpfung oder ein Ordner, schreibt der Befehl nicht.
- Lässt sich die Reihe nicht laden oder der Band nicht exportieren, endet der Befehl mit Exit-Code 1, und am Ziel ändert sich nichts. Nur wenn sich im Zielordner keine Dateien anlegen lassen, schreibt der Befehl direkt in eine vorhandene Datei; scheitert das mittendrin, ist sie unvollständig.
- Meldungen, nach denen etwas im Export fehlen kann, stehen auf der Fehlerausgabe, in der Form wie bei `oeffnen`: Fehler in `reihe.yml` und im Band (ohne lesbare `band.yml` steht der Name des Ordners als Titel) und Dateien und Ordner des Bandes, die Writer übergeht. Die Datei entsteht trotzdem, der Exit-Code bleibt 0; scheitert der Export, stehen sie vor dem Grund. Alle Meldungen zeigt `oeffnen`.

### Index neu aufbauen

`amiscara-writer index <reihe>` liest alle Kapitel und baut den Index der Erwähnungen neu auf (siehe "Erwähnungen"). An der Reihe ändert sich nichts:

```
$ amiscara-writer index .
band-1  12 Kapitel  1577 Erwähnungen  212 Vorschläge
band-2  3 Kapitel  240 Erwähnungen  31 Vorschläge
1817 Erwähnungen, 243 Vorschläge
Index: /Users/anna/Library/Caches/net.staude.amiscara.writer/erwaehnungen/5c1f….sqlite
```

- `--ablage <ordner>` legt den Index in einen anderen Ordner; fehlt er, legt der Befehl ihn an. Ein Ordner in der Reihe ist nicht erlaubt.
- Ein Band ohne lesbares Kapitel hat keine Zeile. Fehler der Reihe stehen auf der Fehlerausgabe, in der Form wie bei `oeffnen`: Was Writer nicht lesen kann, fehlt im Index. Der Exit-Code bleibt 0, wenn der Index entstanden ist, sonst ist er 1.

### Buch-Repo umwandeln

`amiscara-writer umwandeln <ordner>` macht aus einem vorhandenen Buch-Repo mit eigenem Aufbau einen Reihenordner, an Ort und Stelle. Ohne `--ausfuehren` zeigt der Befehl nur, was er ändern würde:

```
$ amiscara-writer umwandeln . --titel "Die Küste"
buecher/band-1/manuskript/03-flut.md: Kopfdaten in Anführungszeichen setzen (`hinweis`)
buecher/band-1/buch.yml: umbenennen in `band.yml`
buecher/band-2/buch.yml: umbenennen in `band.yml`
reihe.yml: anlegen mit dem Titel "Die Küste"
buecher/: umbenennen in `baende/`
Hinweis: Regeln in der `.gitignore`, Skripte und Doku mit den alten Namen ändert der Befehl nicht. Vor dem nächsten `git add` anpassen, sonst nimmt Git bisher ausgeschlossene Dateien auf.
Vorschau, nichts geändert. Mit --ausfuehren umwandeln.
```

| Angabe | Bedeutung |
|---|---|
| `--titel <titel>` | Titel der Reihe für die neue `reihe.yml`; nötig, solange diese Datei fehlt |
| `--baende-ordner <name>` | Ordner mit den Bänden, sonst `buecher` |
| `--band-datei <name>` | Datei mit den Angaben eines Bandes, sonst `buch.yml` |
| `--ausfuehren` | führt die Änderungen aus |

Was sich ändert:

1. **Kopfdaten.** Nur in Kapiteln (`*.md` direkt in `manuskript/`), deren Front Matter Writer nicht lesen kann, setzt der Befehl die störenden Werte in Anführungszeichen: Werte ohne Anführungszeichen auf einer Zeile, die einen Doppelpunkt mit Leerzeichen enthalten, auf einen Doppelpunkt enden oder mit `%`, `@` oder `` ` `` beginnen. Aus `hinweis: Rahmen: Merle erzählt` wird `hinweis: "Rahmen: Merle erzählt"`. Feldnamen und Inhalte bleiben, auch eigene Felder.
2. **Banddateien** heißen danach `band.yml`, ihr Inhalt bleibt.
3. **`reihe.yml`** entsteht mit dem Titel. Eine vorhandene bleibt, wie sie ist.
4. **Der Ordner mit den Bänden** heißt danach `baende/`.

Der Text der Kapitel ändert sich nicht, jedes Byte hinter dem Front Matter bleibt. Andere Dateien fasst der Befehl nicht an: Skripte, eine `.gitignore` oder Doku, die die alten Namen nennen, muss man selbst anpassen. Daran erinnern Vorschau und Umwandlung mit einem Hinweis, denn eine Regel der `.gitignore` für den alten Ordner greift danach nicht mehr, und das nächste `git add` nähme bisher ausgeschlossene Dateien auf.

Gibt es ein Problem, ändert der Befehl nichts, nennt jedes Problem und endet mit Exit-Code 1:

- Kopfdaten eines Kapitels, eine Banddatei oder eine vorhandene `reihe.yml` haben einen Fehler, den Anführungszeichen nicht beheben, zum Beispiel eine Liste, wo ein Text stehen muss (mit Zeile, "Bitte von Hand ändern."),
- hinter einem störenden Wert steht ` #` (`titel: Ort: Zimmer #3`): Ob dort ein Kommentar beginnt, weiß nur der Autor,
- die störenden Kopfdaten sind vielleicht Text: Beginnt ein Kapitel mit einer Trennlinie `---`, liest Writer bis zur nächsten alles als Kopfdaten. Steht dort kein Feld eines Kapitels (`titel`, `kapitel`, `stand`, `pov`, `erzaehlzeit`, `buch`, `status`, `date`, `tags`, `typ`, `wortzahl`) oder enthält der Name des störenden Feldes ein Leerzeichen, ändert der Befehl nichts,
- ein Kapitel, dessen Kopfdaten sich ändern müssen, oder eine Banddatei ist schreibgeschützt,
- ein Band hat ein `manuskript/`, aber keine Banddatei,
- `baende/` und der alte Ordner oder `band.yml` und die alte Banddatei liegen nebeneinander,
- es gibt weder `baende/` noch den alten Ordner, der alte Ordner enthält keinen Band oder ist versteckt (`.git`),
- `reihe.yml` fehlt und `--titel` auch,
- ein Name unterscheidet sich nur in der Groß- und Kleinschreibung oder in der Speicherform der Umlaute, zum Beispiel `Baende/`,
- eine Verknüpfung liegt an einer Stelle, die der Befehl liest oder ändert; er folgt ihr nicht,
- ein Kapitel ist größer als 4 MB, kein gültiges UTF-8 oder hat einen zweiten Namen (harte Verknüpfung).

Ein Unterordner ohne Banddatei und ohne `manuskript/` hält nichts auf. Die Vorschau nennt ihn als Hinweis, weil Writer ihn danach als Band ohne Angaben zeigt und einen Fehler meldet.

Nach dem Ausführen lädt der Befehl die Reihe, nennt jeden Fehler (siehe "Meldungen beim Laden des Reihenordners") und die Zahl der Bände, Fehler und Hinweise. Bleibt ein Fehler, ist der Exit-Code 1, die Umwandlung ist trotzdem geschehen.

Scheitert ein Schritt, bleiben die Schritte davor erledigt, und ein neuer Aufruf macht danach weiter. Einen Rückweg hat der Befehl nicht: Vorher den Stand sichern, in einem Git-Repo also alles committen. Ein zweiter Lauf über eine umgewandelte Reihe meldet "Nichts umzuwandeln."
