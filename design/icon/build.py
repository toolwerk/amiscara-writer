#!/usr/bin/env python3
"""Erzeugt Vorlage, Ebenen und Icon-Composer-Dokument des App-Icons.

Aufruf über scripts/icon.sh. Das Skript hier schreibt nur SVG und JSON,
die Rasterformate baut icon.sh daraus.

Ausgabe ist deterministisch: feste Reihenfolge, feste Nachkommastellen.
"""

import json
import math
import shutil
from pathlib import Path

HIER = Path(__file__).resolve().parent

# Aufbau der Familie, Koordinaten im 1024er Raster
MASKE = (32, 32, 960, 216)  # x, y, Kante, Radius
FENSTER_B, FENSTER_H, FENSTER_R = 560, 430, 72
FENSTER = {"hinten": (327, 200), "mitte": (232, 295), "vorn": (137, 390)}
PUNKT = (805, 282, 38)

# Raster für Mac-Icons: Fläche 824 von 1024, mittig
MAC_KANTE = 824

FARBEN = {
    "hell": {
        "grund": ("#E6F4F3", "#BFE3E0"),
        "hinten": ("#0C6B66", 0.30),
        "mitte": ("#3AA6A0", 0.45),
        "vorn": ("#0C6B66", 0.92),
        "symbol": ("#FFFFFF", 1.0),
        "punkt": ("#FF9500", 1.0),
    },
    "dunkel": {
        "grund": ("#0D2B2C", "#051516"),
        "hinten": ("#3AA6A0", 0.22),
        "mitte": ("#3AA6A0", 0.34),
        "vorn": ("#1F8C86", 0.92),
        "symbol": ("#F2FBFA", 1.0),
        "punkt": ("#FF9F0A", 1.0),
    },
}

# Symbol: Federspitze in eigenen Koordinaten (Spitze im Ursprung, Schaft nach
# oben), danach um FEDER_WINKEL gedreht und an FEDER_ORT gesetzt.
FEDER_ORT = (318, 716)
FEDER_WINKEL = 42
LOCH_Y, LOCH_R = -146, 24
SCHLITZ_HALB = 10  # halbe Breite des Schlitzes am Loch, zur Spitze hin null

# Geschriebene Linie, beginnt an der Spitze
LINIE = [
    ("M", (318, 722)),
    ("C", (372, 770), (420, 668), (478, 712)),
    ("C", (520, 742), (556, 732), (624, 706)),
]
LINIE_BREITE = 30

# Das Symbol wird auf dem vorderen Fenster zentriert und so skaliert
SYMBOL_MASS = 1.12


def f(zahl):
    text = f"{zahl:.2f}".rstrip("0").rstrip(".")
    return "0" if text == "-0" else text


# Pfade sind Listen aus Befehlen: ("M", p), ("L", p), ("C", p1, p2, p),
# ("A", radius, gross, richtung, p) und ("Z",).


def feder_koerper():
    """Spitze mit ausgespartem Schlitz und Loch (fill-rule evenodd)."""
    ansatz = LOCH_Y + math.sqrt(LOCH_R**2 - SCHLITZ_HALB**2)
    return [
        ("M", (0, 0)),
        ("C", (-18, -40), (-82, -120), (-82, -178)),
        ("C", (-82, -206), (-64, -222), (-52, -232)),
        ("L", (52, -232)),
        ("C", (64, -222), (82, -206), (82, -178)),
        ("C", (82, -120), (18, -40), (0, 0)),
        ("Z",),
        ("M", (0, -2)),
        ("L", (-SCHLITZ_HALB, ansatz)),
        ("A", LOCH_R, 1, 1, (SCHLITZ_HALB, ansatz)),
        ("Z",),
    ]


def rechteck(x, y, breite, hoehe, r):
    return [
        ("M", (x + r, y)),
        ("L", (x + breite - r, y)),
        ("A", r, 0, 1, (x + breite, y + r)),
        ("L", (x + breite, y + hoehe - r)),
        ("A", r, 0, 1, (x + breite - r, y + hoehe)),
        ("L", (x + r, y + hoehe)),
        ("A", r, 0, 1, (x, y + hoehe - r)),
        ("L", (x, y + r)),
        ("A", r, 0, 1, (x + r, y)),
        ("Z",),
    ]


def abbilden(pfad, punkt, mass=1.0):
    """Wendet eine Ähnlichkeitsabbildung auf alle Punkte und Radien an."""
    neu = []
    for befehl in pfad:
        art = befehl[0]
        if art == "A":
            _, r, gross, richtung, ziel = befehl
            neu.append(("A", r * mass, gross, richtung, punkt(ziel)))
        else:
            neu.append((art, *(punkt(p) for p in befehl[1:])))
    return neu


def setze_feder(p):
    w = math.radians(FEDER_WINKEL)
    x, y = p
    return (
        FEDER_ORT[0] + x * math.cos(w) - y * math.sin(w),
        FEDER_ORT[1] + x * math.sin(w) + y * math.cos(w),
    )


def stuetzpunkte(pfad, rand=0.0):
    """Punkte auf dem Pfad, genau genug für die Ausdehnung (ohne Bögen)."""
    punkte = []
    zuletzt = (0, 0)
    for befehl in pfad:
        art = befehl[0]
        if art == "C":
            p0, (p1, p2, p3) = zuletzt, befehl[1:]
            for i in range(101):
                t = i / 100
                u = 1 - t
                punkte.append(
                    tuple(
                        u**3 * p0[k]
                        + 3 * u**2 * t * p1[k]
                        + 3 * u * t**2 * p2[k]
                        + t**3 * p3[k]
                        for k in (0, 1)
                    )
                )
        elif art != "Z":
            punkte.append(befehl[-1])
        if art != "Z":
            zuletzt = befehl[-1]
    return [
        (x + dx, y + dy) for x, y in punkte for dx in (-rand, rand) for dy in (-rand, rand)
    ]


def symbol():
    """Spitze, Schaft und Linie, zentriert auf dem vorderen Fenster."""
    spitze = abbilden(feder_koerper(), setze_feder)
    schaft = abbilden(rechteck(-52, -292, 104, 44, 14), setze_feder)
    punkte = (
        stuetzpunkte(spitze)
        + stuetzpunkte(schaft)
        + stuetzpunkte(LINIE, LINIE_BREITE / 2)
    )
    xs, ys = [p[0] for p in punkte], [p[1] for p in punkte]
    mitte = ((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2)
    ziel = (
        FENSTER["vorn"][0] + FENSTER_B / 2,
        FENSTER["vorn"][1] + FENSTER_H / 2,
    )

    def zentriert(p):
        return tuple(ziel[k] + SYMBOL_MASS * (p[k] - mitte[k]) for k in (0, 1))

    return tuple(
        abbilden(pfad, zentriert, SYMBOL_MASS) for pfad in (spitze, schaft, LINIE)
    )


def d(pfad):
    teile = []
    for befehl in pfad:
        art = befehl[0]
        if art == "A":
            _, r, gross, richtung, (x, y) = befehl
            teile.append(f"A{f(r)} {f(r)} 0 {gross} {richtung} {f(x)} {f(y)}")
        else:
            teile.append(art + " ".join(f"{f(x)} {f(y)}" for x, y in befehl[1:]))
    return "".join(teile)


def symbol_markup(farbe):
    spitze, schaft, linie = symbol()
    return (
        f'<path d="{d(linie)}" fill="none" stroke="{farbe}" '
        f'stroke-width="{f(LINIE_BREITE * SYMBOL_MASS)}" stroke-linecap="round" '
        f'stroke-linejoin="round"/>'
        f'<path d="{d(spitze)}" fill="{farbe}" fill-rule="evenodd"/>'
        f'<path d="{d(schaft)}" fill="{farbe}"/>'
    )


def fenster(name):
    x, y = FENSTER[name]
    return (
        f'<rect x="{x}" y="{y}" width="{FENSTER_B}" height="{FENSTER_H}" '
        f'rx="{FENSTER_R}" ry="{FENSTER_R}"'
    )


def punkt_markup():
    x, y, r = PUNKT
    return f'<circle cx="{x}" cy="{y}" r="{r}"'


def ebenen():
    """Die fünf Ebenen als SVG-Fragmente, weiß, die Farbe setzt Icon Composer."""
    return {
        "1-pane-back": fenster("hinten") + "/>",
        "2-pane-mid": fenster("mitte") + "/>",
        "3-pane-front": fenster("vorn") + "/>",
        "4-symbol": symbol_markup("#FFFFFF"),
        "5-dot": punkt_markup() + "/>",
    }


def kopf(breite, hoehe, titel=None):
    t = f' aria-label="{titel}" role="img"' if titel else ""
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {breite} {hoehe}" '
        f'width="{breite}" height="{hoehe}"{t}>\n'
    )


def icon_markup(modus, kennung):
    """Komplettes flaches Icon als <g>; kennung macht Verlauf-IDs eindeutig."""
    c = FARBEN[modus]
    x, y, kante, radius = MASKE
    gid = f"g-{kennung}"
    out = [
        f'<defs><linearGradient id="{gid}" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="0" stop-color="{c["grund"][0]}"/>'
        f'<stop offset="1" stop-color="{c["grund"][1]}"/></linearGradient></defs>',
        f'<rect x="{x}" y="{y}" width="{kante}" height="{kante}" rx="{radius}" '
        f'ry="{radius}" fill="url(#{gid})"/>',
    ]
    for name in FENSTER:
        farbe, alpha = c[name]
        out.append(fenster(name) + f' fill="{farbe}" fill-opacity="{f(alpha)}"/>')
    out.append(symbol_markup(c["symbol"][0]))
    out.append(punkt_markup() + f' fill="{c["punkt"][0]}"/>')
    return "<g>" + "".join(out) + "</g>"


def platziert(markup, x, y, groesse):
    return f'<g transform="translate({f(x)} {f(y)}) scale({groesse / 1024:.6f})">{markup}</g>\n'


def mac_markup(modus, kennung):
    """Das flache Icon, auf das Raster für Mac-Icons verkleinert."""
    x, y, kante, _ = MASKE
    mass = MAC_KANTE / kante
    rand = (1024 - MAC_KANTE) / 2
    return (
        f'<g transform="translate({f(rand - x * mass)} {f(rand - y * mass)}) '
        f'scale({mass:.6f})">{icon_markup(modus, kennung)}</g>'
    )


def schreibe(pfad, text):
    pfad.parent.mkdir(parents=True, exist_ok=True)
    pfad.write_text(text, encoding="utf-8")


def farbe_composer(hexfarbe):
    h = hexfarbe.lstrip("#")
    r, g, b = (int(h[i : i + 2], 16) / 255 for i in (0, 2, 4))
    return f"extended-srgb:{r:.5f},{g:.5f},{b:.5f},1.00000"


def composer_dokument():
    hell, dunkel = FARBEN["hell"], FARBEN["dunkel"]

    def verlauf(c):
        return {"linear-gradient": [farbe_composer(h) for h in c["grund"]]}

    def ebene(name, schluessel, glas):
        (fh, ah), (fd, ad) = hell[schluessel], dunkel[schluessel]
        return {
            "name": name,
            "image-name": f"{name}.svg",
            "glass": glas,
            "fill-specializations": [
                {"value": {"solid": farbe_composer(fh)}},
                {"appearance": "dark", "value": {"solid": farbe_composer(fd)}},
            ],
            "opacity-specializations": [
                {"value": ah},
                {"appearance": "dark", "value": ad},
            ],
        }

    def gruppe(layers, durchsicht):
        return {
            "layers": layers,
            "shadow": {"kind": "neutral", "opacity": 0.5},
            "translucency": {"enabled": True, "value": durchsicht},
        }

    # Gruppen von vorn nach hinten
    return {
        "fill-specializations": [
            {"value": verlauf(hell)},
            {"appearance": "dark", "value": verlauf(dunkel)},
        ],
        "groups": [
            gruppe([ebene("5-dot", "punkt", True)], 0.2),
            gruppe(
                [
                    ebene("4-symbol", "symbol", False),
                    ebene("3-pane-front", "vorn", True),
                ],
                0.1,
            ),
            gruppe([ebene("2-pane-mid", "mitte", True)], 0.5),
            gruppe([ebene("1-pane-back", "hinten", True)], 0.7),
        ],
        "supported-platforms": {"squares": "shared"},
    }


def vorschau_groessen():
    """Das Mac-Icon in kleinen und mittleren Größen, hell und dunkel."""
    groessen = (16, 32, 48, 64, 96, 128, 256)
    breite = sum(g + 24 for g in groessen) + 24
    svg = kopf(breite, 2 * 256 + 72)
    for reihe, modus in enumerate(("hell", "dunkel")):
        grund = "#F4F4F4" if modus == "hell" else "#2B2B2B"
        y = reihe * (256 + 24)
        svg += f'<rect x="0" y="{y}" width="{breite}" height="{256 + 48}" fill="{grund}"/>\n'
        x = 24
        for g in groessen:
            svg += platziert(mac_markup(modus, f"v{modus}{g}"), x, y + 24, g)
            x += g + 24
    return svg + "</svg>\n"


def main():
    # Vorlage: flaches Icon, dunkle und helle Fassung
    for modus, name in (("dunkel", "icon.svg"), ("hell", "icon-hell.svg")):
        svg = kopf(1024, 1024, "Amiscara Writer") + icon_markup(modus, modus)
        schreibe(HIER / name, svg + "\n</svg>\n")

    # Quelle für die .icns
    svg = kopf(1024, 1024, "Amiscara Writer") + mac_markup("dunkel", "mac")
    schreibe(HIER / "mac" / "icon-macos.svg", svg + "\n</svg>\n")

    for ordner in (HIER / "layers", HIER / "mac" / "AppIcon.icon"):
        if ordner.exists():
            shutil.rmtree(ordner)

    assets = HIER / "mac" / "AppIcon.icon" / "Assets"
    for name, inhalt in ebenen().items():
        svg = kopf(1024, 1024) + f'<g fill="#FFFFFF">{inhalt}</g>\n</svg>\n'
        schreibe(HIER / "layers" / f"{name}.svg", svg)
        schreibe(assets / f"{name}.svg", svg)
    schreibe(assets.parent / "icon.json", json.dumps(composer_dokument(), indent=2) + "\n")

    schreibe(HIER / "preview-sizes.svg", vorschau_groessen())


if __name__ == "__main__":
    main()
