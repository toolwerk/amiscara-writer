#!/usr/bin/env bash
# Misst die Leistung bei großen Reihen: erzeugt eine Messreihe unter
# target/leistung/reihe, gibt jeden Messwert mit seiner Grenze aus und endet mit
# Fehler, sobald einer darüber liegt. Bedeutung und Werte: docs/leistung.md.
# Nicht Teil von scripts/check.sh, weil Zeiten auf einem beschäftigten Rechner
# schwanken.
# Aufruf: scripts/leistung.sh
set -euo pipefail

if [ "$#" -gt 0 ]; then
    echo "leistung.sh: unbekannte Option $1" >&2
    exit 1
fi

ROOT="$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"
. scripts/node-pruefung.sh

node_pruefen || {
    echo "leistung.sh: $node_fehler" >&2
    exit 1
}
if [ ! -d editor/node_modules ]; then
    npm --prefix editor ci
fi

REIHE="$ROOT/target/leistung/reihe"
rm -rf "$REIHE"
mkdir -p "$REIHE"

echo "Last des Rechners: $(uptime)"

# Beide Messungen laufen immer, die erste mit Fehler bestimmt den Exit-Code.
rc=0
LEISTUNG_ORDNER="$REIHE" cargo test --release --locked -p writer-ffi \
    --test leistung -- --ignored --nocapture || rc=$?
# Das größte Kapitel, LARGE_BOOK in crates/writer-ffi/tests/leistung.rs.
KAPITEL="$REIHE/baende/05-band/manuskript/01-kapitel.md"
if [ -f "$KAPITEL" ]; then
    # Mit festem Reporter: In der Umgebung eines Agenten verschweigt vitest sonst
    # die Tabelle eines bestandenen Laufs.
    LEISTUNG_KAPITEL="$KAPITEL" npm --prefix editor test -- leistung --reporter=default ||
        { [ "$rc" -ne 0 ] || rc=1; }
else
    echo "leistung.sh: Kapitel für die Editor-Fläche fehlt, sie ist nicht gemessen: $KAPITEL" >&2
    [ "$rc" -ne 0 ] || rc=1
fi

echo "Last des Rechners: $(uptime)"
exit "$rc"
