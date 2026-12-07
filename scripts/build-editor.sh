#!/usr/bin/env bash
# Baut die Editor-Fläche nach editor/dist (nicht eingecheckt), für den Bau der
# Mac-App. Installiert die Abhängigkeiten nur, wenn sie fehlen oder älter als
# editor/package-lock.json sind.
# Aufruf: scripts/build-editor.sh
set -euo pipefail

ROOT="$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
# Xcode startet Bauphasen ohne den PATH der Shell; Homebrew liegt dann nicht darin.
export PATH="$PATH:/opt/homebrew/bin:/usr/local/bin"

. scripts/node-pruefung.sh
abbruch() {
    echo "error: build-editor.sh: $1" >&2
    exit 1
}

# Die Ausgabe von node selbst bleibt aus dem Build-Protokoll heraus.
node_pruefen 2>/dev/null || abbruch "$node_fehler"

if [ ! -f editor/node_modules/.package-lock.json ] ||
    [ editor/package-lock.json -nt editor/node_modules/.package-lock.json ]; then
    npm --prefix editor ci
fi
npm --prefix editor run build
