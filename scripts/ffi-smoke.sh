#!/usr/bin/env bash
# Probelauf der Swift-Anbindung: lädt die Testreihe testdaten/reich aus Swift.
# Voraussetzung: scripts/build-ffi.sh wurde ausgeführt.
set -euo pipefail

ROOT="$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

GEN="$ROOT/apps/AmiscaraWriter/Generated"
SLICE="$GEN/WriterFFI.xcframework/macos-arm64"
if [[ ! -d "$SLICE" || ! -f "$GEN/writer_ffi.swift" ]]; then
    echo "ffi-smoke.sh: XCFramework fehlt. Zuerst scripts/build-ffi.sh ausführen." >&2
    exit 1
fi

OUT="$ROOT/target/ffi-smoke"
mkdir -p "$OUT"
swiftc -O -swift-version 6 -I "$SLICE/Headers" -L "$SLICE" -lwriter_ffi \
    "$GEN/writer_ffi.swift" "$ROOT/apps/AmiscaraWriter/Tests/FFISmoke/main.swift" \
    -o "$OUT/ffi-smoke"

RESULT="$("$OUT/ffi-smoke" "$ROOT/testdaten/reich")"
echo "$RESULT"

EXPECTED="writer-ffi ok: 3 Bände, 6 Kapitel, 9 Szenen"
if [[ "$RESULT" != "$EXPECTED" ]]; then
    echo "ffi-smoke.sh: erwartet \"$EXPECTED\"." >&2
    exit 1
fi
