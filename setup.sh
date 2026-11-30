#!/usr/bin/env bash
# Prüft die Werkzeuge, richtet das Repo ein und baut und testet den Kern.
set -euo pipefail

nutzung() {
    cat <<'EOF'
Nutzung: ./setup.sh [--git-identitaet] [-h|--help]

Prüft die Werkzeuge, baut und testet den Rust-Kern.

  --git-identitaet  setzt user.name und user.email des Maintainers nur in diesem Repo
  -h, --help        zeigt diese Hilfe
EOF
}

fehler() {
    echo "Fehler: $1" >&2
    exit 1
}

# version_ab <version> <major> <minor>
version_ab() {
    local major=${1%%.*} rest=${1#*.}
    local minor=${rest%%.*}
    case "$major" in '' | *[!0-9]*) return 1 ;; esac
    case "$minor" in '' | *[!0-9]*) return 1 ;; esac
    [ "$major" -gt "$2" ] || { [ "$major" -eq "$2" ] && [ "$minor" -ge "$3" ]; }
}

git_identitaet=0
for arg in "$@"; do
    case "$arg" in
        --git-identitaet) git_identitaet=1 ;;
        -h | --help)
            nutzung
            exit 0
            ;;
        *)
            nutzung >&2
            exit 1
            ;;
    esac
done

CDPATH='' cd -- "$(dirname -- "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

command -v cargo >/dev/null 2>&1 ||
    fehler "cargo fehlt. Rust mit rustup installieren: https://rustup.rs"
command -v rustc >/dev/null 2>&1 ||
    fehler "rustc fehlt. Rust mit rustup installieren: https://rustup.rs"
rust_ausgabe=$(rustc --version) ||
    fehler "rustc lässt sich nicht ausführen. Mit rustup hilft: rustup default stable"
rust_version=${rust_ausgabe#rustc }
rust_version=${rust_version%% *}
version_ab "$rust_version" 1 85 ||
    fehler "Rust $rust_version ist zu alt, nötig ist 1.85 oder neuer (Edition 2024). Aktualisieren: rustup update (ohne rustup über den Paketmanager oder https://rustup.rs)"
echo "Rust $rust_version"

if command -v rustup >/dev/null 2>&1; then
    rustup component add rustfmt clippy ||
        fehler "rustfmt und Clippy ließen sich nicht installieren: rustup component add rustfmt clippy"
else
    echo "Warnung: rustup fehlt, rustfmt und Clippy werden nur geprüft, nicht installiert." >&2
    cargo fmt --version >/dev/null 2>&1 ||
        echo "Warnung: cargo fmt fehlt, scripts/check.sh braucht es. rustfmt installieren, am einfachsten mit rustup: https://rustup.rs" >&2
    cargo clippy --version >/dev/null 2>&1 ||
        echo "Warnung: cargo clippy fehlt, scripts/check.sh braucht es. Clippy installieren, am einfachsten mit rustup: https://rustup.rs" >&2
fi

if [ "$git_identitaet" -eq 1 ]; then
    git config --local user.name "Frank Neumann-Staude" ||
        fehler "Git-Identität ließ sich nicht setzen."
    git config --local user.email "frank@staude.net" ||
        fehler "Git-Identität ließ sich nicht setzen."
    echo "Git-Identität des Maintainers für dieses Repo gesetzt."
fi

if [ -f editor/package.json ]; then
    command -v node >/dev/null 2>&1 ||
        fehler "node fehlt. Node 22.12 oder neuer installieren: https://nodejs.org"
    command -v npm >/dev/null 2>&1 ||
        fehler "npm fehlt. Node 22.12 oder neuer installieren: https://nodejs.org"
    node_ausgabe=$(node --version) ||
        fehler "node lässt sich nicht ausführen. Node 22.12 oder neuer installieren: https://nodejs.org"
    node_version=${node_ausgabe#v}
    version_ab "$node_version" 22 12 ||
        fehler "Node $node_version ist zu alt, nötig ist 22.12 oder neuer: https://nodejs.org"
    echo "Node $node_version"
    npm --prefix editor ci ||
        fehler "Die Abhängigkeiten der Editor-Fläche ließen sich nicht installieren."
else
    echo "Editor-Fläche: übersprungen (#12)"
fi

cargo build --workspace --locked ||
    fehler "Der Build des Kerns ist fehlgeschlagen."
cargo test --workspace --locked ||
    fehler "Die Tests des Kerns sind fehlgeschlagen."

echo "Einrichtung fertig. Vor jedem PR scripts/check.sh ausführen."
