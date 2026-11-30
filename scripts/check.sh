#!/usr/bin/env bash
# Lokale Prüfung vor jedem PR: Workflows, Rust-Kern und Editor-Fläche.
# Bricht beim ersten Fehler ab.
set -euo pipefail

if [ "$#" -gt 0 ]; then
    echo "check.sh: unbekannte Option $1" >&2
    exit 1
fi

CDPATH='' cd -- "$(dirname -- "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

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

# Der Block unter "jobs:" bleibt außen vor, dort dürfen die Wörter vorkommen.
# Alle anderen Zeilen werden geprüft, auch solche hinter dem Block.
pruefe_workflows() {
    local datei zeile nr in_jobs funde=0
    local ausloeser='(^|[^[:alnum:]_-])(push|pull_request|pull_request_target)([^[:alnum:]_-]|$)'
    local kommentar='^[[:space:]]*#'
    local oberste_ebene='^[^[:space:]]'

    shopt -s nullglob dotglob
    for datei in .github/workflows/*.yml .github/workflows/*.yaml; do
        if [ ! -f "$datei" ] || [ ! -r "$datei" ]; then
            echo "$datei: nicht lesbar" >&2
            return 1
        fi
        nr=0
        in_jobs=0
        while IFS= read -r zeile || [ -n "$zeile" ]; do
            nr=$((nr + 1))
            if [[ $zeile =~ $kommentar ]]; then
                continue
            fi
            if [[ $zeile == jobs:* ]]; then
                in_jobs=1
            elif [[ $zeile =~ $oberste_ebene ]]; then
                in_jobs=0
            fi
            if [ "$in_jobs" -eq 0 ] && [[ $zeile =~ $ausloeser ]]; then
                echo "$datei:$nr: $zeile" >&2
                funde=1
            fi
        done <"$datei"
    done
    shopt -u nullglob dotglob

    if [ "$funde" -ne 0 ]; then
        echo "Workflows dürfen nicht bei Push oder PR starten, nur von Hand (workflow_dispatch)." >&2
        return 1
    fi
}

command -v cargo >/dev/null 2>&1 ||
    abbruch "cargo fehlt. Rust mit rustup installieren: https://rustup.rs"
cargo fmt --version >/dev/null 2>&1 ||
    abbruch "cargo fmt fehlt. Installieren: rustup component add rustfmt (ohne rustup: https://rustup.rs)"
cargo clippy --version >/dev/null 2>&1 ||
    abbruch "cargo clippy fehlt. Installieren: rustup component add clippy (ohne rustup: https://rustup.rs)"
if [ -f editor/package.json ]; then
    command -v npm >/dev/null 2>&1 ||
        abbruch "npm fehlt. Node 22.12 oder neuer installieren: https://nodejs.org"
fi

schritt "Workflows" pruefe_workflows

# spikes/ hat eigene Cargo-Workspaces und wird hier nicht geprüft.
schritt "Kern: Format" cargo fmt --all --check
schritt "Kern: Clippy" \
    cargo clippy --workspace --all-targets --locked -- -D warnings
schritt "Kern: Clippy (alle Features)" \
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
schritt "Kern: Tests" cargo test --workspace --locked
schritt "Kern: Tests (alle Features)" cargo test --workspace --all-features --locked

if [ -f editor/package.json ]; then
    if [ ! -d editor/node_modules ]; then
        schritt "Editor-Fläche: Abhängigkeiten" npm --prefix editor ci
    fi
    schritt "Editor-Fläche: Build" npm --prefix editor run build
    schritt "Editor-Fläche: Tests" npm --prefix editor test
else
    echo "==> Editor-Fläche: übersprungen (kommt mit #12)"
fi

echo "Alle Prüfungen bestanden."
