#!/usr/bin/env bash
# Lokale Prüfung vor jedem PR: Workflows, Rust-Kern, Proben der Prüfskripte,
# auf Macs mit Apple Silicon die Swift-Anbindung, den Zustand des
# Almanach-Formulars, den Schreibverlauf, die Regeln und den Bau der Mac-App, dazu die
# Editor-Fläche.
# Bricht beim ersten Fehler ab.
set -euo pipefail

if [ "$#" -gt 0 ]; then
    echo "check.sh: unbekannte Option $1" >&2
    exit 1
fi

CDPATH='' cd -- "$(dirname -- "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
. scripts/node-pruefung.sh

abbruch() {
    echo "check.sh: $1" >&2
    exit 1
}

schritt() {
    local name=$1 rc=0
    shift
    echo "==> $name"
    "$@" || rc=$?
    if [ "$rc" -ne 0 ]; then
        echo "check.sh: Schritt \"$name\" fehlgeschlagen (Exit $rc)." >&2
        exit "$rc"
    fi
}

# Erlaubt ist nur der Auslöser workflow_dispatch. Gelesen wird zeilenweise, was
# unter "on:" steht; der Block endet erst an einem schlichten Schlüssel in
# Spalte 0. Jede nicht erkannte Zeile im Block gilt als Fund, ebenso eine Datei
# ohne "on:". Das ist kein YAML-Parser: Er fängt versehentliche Auslöser,
# absichtlich gebaute Verschleierungen können durchgehen.
# Der Rumpf läuft in einer Subshell, damit Locale und shopt dort bleiben.
pruefe_workflows() (
    # Bytes vergleichen, unabhängig von der Locale
    export LC_ALL=C
    local datei zeile inhalt text wert nr funde=0
    # YAML kennt neben LF weitere Zeilenumbrüche, read trennt dort nicht
    local cr=$'\r' nel=$'\xc2\x85' u2028=$'\xe2\x80\xa8' u2029=$'\xe2\x80\xa9'
    local schlichter_schluessel='^[A-Za-z_][A-Za-z0-9_-]*:([[:space:]]|$)'
    # im_block: Zeile folgt auf ein "on:" ohne Wert
    # einzug: Einrückung der Auslöser im Block, -1 solange unbekannt
    # tiefer_erlaubt: unter dem letzten Auslöser dürfen Zeilen eingerückt folgen
    local im_block einzug tiefe tiefer_erlaubt gesehen
    local wd="(workflow_dispatch|\"workflow_dispatch\"|'workflow_dispatch')"
    local on_zeile="^(on|\"on\"|'on')[[:space:]]*:([[:space:]]+(.*))?$"
    local on_wert="^($wd|\[[[:space:]]*$wd([[:space:]]*,[[:space:]]*$wd)*[[:space:]]*\])$"
    local als_listenpunkt="^-[[:space:]]+$wd$"
    local als_schluessel="^${wd}[[:space:]]*:([[:space:]].*)?$"

    shopt -s nullglob dotglob nocaseglob
    for datei in .github/workflows/*.yml .github/workflows/*.yaml; do
        if [ ! -f "$datei" ] || [ ! -r "$datei" ]; then
            echo "$datei: nicht lesbar" >&2
            exit 1
        fi
        nr=0
        im_block=0
        einzug=-1
        tiefer_erlaubt=0
        gesehen=0
        while IFS= read -r zeile || [ -n "$zeile" ]; do
            nr=$((nr + 1))
            if [ "$nr" -eq 1 ]; then
                zeile=${zeile#$'\xef\xbb\xbf'}
            fi
            zeile=${zeile%"$cr"}
            # vor allem anderen, auch Kommentare können so etwas verstecken
            if [[ $zeile == *"$cr"* || $zeile == *"$nel"* ||
                $zeile == *"$u2028"* || $zeile == *"$u2029"* ]]; then
                echo "$datei:$nr: unerlaubter Zeilenumbruch (CR ohne LF, U+0085, U+2028 oder U+2029)" >&2
                funde=1
                gesehen=1
                continue
            fi
            # ohne Kommentar am Ende und ohne Leerraum am Ende
            inhalt=${zeile%%[[:space:]]#*}
            inhalt=${inhalt%"${inhalt##*[![:space:]]}"}
            text=${inhalt#"${inhalt%%[! ]*}"}
            case "$text" in '' | '#'*) continue ;; esac
            tiefe=$((${#inhalt} - ${#text}))

            if [ "$im_block" -eq 1 ] && [[ ! $inhalt =~ $schlichter_schluessel ]]; then
                if [ "$einzug" -lt 0 ]; then
                    einzug=$tiefe
                fi
                gesehen=1
                if [ "$tiefe" -eq "$einzug" ] && [[ $text =~ $als_schluessel ]]; then
                    tiefer_erlaubt=1
                    continue
                fi
                if [ "$tiefe" -eq "$einzug" ] && [[ $text =~ $als_listenpunkt ]]; then
                    tiefer_erlaubt=0
                    continue
                fi
                if [ "$tiefe" -gt "$einzug" ] && [ "$tiefer_erlaubt" -eq 1 ]; then
                    continue
                fi
                echo "$datei:$nr: $zeile" >&2
                funde=1
                continue
            fi

            im_block=0
            if [[ $inhalt =~ $on_zeile ]]; then
                wert=${BASH_REMATCH[3]}
                if [ -z "$wert" ]; then
                    im_block=1
                    einzug=-1
                    tiefer_erlaubt=0
                    continue
                fi
                gesehen=1
                if [[ ! $wert =~ $on_wert ]]; then
                    echo "$datei:$nr: $zeile" >&2
                    funde=1
                fi
            fi
        done <"$datei"
        if [ "$gesehen" -eq 0 ]; then
            echo "$datei:1: kein Auslöser unter \"on:\" gefunden" >&2
            funde=1
        fi
    done

    if [ "$funde" -ne 0 ]; then
        echo "Als Auslöser ist nur workflow_dispatch erlaubt, Workflows starten nur von Hand." >&2
        echo "Erkannt werden \"on: workflow_dispatch\", \"on: [workflow_dispatch]\" und ein Block unter \"on:\" mit workflow_dispatch." >&2
        exit 1
    fi
)

command -v cargo >/dev/null 2>&1 ||
    abbruch "cargo fehlt. Rust mit rustup installieren: https://rustup.rs"
cargo fmt --version >/dev/null 2>&1 ||
    abbruch "cargo fmt fehlt. Installieren: rustup component add rustfmt (ohne rustup: https://rustup.rs)"
cargo clippy --version >/dev/null 2>&1 ||
    abbruch "cargo clippy fehlt. Installieren: rustup component add clippy (ohne rustup: https://rustup.rs)"
[ -f editor/package.json ] ||
    abbruch "editor/package.json fehlt, der Checkout ist unvollständig. Wiederherstellen: git restore editor/package.json"
command -v npm >/dev/null 2>&1 ||
    abbruch "npm fehlt. $node_hinweis"

schritt "Workflows" pruefe_workflows

# spikes/ hat eigene Cargo-Workspaces und wird hier nicht geprüft.
schritt "Kern: Format" cargo fmt --all --check
# Muss nach "Kern: Format" stehen: Dort halten die Proben ihre Kopie dieses
# Skripts an. Stünde der Schritt davor, scheiterte die Kopie an ihm, weil ihr
# das Probenskript fehlt.
schritt "Prüfskripte: Proben" scripts/pruefskript-proben.sh
schritt "Kern: Clippy" \
    cargo clippy --workspace --all-targets --locked -- -D warnings
schritt "Kern: Clippy (alle Features)" \
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
schritt "Kern: Tests" cargo test --workspace --locked
schritt "Kern: Tests (alle Features)" cargo test --workspace --all-features --locked

# Die Mac-App gibt es nur für Apple Silicon, gebaut wird die Hülle nur dort.
if [ "$(uname -s)" = "Darwin" ] && [ "$(uname -m)" = "arm64" ]; then
    command -v swiftc >/dev/null 2>&1 ||
        abbruch "swiftc fehlt. Xcode aus dem App Store installieren."
    xcodebuild -version >/dev/null 2>&1 ||
        abbruch "Das volle Xcode fehlt oder ist nicht aktiv, die Command Line Tools reichen nicht. Nach der Installation: sudo xcode-select -s /Applications/Xcode.app"
    command -v xcodegen >/dev/null 2>&1 ||
        abbruch "xcodegen fehlt. Installieren: brew install xcodegen"
    schritt "Mac: Kern als XCFramework" scripts/build-ffi.sh debug
    schritt "Mac: Probelauf Swift-Anbindung" scripts/ffi-smoke.sh
    schritt "Mac: Almanach-Formular und Schreibverlauf" scripts/almanac-store-test.sh
    schritt "Mac: Geöffnete Reihe" scripts/series-session-test.sh
    schritt "Mac: Regeln der App" scripts/app-logic-test.sh
    schritt "Mac: Xcode-Projekt erzeugen" \
        bash -c 'cd apps/AmiscaraWriter && xcodegen generate --quiet'
    schritt "Mac: App bauen" \
        xcodebuild -project apps/AmiscaraWriter/AmiscaraWriter.xcodeproj \
        -scheme AmiscaraWriter -derivedDataPath target/xcode -quiet build
else
    echo "==> Swift-Anbindung und Mac-App: übersprungen (nur auf einem Mac mit Apple Silicon)"
fi

if [ ! -d editor/node_modules ]; then
    schritt "Editor-Fläche: Abhängigkeiten" npm --prefix editor ci
fi
schritt "Editor-Fläche: Build" npm --prefix editor run build
schritt "Editor-Fläche: Tests" npm --prefix editor test

echo "Alle Prüfungen bestanden."
