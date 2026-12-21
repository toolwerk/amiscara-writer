#!/usr/bin/env bash
# Prüft den Zustand des Almanach-Formulars der Mac-App (AlmanacStore) ohne
# Fenster gegen eine Kopie der Testreihe testdaten/reich: Laden, Feld ändern
# und sichern, abgelehnter Wert, Änderung von außen, Eintrag anlegen, Datei
# entfernt und wieder da. Dazu der Weg des Schreibverlaufs in den Reihenordner
# (WritingLogStore).
# Voraussetzung: scripts/build-ffi.sh wurde ausgeführt.
set -euo pipefail

ROOT="$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

APP="$ROOT/apps/AmiscaraWriter"
GEN="$APP/Generated"
SLICE="$GEN/WriterFFI.xcframework/macos-arm64"
if [[ ! -d "$SLICE" || ! -f "$GEN/writer_ffi.swift" ]]; then
    echo "almanac-store-test.sh: XCFramework fehlt. Zuerst scripts/build-ffi.sh ausführen." >&2
    exit 1
fi

OUT="$ROOT/target/almanac-store"
mkdir -p "$OUT"
swiftc -swift-version 6 -I "$SLICE/Headers" -L "$SLICE" -lwriter_ffi \
    "$GEN/writer_ffi.swift" \
    "$APP/AmiscaraWriter/Series/AlmanacStore.swift" \
    "$APP/AmiscaraWriter/Series/AlmanacRules.swift" \
    "$APP/AmiscaraWriter/Series/SerialWork.swift" \
    "$APP/AmiscaraWriter/Series/SeriesErrorText.swift" \
    "$APP/AmiscaraWriter/Series/FindingList.swift" \
    "$APP/AmiscaraWriter/Series/FindingAnchorBridge.swift" \
    "$APP/AmiscaraWriter/Series/OutlineSelection.swift" \
    "$APP/AmiscaraWriter/Series/OutlineReorder.swift" \
    "$APP/AmiscaraWriter/Series/WritingStats.swift" \
    "$APP/AmiscaraWriter/Series/WritingLogStore.swift" \
    "$APP/AmiscaraWriter/Series/WritingLogFolder.swift" \
    "$APP/Tests/AlmanacStore/main.swift" \
    -o "$OUT/almanac-store"

"$OUT/almanac-store" "$ROOT/testdaten/reich"
