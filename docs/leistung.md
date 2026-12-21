# Leistung bei großen Reihen

Das Konzept verlangt, dass 8 Bände und über 1 Mio. Zeichen Almanach flüssig bleiben (`docs/konzept.md`, Abschnitt "Nicht-funktionale Ziele"). Dieser Bericht legt fest, was "flüssig" in Zahlen heißt, wie es gemessen wird und was herauskam.

## Was flüssig heißt

Die Grenzen gelten auf einem Mac mit Apple Silicon für den Release-Bau. Eine im Debug gebaute App rechnet den Kern großenteils ohne Optimierung und ist deutlich langsamer.

| Was der Autor tut | Grenze | Grund |
|---|---|---|
| Ein Zeichen tippen | 16 ms | ein Bild bei 60 Bildern je Sekunde |
| Reihe öffnen, Almanach, Zeitstrahl, Figurenverlauf | je 0,5 s | darauf wartet er oft und mitten in der Arbeit |
| Prüflauf und Schnappschuss der Reihe | je 3 s | selten und mit Absicht gestartet |

Das größte Kapitel soll dazu in höchstens 0,1 s im Editor stehen, und die Namen des Almanachs darin sollen in höchstens 0,1 s erkannt sein: Das läuft nach einer Tipp-Pause im Hintergrund, die Markierungen kommen also spätestens so viel nach der Pause.

## Messreihe und Aufruf

`scripts/leistung.sh` erzeugt die Messreihe unter `target/leistung/reihe`, misst sie und endet mit Fehler, sobald ein Wert über seiner Grenze liegt. Die Reihe ist immer dieselbe, ihr Text ist erfunden:

- 8 Bände mit je 30 Kapiteln, rund 5 Mio. Zeichen Manuskript, in jedem Satz ein Verweis; das größte Kapitel (Band 5, Kapitel 1) hat 400 000 Zeichen,
- 1500 Einträge im Almanach (Figuren mit Verlauf, Orte, Ereignisse) mit zusammen über 1 Mio. Zeichen, untereinander verknüpft.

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

Seit #28 sucht die Erkennung im Kapitel auch nach neuen Namen, und der Namen-Erkenner liest beim Öffnen, welche Wörter die Reihe gewöhnlich benutzt (alle Kapitel, parallel). Dazu kamen zwei Messpunkte: "Namen-Erkenner öffnen" ist das Öffnen mit Almanach und Wortschatz der ganzen Messreihe, das nach dem Öffnen der Reihe und nach jedem Neuladen des Almanachs im Hintergrund läuft; es gilt die Grenze von 0,5 s wie beim Laden. "Tastendruck mit neuen Namen im Text" tippt wie der Lauf mit Namen, mit zusätzlich einem neuen Namen je Satz (über 1000). Gemessen am 2026-12-21 auf demselben Mac, Release-Bau, Stand `0cd683d` (auf `main` `bbbd957`), bei Last 8 bis 11:

| Messpunkt | Median s | Schnellster s | Grenze s | Ergebnis |
|---|---|---|---|---|
| Reihe laden (einmal) | 0,3551 | 0,3531 | 0,5 | ok |
| Almanach | 0,3684 | 0,3657 | 0,5 | ok |
| Zeitstrahl | 0,4313 | 0,4278 | 0,5 | ok |
| Figurenverlauf | 0,3522 | 0,3511 | 0,5 | ok |
| Prüflauf | 0,7171 | 0,7137 | 3 | ok |
| Wörter im größten Kapitel | 0,0079 | 0,0079 | 0,016 | ok |
| Namen-Erkenner öffnen | 0,3797 | 0,3732 | 0,5 | ok |
| Namen im größten Kapitel erkennen | 0,0589 | 0,0583 | 0,1 | ok |
| Schnappschuss der Reihe | 0,2524 | 0,2415 | 3 | ok |
| Größtes Kapitel in den Editor | 0,0020 | 0,0014 | 0,1 | ok |
| Tastendruck im Editor (95. Perzentil) | 0,0003 | 0,0003 | 0,016 | ok |
| Tastendruck mit Namen im Text (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |
| Tastendruck mit neuen Namen im Text (95. Perzentil) | 0,0002 | 0,0002 | 0,016 | ok |

Die Erkennung im größten Kapitel braucht mit den neuen Namen 0,06 statt 0,035 s, bleibt aber unter 0,1 s; sie läuft nach einer Tipp-Pause im Hintergrund, nicht je Taste. Der Aufwand wächst linear mit der Länge eines Absatzes: Auch ein Kapitel von 4 MB in einem einzigen Absatz mit lauter großgeschriebenen Wörtern braucht rund 0,4 s. Liest der Namen-Erkenner die Kapitel nacheinander statt parallel, braucht sein Öffnen 0,64 s und liegt über der Grenze.

## Was geändert wurde

- **Verweise auflösen.** Der Almanach, der Zeitstrahl und mit ihm Figurenverlauf und Prüflauf gingen für jeden neuen Namen einmal durch alle Einträge. Jetzt entsteht je Laden ein Verzeichnis der Kennungen, Namen und Aliase, in dem jeder Name direkt zu finden ist. Die Regeln in `docs/format.md`, Abschnitt "Verweise", gelten unverändert.
- **Reihe öffnen.** Beim Öffnen lud die App die Reihe zweimal nacheinander: einmal, um den Ordner zu prüfen, und noch einmal im neuen Fenster. Jetzt bekommt das Fenster das Ergebnis der Prüfung (#315), "Reihe laden (einmal)" ist damit die Zeit fürs Öffnen. Nur wenn das Fenster länger als 5 Sekunden auf sich warten lässt, lädt es neu, damit es keinen alten Stand zeigt.
- **Schnappschuss.** Auf dem Mac leerte Writer nach jeder kopierten Datei den Zwischenspeicher der Platte. Jetzt übergibt er jede Datei der Platte und leert den Zwischenspeicher einmal am Ende, mit `fassung.yml`. Erst danach bekommt der Ordner seinen Namen: Eine Fassung in der Liste liegt weiter vollständig auf der Platte.

## Offen

- Zur Grenze von 0,5 s bleibt beim Laden nur ein Viertel Luft. Almanach, Zeitstrahl, Figurenverlauf und Prüflauf laden jeweils die ganze Reihe neu, und beim Laden liest der Markdown-Parser jedes Kapitel viermal (Werkstatt, Manuskripttext, Szenen, Verweise). Das ist fast die ganze verbleibende Zeit. Wird es dort zu eng, hilft zuerst, das Ergebnis eines Durchgangs weiterzugeben.

### Nach #26

Den Erwähnungsindex gibt es im Kern (`docs/format.md`, Abschnitt "Erwähnungen"). Es fehlen noch zwei Messpunkte: ihn für die ganze Reihe aufbauen und ihn nach dem Sichern eines Kapitels nachziehen, beides im Hintergrund, während die Grenzen oben weiter gelten (#302).
