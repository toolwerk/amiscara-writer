# Amiscara Writer - Formatreferenz

Diese Referenz beschreibt die Dateien einer Reihe so, dass ein Autor sie von Hand anlegen kann. Alle Dateien sind reines Markdown oder YAML. Writer liest sie, schreibt aber nichts hinein, was der Autor nicht selbst sieht. Hintergrund und Begriffe stehen in [`konzept.md`](konzept.md), Abschnitt "Datenmodell".

Feldnamen und Werte sind deutsch und ohne Umlaute geschrieben (`ueberarbeitung`, `gegenstaende`). Datumsangaben bleiben Text im Kalender der Reihe, zum Beispiel `1488-04-01`; Writer rechnet erst mit ihnen, wenn der Kalender sie liest.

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
```

Bände liegen nur unter `baende/`, jeder mit einer `band.yml`. Die Reihenfolge der Bände und Kapitel ergibt sich aus den Ordner- und Dateinamen.

## Meldungen

Writer meldet Probleme mit Zeile und, wo es um ein Feld geht, mit dem Feld, zum Beispiel "Zeile 3, Feld `titel`: Pflichtfeld fehlt oder ist leer." Die Zeile zählt in der ganzen Datei, bei Kapiteln und Einträgen also samt der Zeile `---` am Anfang. Bei unlesbarem YAML nennt die Meldung die Zeile des Fehlers; das Feld nennt sie nur, wenn der Fehler im Wert eines Feldes liegt, etwa bei einem Doppelpunkt ohne Anführungszeichen. Ein Tabulator wird in seiner eigenen Zeile gemeldet, ohne Feld. Werte und Feldnamen aus der Datei zeigt eine Meldung höchstens 40 Zeichen lang, ohne Zeilenumbrüche und ohne unsichtbare Zeichen. Zu einer Datei meldet Writer höchstens 100 Fehler und Hinweise, danach einen Hinweis, dass weitere ausgelassen sind.

Ein Byte Order Mark am Anfang einer Datei überliest Writer.

- **Fehler**: Die Datei oder ein Feld ist falsch. Ein falsches Feld bleibt leer. Fehlt ein Pflichtfeld oder ist das YAML nicht lesbar, lädt Writer die Datei nicht. Ausnahme sind Kapitel: Sie bleiben immer offen, auch mit unlesbarem Front Matter.
- **Hinweis**: Etwas fehlt oder ist unbekannt. Writer lädt die Datei trotzdem und rechnet so, als stünde das Feld nicht da.

Fehler sind:

- unlesbares YAML, zum Beispiel ein Wert mit Doppelpunkt und Leerzeichen ohne Anführungszeichen (`randnotiz: Kielwasser: tief` statt `randnotiz: "Kielwasser: tief"`), ein Tabulator in der Einrückung, ein nicht geschlossenes Anführungszeichen oder eine Zeile, die mit `%` beginnt (YAML-Angaben wie `%TAG` werden nicht unterstützt),
- eine oberste Ebene, die nicht aus Feldern der Form `name: wert` besteht,
- ein fehlendes oder leeres Pflichtfeld,
- ein Wert der falschen Art, zum Beispiel eine Liste, wo Text stehen soll, oder `90.000` oder `-3`, wo eine ganze Zahl ab 0 ohne Punkt, Komma und Vorzeichen stehen soll (`90000`); ein Pflichtfeld oder empfohlenes Feld mit Wert der falschen Art meldet nur diesen Fehler, nicht zusätzlich "fehlt",
- ein Feld, das doppelt steht (es gilt das erste),
- ein Verweis mit `*` auf einen Anker (wird nicht unterstützt, der Wert bleibt leer); ein Anker mit `&` allein ist erlaubt und wird übergangen,
- ein `kalender`, der aus dem Reihenordner führen könnte: `/` oder `~` am Anfang, `..`, `\`, `:` oder unsichtbare Zeichen (der Wert bleibt leer),
- bei Almanach-Einträgen ein `typ`, der nicht zum Ordner passt (es gilt der Ordner).

Hinweise sind:

- ein unbekanntes Feld in `reihe.yml` und `band.yml` (in Kapiteln und Einträgen bleiben eigene Felder ohne Meldung erhalten),
- ein unbekannter Wert in Feldern mit fester Auswahl,
- eine Lücke: ein empfohlenes Feld fehlt.

Eine Zahl in einem Textfeld gilt als Text, so wie sie geschrieben ist (`kapitel: 9.5`). Wo eine Liste erwartet wird, darf auch ein einzelner Text stehen. Wahrheitswerte sind nur `true` und `false`.

## reihe.yml

```yaml
titel: Die Chroniken von Muschelhafen
sprache: de
kalender: almanach/zeit/kalender.md
typografie:
  anfuehrungszeichen: deutsch
  gedankenstrich: halbgeviert
```

| Feld | Pflicht | Inhalt | Ohne Angabe |
|---|---|---|---|
| `titel` | ja | Titel der Reihe | Fehler |
| `sprache` | nein | Sprachkennung, zum Beispiel `de` oder `de-AT` | `de` |
| `kalender` | nein | Pfad zur Kalenderdatei, relativ zum Reihenordner und in ihm, zum Beispiel `almanach/zeit/kalender.md`; Leerraum am Rand fällt weg | gregorianischer Kalender |
| `typografie` | nein | Regeln des Editors, siehe unten | alles `aus` |

`typografie` hat zwei Felder. Ein unbekannter Wert ergibt einen Hinweis, dann gilt `aus`.

| Feld | Werte | Ohne Angabe |
|---|---|---|
| `anfuehrungszeichen` | `deutsch` („…“ und ‚…‘), `franzoesisch` (»…« und ›…‹), `schweizerisch` («…» und ‹…›), `aus` | `aus` |
| `gedankenstrich` | `halbgeviert` (Halbgeviertstrich), `geviert` (Geviertstrich), `aus` | `aus` |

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
| `ziel_woerter` | nein | Ziel-Umfang als ganze Zahl ab 0 |

## Kapitel

Ein Kapitel ist eine Markdown-Datei unter `manuskript/`. Das Front Matter steht zwischen zwei Zeilen `---` am Anfang. Es ist ganz freiwillig: Ein Kapitel ohne Front Matter ist gültig.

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

Alle anderen Felder (`tags`, `date`, `status` und eigene) bleiben erhalten und werden ohne Meldung übergangen. Der Stand heißt `stand` und nicht `status`, damit ein vorhandenes `status` nicht anders gelesen wird. Angaben je Szene folgen mit den Szenen.

## Almanach-Einträge

Ein Eintrag ist eine Markdown-Datei im Ordner seines Typs. Der Dateiname ohne `.md` ist die Kennung des Eintrags und innerhalb des Typs eindeutig. Unter dem Front Matter steht die Prosa zum Eintrag.

```markdown
---
name: Merle Fanholt
aliase: [Merle, die Fanholt]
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
| `stand` | nein | `entwurf`, `importiert` oder `fertig`; ein anderer Wert ergibt einen Hinweis |
| `quelle` | nein | Liste, wo der Eintrag erzählt oder erwähnt wird |
| `kategorie` | nein | Text |
| `modul` | nein | Themenmodul, zu dem der Eintrag gehört |
| `typ_pruefen` | nein | `true`, wenn der Typ noch zu prüfen ist, etwa nach einem Import; ohne Angabe `false` |
| `typ` | nein | Typ des Eintrags; muss zum Ordner passen, sonst Fehler |

Andere Felder bleiben erhalten und werden ohne Meldung übergangen.

### Typen und ihre Felder

Alle Felder sind Text, außer `beteiligte` (Liste).

| Typ | `typ` | Ordner | Weitere Felder | Empfohlen |
|---|---|---|---|---|
| Figur | `figur` | `figuren/` | `rolle`, `art`, `beruf`, `wohnort`, `herkunft`, `geburtsname`, `geburt`, `tod`, `alter_angabe` | `art`, `beruf`, `geburt` |
| Ort | `ort` | `orte/` | `art`, `liegt_in` | |
| Gegenstand | `gegenstand` | `gegenstaende/` | `art` | |
| Gruppe | `gruppe` | `gruppen/` | `sitz` | |
| Begriff | `begriff` | `lexikon/` | keine | |
| Ereignis | `ereignis` | `ereignisse/` | `datum`, `ende`, `ort`, `beteiligte` | |
| Regel | `regel` | `regeln/` | `gilt_ab` | |
| Strang | `strang` | `straenge/` | keine | |

Pflicht ist bei allen Typen nur `name`. Fehlt ein empfohlenes Feld, meldet Writer eine Lücke als Hinweis und lädt den Eintrag trotzdem. `alter_angabe` hält ein erzähltes Alter fest, solange es kein Geburtsdatum gibt. Zustände über die Zeit und weitere Abschnitte im Text der Einträge folgen mit dem Almanach.
