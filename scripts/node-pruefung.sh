# shellcheck shell=bash disable=SC2034  # die Variablen liest der Aufrufer
# Gemeinsame Node-Prüfung für setup.sh, scripts/check.sh,
# scripts/build-editor.sh und scripts/leistung.sh. Wird per "." eingebunden,
# nicht ausgeführt.

# Maßgeblich ist "engines" in editor/package.json. Der Vergleich in
# node_pruefen bildet das nach und ändert sich mit. Die Grenzen stehen auch in
# den Proben (scripts/pruefskript-proben.sh).
node_hinweis="Node installieren (Version siehe \"engines\" in editor/package.json): https://nodejs.org"

# Prüft node, npm und die Version. Setzt node_version, im Fehlerfall zusätzlich
# node_fehler und liefert 1. Abbrechen muss der Aufrufer, mit seinem Präfix.
node_pruefen() {
    local ausgabe major rest minor
    node_version=""
    node_fehler=""
    command -v node >/dev/null 2>&1 || {
        node_fehler="node fehlt. $node_hinweis"
        return 1
    }
    command -v npm >/dev/null 2>&1 || {
        node_fehler="npm fehlt. $node_hinweis"
        return 1
    }
    ausgabe=$(node --version) || {
        node_fehler="node lässt sich nicht ausführen. $node_hinweis"
        return 1
    }
    node_version=${ausgabe#v}
    major=${node_version%%.*}
    rest=${node_version#*.}
    minor=${rest%%.*}
    case "$major.$minor" in
        *[!0-9.]* | .* | *.)
            node_fehler="Node-Version $node_version nicht erkannt. $node_hinweis"
            return 1
            ;;
    esac
    if [ "$major" -eq 22 ]; then
        [ "$minor" -ge 12 ] && return 0
    elif [ "$major" -eq 24 ] || [ "$major" -ge 26 ]; then
        return 0
    fi
    node_fehler="Node $node_version passt nicht zur Editor-Fläche. $node_hinweis"
    return 1
}
