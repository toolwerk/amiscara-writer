---
name: Reichskalender
zaehlung: { kuerzel: n.A., erstes_jahr: 1 }
monate:
  - { name: Januar, tage: 30 }
  - { name: Februar, tage: 30 }
  - { name: März, tage: 30 }
  - { name: April, tage: 30 }
  - { name: Mai, tage: 30 }
  - { name: Juni, tage: 30 }
  - { name: Juli, tage: 30 }
  - { name: August, tage: 30 }
  - { name: September, tage: 30 }
  - { name: Oktober, tage: 30 }
  - { name: November, tage: 30 }
  - { name: Dezember, tage: 30 }
zusatztage:
  - { name: Reichsabschluss-Tag, nach_monat: 12, anzahl: 5 }
woche:
  tage:
    - { name: Stempeltag, auch: [Montag] }
    - { name: Aktenstag, auch: [Dienstag] }
    - { name: Vermerktag, auch: [Mittwoch] }
    - { name: Bescheidstag, auch: [Donnerstag] }
    - { name: Ablagetag, auch: [Freitag] }
    - { name: Ruhetag, auch: [Samstag, Sonntag] }
  anker: { datum: 2026-01-01, tag: Bescheidstag }
feiertage:
  - { name: Steuertag, monat: 2, tag: letzter }
  - { name: Tag des Antrags, monat: 3, tag: 15 }
  - { name: Erster Mai, monat: 5, tag: 1 }
  - { name: Tag der Beglaubigung, monat: 5, tag: 15 }
  - { name: Stempelfest, monat: 8, tag: 1 }
  - { name: Tintenfreude, monat: 11, tag: 21 }
---

# Kalender: Reichskalender laut Worldbuilding

Quelle: Reichsgeschichte und Zeitlinie, Abschnitt Reichszeitrechnung; Lexikon,
Abschnitt n.A. und Reichsfeiertage.

- 12 Monate zu 30 Tagen, danach fünf Reichsabschluss-Tage, 365 Tage, keine
  Schaltregel (das Worldbuilding nennt keine).
- Sechs-Tage-Woche; `auch` nennt die Entsprechung laut Worldbuilding, damit
  Wochentage aus dem Text verglichen werden können.
- Annahmen dieses Spikes, nicht aus den Quellen: Monatsnamen wie im Text
  (Übersetzungskonvention analog zu den Wochentagen); Wochenanker 1. Januar
  2026 ist ein Bescheidstag, passend zum gregorianischen Donnerstag.
- Datum eines Zusatztags: `3. Reichsabschluss-Tag 2026`.
