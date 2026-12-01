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

# ictool exportiert auch ein unvollständiges Dokument, deshalb hier prüfen:
# Gruppen und Ebenen-Dateien vorhanden, helles und dunkles Aussehen gesetzt.
python3 - "$ICON/mac/AppIcon.icon" <<'PY' || abbruch "AppIcon.icon ist unvollständig."
import json
import sys
from pathlib import Path

pkg = Path(sys.argv[1])
doc = json.loads((pkg / "icon.json").read_text(encoding="utf-8"))
fehler = []


def aussehen(eintrag, schluessel, ort):
    arten = [s.get("appearance") for s in eintrag.get(schluessel, [])]
    if None not in arten or "dark" not in arten:
        fehler.append(f"{ort}: {schluessel} ohne helles oder dunkles Aussehen")


aussehen(doc, "fill-specializations", "Grund")
ebenen = [e for gruppe in doc.get("groups", []) for e in gruppe.get("layers", [])]
if not ebenen:
    fehler.append("keine Ebenen in groups")
for ebene in ebenen:
    aussehen(ebene, "fill-specializations", ebene["name"])
    aussehen(ebene, "opacity-specializations", ebene["name"])
    if not (pkg / "Assets" / ebene["image-name"]).is_file():
        fehler.append(f"{ebene['name']}: Datei {ebene['image-name']} fehlt")
for meldung in fehler:
    print(meldung, file=sys.stderr)
sys.exit(1 if fehler else 0)
PY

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
