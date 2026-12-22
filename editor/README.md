# Editor-Fläche

Schreibfläche von Amiscara Writer: eine Seite mit CodeMirror 6, in der ein Kapitel als Markdown bearbeitet wird. Sie wird einmal gebaut und von der Mac-App geladen, später auch von der Desktop-Hülle. Sie enthält keine plattformspezifische Logik, alles läuft über die Brücke unten.

Die Markdown-Zeichen bleiben sichtbar. Die Schrift hat Serifen, der Text steht in einer mittigen Spalte (höchstens 40em) mit weichem Umbruch ohne Zeilennummern, hell oder dunkel folgt dem System. Jedes hervorgehobene Zeichen bekommt eine Klasse `tok-<name>` (`src/editor.ts`), Aussehen und Farben stehen in `src/style.css`. Die Seite hat keine Vorschau, keine Werkzeugleisten und keine Gliederung, das ist Sache der Hülle. Nur die Suchleiste (⌘F) blendet der Editor selbst ein.

## Schreiben

Absatzsatz, Zitate und Fußnotendefinitionen sind nur Klassen an den Zeilen (`src/absatz.ts`) und ändern den Text nicht. Kursiv, Fett und Typografie schreiben dagegen Markdown-Zeichen bzw. Anführungszeichen und Striche in den Text, der Text bleibt dabei reines Markdown.

- **Absatzsatz:** Ab dem zweiten von aufeinanderfolgenden Absätzen ist die erste Zeile eingezogen, die Leerzeile dazwischen wird schmal gezeichnet. Nach Überschrift, Zitat, Trenner, Liste und Front Matter gibt es keinen Einzug. Flattersatz ohne Silbentrennung, damit beim Tippen nichts springt.
- **Szenenwechsel:** Ein Trenner (`---`, `***`, `___`) im Text steht gedämpft in der Mitte, mit Abstand davor und danach; die Zeichen bleiben sichtbar. Trenner in Zitaten, Listen und im Front Matter bleiben ohne diese Klasse.
- **Zitate:** Blockzitate stehen links und rechts eingerückt und etwas kleiner, das `>` bleibt sichtbar.
- **Fußnoten** (`src/fussnoten.ts`): Verweise `[^1]` stehen kleiner und erhöht, Definitionen `[^1]: Text` kleiner und ohne Einzug; die Zeichen bleiben sichtbar. Folgezeilen und weitere Absätze einer Definition sind um vier Spalten eingerückt, eine Folgezeile direkt nach Text auch ohne. Ein Absatz nach einer Definition wird eingezogen, als stünde sie nicht da. ⌘⌥J springt vom Verweis an den Anfang des Fußnotentexts und aus der Definition zurück hinter ihren ersten Verweis; ohne Gegenstück passiert nichts. ⌘⌥N setzt einen Verweis mit der nächsten Nummer an den Cursor (größte Zahl unter den Labels plus 1, Labels mit Buchstaben zählen nicht) und legt die Definition direkt unter dem aktuellen Absatz an, hinter dort schon stehende Definitionen; der Cursor steht danach im Text der Definition, ein Schritt Rückgängig nimmt beides zurück. Steht direkt unter der Einfügestelle Text, etwa ein Absatz unter einer Überschrift, trennt ihn eine Leerzeile von der Definition. In Code, Front Matter, HTML-Blöcken, Kommentaren, Link-Adressen und -Titeln, Referenzdefinitionen, Definitionen, Trennern, direkt vor oder hinter `#` und `-` am Zeilenanfang, vor `>` und auf Leerzeilen (auch `>` allein im Zitat) tut ⌘⌥N nichts, ebenso in einem Absatz, auf den eingerückter Code folgt: Die neue Definition läse ihn sonst als ihren Text.
- **Kursiv und Fett** (`src/auszeichnung.ts`): ⌘I schaltet `*` um die Auswahl um, ⌘B `**`; Leerraum am Rand der Auswahl bleibt außerhalb. Ohne Auswahl fügen sie das Paar ein und setzen den Cursor dazwischen. `*` oder `_` bei markiertem Text umschließen die Auswahl.
- **Typografie beim Tippen** (`src/typografie.ts`): Nach den Regeln der Reihe (Nachricht `settings`) werden gerade getippte `"`, `'` und Striche umgewandelt: `"` je nach Stil in „“, »« oder «», `'` in das einfache Zeichen des Stils oder den Apostroph ’, ` - ` und `--` nach Text in den Halbgeviert- oder Geviertstrich. Folgt auf ein gerade zum Schlusszeichen gewordenes einfaches Zeichen direkt ein Buchstabe, wird es zum Apostroph (`geht's` in einem Zitat). Die Rücktaste direkt nach einer Umwandlung stellt das Getippte wieder her. Vorhandener und eingefügter Text, Text von der Hülle (`load`, `replace`), Code, Front Matter, Links, Bilder, HTML, Kommentare, Adressen, Listenzeichen und Trenner bleiben unverändert, auch während sie noch getippt werden: Steht im Absatz vor dem Cursor ein Backtick, ein `<` vor einem Tag oder Kommentar, ein `](` oder `![`, das der Parser noch keinem geschlossenen Knoten zuordnet, wird nichts umgewandelt. Fußnoten sind Prosa, Code, Kommentare und Links darin bleiben aber unverändert, auch in eingerückten Folgezeilen; eingerückter Code in einer Fußnote beginnt erst bei acht Spalten. Referenzdefinitionen `[k]: ziel "Titel"` bleiben auch, wenn Ziel oder Titel auf der Folgezeile stehen oder der Titel über mehrere Zeilen geht. Front Matter ohne Schlusszeile gilt bis zur ersten Leerzeile. Ohne `settings` wird nichts umgewandelt.
- **Schreibmodi** (`src/schreibmodus.ts`): Die Hülle schaltet sie mit `schreibmodus` in `settings`, beide ändern nur Klassen und die Rollposition, nie den Text. Der **Fokus** nimmt alles außer dem Absatz mit dem Cursor zurück (geringere Deckkraft, lesbar und bearbeitbar), in der Stufe `satz` auch den Rest dieses Absatzes. Ein Absatz reicht von Leerzeile zu Leerzeile; ein Satz endet an `.`, `!`, `?` oder `…` samt schließenden Anführungszeichen, Klammern, Auszeichnung und Fußnotenverweisen `[^1]`, wenn Leerraum oder das Absatzende folgt (Abkürzungen kennt die Regel nicht). Im Leerraum zwischen zwei Sätzen gilt der Satz davor, eine Auswahl bleibt von ihrem Anfang bis zu ihrem Ende hervorgehoben. Die **Schreibmaschine** rollt nach jeder Änderung von Text oder Auswahl so, dass die Zeile mit dem Cursor in der Mitte steht; der Text beginnt und endet dafür in der Fenstermitte. Klick, Ziehen und Ablegen mit der Maus und `replace` rollen nicht, die Suche rollt wie sonst selbst zu ihrem Treffer (Ersetzen in der Suchleiste zentriert), `load` und `select` rollen ihre Stelle in die Mitte statt nach oben.
- **Namen** (`src/namen.ts`): Die Hülle erkennt in einer Tipp-Pause die Namen des Almanachs im Text, den die Fläche mit `text` gemeldet hat (Regeln in `docs/format.md`, Abschnitt "Erwähnungen"), und schickt sie mit `names` und der `version` dieses Textes. Eine Erwähnung ist dezent unterstrichen (`cm-name`), ein Vorschlag gepunktet und blasser (zusätzlich `cm-name-vorschlag`). Wurde seither getippt, verschiebt die Fläche die Marken über die Änderungen; dafür merkt sie sich die letzten vier gemeldeten Stände, eine Antwort zu einem älteren verwirft sie, ebenso eine ältere nach einer neueren. Beim Tippen wandern die Marken mit, eine Marke, in oder direkt an der getippt wird, fällt weg, bis die nächste Antwort sie wieder bringt. Fährt die Maus über eine Marke, zeigt ein Hinweis die Karteikarte des Eintrags (Name, Typ, "Entwurf", Felder, Anfang des Textes), bei einem Vorschlag die aller möglichen Einträge; gebaut nur aus Text, nie aus HTML. Kommt der Cursor in oder an eine Marke mit anderen Einträgen als zuletzt, meldet die Fläche `cursorNames`; ohne Marke unter dem Cursor meldet sie nichts. Die Marken sind nur Klassen, der Text ändert sich nie; `load` nimmt sie weg. Neue Namen, die der Almanach nicht kennt, kommen in derselben Nachricht (`neue`) und sind gestrichelt in einer warmen Farbe markiert (zusätzlich `cm-name-neu`); sie wandern und fallen weg wie die anderen. Ihr Hinweis nennt "Neuer Name", den Namen und die Kürzel ⌃⌘N (Figur) und ⌃⌥⌘N (Ort), mit denen die Hülle ihn anlegt. Kommt der Cursor an einen anderen neuen Namen als zuletzt, meldet die Fläche `cursorNew`. Auf `askName` nennt sie den Namen am Cursor (`nameAtCursor`): die Auswahl ohne Absatzwechsel, mit einfachem Leerraum und außen ohne Anführungs- und Satzzeichen, höchstens 120 Zeichen; ohne Auswahl den neuen Namen, in oder an dem der Cursor steht; sonst `null`.
- **Funde** (`src/funde.ts`): Die Hülle nennt mit `findings` die Zeilen, an denen eine Prüfung etwas gefunden hat. Jede dieser Zeilen trägt links einen Strich und einen zurückhaltenden Grund, der Text des Funds steht als Hinweis an der Zeile (mehrere Funde einer Zeile untereinander). Das ist nur eine Klasse an der Zeile, der Text ändert sich nie, auch nicht bei Schreibschutz. Beim Tippen wandert die Markierung mit ihrer Zeile mit; wird die Zeile gelöscht oder ihr ganzer Text ersetzt, fällt sie weg und kommt auch mit Rückgängig erst mit der nächsten Liste der Hülle wieder. Die Zeilennummern der Hülle gelten nur für den Text, zu dem sie kamen, danach kennt allein die Fläche die Stellen: Ist ein Fund erledigt oder wieder offen, schickt die Hülle die Liste mit `behalten`, und die Fläche blendet ihn an seiner gewanderten Stelle aus oder ein. Die Funde gehören zum geladenen Text: `load` nimmt sie weg, `replace` lässt sie mitwandern.

## Entwickeln

```sh
npm ci            # Abhängigkeiten laut package-lock.json
npm run dev       # Entwicklungsserver, die ausgegebene Adresse im Browser öffnen
npm run build     # Typprüfung und Bau nach dist/
npm test          # Tests von Protokoll, Brücke, Editor, Start, Typografie, Absatzsatz, Auszeichnung, Fußnoten, Werkstatt, Schreibmodi, Funden und Namen
```

Gebraucht wird Node 22 ab 22.12, Node 24 oder Node ab 26 (genau: `engines` in `package.json`). Der Bau legt die Seite mit relativen Pfaden in `dist/` ab (`index.html` und `assets/`), `dist/` wird nicht eingecheckt.

Ohne Hülle schreibt die Seite ihre Nachrichten mit `console.debug` in die Konsole (je nach Browser erst mit der Stufe „Verbose“ bzw. „Debug“ sichtbar). Nachrichten an die Fläche lassen sich dort von Hand schicken:

```js
amiscaraEditor.receive({ type: "load", text: "# Test\n\nÄrger über „Zitate“" });
amiscaraEditor.receive({ type: "getText" });
// Typografie einschalten, danach "Ja" - geht's tippen:
amiscaraEditor.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch", gedankenstrich: "halbgeviert" } });
// Fokus auf den Satz und Schreibmaschine:
amiscaraEditor.receive({ type: "settings", schreibmodus: { fokus: "satz", schreibmaschine: true } });
```

## Einbinden in eine Hülle

1. **Ausliefern:** Der Inhalt von `dist/` kommt ins App-Paket. Die Hülle lädt `index.html` über ein eigenes URL-Schema, nicht über `file://`: Modul-Skripte brauchen einen echten Ursprung (der Bau schreibt `crossorigin`).
2. **`window.amiscaraHost` einspritzen:** vor dem Seitenskript, etwa als Skript bei Dokumentbeginn und nur im Hauptrahmen. Das Objekt hat eine Methode `postMessage(nachricht)`. In einer Mac-Webansicht reicht sie die Nachricht an einen Nachrichten-Handler der App weiter.
3. **Absender prüfen:** Die Hülle nimmt nur Nachrichten aus dem Hauptrahmen und vom eigenen Ursprung an und verhindert, dass die Webansicht die Seite verlässt (Links, abgelegte Dateien).
4. **Senden:** über `window.amiscaraEditor.receive(m)`. `m` wird als Argument übergeben (etwa `callAsyncJavaScript` mit `arguments`) und nie in JavaScript-Quelltext eingesetzt, sonst könnte Text aus einem Kapitel als Code laufen.

## Brücke

Nachrichten sind einfache Objekte mit dem Feld `type`.

- **Fläche an Hülle:** `window.amiscaraHost.postMessage(nachricht)`. Fehlt das Objekt, geht die Nachricht an `console.debug`.
- **Hülle an Fläche:** `window.amiscaraEditor.receive(nachricht)`. Die Nachricht ist ein Objekt oder ein JSON-String.

Stellen im Text (`cursor`, `anchor`) zählen in UTF-16-Einheiten. Die Fläche rechnet mit dem Zeilenende `\n`: `\r\n` und `\r` aus `load` und `replace` werden zu `\n`, und `text` enthält nur `\n`. Das Zeilenende der Datei merkt sich die Hülle und stellt es beim Speichern wieder her.

### Hülle an Fläche

| `type` | Felder | Wirkung |
|---|---|---|
| `load` | `text` (String), optional `cursor` (ganze Zahl) | Ersetzt den Inhalt, leert den Verlauf (kein Rückgängig auf den alten Text) und setzt `version` auf 0. Der Cursor kommt an `cursor`, auf 0 bis zur Länge des Textes begrenzt, ohne das Feld an den Anfang; liegt er nach dem Begrenzen hinter dem Anfang, rollt seine Zeile an den oberen Rand. Keine Meldung; eine noch ausstehende `text`-Meldung zum alten Text entfällt. |
| `select` | `cursor` (ganze Zahl) | Setzt den Cursor an `cursor`, auf 0 bis zur Länge des Textes begrenzt, und rollt seine Zeile an den oberen Rand (Sprung zu einer Szene). Text, Verlauf und `version` bleiben, eine ausstehende `text`-Meldung auch. Keine Antwort. |
| `replace` | `text` (String), `version` (ganze Zahl) | Ersetzt den Inhalt als ein Schritt für Rückgängig, geändert wird nur der Teil zwischen gleichem Anfang und gleichem Ende. Nur wenn `version` die aktuelle ist; sonst wurde inzwischen getippt, und der Text bleibt. Bei geändertem Text kommt `changed`, danach in beiden Fällen sofort `text`. |
| `getText` | - | Antwortet sofort mit `text`; eine ausstehende Meldung ist damit erledigt. |
| `focus` | - | Gibt dem Editor den Fokus. Keine Antwort. |
| `findings` | `funde` (Liste, höchstens 1000 Einträge) mit je `zeile` (ganze Zahl ab 1, gezählt im ganzen Text samt Front Matter), `text` (String) und optional `verborgen` (Boolean); optional `behalten` (Boolean) | Markiert die genannten Zeilen als Funde (siehe „Schreiben“). Ein Fund mit `verborgen: true` ist nicht ausgezeichnet, seine Stelle bleibt aber gemerkt. Ohne `behalten` ersetzt die Liste alle bisherigen Funde, jeder steht an seiner Zeile; Zeilen hinter dem Textende entfallen, eine leere Liste nimmt alles weg. Mit `behalten: true` gelten die Zeilennummern nicht neu: Von den bisherigen Funden bleibt an seiner gewanderten Stelle, was die Liste mit gleicher `zeile` und gleichem `text` nennt, mit deren `verborgen`; alles andere entfällt, Unbekanntes kommt nicht dazu. Text, Verlauf, `version` und Cursor bleiben. `load` nimmt die Funde weg, die Hülle schickt sie danach neu. Keine Antwort. |
| `names` | `version` (ganze Zahl ab 0), `marken` (Liste, höchstens 20000) mit je `von`, `bis` (ganze Zahlen, `0 ≤ von < bis`, UTF-16-Einheiten im Text der Version), `eintraege` (nicht leere Liste von Schlüsseln `<art>:<id>`, Art `figure`, `place`, `item`, `group`, `term`, `event`, `rule` oder `thread`) und `sicher` (Boolean); `karten` (Liste, höchstens 20000) mit je `schluessel`, `name`, `art` (Strings), `zeilen` (Liste mit je `label` und `wert` als String), optional `entwurf` (Boolean) und `text` (String); `neue` (Liste, höchstens 20000) mit je `von`, `bis` (wie bei `marken`), `name` (String, 1 bis 200 Zeichen) und `art` (`figure` oder `place`) | Markiert die erkannten und die neuen Namen im Text der Version `version` (siehe „Schreiben“): Die Fläche mischt beide Listen nach `von` und verschiebt sie über das seither Getippte, Marken in oder an Geändertem, überlappende und solche hinter dem Text entfallen. Ersetzt alle bisherigen Marken und Karten. Kennt die Fläche die Version nicht mehr (nicht unter den letzten vier gemeldeten, nach `load` oder nach einer neueren Antwort), ändert sich nichts. `version` ist 0 für den Text aus `load` oder die Version eines gemeldeten `text`. Text, Verlauf, `version` und Cursor bleiben. Keine Antwort, außer `cursorNames` oder `cursorNew`, wenn der Cursor dadurch an einem Namen steht. |
| `askName` | `anfrage` (ganze Zahl ab 0) | Fragt nach dem Namen am Cursor, um ihn anzulegen. Antwortet sofort mit `nameAtCursor` und derselben `anfrage`. Ändert nichts. |
| `selectLine` | `zeile` (ganze Zahl) | Setzt den Cursor an den Anfang der Zeile und rollt sie wie `select`. Kam die Zeile mit `findings` (auch verborgen), zählt die Stelle, an der ihr Fund heute steht, sonst die Zeile selbst, begrenzt auf 1 bis zur letzten Zeile. Text, Verlauf und `version` bleiben. Keine Antwort. |
| `settings` | optional `typografie` (Objekt) mit optional `anfuehrungszeichen` (`aus`, `deutsch`, `franzoesisch`, `schweizerisch`) und `gedankenstrich` (`aus`, `halbgeviert`, `geviert`); optional `schreibgeschuetzt` (Boolean); optional `schreibmodus` (Objekt) mit optional `fokus` (`aus`, `absatz`, `satz`) und `schreibmaschine` (Boolean) | Setzt die Regeln der Reihe für das Tippen. Vorhandene Felder ersetzen den bisherigen Stand, fehlende behalten ihn; der Anfangsstand ist bei beiden `aus`. `schreibgeschuetzt: true` sperrt den Text gegen Eingaben des Nutzers (Tippen, Einfügen, Enter und Rücktaste in Listen und Zitaten, ⌘I, ⌘B, ⌘⌥N, Rückgängig, Typografie); Suche, Auswahl, Kopieren und ⌘⌥J bleiben, `load` und `replace` wirken weiter. Anfangsstand ist `false`. `schreibmodus` schaltet Fokus und Schreibmaschine (siehe „Schreiben“), auch bei Schreibschutz; fehlende Felder behalten ihren Stand, der Anfangsstand ist `aus` und `false`. Der Stand gilt über `load` hinweg, bis zum Neuladen der Seite. Ändert keinen Text. Keine Antwort. |

Fehlt ein Feld oder hat es den falschen Typ oder einen unbekannten Wert, ist `type` unbekannt oder die Nachricht kein Objekt bzw. kein gültiges JSON, antwortet die Fläche mit `error`. Es ändert sich dann nichts. Weitere Felder werden ignoriert.

### Fläche an Hülle

| `type` | Felder | Bedeutung |
|---|---|---|
| `ready` | `protocol` (Zahl) | Die Fläche ist bereit, `receive` ist gesetzt. |
| `changed` | `version` (Zahl) | Der Text hat sich geändert. Kommt sofort bei jeder Änderung, ohne Text. |
| `text` | `version`, `text`, `cursor`, `anchor` | Der ganze Text (nie nur die Änderung), dazu Kopf (`cursor`) und Anker (`anchor`) der Hauptauswahl; ohne Auswahl sind beide gleich. Kommt 300 ms nach der letzten Änderung und als Antwort auf `getText` und `replace`. |
| `error` | `message` (String) | Eine Nachricht der Hülle war ungültig. |
| `cursorNames` | `eintraege` (Liste von Schlüsseln), `sicher` (Boolean) | Der Cursor steht in oder an einer Marke aus `names` mit anderen Einträgen als zuletzt gemeldet. Kommt nicht, wenn er an keiner Marke steht; nach `load` gilt die nächste Marke wieder als neu. |
| `cursorNew` | `name` (String), `art` (`figure` oder `place`) | Der Cursor steht in oder an einem neuen Namen aus `names`, einem anderen als zuletzt gemeldet. Wie bei `cursorNames` still ohne Marke unter dem Cursor. |
| `nameAtCursor` | `anfrage` (Zahl), `name` (String oder `null`) | Antwort auf `askName`, siehe „Schreiben“. |

### `version`

`version` zählt die Änderungen seit dem letzten `load`: 0 nach `load`, plus 1 je Änderung am Text, auch durch Rückgängig oder `replace`. Reine Cursorbewegungen zählen nicht und werden nicht gemeldet. Weil die Zählung mit jedem `load` neu beginnt, sagt `version` nicht, zu welchem Dokument eine Nachricht gehört; dafür gelten die Regeln im Ablauf.

## Ablauf

1. **Bereit:** Die Hülle lädt die Seite, wartet auf `ready`, prüft `protocol` und schickt `settings` mit den Regeln der Reihe, bei Bedarf mit `schreibgeschuetzt` und `schreibmodus`.
2. **Laden:** Sie schickt `load`. Was an `changed` und `text` eintrifft, bevor dieser Aufruf von `receive` zurückgekehrt ist (in der Webansicht: bis zum Abschluss des Aufrufs), gehört noch zum alten Text.
3. **Änderungen:** `changed` zeigt sofort, dass etwas ungespeichert ist; `text` liefert nach der Tipp-Pause den Stand.
4. **Speichern:** Die Hülle schickt `getText` und speichert den Text der Antwort. Die Antwort ist gesendet, bevor `receive` zurückkehrt; maßgeblich ist also das letzte `text` bis dahin, nicht das erste nach dem Senden.
5. **Dokument wechseln:** erst speichern wie in 4, dann `load`. `load` verwirft alles, was noch nicht abgeholt ist. Kommt zwischen Antwort und `load` noch ein `changed`, holt die Hülle den Text erneut; während des Wechsels sollte niemand tippen können.
6. **Ersetzen:** Für Änderungen von außen holt die Hülle mit `getText` den Stand und schickt `replace` mit dessen `version`. Angewandt ist die Ersetzung, wenn das folgende `text` den geschickten Text enthält. Nach einem `load` schickt sie kein `replace` mehr, das zum alten Dokument gehört.
7. **Namen:** Nach `load` (Version 0) und jedem `text` kann die Hülle mit `names` die erkannten Namen dieses Textes schicken, mit dessen `version`. Nach `load` gehören nur Antworten zur Version 0 des neuen Textes; die Hülle schickt keine, die sie für den alten Text begonnen hat.
8. **Neuen Namen anlegen:** Für ein Kürzel schickt die Hülle `askName` mit einer neuen `anfrage` und nimmt nur die Antwort mit dieser Zahl. Legt sie den Namen an, erkennt sie danach den Text neu; mit dem nächsten `names` ist er ein bekannter Name.

Lädt die Webansicht die Seite neu (etwa nach einem Absturz ihres Prozesses), kommt wieder `ready`. Die Fläche hat dann ihre Einstellungen verloren: Die Hülle schickt erneut `settings` und danach `load` mit dem zuletzt bekannten Stand.

## Protokollversionen

`PROTOCOL_VERSION` (`src/protocol.ts`) ist `8` (#28) und zählt unabhängig von anderen Brücken. Jede Änderung an den Nachrichten erhöht die Zahl und ergänzt diesen Abschnitt und die Tabellen.

| Version | Inhalt |
|---|---|
| 1 | `load`, `replace`, `getText`, `focus`; `ready`, `changed`, `text`, `error` |
| 2 | dazu `settings` mit `typografie` |
| 3 | dazu `schreibgeschuetzt` in `settings` |
| 4 | dazu `select`; `load` mit `cursor` rollt dessen Zeile nach oben |
| 5 | dazu `schreibmodus` in `settings` |
| 6 | dazu `findings` (Funde an Zeilen, mit `verborgen` und `behalten`) und `selectLine` |
| 7 | dazu `names` (erkannte Namen mit Karteikarten) und `cursorNames` |
| 8 | dazu `neue` in `names` (neue Namen), `askName`; `cursorNew`, `nameAtCursor` |
