#!/usr/bin/env bash
# Proben der Prüfskripte: die Workflow-Prüfung in scripts/check.sh, die
# Versionsgrenzen in setup.sh und node_pruefen aus scripts/node-pruefung.sh.
#
# Die Skripte laufen als Kopie in einem temporären Ordner, mit leerer Umgebung
# und Attrappen statt der Werkzeuge: Nichts wird installiert, gebaut oder im
# Repo geändert.
#
# Die Probentexte bleiben in dieser Datei und werden nicht in eine Befehlszeile
# kopiert: Der Schutz eines Agenten gegen versehentliche Pushes liest die
# Befehlszeile und lehnt sie wegen Wörtern wie den verbotenen Auslösern ab.
# Der Aufruf über den Dateinamen bleibt frei.
# shellcheck disable=SC2016  # die Variablen lösen erst Attrappe und Kindshell auf
set -euo pipefail

if [ "$#" -gt 0 ]; then
    echo "pruefskript-proben.sh: unbekannte Option $1" >&2
    exit 1
fi

CDPATH='' cd -- "$(dirname -- "$0")/.."

tmp=$(mktemp -d "${TMPDIR:-/tmp}/pruefskript-proben.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
# Absolut, auch bei relativem TMPDIR: Die Kopien wechseln den Ordner und fänden
# die Attrappen sonst nicht, sondern die echten Werkzeuge.
tmp=$(CDPATH='' cd -- "$tmp" && pwd)
# Ein Doppelpunkt zerlegte den PATH der Attrappen mit derselben Folge.
case "$tmp" in
    *:*)
        echo "pruefskript-proben.sh: TMPDIR darf keinen Doppelpunkt enthalten: $tmp" >&2
        exit 1
        ;;
esac

kopie=$tmp/repo
stubs=$tmp/stubs
mkdir -p "$kopie/scripts" "$kopie/editor" "$stubs/check" "$stubs/setup" \
    "$stubs/node" "$stubs/ohne-node" "$stubs/ohne-npm" "$stubs/node-kaputt"
cp setup.sh "$kopie/"
cp scripts/check.sh scripts/node-pruefung.sh "$kopie/scripts/"
echo '{}' >"$kopie/editor/package.json"

# attrappe <datei> <Rumpf in sh>
attrappe() {
    printf '#!/bin/sh\n%s\n' "$2" >"$1"
    chmod +x "$1"
}

# check.sh endet bei erlaubten Workflows am Schritt "Kern: Format" mit Exit 97.
attrappe "$stubs/check/cargo" 'case "$*" in "fmt --all --check") exit 97 ;; esac'
attrappe "$stubs/check/npm" 'exit 97'

# setup.sh endet bei passenden Versionen an "npm ci". Jedes Werkzeug, das es bis
# dahin ruft, ist eine Attrappe, damit nichts Echtes installiert wird.
node_version_ausgeben='printf "%s\n" "$PROBE_NODE"'
attrappe "$stubs/setup/cargo" 'exit 0'
attrappe "$stubs/setup/rustc" 'printf "rustc %s (attrappe)\n" "$PROBE_RUST"'
attrappe "$stubs/setup/rustup" 'exit 0'
attrappe "$stubs/setup/uname" 'echo Linux'
attrappe "$stubs/setup/node" "$node_version_ausgeben"
attrappe "$stubs/setup/npm" 'exit 97'
attrappe "$stubs/setup/git" 'exit 97'

# node_pruefen läuft nur mit diesen Ordnern im PATH.
attrappe "$stubs/node/node" "$node_version_ausgeben"
attrappe "$stubs/node/npm" 'exit 0'
attrappe "$stubs/ohne-node/npm" 'exit 0'
attrappe "$stubs/ohne-npm/node" "$node_version_ausgeben"
attrappe "$stubs/node-kaputt/node" 'exit 1'
attrappe "$stubs/node-kaputt/npm" 'exit 0'

anzahl=0
abweichungen=0

abweichung() {
    abweichungen=$((abweichungen + 1))
    printf 'Abweichung: %s\n' "$1" >&2
    printf '%s\n' "$2" | sed 's/^/    /' >&2
}

# lauf <PATH> <Befehl...>: setzt ausgabe (stdout und stderr) und rc
lauf() {
    local pfad=$1
    shift
    anzahl=$((anzahl + 1))
    rc=0
    ausgabe=$(env -i HOME="$tmp/home" PATH="$pfad" \
        PROBE_RUST="${PROBE_RUST-}" PROBE_NODE="${PROBE_NODE-}" \
        "$BASH" "$@" 2>&1) || rc=$?
}

# --- Workflow-Prüfung in scripts/check.sh ---

# workflow_lauf <frei|Zeilennummer> <Name der Probe> <Dateiname>
# Prüft, was gerade unter .github/workflows der Kopie liegt.
workflow_lauf() {
    local erwartet=$1 name=$2 datei=.github/workflows/$3
    lauf "$stubs/check:/usr/bin:/bin" "$kopie/scripts/check.sh"
    if [ "$erwartet" = frei ]; then
        [ "$rc" -eq 97 ] && [[ $ausgabe == *'Schritt "Kern: Format"'* ]] && return 0
    else
        [ "$rc" -eq 1 ] && [[ $ausgabe == *'Schritt "Workflows"'* ]] &&
            [[ $ausgabe == *"$datei:$erwartet:"* ]] && return 0
    fi
    abweichung "Workflow \"$name\": erwartet $erwartet, Exit $rc" "$ausgabe"
}

# workflow <frei|Zeilennummer> <Name der Probe> <Inhalt> [Dateiname]
workflow() {
    local datei=${4:-probe.yml}
    rm -rf -- "$kopie/.github"
    mkdir -p "$kopie/.github/workflows"
    printf '%s' "$3" >"$kopie/.github/workflows/$datei"
    workflow_lauf "$1" "$2" "$datei"
}

workflow_lauf frei "ohne Ordner für Workflows" keine

workflow frei "Wert" $'on: workflow_dispatch\n'
workflow frei "Liste in einer Zeile" $'on: [workflow_dispatch]\n'
workflow frei "Liste mit Anführungszeichen" $'on: ["workflow_dispatch", \'workflow_dispatch\']\n'
workflow frei "Block" $'on:\n  workflow_dispatch:\njobs: {}\n'
workflow frei "Block mit Eingaben" $'on:\n  workflow_dispatch:\n    inputs:\n      push:\n        type: string\n'
workflow frei "Block als Liste" $'on:\n  - workflow_dispatch\n'
workflow frei "Liste ohne Einzug" $'on:\n- workflow_dispatch\n'
workflow frei "on in doppelten Anführungszeichen" $'"on": workflow_dispatch\n'
workflow frei "alles in Anführungszeichen" $'\'on\':\n  "workflow_dispatch":\n'
workflow frei "Kommentare nennen Auslöser" $'on: # push:\n# push:\n\n  workflow_dispatch: # push\n'
workflow frei "push erst unter jobs" $'on:\n  workflow_dispatch:\njobs:\n  push:\n    runs-on: x\n'
workflow frei "CRLF" $'on:\r\n  workflow_dispatch:\r\n'
workflow frei "BOM" $'\xef\xbb\xbfon: workflow_dispatch\n'
workflow frei "ohne Zeilenende" 'on: workflow_dispatch'

workflow 2 "push als Wert" $'name: x\non: push\n'
workflow 1 "pull_request als Wert" $'on: pull_request\n'
workflow 1 "push in der Liste" $'on: [push, workflow_dispatch]\n'
workflow 1 "pull_request in der Liste" $'on: [workflow_dispatch, pull_request]\n'
workflow 2 "push im Block" $'on:\n  push:\n'
workflow 3 "schedule neben workflow_dispatch" $'on:\n  workflow_dispatch:\n  schedule:\n    - cron: "0 0 * * *"\n'
workflow 3 "push als Listenpunkt" $'on:\n  - workflow_dispatch\n  - push\n'
workflow 3 "tiefer unter einem Listenpunkt" $'on:\n  - workflow_dispatch\n    push:\n'
workflow 3 "push nach Leerzeile und Kommentar" $'on:\n\n  push: # x\n'
workflow 3 "push in Anführungszeichen" $'on:\n  workflow_dispatch:\n  "push":\n'
workflow 1 "Abbildung in einer Zeile" $'on: {workflow_dispatch: {}}\n'
workflow 2 "Wert auf der Folgezeile" $'on:\n  workflow_dispatch\n'
workflow 1 "mehrzeilige Liste" $'on: [workflow_dispatch,\n  push]\n'
workflow 3 "Schlüssel in Anführungszeichen nach dem Block" $'on:\n  workflow_dispatch:\n"jobs": {}\n'
workflow 3 "Trennzeile nach dem Block" $'on:\n  workflow_dispatch:\n---\n'
workflow 2 "zweites on" $'on: workflow_dispatch\non: push\n'
workflow 1 "ohne on" $'name: x\njobs: {}\n'
workflow 1 "leeres on" $'on:\njobs: {}\n'
workflow 1 "CR als Zeilenumbruch" $'on: workflow_dispatch # x\rpush:\n'
workflow 2 "U+0085 im Kommentar" $'on: workflow_dispatch\n# x\xc2\x85on: push\n'
workflow 2 "U+2028 im Kommentar" $'on: workflow_dispatch\n# x\xe2\x80\xa8on: push\n'
workflow 2 "U+2029 im Kommentar" $'on: workflow_dispatch\n# x\xe2\x80\xa9on: push\n'
workflow 1 "Endung yaml" $'on: push\n' probe.yaml
workflow 1 "versteckte Datei" $'on: push\n' .probe.yml
workflow 1 "Endung groß geschrieben" $'on: push\n' probe.YML

rm -rf -- "$kopie/.github"
mkdir -p "$kopie/.github/workflows/ordner.yml"
lauf "$stubs/check:/usr/bin:/bin" "$kopie/scripts/check.sh"
[ "$rc" -eq 1 ] && [[ $ausgabe == *"ordner.yml: nicht lesbar"* ]] ||
    abweichung "Workflow \"Ordner statt Datei\": erwartet nicht lesbar, Exit $rc" "$ausgabe"
rm -rf -- "$kopie/.github"

# --- Versionsgrenzen in setup.sh ---

# einrichtung <passt|Teil der Fehlermeldung> <Rust-Version> <Ausgabe von node>
einrichtung() {
    local erwartet=$1
    PROBE_RUST=$2 PROBE_NODE=$3
    lauf "$stubs/setup:/usr/bin:/bin" "$kopie/setup.sh"
    if [ "$erwartet" = passt ]; then
        [ "$rc" -eq 1 ] &&
            [[ $ausgabe == *"Rust $2"* && $ausgabe == *"Node ${3#v}"* ]] &&
            [[ $ausgabe == *"Abhängigkeiten der Editor-Fläche ließen sich nicht"* ]] &&
            return 0
    else
        [ "$rc" -eq 1 ] && [[ $ausgabe == *"$erwartet"* ]] && return 0
    fi
    abweichung "setup.sh mit Rust $2 und Node $3: erwartet $erwartet, Exit $rc" "$ausgabe"
}

einrichtung "ist zu alt" 0.99.0 v24.0.0
einrichtung "ist zu alt" 1.9.0 v24.0.0
einrichtung "ist zu alt" 1.90.1 v24.0.0
einrichtung "ist zu alt" unbekannt v24.0.0
einrichtung passt 1.91.0 v24.0.0
einrichtung passt 1.91.0-nightly v24.0.0
einrichtung passt 1.100.0 v24.0.0
einrichtung passt 2.0.0 v24.0.0
# setup.sh bricht auch bei unpassendem Node ab
einrichtung "passt nicht zur Editor-Fläche" 1.91.0 v22.11.0

# --- node_pruefen in scripts/node-pruefung.sh ---

# node_probe <passt|Teil der Fehlermeldung> <Ordner der Attrappen> <Ausgabe von node>
node_probe() {
    local erwartet=$1 soll
    PROBE_NODE=$3
    lauf "$stubs/$2" -c 'set -euo pipefail
. "$1"
if node_pruefen; then
    printf "passt|%s|%s" "$node_version" "$node_fehler"
else
    printf "nein|%s" "$node_fehler"
fi' node_probe "$kopie/scripts/node-pruefung.sh"
    if [ "$erwartet" = passt ]; then
        soll="passt|${3#v}|"
        [ "$rc" -eq 0 ] && [ "$ausgabe" = "$soll" ] && return 0
    else
        [ "$rc" -eq 0 ] && [[ $ausgabe == "nein|"*"$erwartet"* ]] && return 0
    fi
    abweichung "node_pruefen ($2, \"$3\"): erwartet $erwartet, Exit $rc" "$ausgabe"
}

for version in v22.12.0 v22.99.0 v24.0.0 v26.0.0 v27.1.0 v100.0.0; do
    node_probe passt node "$version"
done
for version in v18.20.0 v20.19.0 v21.12.0 v22.11.9 v23.12.0 v25.9.0; do
    node_probe "passt nicht zur Editor-Fläche" node "$version"
done
for version in v v24.x vabc; do
    node_probe "nicht erkannt" node "$version"
done
node_probe "node fehlt" ohne-node v24.0.0
node_probe "npm fehlt" ohne-npm v24.0.0
node_probe "lässt sich nicht ausführen" node-kaputt v24.0.0

if [ "$abweichungen" -ne 0 ]; then
    echo "pruefskript-proben.sh: $abweichungen von $anzahl Proben weichen ab." >&2
    exit 1
fi
echo "Proben der Prüfskripte: $anzahl, alle wie erwartet."
