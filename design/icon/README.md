# App-Icon

Das Logo zeigt eine Federspitze mit geschriebener Linie. Den Aufbau teilt es mit der Amiscara-Familie: drei gestaffelte Glasfenster in Petrol, oben rechts ein oranger Punkt. Gewählt am 2026-12-01 aus vier Entwürfen.

## Erzeugen

```bash
scripts/icon.sh
```

Voraussetzungen: ein Mac mit `python3`, `rsvg-convert` (`brew install librsvg`), `iconutil` (Teil von macOS) und Xcode ab Version 26 (liefert `ictool` im Icon Composer). Fehlt etwas, nennt das Skript es. Ein Netzzugang ist nicht nötig. Das Skript ist nicht Teil von `scripts/check.sh`.

Die SVG- und JSON-Dateien sind deterministisch, ein zweiter Lauf ändert sie nicht. Die PNG- und `.icns`-Dateien können je nach Version der Werkzeuge abweichen.

## Ausgaben

| Pfad | Inhalt | Verwendung |
|---|---|---|
| `icon.svg`, `icon-hell.svg` | Vorlage als Vektor, dunkle und helle Fassung, Fläche 960 von 1024 | Logo in Doku und Oberfläche |
| `mac/AppIcon.icon` | Icon-Composer-Dokument mit hellem und dunklem Aussehen, getönt leitet das System ab | Mac-App (#11): `sources` und `ASSETCATALOG_COMPILER_APPICON_NAME` in `project.yml` |
| `mac/AppIcon.icns` | Icon-Datei mit 16, 32, 128, 256 und 512 Punkt, je einfach und doppelt, dunkle Fassung | Stellen, die eine fertige Icon-Datei brauchen |
| `mac/icon-macos.svg` | Vorlage der `.icns`, Fläche 824 von 1024 nach dem Raster für Mac-Icons | Quelle für `AppIcon.icns` |
| `layers/` | die fünf Ebenen als SVG (weiß, transparent) | gleich wie in `AppIcon.icon/Assets` |
| `preview-sizes.png` | flaches Icon in 16 bis 256 Pixel, hell und dunkel | Ansicht |
| `preview-appicon.png` | `AppIcon.icon` hell, dunkel und getönt | Ansicht |

## Farben

| Rolle | Hell | Dunkel |
|---|---|---|
| Grund (Verlauf) | `#E6F4F3` bis `#BFE3E0` | `#0D2B2C` bis `#051516` |
| Fenster hinten | `#0C6B66`, 30 % | `#3AA6A0`, 22 % |
| Fenster Mitte | `#3AA6A0`, 45 % | `#3AA6A0`, 34 % |
| Fenster vorn | `#0C6B66`, 92 % | `#1F8C86`, 92 % |
| Federspitze und Linie | `#FFFFFF` | `#F2FBFA` |
| Punkt | `#FF9500` | `#FF9F0A` |

## Ändern

Die Quelle ist `build.py`, alle anderen Dateien in diesem Ordner außer dieser Beschreibung sind erzeugt. Wer das Icon in Icon Composer oder in einer SVG-Datei anpasst, zieht die Änderung in `build.py` nach, sonst überschreibt der nächste Lauf sie. Die Farbtabelle oben ist von Hand gepflegt: Wer `FARBEN` in `build.py` ändert, zieht sie mit.
