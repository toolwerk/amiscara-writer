#!/usr/bin/env bash
# Prüft die Regeln der Mac-App, die ohne AppKit auskommen (z. B. das Öffnen
# von Reihen über Adressen von außen, die Übergabe der geladenen Reihe an ihr
# neues Fenster, das Sichern eines Kapitels, die
# Statistik, die Schreibmodi, Schnappschüsse, den Vergleich zweier
# Fassungen, das Export-Blatt, die Reihenübersicht, das Umordnen in der Gliederung, die Lage
# der Einträge auf dem Zeitstrahl, den Figurenverlauf, Liste und Formular
# des Almanachs samt der Warteschlange für Sichern und Laden, die Zuordnung beim Import von Dateien, die Fundliste, die
# Einstellungen, das Nachladen ausstehender Erwähnungen, die Notkopien für die Wiederherstellung, auch die ohne Reihe, und
# welche Erkennung von Namen zählt), mit einem
# kleinen Testprogramm.
set -euo pipefail

ROOT="$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

APP="$ROOT/apps/AmiscaraWriter"
OUT="$ROOT/target/app-logic"
mkdir -p "$OUT"
swiftc -swift-version 6 \
    "$APP/AmiscaraWriter/Series/ExternalOpen.swift" \
    "$APP/AmiscaraWriter/Series/SeriesHandover.swift" \
    "$APP/AmiscaraWriter/Series/OutlineSelection.swift" \
    "$APP/AmiscaraWriter/Series/OutlineReorder.swift" \
    "$APP/AmiscaraWriter/Series/StartWindowGate.swift" \
    "$APP/AmiscaraWriter/Series/ChapterSaving.swift" \
    "$APP/AmiscaraWriter/Series/AlmanacRules.swift" \
    "$APP/AmiscaraWriter/Series/SerialWork.swift" \
    "$APP/AmiscaraWriter/Series/ImportRules.swift" \
    "$APP/AmiscaraWriter/Series/WritingStats.swift" \
    "$APP/AmiscaraWriter/Series/WritingLogStore.swift" \
    "$APP/AmiscaraWriter/Editor/WritingMode.swift" \
    "$APP/AmiscaraWriter/Series/Versions.swift" \
    "$APP/AmiscaraWriter/Series/ExportRules.swift" \
    "$APP/AmiscaraWriter/Series/SeriesOverview.swift" \
    "$APP/AmiscaraWriter/Series/RenumberedTimes.swift" \
    "$APP/AmiscaraWriter/Series/Timeline.swift" \
    "$APP/AmiscaraWriter/Series/FigureCourse.swift" \
    "$APP/AmiscaraWriter/Series/FigureRegister.swift" \
    "$APP/AmiscaraWriter/Series/PendingMentions.swift" \
    "$APP/AmiscaraWriter/Series/Recovery.swift" \
    "$APP/AmiscaraWriter/Series/OrphanedTexts.swift" \
    "$APP/AmiscaraWriter/Series/FindingList.swift" \
    "$APP/AmiscaraWriter/Series/NameMarks.swift" \
    "$APP/AmiscaraWriter/Settings/SettingsRules.swift" \
    "$APP/Tests/AppLogic/main.swift" \
    -o "$OUT/app-logic"

"$OUT/app-logic"
