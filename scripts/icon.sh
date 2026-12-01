#!/usr/bin/env bash
# Baut alle Icon-Dateien aus der Vorlage in design/icon/build.py: SVG, Ebenen,
# Icon-Composer-Dokument, AppIcon.icns und Vorschauen. Nur auf dem Mac.
set -euo pipefail

if [ "$#" -gt 0 ]; then
    echo "icon.sh: unbekannte Option $1" >&2
    exit 1
fi

CDPATH='' cd -- "$(dirname -- "$0")/.."
ICON="$PWD/design/icon"

abbruch() {
    echo "icon.sh: $1" >&2
    exit 1
}

command -v python3 >/dev/null 2>&1 ||
    abbruch "python3 fehlt. Installieren: brew install python"
command -v rsvg-convert >/dev/null 2>&1 ||
    abbruch "rsvg-convert fehlt. Installieren: brew install librsvg"
command -v iconutil >/dev/null 2>&1 ||
    abbruch "iconutil fehlt. Das Skript läuft nur auf dem Mac."
command -v xcode-select >/dev/null 2>&1 ||
    abbruch "xcode-select fehlt. Das Skript läuft nur auf dem Mac."
ICTOOL="$(xcode-select -p)/../Applications/Icon Composer.app/Contents/Executables/ictool"
[ -x "$ICTOOL" ] ||
    abbruch "ictool fehlt. Xcode ab Version 26 installieren und mit xcode-select wählen."

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

python3 "$ICON/build.py"

# .icns mit 16, 32, 128, 256 und 512 Punkt, je einfach und doppelt.
# Erst im Temp-Verzeichnis, damit ein Fehler die vorhandene Datei stehen lässt.
mkdir "$TMP/AppIcon.iconset"
for punkt in 16 32 128 256 512; do
    for faktor in 1 2; do
        pixel=$((punkt * faktor))
        zusatz=""
        [ "$faktor" -eq 2 ] && zusatz="@2x"
        rsvg-convert -w "$pixel" -h "$pixel" "$ICON/mac/icon-macos.svg" \
            -o "$TMP/AppIcon.iconset/icon_${punkt}x${punkt}${zusatz}.png"
    done
done
iconutil --convert icns --output "$TMP/AppIcon.icns" "$TMP/AppIcon.iconset"
mv "$TMP/AppIcon.icns" "$ICON/mac/AppIcon.icns"

# Vorschauen: flaches Icon in Größen, Icon-Composer-Dokument hell, dunkel, getönt
rsvg-convert "$ICON/preview-sizes.svg" -o "$ICON/preview-sizes.png"
for aussehen in Default Dark TintedLight; do
    "$ICTOOL" "$ICON/mac/AppIcon.icon" --export-image \
        --output-file "$TMP/$aussehen.png" --platform macOS \
        --rendition "$aussehen" --width 256 --height 256 --scale 1 >/dev/null
    [ -s "$TMP/$aussehen.png" ] || abbruch "ictool hat $aussehen nicht exportiert."
done
cat >"$TMP/montage.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="828" height="296">
<rect width="828" height="296" fill="#808080"/>
<image xlink:href="Default.png" x="20" y="20" width="256" height="256"/>
<image xlink:href="Dark.png" x="286" y="20" width="256" height="256"/>
<image xlink:href="TintedLight.png" x="552" y="20" width="256" height="256"/>
</svg>
SVG
rsvg-convert "$TMP/montage.svg" -o "$ICON/preview-appicon.png"

echo "Fertig: $ICON"
