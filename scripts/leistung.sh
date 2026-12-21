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
# Der Befehl baut den Erwähnungsindex während der Messung der Editor-Fläche auf.
cargo build --release --locked -p writer-cli
LEISTUNG_ORDNER="$REIHE" cargo test --release --locked -p writer-ffi \
    --test leistung -- --ignored --nocapture || rc=$?
# Das größte Kapitel, LARGE_BOOK in crates/writer-ffi/tests/leistung.rs.
KAPITEL="$REIHE/baende/05-band/manuskript/01-kapitel.md"
if [ -f "$KAPITEL" ]; then
    # Mit festem Reporter: In der Umgebung eines Agenten verschweigt vitest sonst
    # die Tabelle eines bestandenen Laufs.
    LEISTUNG_KAPITEL="$KAPITEL" npm --prefix editor test -- leistung --reporter=default ||
        { [ "$rc" -ne 0 ] || rc=1; }
    # Noch einmal, während der Befehl den Erwähnungsindex der Messreihe immer wieder
    # neu aufbaut, in einem eigenen Ordner statt im Cache des Benutzers.
    INDEX_ABLAGE="$(mktemp -d)"
    INDEX_PID=""
    # Erst die Marke, dann den laufenden Aufbau beenden: Startet die Schleife danach doch
    # noch einen, wartet `wait` ihn ab, bevor der Ordner gelöscht wird. Kein `kill` auf
    # die Schleife selbst, sonst liefe ein gerade gestarteter Aufbau verwaist weiter.
    index_beenden() {
        if [ -n "$INDEX_PID" ]; then
            : >"$INDEX_ABLAGE/stopp"
            pkill -P "$INDEX_PID" 2>/dev/null || true
            wait "$INDEX_PID" 2>/dev/null || true
            INDEX_PID=""
        fi
    }
    trap 'index_beenden; rm -rf "$INDEX_ABLAGE"' EXIT
    (
        while [ ! -e "$INDEX_ABLAGE/stopp" ]; do
            echo . >>"$INDEX_ABLAGE/begonnen"
            target/release/amiscara-writer index "$REIHE" --ablage "$INDEX_ABLAGE" >/dev/null ||
                exit 1
            echo . >>"$INDEX_ABLAGE/laeufe"
        done
        # Meldungen in eine Datei: Beim Beenden meldet die Schleife sonst "Terminated" wie
        # einen Fehler. Bricht der Aufbau vorher ab, kommt die Datei unten heraus.
    ) 2>"$INDEX_ABLAGE/fehler" &
    INDEX_PID=$!
    # Die Editor-Fläche prüft über die Zähler in der Ablage, dass am Anfang und am Ende
    # ihrer Messung ein Aufbau läuft.
    LEISTUNG_AUFBAU="$INDEX_ABLAGE" LEISTUNG_ZUSATZ=" (Index im Hintergrund)" \
        LEISTUNG_KAPITEL="$KAPITEL" \
        npm --prefix editor test -- leistung --reporter=default ||
        { [ "$rc" -ne 0 ] || rc=1; }
    if ! kill -0 "$INDEX_PID" 2>/dev/null; then
        echo "leistung.sh: Der Aufbau des Index im Hintergrund ist abgebrochen." >&2
        cat "$INDEX_ABLAGE/fehler" >&2
        [ "$rc" -ne 0 ] || rc=1
    fi
    index_beenden
    echo "Index im Hintergrund: $(wc -l <"$INDEX_ABLAGE/begonnen" 2>/dev/null || echo 0) Aufbauten begonnen, $(wc -l <"$INDEX_ABLAGE/laeufe" 2>/dev/null || echo 0) fertig."
else
    echo "leistung.sh: Kapitel für die Editor-Fläche fehlt, sie ist nicht gemessen: $KAPITEL" >&2
    [ "$rc" -ne 0 ] || rc=1
fi

echo "Last des Rechners: $(uptime)"
exit "$rc"
