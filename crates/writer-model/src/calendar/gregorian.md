---
name: Gregorianisch
zaehlung: { erstes_jahr: 1 }
monate:
  - { name: Januar, tage: 31 }
  - { name: Februar, tage: 28 }
  - { name: März, tage: 31 }
  - { name: April, tage: 30 }
  - { name: Mai, tage: 31 }
  - { name: Juni, tage: 30 }
  - { name: Juli, tage: 31 }
  - { name: August, tage: 31 }
  - { name: September, tage: 30 }
  - { name: Oktober, tage: 31 }
  - { name: November, tage: 30 }
  - { name: Dezember, tage: 31 }
schaltregel:
  teilbar:
    - { durch: 4, schalt: true }
    - { durch: 100, schalt: false }
    - { durch: 400, schalt: true }
  tag_am_ende_von_monat: 2
woche:
  tage:
    - { name: Montag }
    - { name: Dienstag }
    - { name: Mittwoch }
    - { name: Donnerstag }
    - { name: Freitag }
    - { name: Samstag }
    - { name: Sonntag }
  anker: { datum: 2026-01-01, tag: Donnerstag }
---

# Gregorianischer Kalender

Der Kalender, mit dem Writer rechnet, wenn `reihe.yml` keinen `kalender` nennt.
