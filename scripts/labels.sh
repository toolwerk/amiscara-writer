#!/usr/bin/env bash
# Legt die Labels für Amiscara Writer an (idempotent). Braucht ein angemeldetes gh.
set -euo pipefail
REPO="${1:-toolwerk/amiscara-writer}"

label() { gh label create "$1" --repo "$REPO" --color "$2" --description "$3" --force >/dev/null && echo "Label $1"; }

# Art
label feature "1F8A3B" "Neue Funktion"
label bug     "C4291C" "Fehler"
label docs    "2563D8" "Konzept, Doku, Entscheidung"
label chore   "62666D" "Infrastruktur, Werkzeuge, Pflege"
label spike   "B35C00" "Untersuchung mit Ergebnis, kein Produktcode"

# Bereich
label core     "0C6B66" "Rust-Kern und Crates"
label editor   "3AA6A0" "Gemeinsame Editor-Fläche (CodeMirror)"
label apple    "18191B" "SwiftUI-App für den Mac"
label desktop  "4F535A" "Tauri-App für Windows und Linux"
label ai       "7C5CE6" "KI-Anbieter, Vorschläge, Aktionen"
label mcp      "5B3FB3" "MCP-Server und Agents"
label release  "A8448C" "Signieren, Notarisieren, Installer, Updates"
label almanach "B8860B" "Almanach: Figuren, Orte, Begriffe, Erwähnungen"
label zeit     "8A5A2B" "Weltkalender, Verlauf, Zeitstrahl"
label pruefen  "C2571A" "Konsistenz, Stil und Duden-Prüfung"
label annotate "D6336C" "Austausch mit Amiscara Annotate"
label ausgabe  "2F6F9F" "Export: Manuskript, EPUB, Druck"
