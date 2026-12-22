# Leistung bei großen Reihen

Das Konzept verlangt, dass 8 Bände und über 1 Mio. Zeichen Almanach flüssig bleiben (`docs/konzept.md`, Abschnitt "Nicht-funktionale Ziele"). Dieser Bericht legt fest, was "flüssig" in Zahlen heißt, wie es gemessen wird und was herauskam.

## Was flüssig heißt

Die Grenzen gelten auf einem Mac mit Apple Silicon für den Release-Bau. Eine im Debug gebaute App rechnet den Kern großenteils ohne Optimierung und ist deutlich langsamer.

| Was der Autor tut | Grenze | Grund |
|---|---|---|
| Ein Zeichen tippen | 16 ms | ein Bild bei 60 Bildern je Sekunde |
| Reihe öffnen, Almanach, Zeitstrahl, Figurenverlauf, Personenregister | je 0,5 s | darauf wartet er oft und mitten in der Arbeit |
| Prüflauf und Schnappschuss der Reihe | je 3 s | selten und mit Absicht gestartet |
| Erwähnungsindex der ganzen Reihe neu aufbauen, mit dem Laden der Reihe | 3 s | selten: beim ersten Öffnen des Zeitstrahls, nach einer neuen Version der Erkennung, nach einer Änderung im Almanach oder einer Entscheidung über einen Vorschlag oder mit `amiscara-writer index`; Zeitstrahl, Figurenverlauf und Personenregister erscheinen dann schon vorher, ohne die neuen Erwähnungen (#367, #382) |
| Erwähnungsindex nach dem Sichern eines Kapitels nachziehen | 0,5 s | nach jedem Sichern, wenn danach der Zeitstrahl kommt |

Während nebenher ein Erwähnungsindex aufgebaut wird, gelten für Tippen, Öffnen und Blätter dieselben Grenzen. Die Grenzen des Index hat der Maintainer am 2026-12-21 festgelegt (#302).

Das größte Kapitel soll dazu in höchstens 0,1 s im Editor stehen, und die Namen des Almanachs darin sollen in höchstens 0,1 s erkannt sein: Das läuft nach einer Tipp-Pause im Hintergrund, die Markierungen kommen also spätestens so viel nach der Pause.

## Messreihe und Aufruf

`scripts/leistung.sh` erzeugt die Messreihe unter `target/leistung/reihe`, misst sie und endet mit Fehler, sobald ein Wert über seiner Grenze liegt. Die Reihe ist immer dieselbe, ihr Text ist erfunden:

- 8 Bände mit je 30 Kapiteln, rund 5 Mio. Zeichen Manuskript, in jedem Satz ein Verweis; das größte Kapitel (Band 5, Kapitel 1) hat 400 000 Zeichen, und jede seiner Szenen beginnt mit einer Datumszeile, einem Kommentar `<!-- datum: … -->` (#366),
- 1500 Einträge im Almanach (Figuren mit Verlauf, Orte, Ereignisse) mit zusammen über 1 Mio. Zeichen, untereinander verknüpft.

Gemessen werden dazu der Erwähnungsindex (Neuaufbau mit dem Laden der Reihe, Nachziehen nach dem Sichern des größten Kapitels, nur das Nachziehen zählt), der Zeitstrahl beim ersten Öffnen mit leerem Index, einmal sofort ohne Erwähnungen, wie die App ihn zuerst zeigt, und einmal mit ihnen nach dem Aufbau des Index, der Figurenverlauf beim ersten Öffnen mit leerem Index, Zeitstrahl, Figurenverlauf und Personenregister sofort nach einer Änderung im Almanach, wie die App sie zuerst zeigt ("… nach einer Änderung im Almanach"), und, mit dem Zusatz "(Index im Hintergrund)", Laden, Almanach, Zeitstrahl, Figurenverlauf, Wortzählung und Tippen ein zweites Mal, während ein anderer Faden bzw. der Befehl `amiscara-writer index` den Index der Messreihe ohne Pause neu aufbaut. Jeder Index liegt dabei in einem eigenen temporären Ordner, nicht im Cache des Benutzers.

Jeder Messpunkt läuft fünfmal, es zählt der mittlere Wert (Median). Ein Lauf beim Tippen sind 50 Tastendrücke in der Mitte des größten Kapitels, sein Wert ist das 95. Perzentil: So fällt auch auf, wenn nur jeder zehnte Tastendruck stockt. Die Editor-Fläche läuft dabei ohne Fenster: Gemessen wird, was sie je Taste rechnet, nicht das Zeichnen. "Wörter im größten Kapitel" ist die Wortzählung für die Statistik unter dem Editor.

Die Zeiten schwanken mit der Last des Rechners. Das Skript nennt sie deshalb am Anfang und am Ende, und neben jedem Wert steht der schnellste Lauf. Ein "über" auf einem beschäftigten Rechner ist erst ein Befund, wenn auch der schnellste Lauf über der Grenze liegt.

## Messwerte

Gemessen am 2026-12-21 auf einem Mac mit Apple M4 Max (16 Kerne, 128 GB, macOS 27.3), Release-Bau. "Vorher" ist `main` im Stand `2c364e3`, "Nachher" sind die Änderungen aus #40 auf `main` im Stand `84c0977`. Beide liefen dreimal im Wechsel. Der Rechner war dabei mit anderen Bauten ausgelastet (Last 21 bis 44 bei 16 Kernen), auf einem ruhigen Rechner sind die Werte kleiner. Je Messpunkt steht der kleinste und der größte Median der drei Durchgänge in Sekunden, dahinter der schnellste einzelne Lauf.

| Messpunkt | Vorher | Nachher | Grenze |
|---|---|---|---|
| Reihe laden (einmal) | 0,38 bis 1,00 (0,36) | 0,39 bis 0,50 (0,37) | 0,5 |
| Almanach | 1,37 bis 1,66 (1,22) | 0,40 bis 0,50 (0,37) | 0,5 |
| Zeitstrahl | 1,60 bis 2,57 (1,37) | 0,39 bis 0,59 (0,39) | 0,5 |
| Figurenverlauf | 1,59 bis 3,30 (1,52) | 0,39 bis 0,46 (0,37) | 0,5 |
| Prüflauf | 1,51 bis 2,10 (1,40) | 0,35 bis 0,47 (0,31) | 3 |
| Wörter im größten Kapitel | 0,008 bis 0,011 (0,008) | 0,006 bis 0,009 (0,006) | 0,016 |
| Schnappschuss der Reihe | 16,6 bis 21,2 (11,9) | 0,48 bis 0,64 (0,35) | 3 |

Unter dieser Last lagen einzelne Mediane knapp über 0,5 s (Zeitstrahl zweimal, Laden und Almanach je einmal). Auf dem Stand des PRs (`7247bb6`, auf `main` `9741523`) blieb ein ganzer Durchgang von `scripts/leistung.sh` bei Last 38 unter allen Grenzen:

| Messpunkt | Median s | Schnellster s | Grenze s | Ergebnis |
|---|---|---|---|---|
| Reihe laden (einmal) | 0,3374 | 0,3215 | 0,5 | ok |
| Almanach | 0,3503 | 0,3355 | 0,5 | ok |
| Zeitstrahl | 0,3294 | 0,3124 | 0,5 | ok |
| Figurenverlauf | 0,3996 | 0,3740 | 0,5 | ok |
| Prüflauf | 0,5341 | 0,4968 | 3 | ok |
| Wörter im größten Kapitel | 0,0076 | 0,0074 | 0,016 | ok |
| Schnappschuss der Reihe | 0,5424 | 0,4596 | 3 | ok |
| Größtes Kapitel in den Editor | 0,0058 | 0,0027 | 0,1 | ok |
| Tastendruck im Editor (95. Perzentil) | 0,0009 | 0,0009 | 0,016 | ok |

Zwei Durchgänge direkt danach, bei noch mehr Last durch andere Bauten, lagen beim Laden (0,94 und 1,81 s) und beim Almanach (0,54 und 1,32 s) darüber, einer auch beim Zeitstrahl (0,55 s) und bei der Wortzählung (0,018 s). In zwei späteren Durchgängen brauchte auch der Schnappschuss 3,1 und 4,1 s, während andere Bauten die Platte beschäftigten. Eine Messung auf einem ruhigen Rechner steht noch aus.

### Erkannte Namen im Editor (#27)

Zwei Messpunkte kamen dazu: "Namen im größten Kapitel erkennen" ist die Erkennung, die die App nach einer Tipp-Pause im Hintergrund startet (je Aufruf mit dem Almanach der Messreihe, 1500 Einträge, und allen Regeln). "Tastendruck mit Namen im Text" tippt wie der Tipp-Lauf oben, aber mit einer Marke je Satz im größten Kapitel (über 5000, jede siebte ein Vorschlag) und vier gemerkten Ständen, die jeder Tastendruck mitführt. Gemessen am 2026-12-21 auf demselben Mac, Release-Bau, Stand `809cb2d`, bei Last 12 bis 14:

| Messpunkt | Median s | Schnellster s | Grenze s | Ergebnis |
|---|---|---|---|---|
| Namen im größten Kapitel erkennen | 0,0352 | 0,0345 | 0,1 | ok |
| Tastendruck im Editor (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |
| Tastendruck mit Namen im Text (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |

Die übrigen Werte desselben Durchgangs blieben unter ihren Grenzen. Nicht gemessen ist das Übergeben der Marken an die Fläche auf dem Hauptfaden der App; es geschieht einmal je Tipp-Pause, nicht je Taste.

Das Laden hat #40 nicht beschleunigt: Das Verzeichnis der Namen, das dabei rund zwei Drittel der Zeit spart, kam schon mit #226 in den Kern. In der Planung von #40 dauerte das Laden noch 0,93 bis 1,12 s.

### Neue Namen (#28)

Seit #28 sucht die Erkennung im Kapitel auch nach neuen Namen, und der Namen-Erkenner liest beim Öffnen, welche Wörter die Reihe gewöhnlich benutzt (alle Kapitel, parallel). Dazu kamen zwei Messpunkte: "Namen-Erkenner öffnen" ist das Öffnen mit Almanach und Wortschatz der ganzen Messreihe, das nach dem Öffnen der Reihe und nach jedem Neuladen des Almanachs im Hintergrund läuft; es gilt die Grenze von 0,5 s wie beim Laden. "Tastendruck mit neuen Namen im Text" tippt wie der Lauf mit Namen, mit zusätzlich einem neuen Namen je Satz (über 1000). Gemessen am 2026-12-21 auf demselben Mac, Release-Bau, Stand `d396724` (auf `main` `d87b923`), bei Last 5 bis 7; die Zeilen mit dem Index im Hintergrund (#302) stehen hier nicht, sie blieben ebenfalls unter ihren Grenzen:

| Messpunkt | Median s | Schnellster s | Grenze s | Ergebnis |
|---|---|---|---|---|
| Reihe laden (einmal) | 0,3517 | 0,3493 | 0,5 | ok |
| Almanach | 0,3679 | 0,3669 | 0,5 | ok |
| Zeitstrahl | 0,4067 | 0,4020 | 0,5 | ok |
| Figurenverlauf | 0,3594 | 0,3565 | 0,5 | ok |
| Prüflauf | 0,7227 | 0,7188 | 3 | ok |
| Wörter im größten Kapitel | 0,0079 | 0,0079 | 0,016 | ok |
| Namen-Erkenner öffnen | 0,3854 | 0,3838 | 0,5 | ok |
| Namen im größten Kapitel erkennen | 0,0590 | 0,0588 | 0,1 | ok |
| Schnappschuss der Reihe | 0,2558 | 0,2536 | 3 | ok |
| Größtes Kapitel in den Editor | 0,0018 | 0,0013 | 0,1 | ok |
| Tastendruck im Editor (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |
| Tastendruck mit Namen im Text (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |
| Tastendruck mit neuen Namen im Text (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |

Die Erkennung im größten Kapitel braucht mit den neuen Namen 0,06 statt 0,035 s, bleibt aber unter 0,1 s; sie läuft nach einer Tipp-Pause im Hintergrund, nicht je Taste. Der Aufwand wächst linear mit der Länge eines Absatzes: Auch ein Kapitel von 4 MB in einem einzigen Absatz mit lauter großgeschriebenen Wörtern braucht rund 0,4 s. Liest der Namen-Erkenner die Kapitel nacheinander statt parallel, braucht sein Öffnen 0,64 s und liegt über der Grenze.

### Kommentare im Kapitel (#366)

Sobald ein Kapitel einen Kommentar `<!-- … -->` enthielt, etwa die Datumszeile einer Szene, verdoppelte sich die Wortzählung ungefähr: Mit nur drei Datumszeilen im größten Kapitel lag "Wörter im größten Kapitel" bei 0,017 s, über der Grenze von 0,016 s, die Erkennung der Namen bei rund 0,077 s statt 0,060 s. Die Messreihe hatte bis dahin keine Kommentare im größten Kapitel, deshalb fiel das nicht auf.

Writer suchte die Kommentare des Kapitels für den Manuskripttext zweimal, und das Ergebnis der einen Suche brauchte er dort gar nicht, nur wo die Werkstatt beginnt. Dieselbe überflüssige Suche lief zweimal bei jeder Erkennung der Namen. Dazu rechnete die Suche für jeden Teil des Textes eine Position im Editor aus, die sie nicht braucht. Beides fällt weg; welcher Text als Kommentar gilt und herausfällt, bleibt gleich (`docs/format.md`). Seitdem beginnt jede Szene des größten Kapitels der Messreihe mit einer Datumszeile, damit der Fall dauerhaft gemessen wird.

Gemessen am 2026-12-22 auf demselben Mac, Release-Bau, Stand `79a3b01` (auf `main` `8fa428f`), bei Last 7; drei Durchgänge hintereinander bei Last 7 bis 13 ergaben für "Wörter im größten Kapitel" 0,0106 bis 0,0113 s (schnellster Lauf 0,0106 s) und für "Namen im größten Kapitel erkennen" 0,0658 bis 0,0662 s. Hier der dritte Durchgang ohne die Zeilen mit dem Index im Hintergrund, die ebenfalls unter ihren Grenzen blieben:

| Messpunkt | Median s | Schnellster s | Grenze s | Ergebnis |
|---|---|---|---|---|
| Reihe laden (einmal) | 0,3616 | 0,3598 | 0,5 | ok |
| Almanach | 0,3795 | 0,3778 | 0,5 | ok |
| Zeitstrahl | 0,4126 | 0,4103 | 0,5 | ok |
| Zeitstrahl beim ersten Öffnen | 0,8904 | 0,8749 | 3 | ok |
| Figurenverlauf | 0,3759 | 0,3668 | 0,5 | ok |
| Prüflauf | 0,7472 | 0,7420 | 3 | ok |
| Wörter im größten Kapitel | 0,0108 | 0,0106 | 0,016 | ok |
| Namen-Erkenner öffnen | 0,3996 | 0,3973 | 0,5 | ok |
| Namen im größten Kapitel erkennen | 0,0662 | 0,0656 | 0,1 | ok |
| Erwähnungsindex neu aufbauen | 1,0746 | 0,8769 | 3 | ok |
| Erwähnungsindex nach dem Sichern eines Kapitels | 0,0865 | 0,0857 | 0,5 | ok |
| Schnappschuss der Reihe | 0,2740 | 0,2652 | 3 | ok |
| Größtes Kapitel in den Editor | 0,0019 | 0,0014 | 0,1 | ok |
| Tastendruck im Editor (95. Perzentil) | 0,0003 | 0,0002 | 0,016 | ok |
| Tastendruck mit Namen im Text (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |
| Tastendruck mit neuen Namen im Text (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |

Mit allen Datumszeilen braucht die Wortzählung rund 0,011 s statt 0,008 s ohne Kommentare; zur Grenze bleibt rund ein Drittel Luft. Die Erkennung der Namen liest das Kapitel weiter zweimal aus, einmal für die bekannten und einmal für die neuen Namen; das ist nicht Teil von #366.

## Was geändert wurde

- **Verweise auflösen.** Der Almanach, der Zeitstrahl und mit ihm Figurenverlauf und Prüflauf gingen für jeden neuen Namen einmal durch alle Einträge. Jetzt entsteht je Laden ein Verzeichnis der Kennungen, Namen und Aliase, in dem jeder Name direkt zu finden ist. Die Regeln in `docs/format.md`, Abschnitt "Verweise", gelten unverändert.
- **Reihe öffnen.** Beim Öffnen lud die App die Reihe zweimal nacheinander: einmal, um den Ordner zu prüfen, und noch einmal im neuen Fenster. Jetzt bekommt das Fenster das Ergebnis der Prüfung (#315), "Reihe laden (einmal)" ist damit die Zeit fürs Öffnen. Nur wenn das Fenster länger als 5 Sekunden auf sich warten lässt, lädt es neu, damit es keinen alten Stand zeigt.
- **Schnappschuss.** Auf dem Mac leerte Writer nach jeder kopierten Datei den Zwischenspeicher der Platte. Jetzt übergibt er jede Datei der Platte und leert den Zwischenspeicher einmal am Ende, mit `fassung.yml`. Erst danach bekommt der Ordner seinen Namen: Eine Fassung in der Liste liegt weiter vollständig auf der Platte.

## Offen

- Zur Grenze von 0,5 s bleibt beim Laden nur ein Viertel Luft. Almanach, Zeitstrahl, Figurenverlauf und Prüflauf laden jeweils die ganze Reihe neu, und beim Laden liest der Markdown-Parser jedes Kapitel viermal (Werkstatt, Manuskripttext, Szenen, Verweise). Das ist fast die ganze verbleibende Zeit. Wird es dort zu eng, hilft zuerst, das Ergebnis eines Durchgangs weiterzugeben.

## Erwähnungsindex (#302)

Gemessen am 2026-12-21 auf demselben Mac (Apple M4 Max, 16 Kerne, 128 GB, macOS 27.3), Release-Bau, `main` im Stand `5fb4e43` mit den Änderungen aus #302. `scripts/leistung.sh` lief fünfmal hintereinander, während andere Bauten liefen (Last 9 bis 23 bei 16 Kernen). Je Messpunkt steht der kleinste und der größte Median der fünf Durchgänge in Sekunden, dahinter der schnellste einzelne Lauf.

| Messpunkt | Median s | Grenze s |
|---|---|---|
| Reihe laden (einmal) | 0,35 bis 0,38 (0,35) | 0,5 |
| Almanach | 0,37 bis 0,40 (0,36) | 0,5 |
| Zeitstrahl | 0,40 bis 0,42 (0,40) | 0,5 |
| Zeitstrahl beim ersten Öffnen mit Erwähnungen | 0,87 bis 2,78 (0,85) | 3 |
| Figurenverlauf | 0,36 bis 0,37 (0,35) | 0,5 |
| Prüflauf | 0,72 bis 1,14 (0,71) | 3 |
| Wörter im größten Kapitel | 0,008 bis 0,011 (0,008) | 0,016 |
| Erwähnungsindex neu aufbauen | 1,04 bis 1,86 (0,85) | 3 |
| Erwähnungsindex nach dem Sichern eines Kapitels | 0,08 bis 0,23 (0,08) | 0,5 |
| Reihe laden (Index im Hintergrund) | 0,37 bis 0,87 (0,36) | 0,5 |
| Almanach (Index im Hintergrund) | 0,39 bis 0,70 (0,38) | 0,5 |
| Zeitstrahl (Index im Hintergrund) | 0,41 bis 0,59 (0,41) | 0,5 |
| Figurenverlauf (Index im Hintergrund) | 0,37 bis 0,44 (0,37) | 0,5 |
| Wörter im größten Kapitel (Index im Hintergrund) | 0,008 bis 0,009 (0,008) | 0,016 |
| Schnappschuss der Reihe | 0,26 bis 1,09 (0,26) | 3 |
| Größtes Kapitel in den Editor | 0,002 bis 0,003 (0,001) | 0,1 |
| Tastendruck im Editor (95. Perzentil) | 0,0002 bis 0,0003 (0,0002) | 0,016 |
| Größtes Kapitel in den Editor (Index im Hintergrund) | 0,002 bis 0,003 (0,001) | 0,1 |
| Tastendruck im Editor (95. Perzentil) (Index im Hintergrund) | 0,0002 bis 0,0003 (0,0002) | 0,016 |

Vier der fünf Durchgänge blieben unter allen Grenzen. Im dritten stieg die Last während der Messung von 10 auf 23; dort lagen Laden (0,87 s), Almanach (0,70 s) und Zeitstrahl (0,59 s) mit Index im Hintergrund über 0,5 s, Laden und Almanach auch im schnellsten Lauf. In den übrigen Durchgängen kostete der Aufbau nebenher höchstens 0,02 s; der Ausreißer kam von der Last, nicht vom Index. Bei einem sechsten Durchgang und bei elf weiteren Läufen nur der Messung des Kerns lag der Zeitstrahl zweimal über der Grenze (0,61 und 0,77 s, schnellster Lauf 0,42 und 0,63 s, Last 5 bis 9), alle anderen Messpunkte darunter; in den übrigen Läufen lag er bei 0,40 bis 0,46 s. Ein Nachziehen ohne Änderung schreibt nichts in den Index, das Stocken kommt also nicht vom Schreiben. Die Ausreißer fielen in Zeiten, in denen andere Bauten liefen. Ein Durchgang nach dem Nachziehen von `main` (mit der Erkennung der Namen im Editor, #27) blieb bei einer Last von 16 bis 30 unter allen Grenzen. Eine Messung auf einem ruhigen Rechner steht weiter aus.

Der Zeitstrahl brauchte mit dem Index aus #198 vor diesen Änderungen 0,53 s (Last 12 bis 15), knapp über der Grenze. Er holte aus dem Index auch alle Verweise, auf der Messreihe rund 65 000 Stellen, obwohl er die Verweise beim Laden schon selbst liest. Jetzt holt er nur Namen, Aliase und Namensteile; das Ergebnis bleibt gleich, und der Zeitstrahl liegt bei 0,40 bis 0,42 s. Vom Rest des Mehraufwands entfallen rund 0,025 s auf das Nachziehen des Index: Writer liest dafür jedes Kapitel und vergleicht seine Prüfsumme.

## Zeitstrahl ohne Warten (#367)

Beim ersten Öffnen des Zeitstrahls einer Reihe, und nach einer neuen Version der Erkennung, ist der Index leer. Bisher wartete der Autor auf seinen ganzen Aufbau, auf der Messreihe rund 0,9 s. Nach der Entscheidung des Maintainers vom 2026-12-22 zeigt die App den Zeitstrahl dann sofort ohne Erwähnungen und reicht sie nach, sobald der Index fertig ist. "Zeitstrahl beim ersten Öffnen" misst seitdem diesen ersten Schritt mit der Grenze der Blätter (0,5 s), "Zeitstrahl beim ersten Öffnen mit Erwähnungen" den Weg mit Aufbau mit der Grenze des Neuaufbaus (3 s). "Zeitstrahl" misst den Weg, den die App bei gefülltem Index nimmt.

Gemessen am 2026-12-22 auf demselben Mac, Release-Bau, `main` im Stand `d10d048` mit den Änderungen aus #367, ein Durchgang bei Last 20 bis 24. Median in Sekunden, dahinter der schnellste Lauf.

| Messpunkt | Median s | Grenze s |
|---|---|---|
| Zeitstrahl | 0,41 (0,41) | 0,5 |
| Zeitstrahl beim ersten Öffnen | 0,38 (0,37) | 0,5 |
| Zeitstrahl beim ersten Öffnen mit Erwähnungen | 0,90 (0,88) | 3 |
| Zeitstrahl (Index im Hintergrund) | 0,44 (0,43) | 0,5 |

## Figurenverlauf mit Erwähnungen (#368)

Der Figurenverlauf zeigt seit #368 auch die Kapitel, die eine Figur nur erwähnen, und bringt dafür vor dem Anzeigen den Index auf den Stand, wie Zeitstrahl und Personenregister. "Figurenverlauf" misst das mit gefülltem Index, "Figurenverlauf beim ersten Öffnen mit Erwähnungen" mit leerem Index und der Grenze des Neuaufbaus (3 s): Anders als der Zeitstrahl wartet der Figurenverlauf dann auf den Aufbau.

Gemessen am 2026-12-22 auf demselben Mac, Release-Bau, `main` im Stand `77a2c40` mit den Änderungen aus #368, ein Durchgang bei Last 10 bis 18. Median in Sekunden, dahinter der schnellste Lauf.

| Messpunkt | Median s | Grenze s |
|---|---|---|
| Figurenverlauf | 0,41 (0,40) | 0,5 |
| Figurenverlauf beim ersten Öffnen mit Erwähnungen | 0,89 (0,88) | 3 |
| Figurenverlauf (Index im Hintergrund) | 0,42 (0,41) | 0,5 |

Vorher lag "Figurenverlauf" bei 0,36 bis 0,38 s; das Nachziehen des Index und die Erwähnungen kosten rund 0,04 s.

## Karteikarte zum Datum der Szene (#35)

Seit #35 bekommt jede Marke das Datum ihrer Szene und jede Karte ihren Stand zu diesem Datum (Alter und Verlaufswerte). In der Messreihe beginnt dafür jede der drei Szenen des größten Kapitels mit einer Zeile `<!-- datum: … -->`, und "Namen im größten Kapitel erkennen" übergibt das Kapitel wie die App. Neu ist "Namen im größten Kapitel erkennen, erster Lauf": die erste Erkennung nach dem Öffnen des Erkenners, die auch die Verläufe der Einträge liest. Gemessen am 2026-12-22 auf demselben Mac, Release-Bau, Stand `478c72a` (mit #366), zwei Durchgänge von `scripts/leistung.sh` hintereinander bei Last 15 bis 20. Je Messpunkt die beiden Mediane in Sekunden, dahinter der schnellste einzelne Lauf.

| Messpunkt | Median s | Grenze s |
|---|---|---|
| Reihe laden (einmal) | 0,36 und 0,45 (0,36) | 0,5 |
| Wörter im größten Kapitel | 0,011 und 0,011 (0,011) | 0,016 |
| Namen-Erkenner öffnen | 0,40 und 0,41 (0,39) | 0,5 |
| Namen im größten Kapitel erkennen, erster Lauf | 0,074 und 0,073 (0,072) | 0,1 |
| Namen im größten Kapitel erkennen | 0,071 und 0,071 (0,070) | 0,1 |
| Tastendruck im Editor (95. Perzentil) | 0,0003 und 0,0003 (0,0002) | 0,016 |
| Tastendruck mit Namen im Text (95. Perzentil) | 0,0003 und 0,0003 (0,0002) | 0,016 |

Alle übrigen Messpunkte blieben in beiden Durchgängen unter ihren Grenzen. Vor #366 lag "Wörter im größten Kapitel" mit den Zeilen `<!-- datum: … -->` schon ohne #35 bei 0,017 s über der Grenze, weil jeder Kommentar einen zweiten Durchgang über den Text auslöste. Die Daten der Szenen und die Stände kosten die Erkennung rund 0,005 bis 0,009 s: Die Szenen liest Writer nur, wenn der Text einen Kommentar mit `datum` oder `ende` hat, das Datum jeder Marke findet er per binärer Suche, und Alter und Stand rechnet er je Eintrag und Datum nur einmal.

Ein dritter Durchgang auf dem Stand nach dem Nachziehen von `main` (mit #370, Merge `a7cd9d2`) bei Last 15 bis 26 blieb ebenfalls unter allen Grenzen: Reihe laden 0,36 s, Wörter im größten Kapitel 0,011 s, Namen-Erkenner öffnen 0,40 s, Namen erkennen im ersten Lauf und danach je 0,071 s, Tastendruck 0,0002 bis 0,0003 s.

## Satzanfang in neuen Namen (#377)

Seit #377 merkt sich der Namen-Erkenner beim Öffnen neben den gewöhnlichen Wörtern auch, welche großgeschriebenen Wörter die Kapitel mitten im Satz haben und welche zwei davon mit einem Leerzeichen hintereinander stehen, je Paar mit den Kapiteln. Die Erkennung schlägt bei einem Wort am Satzanfang darin nach; der Tastendruck rechnet nichts Neues. Gemessen am 2026-12-22 auf demselben Mac, Release-Bau, Stand `0cbea84` (auf `main` `1d3621e`), drei Durchgänge von `scripts/leistung.sh` bei Last 8, 21 bis 35 und 13 bis 20, während andere Bauten liefen. Je Messpunkt die drei Mediane in Sekunden, dahinter der schnellste einzelne Lauf.

| Messpunkt | Median s | Grenze s |
|---|---|---|
| Namen-Erkenner öffnen | 0,397, 0,440 und 0,409 (0,388) | 0,5 |
| Namen im größten Kapitel erkennen, erster Lauf | 0,073, 0,074 und 0,073 (0,072) | 0,1 |
| Namen im größten Kapitel erkennen | 0,072, 0,073 und 0,072 (0,071) | 0,1 |
| Tastendruck im Editor (95. Perzentil) | 0,0003 in allen drei (0,0002) | 0,016 |
| Tastendruck mit Namen im Text (95. Perzentil) | 0,0002 bis 0,0003 (0,0002) | 0,016 |
| Tastendruck mit neuen Namen im Text (95. Perzentil) | 0,0002 in allen drei (0,0002) | 0,016 |

Alle übrigen Messpunkte blieben in allen drei Durchgängen unter ihren Grenzen. Die 0,440 s beim Öffnen fielen in den Durchgang bei Last 35. Vorher lag das Öffnen bei 0,40 bis 0,41 s und die Erkennung bei 0,071 s (#35); die neue Arbeit fällt in der Messung nicht auf, weil sie nur großgeschriebene Wörter betrifft und dieselben Schlüssel benutzt.

## Blätter sofort nach einer Änderung (#382)

Nach einer Änderung im Almanach oder einer Entscheidung über einen Vorschlag baut Writer den Index ganz neu auf. Bisher warteten Zeitstrahl, Figurenverlauf und Personenregister darauf, auf der Messreihe rund 0,9 s. Nach der Entscheidung des Maintainers vom 2026-12-22 erscheinen sie dann sofort mit den Erwähnungen des letzten Stands und reichen die neuen nach, sobald der Index fertig ist; der Figurenverlauf wartet damit auch beim ersten Öffnen nicht mehr. Die drei Messpunkte "… nach einer Änderung im Almanach" legen dafür eine Figur in den Almanach und messen den ersten Schritt, wie die App ihn zeigt, mit der Grenze der Blätter (0,5 s). "Figurenverlauf beim ersten Öffnen mit Erwähnungen" misst weiter den zweiten, wartenden Schritt.

Gemessen am 2026-12-22 auf demselben Mac, Release-Bau, Stand `0c6afe9` (auf `e291b86`) mit den Änderungen aus #382, ein Durchgang bei Last 9 bis 13. Median in Sekunden, dahinter der schnellste Lauf.

| Messpunkt | Median s | Grenze s |
|---|---|---|
| Zeitstrahl | 0,41 (0,40) | 0,5 |
| Figurenverlauf | 0,41 (0,41) | 0,5 |
| Zeitstrahl nach einer Änderung im Almanach | 0,40 (0,38) | 0,5 |
| Figurenverlauf nach einer Änderung im Almanach | 0,39 (0,38) | 0,5 |
| Personenregister nach einer Änderung im Almanach | 0,43 (0,43) | 0,5 |
| Figurenverlauf beim ersten Öffnen mit Erwähnungen | 0,89 (0,89) | 3 |
| Zeitstrahl (Index im Hintergrund) | 0,43 (0,42) | 0,5 |
| Figurenverlauf (Index im Hintergrund) | 0,43 (0,43) | 0,5 |

Alle übrigen Messpunkte blieben unter ihren Grenzen. Die Prüfung, ob der Index aktuell ist, bildet den Fingerabdruck aus Namen, Regeln und Entscheidungen und vergleicht ihn mit einer Zeile des Index; gegen einen Lauf ohne diese Prüfung ist sie nicht gemessen, Zeitstrahl und Figurenverlauf liegen aber auf dem Stand von vorher (0,40 bis 0,41 s).
