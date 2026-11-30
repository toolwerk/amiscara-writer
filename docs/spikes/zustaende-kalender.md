# Spike: Zustände und Weltkalender

Issue #1, Meilenstein M0 Spikes. Bezug: `docs/konzept.md`, Abschnitt "Der Kernbegriff: Zustand über Zeit"; `docs/umsetzungsplan.md`, M0 und M4.

Frage: Lässt sich ein Verlauf von Hand pflegen, aus dem Writer "Stand zum Datum" und Alter rechnet, und trägt ein frei definierter Kalender die Zeitrechnung des Reichs? Geprüft mit den Figuren und Manuskripten des Heiligen Formularischen Reichs.

**Ergebnis in einem Satz:** Ja, mit zwei Ergänzungen an der Syntax (Altersangaben als eigene Form, Bandbezug als Anker); der Bestand des Reichs rechnet gregorianisch, und das Werkzeug findet echte Widersprüche, die der Autor entscheiden muss.

## Aufbau

Prototyp in `spikes/zustaende-kalender/` (eigenständiges Rust-Projekt, Edition 2024, nicht Teil des späteren Workspace):

| Datei | Inhalt |
|---|---|
| `src/kalender.rs` | Kalenderdefinition, Tageszahl, Datum mit Genauigkeit, Wochentag, Alter, Abstand, Feiertage |
| `src/verlauf.rs` | Reihe (Erzählzeiträume), Verlauf in Variante A und B, Stand zum Datum, Alter mit Abgleich der Altersangaben |
| `src/wochentage.rs` | Prüfung von Wochentagsangaben in Manuskripten |
| `src/main.rs` | Kommandozeile: `stand`, `alter`, `abstand`, `wochentage`, `pruefen` |
| `tests/stichproben.rs` | Stichproben dieses Berichts als Tests |
| `daten/` | zwei Kalender, Reihe, acht Figuren je in Variante A und B |

Aufrufe im Spike-Ordner:

```
cargo test
cargo run -- stand hildegunde 2024-07
cargo run -- alter bernadette "Band 4"
cargo run -- abstand "Ende Band 1" "Band 2" --kalender daten/kalender-reich.md
cargo run -- wochentage ~/dev/Bücher/heiliges-formularisches-reich/buecher/*/manuskript
cargo run -- pruefen --figuren daten/figuren/b
```

## Datenlage

Quellen, nur gelesen: Vault `03 Bereiche/HFR Buchreihe/` (Figuren, Figuren-CSV, Lexikon, Reichsgeschichte und Zeitlinie, Alltag und Mode, Religion, Projektübersicht, Szenenraster, Buchprogramm, Konsistenz-Check Buch 1 zu Buch 2) und die Manuskripte im Buch-Repo.

- **Figuren:** Von 49 Figuren der Figuren-CSV hat genau eine ein volles Geburtsdatum (Bernadette). Bei 17 steht im Feld Alter irgendeine Jahreszahl, 19 haben eine Zahl ohne Bezugsjahr (15 nur die Zahl, 4 mit erläuterndem Text), 13 gar kein Alter. Hildegunde hat Lebensjahre nur in der Überschrift in Figuren.md. Die Figurendateien enthalten keine Verlauf-Zeilen.
- **Abgeleitet:** acht Figuren in `daten/figuren/a` und `daten/figuren/b`, gemischt nach Genauigkeit: voller Tag (Bernadette), Jahr (Zinnober, Hildegunde), Monat (Tod Hildegunde), "um" (Finn, Adalbert, Fafnir), nur Alter ohne Bezug (Finn, Simplicius, Adalbert, Fafnir, Brunhilde). Je Zeile nur Datum, Aussage, kurzer Wert und Quellenverweis. Wo die Quelle keinen Bezug für ein Alter nennt, ist der erste Auftritt angenommen und als Kommentar vermerkt.
- **Erzählzeiträume:** Kein Band hat einen maschinenlesbaren Zeitraum; `buch.yml` kennt nur Band, Titel, Status und Gestaltung. `daten/reihe.md` legt Beginn und Ende aus der Planung fest (Bände 1 bis 7, ohne V9 mit seinen drei Zeitebenen).

## Syntax: Vergleich Variante A und B

Variante A, eine Zeile je Aussage im Abschnitt `## Verlauf`:

```
- ab 1996 bis 2024-07 | pflegt | Mutter Hildegunde | Figuren.md, Familie
```

Variante B, Tabelle:

```
| ab | bis | Aussage | Wert | Quelle |
|---|---|---|---|---|
| 1996 | 2024-07 | pflegt | Mutter Hildegunde | Figuren.md, Familie |
```

Beide werden mit beiden Kalendern ohne Meldung gelesen und ergeben dieselben Einträge (Test `beide_varianten_ohne_meldung_und_gleich`). Unlesbare Zeilen werden mit Datei und Zeile gemeldet, das Lesen geht weiter; gleiche Aussage mit gleichem `ab` ist ein Widerspruch (Test `unlesbare_zeile_und_widerspruch_werden_gemeldet`).

| Gesichtspunkt | A (Zeile) | B (Tabelle) |
|---|---|---|
| Von Hand schreiben | eine Zeile, kein Ausrichten | Spalten zählen, leere `bis`-Zelle nötig |
| Lesen im Rohtext | gut, auch mit langer Quelle | breit, Quelle bricht um |
| Lesen gerendert | Liste | übersichtliche Tabelle |
| Änderungen im Diff | eine Zeile je Aussage | ebenso, aber Ausrichtung verrutscht |
| Kommentare dazwischen | möglich | unterbrechen die Tabelle |
| Fehleranfälligkeit | fehlendes `ab` sofort sichtbar | vertauschte Spalten unauffällig |

Datumsformen, beide Varianten: `JJJJ`, `JJJJ-MM`, `JJJJ-MM-TT`, `7. Mai 1991`, `Mai 1991`, Vorsatz `um` (eine Einheit nach beiden Seiten), `Band <n>` (Beginn laut Reihe) und `Ende Band <n>`.

Zwei Befunde aus der Arbeit mit den Daten:

1. **Altersangaben sind keine Zustände.** "35 in Band 1" gilt nicht ab Band 1 weiter. Der Prototyp behandelt die Aussage `Alter` deshalb gesondert: Sie fließt nicht in den Stand, sondern in die Ableitung der Geburt und den Abgleich. Die Syntax sollte das sichtbar machen, etwa `am Band 1 | Alter | 35`.
2. **Bandbezug braucht einen Anker.** Ist Band 1 nur als "Mai 2026" bekannt, wäre "ab Band 1" zum Zeitpunkt "Band 1" immer unsicher. Der Prototyp führt `Band <n>` als Anker: Gleiche Anker gelten als derselbe Zeitpunkt.

## Beide Kalender

Beide Kalender stehen in derselben Form im Front Matter (`daten/kalender-gregorianisch.md`, `daten/kalender-reich.md`): Jahreszählung (`kuerzel`, `erstes_jahr`), Monate mit Tagen, Zusatztage außerhalb der Monate (`nach_monat`, `anzahl`), Schaltregel als Teilbarkeitsliste mit dem Monat, der den Schalttag am Ende bekommt, Woche mit Anker und Entsprechungen (`auch`), Feiertage als "Tag n von Monat m" oder "letzter Tag von Monat m".

| | Gregorianisch n.A. | Reichskalender |
|---|---|---|
| Monate | 12, 28 bis 31 Tage | 12 zu 30 Tagen |
| Zusatztage | keine | 5 Reichsabschluss-Tage nach Monat 12 |
| Schaltregel | 4 ja, 100 nein, 400 ja, Monat 2 | keine (Worldbuilding nennt keine) |
| Woche | 7 Tage, Anker 1. Januar 2026 Donnerstag | 6 Tage, Anker 1. Januar 2026 Bescheidstag (Annahme) |
| Monatsnamen | Januar bis Dezember | wie im Text (Annahme, Übersetzungskonvention) |
| Feiertage | Steuertag, Tag des Antrags, Erster Mai, Tag der Beglaubigung, Stempelfest, Tintenfreude | dieselben Regeln |

Annahmen, die nicht aus den Quellen stammen: der Wochenanker des Reichskalenders und seine Monatsnamen. Beide rechnen Alter, Abstände, Wochentage und Feiertage; ungültige Daten (31. Mai im Reichskalender, 29. Februar 2027, Jahr 0) ergeben einen Fehler mit Grund. Nicht abbildbar sind bisher: Feiertage ohne festen Tag (Aktenosten, Reichsweihnachten über drei Tage, Brückentag), Tageszeiten und die Umrechnung zu anderen Zählungen (n.S., n.W.).

YAML-Bibliothek: `serde_yaml_ng`. Mit `serde` und `deny_unknown_fields` meldet sie Tippfehler in einer von Hand geschriebenen Definition mit Zeile und Feldname, ohne eigenen Code für die Zuordnung; im Amiscara-Umfeld ist sie bereits im Einsatz. Nachteil: Sie hängt an `unsafe-libyaml`. Die reinen Rust-Bibliotheken der Familie verlangen eine Zuordnung von Hand. Die Wahl für den Kern trifft #8 zusammen mit dem Front Matter; die Definition selbst hängt nicht an der Bibliothek.

## Wochentage über die Manuskripte

`wochentage` über alle acht Manuskriptordner (86 Dateien), Muster `Wochentag, [den] T. Monat [JJJJ]`. Front Matter und Werkstatt-Abschnitte zählen nicht zum Text.

| | Gregorianisch | Reichskalender |
|---|---|---|
| Angaben mit Jahr | 16 | 16 |
| davon passend | 16 | 2 |
| davon abweichend | 0 | 14 |
| ungültiges Datum | 0 | 0 |
| ohne Jahr, nur gezählt | 3 | 3 |
| in Werkstatt-Abschnitten, nur gezählt | 20 | 20 |

Die Angaben stammen aus Band 2 und Band 3. Alle 16 passen zum gregorianischen Kalender, im Reichskalender passen nur zwei, und das zufällig. Das deckt sich mit der Festlegung im Lexikon, dass die Erzählung vertraute Wochentagsnamen als Übersetzung verwendet; ihre Tage folgen aber auch dem gregorianischen Kalender, nicht dem Reichskalender. Der im Plan vermutete 31. eines Monats kommt in den Manuskripten nicht vor; der einzige Fund im Vault ist das reale Datum einer Korrekturnotiz. Eine Angabe mit Zahlendatum steht nur in einem Werkstatt-Abschnitt und fällt nicht unter das Muster.

## Stichproben

Erwartungswerte von Hand gerechnet, bevor der Test lief; alle Tests sind grün (`cargo test`). Kalender gregorianisch, wo nicht anders genannt. Bandbezüge laut `daten/reihe.md`.

### Alter

| Nr | Abfrage | Grundlage | Erwartung | Ergebnis |
|---|---|---|---|---|
| A1 | Bernadette, Band 1 (Mai 2026) | geboren 7. Mai 1991 | 34 bis 35 | 34 bis 35 |
| A2 | Bernadette, 1. Juni 2026 | wie A1 | 35 | 35 |
| A3 | Bernadette, Band 4 (Januar 2029) | wie A1 | 37 | 37 |
| A4 | Bernadette, Band 6 (Mai 2030) | wie A1 | 38 bis 39 | 38 bis 39 |
| A5 | Zinnober, Band 2 (April 2027) | geboren 1989 | 37 bis 38 | 37 bis 38 |
| A6 | Hildegunde, Juli 2024 (Tod) | geboren 1939 | 84 bis 85 | 84 bis 85 |
| A7 | Finn, Band 3 (Oktober 2027) | 24 in Band 2, Geburt 2. April 2002 bis 30. April 2003 | 24 bis 25 | 24 bis 25 |
| A8 | Fafnir, Band 6 | 800 in Band 1, Geburt 2. Mai 1225 bis 31. Mai 1226 | 803 bis 805 | 803 bis 805 |
| A9 | Adalbert, Band 3 | 88 in Band 1, Geburt 2. Mai 1937 bis 31. Mai 1938 | 89 bis 90 | 89 bis 90 |
| A10 | Bernadette, Altersangaben gegen Geburt | 35 in Band 1, 38 in Band 4, 35 in Band 6 | passt, Widerspruch, Widerspruch | passt, Widerspruch, Widerspruch |
| A11 | Brunhilde, Band 6 | 2 in 1973, 23 in 1996, 53 in Band 2, 51 in Band 6 | Widerspruch, kein Alter | Widerspruch, kein Alter |
| A1 R | Bernadette, Band 1, Reichskalender | wie A1 | 34 bis 35 | 34 bis 35 |
| A3 R | Bernadette, Band 4, Reichskalender | wie A1 | 37 | 37 |
| A8 R | Fafnir, Band 6, Reichskalender | wie A8 | 803 bis 805 | 803 bis 805 |

Ein Schalttag-Geburtstag zählt im Nichtschaltjahr am Folgetag (Einheitstest mit 29. Februar 2000).

### Stand zum Datum

"unsicher" heißt: Der Zeitpunkt fällt in die Unschärfe eines Beginns oder Endes. Hat der jüngste Eintrag vielleicht noch nicht begonnen, erscheint der vorige ebenfalls als unsicher.

| Nr | Abfrage | Erwartung | Ergebnis |
|---|---|---|---|
| S1 | Hildegunde, Juni 2024 | Status pensioniert, kein Beruf | wie erwartet |
| S2 | Hildegunde, Juli 2024 | Status pensioniert oder verstorben, beide unsicher | wie erwartet |
| S3 | Hildegunde, 1. August 2024 | Status verstorben, sicher | wie erwartet |
| S4 | Brunhilde, 15. Juni 2024 | pflegt Mutter, sicher | wie erwartet |
| S5 | Brunhilde, 15. Juli 2024 | pflegt Mutter, unsicher | wie erwartet |
| S6 | Brunhilde, 1. Januar 2025 | pflegt nicht mehr | wie erwartet |
| S7 | Bernadette, Band 1 | Beruf Prüferin im Außendienst-Probedienst, Magielizenz Klasse A, sicher | wie erwartet |
| S8 | Bernadette, Band 2 | Beruf Reichsfinanzamt, fest angestellt | wie erwartet |
| S9 | Finn, Dezember 2026 | Antrag gestellt, sicher; sonst nichts | wie erwartet |
| S10 | Finn, 15. August 2026 | Antrag gestellt, unsicher | wie erwartet |
| S11 | Zinnober, 2015 | Ausbildung, sicher; keine Lizenz | wie erwartet |
| S12 | Zinnober, 2018 | Ausbildung und Lizenz, beide unsicher | wie erwartet |
| S13 | Adalbert, 1990 | Aufstehzeit, kein Amt | wie erwartet |
| S14 | Fafnir, Band 1 | Versicherung keine | wie erwartet |

### Abstände zwischen Bänden

Tage als kleinster und größter Wert, weil die Bandgrenzen nur auf den Monat genau bekannt sind.

| Nr | Abstand | Quelle sagt | Erwartung gregorianisch | Ergebnis | Reichskalender |
|---|---|---|---|---|---|
| B1 | Ende Band 1 bis Band 2 | zehn Monate (Buchprogramm, Konsistenz-Check); rund sechs Monate (Szenenraster Buch 1) | 275 bis 333 | 275 bis 333 | 276 bis 334 |
| B2 | Ende Band 2 bis Band 3 | sechs Monate (Szenenraster Buch 3) | 154 bis 213 | 154 bis 213 | 151 bis 209 |
| B3 | Ende Band 3 bis Band 4 | sechs bis neun Monate (Szenenraster Buch 4) | 154 bis 214 | 154 bis 214 | 156 bis 214 |
| B4 | Band 1 bis Band 6 | vier Jahre (Szenenraster Buch 6) | 1431 bis 1491 | 1431 bis 1491 | 1431 bis 1489 |

Zehn Monate (etwa 304 Tage) liegen in B1, sechs Monate (etwa 182) nicht. In B3 passen sechs Monate, neun Monate (etwa 274) nicht. B2 und B4 passen.

## Widersprüche im Bestand

Das Werkzeug glättet nichts; die Daten stehen wie in den Quellen.

1. **Bernadette, Band 4:** Figuren.md nennt 38, aus dem Geburtsdatum folgt 37, weil Band 4 vor ihrem Geburtstag im Mai endet.
2. **Bernadette, Band 6:** Das Szenenraster nennt 35, aus dem Geburtsdatum folgen 38 bis 39.
3. **Brunhilde:** Die vier Altersangaben ergeben keine gemeinsame Geburt. 23 in 1996 und 53 in Band 2 passen zusammen (Geburt 1973), 2 in 1973 verlangt 1970 bis 1971, 51 in Band 6 verlangt 1978 bis 1979. Dazu: 34 Dienstjahre in Band 2 setzen einen Dienstbeginn um 1993 voraus, der Eingangstest liegt aber 1996.
4. **Hildegunde:** Beruf 1958 bis 1996 sind 38 Jahre, Figuren.md nennt 41 Berufsjahre.
5. **Abstand Band 1 zu Band 2:** zehn Monate gegen rund sechs Monate (B1).
6. **Welt-Timeline im Buchprogramm:** Band 4 als 2027/28 und Band 5 als 2028, die Szenenraster legen beide in 2029.
7. **Band 6:** Szenenraster Mai 2030, die Monatsangaben mit Jahr im Manuskript liegen gehäuft in September bis November 2030.

## Empfehlung zur Syntax

**Verlauf:** Variante A als Schreibform, Writer zeigt sie gerendert als Tabelle. Sie ist von Hand schneller und robuster, und die Tabelle ist nur eine Ansicht davon.

```
## Verlauf

- ab 7. Mai 1991 | geboren | Aktenberg | Figuren.md, Alter
- ab Band 1 | Beruf | Reichsfinanzprüferin | Figuren.md, Beruf
- ab 1996 bis 2024-07 | pflegt | Mutter Hildegunde | Figuren.md, Familie
- am Band 4 | Alter | 38 | Figuren.md, Alter
```

- `ab <Datum> [bis <Datum>]` für Zustände, `am <Datum>` für Angaben zu einem Zeitpunkt (Alter, Ereignis). `bis` ist eingeschlossen.
- Daten mit Genauigkeit: Tag, Monat, Jahr, Vorsatz `um`; dazu `Band <n>` und `Ende Band <n>` als Anker.
- Eine Aussage gilt bis zum nächsten Eintrag derselben Aussage oder bis `bis`.
- `Quelle` als Verweis (Datei und Abschnitt oder Band und Kapitel), optional.
- Writer meldet: unlesbare Zeilen, gleiche Aussage mit gleichem Beginn (verglichen nach aufgelöstem Datum, also auch `Band 2` gegen `April 2027`), Altersangaben, die nicht zur Geburt passen oder vor ihr liegen.
- `um` bei einem Monat reicht bis in den Nachbarmonat; Zusatztage dazwischen zählen mit.

**Kalender:** die Definitionsform dieses Spikes im Front Matter einer Kalenderdatei, wie in `daten/`. Ergänzen: Feiertage ohne festen Tag (Regel oder Liste je Jahr), mehrtägige Feiertage und Umrechnung zwischen Zählungen.

## Folgen

- **#31 (Weltkalender):** Definitionsform, Tageszahl-Modell, Zeitraum mit Genauigkeit und Anker, Fehler statt Absturz übernehmen. Der Prototyp summiert Jahreslängen in einer Schleife und begrenzt deshalb Jahre auf 100.000 sowie Monate und Zusatztage-Blöcke auf je 1.000, damit ein Tippfehler wie `20260101` oder eine überladene Definition nicht minutenlang rechnet; für den Kern eine Tabelle oder Formel und eine bewusst gewählte Grenze. Fällt ein Stichtag in die Unschärfe der Geburt, beginnt die Altersspanne bei 0.
- **#32 (Verlauf):** Variante A mit der Form `am`. Regel für den Stand wie im Prototyp, Markierung "unsicher" samt Vorgänger, Abgleich der Altersangaben. Offen: Aussagen mit mehreren gleichzeitigen Werten (Wissen, Besitz).
- **#8 (Schema):** `band.yml` braucht Beginn und Ende des Erzählzeitraums, `reihe.yml` einen Verweis auf den Kalender. Die Zuordnung in `daten/reihe.md` ist ein Vorschlag dafür.
- **#4 (Import):** leitet dieselben Figuren ab. Weichen beide Ableitungen ab, führt #8 sie zusammen; die Altersangaben ohne Bezug brauchen dort dieselbe Annahme oder eine Rückfrage.

## Fragen an den Autor

1. **Welcher Kalender ist Kanon?** Der Text zählt durchgehend gregorianisch (16 von 16 Wochentagsangaben). Empfehlung: gregorianisch mit n.A. als Kalender der Erzählung, der Reichskalender mit 30-Tage-Monaten und Sechs-Tage-Woche als historische Kanzlei-Zählung, wie es das Lexikon für die Wochentagsnamen schon festlegt. Andernfalls müssten 14 Wochentagsangaben geändert werden.
2. Bernadette in Band 4 und Band 6: Gilt das Geburtsdatum, und die Altersangaben werden nachgezogen?
3. Brunhilde: Welches Geburtsjahr gilt (die Angaben deuten auf 1973), und wie passen 34 Dienstjahre zum Eingangstest 1996?
4. Hildegunde: 41 Berufsjahre oder Beruf ab 1955?
5. Abstand Band 1 zu Band 2: zehn oder sechs Monate?
6. Welt-Timeline im Buchprogramm: Bände 4 und 5 auf 2029 ziehen?
7. Band 6: Beginnt die Handlung im Mai 2030 oder im Herbst 2030?
8. Bezugsjahr der Altersangaben ohne Jahr (Finn, Simplicius, Adalbert, Fafnir, Brunhilde, Zinnober): erster Auftritt, wie hier angenommen?

Konzept und Umsetzungsplan bleiben unverändert; die Folgen gehen in #31, #32, #8 und #4 ein.
