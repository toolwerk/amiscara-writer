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

hinweis="Node installieren (22 ab 22.12, 24 oder ab 26): https://nodejs.org"
abbruch() {
    echo "error: build-editor.sh: $1" >&2
    exit 1
}

command -v node >/dev/null 2>&1 || abbruch "node fehlt. $hinweis"
command -v npm >/dev/null 2>&1 || abbruch "npm fehlt. $hinweis"
ausgabe="$(node --version 2>/dev/null)" || abbruch "node lässt sich nicht ausführen. $hinweis"
version="${ausgabe#v}"

# wie "engines" in editor/package.json: ^22.12.0 || ^24.0.0 || >=26.0.0
major="${version%%.*}"
rest="${version#*.}"
minor="${rest%%.*}"
case "$major.$minor" in
    *[!0-9.]* | .* | *.) abbruch "Node-Version $version nicht erkannt. $hinweis" ;;
esac
passt=false
if [ "$major" -eq 22 ]; then
    [ "$minor" -ge 12 ] && passt=true
elif [ "$major" -eq 24 ] || [ "$major" -ge 26 ]; then
    passt=true
fi
$passt || abbruch "Node $version passt nicht zur Editor-Fläche. $hinweis"

if [ ! -f editor/node_modules/.package-lock.json ] ||
    [ editor/package-lock.json -nt editor/node_modules/.package-lock.json ]; then
    npm --prefix editor ci
fi
npm --prefix editor run build
