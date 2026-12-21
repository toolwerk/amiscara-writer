# Leistung bei großen Reihen

Das Konzept verlangt, dass 8 Bände und über 1 Mio. Zeichen Almanach flüssig bleiben (`docs/konzept.md`, Abschnitt "Nicht-funktionale Ziele"). Dieser Bericht legt fest, was "flüssig" in Zahlen heißt, wie es gemessen wird und was herauskam.

## Was flüssig heißt

Die Grenzen gelten auf einem Mac mit Apple Silicon für den Release-Bau. Eine im Debug gebaute App rechnet den Kern großenteils ohne Optimierung und ist deutlich langsamer.

| Was der Autor tut | Grenze | Grund |
|---|---|---|
| Ein Zeichen tippen | 16 ms | ein Bild bei 60 Bildern je Sekunde |
| Reihe öffnen, Almanach, Zeitstrahl, Figurenverlauf | je 0,5 s | darauf wartet er oft und mitten in der Arbeit |
| Prüflauf und Schnappschuss der Reihe | je 3 s | selten und mit Absicht gestartet |

Das größte Kapitel soll dazu in höchstens 0,1 s im Editor stehen.

## Messreihe und Aufruf

`scripts/leistung.sh` erzeugt die Messreihe unter `target/leistung/reihe`, misst sie und endet mit Fehler, sobald ein Wert über seiner Grenze liegt. Die Reihe ist immer dieselbe, ihr Text ist erfunden:

- 8 Bände mit je 30 Kapiteln, rund 5 Mio. Zeichen Manuskript, in jedem Satz ein Verweis; das größte Kapitel (Band 5, Kapitel 1) hat 400 000 Zeichen,
- 1500 Einträge im Almanach (Figuren mit Verlauf, Orte, Ereignisse) mit zusammen über 1 Mio. Zeichen, untereinander verknüpft.

Jeder Messpunkt läuft fünfmal, es zählt der mittlere Wert (Median). Ein Lauf beim Tippen sind 50 Tastendrücke in der Mitte des größten Kapitels, sein Wert ist das 95. Perzentil: So fällt auch auf, wenn nur jeder zehnte Tastendruck stockt. Die Editor-Fläche läuft dabei ohne Fenster: Gemessen wird, was sie je Taste rechnet, nicht das Zeichnen. "Wörter im größten Kapitel" ist die Wortzählung für die Statistik unter dem Editor.

Die Zeiten schwanken mit der Last des Rechners. Das Skript nennt sie deshalb am Anfang und am Ende, und neben jedem Wert steht der schnellste Lauf. Ein "über" auf einem beschäftigten Rechner ist erst ein Befund, wenn auch der schnellste Lauf über der Grenze liegt.

WERTE

## Was geändert wurde

- **Verweise auflösen.** Der Almanach, der Zeitstrahl und mit ihm Figurenverlauf und Prüflauf gingen für jeden neuen Namen einmal durch alle Einträge. Jetzt entsteht je Laden ein Verzeichnis der Kennungen, Namen und Aliase, in dem jeder Name direkt zu finden ist. Die Regeln in `docs/format.md`, Abschnitt "Verweise", gelten unverändert.
- **Schnappschuss.** Auf dem Mac leerte Writer nach jeder kopierten Datei den Zwischenspeicher der Platte. Jetzt übergibt er jede Datei der Platte und leert den Zwischenspeicher einmal am Ende, mit `fassung.yml`. Erst danach bekommt der Ordner seinen Namen: Eine Fassung in der Liste liegt weiter vollständig auf der Platte.

## Offen

- Almanach, Zeitstrahl, Figurenverlauf und Prüflauf laden jeweils die ganze Reihe neu, und beim Laden liest der Markdown-Parser jedes Kapitel viermal (Werkstatt, Manuskripttext, Szenen, Verweise). Das ist fast die ganze verbleibende Zeit. Wird es dort zu eng, hilft zuerst, das Ergebnis eines Durchgangs weiterzugeben.

### Nach #26

Den Erwähnungsindex gibt es noch nicht. Wenn er steht, kommen zwei Messpunkte dazu: ihn für die ganze Reihe aufbauen und ihn nach dem Sichern eines Kapitels nachziehen, beides im Hintergrund, während die Grenzen oben weiter gelten (#302).
