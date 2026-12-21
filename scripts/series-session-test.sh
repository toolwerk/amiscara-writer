#!/usr/bin/env bash
# Prüft die geöffnete Reihe der Mac-App (SeriesSession) ohne Fenster gegen eine
# Kopie der Testreihe testdaten/reich: Umordnen, Verschieben in einen anderen
# Band und beides zurück, mit den Zeiten in "Zuletzt bearbeitet" und auf der
# Karte des Bandes, und dass die Karteikarte des offenen Kapitels dabei bleibt.
# Voraussetzung: scripts/build-ffi.sh wurde ausgeführt.
set -euo pipefail

ROOT="$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

APP="$ROOT/apps/AmiscaraWriter"
GEN="$APP/Generated"
SLICE="$GEN/WriterFFI.xcframework/macos-arm64"
if [[ ! -d "$SLICE" || ! -f "$GEN/writer_ffi.swift" ]]; then
    echo "series-session-test.sh: XCFramework fehlt. Zuerst scripts/build-ffi.sh ausführen." >&2
    exit 1
fi

OUT="$ROOT/target/series-session"
mkdir -p "$OUT"
# Der Modulname der App, weil SeriesSession Funktionen des Kerns damit anspricht.
swiftc -swift-version 6 -module-name AmiscaraWriter -I "$SLICE/Headers" -L "$SLICE" -lwriter_ffi \
    "$GEN/writer_ffi.swift" \
    "$APP"/AmiscaraWriter/Series/*.swift \
    "$APP/AmiscaraWriter/Settings/SettingsRules.swift" \
    "$APP/AmiscaraWriter/Editor/EditorSchemeHandler.swift" \
    "$APP/AmiscaraWriter/Editor/EditorWebView.swift" \
    "$APP/AmiscaraWriter/Editor/WritingMode.swift" \
    "$APP/Tests/SeriesSession/main.swift" \
    -o "$OUT/series-session"

"$OUT/series-session" "$ROOT/testdaten/reich"
