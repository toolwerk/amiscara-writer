import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import { Decoration, type DecorationSet, type EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { frontMatterEnde } from "./typografie";

/**
 * Werkstatt eines Kapitels: Sie beginnt bei der ersten Überschrift zweiter
 * Ebene, die mit "Werkstatt" oder "Anmerkungen" beginnt und vor der ein Absatz
 * steht, und reicht bis zum Textende. Dieselbe Regel wie im Kern
 * (`writer-model`, `workshop_start` in `scene.rs`); die gemeinsamen Fälle stehen in
 * `crates/writer-model/tests/werkstatt-faelle.json`. Die Werkstatt erscheint
 * zurückgenommen und bleibt bearbeitbar, nur Klassen an den Zeilen.
 */

const werkstattZeile = Decoration.line({ class: "cm-werkstatt" });

/** Knoten ohne Text der Überschrift: Markierungen, Kommentare und HTML-Tags, wie im Kern. */
const OHNE_TEXT = /Mark$|^Comment$|^HTMLTag$/;

/** Der Baum bis zum Textende, solange er sich in kurzer Zeit parsen lässt, sonst der vorhandene. */
function baum(state: EditorState): ReturnType<typeof syntaxTree> {
  return ensureSyntaxTree(state, state.doc.length, 50) ?? syntaxTree(state);
}

/** Ob eine Überschrift die Werkstatt beginnt: ihr Text ohne `marken`, getrimmt und klein. */
function beginntWerkstatt(state: EditorState, von: number, bis: number, marken: { from: number; to: number }[]): boolean {
  let text = "";
  let pos = von;
  for (const marke of marken) {
    text += state.doc.sliceString(pos, Math.max(pos, marke.from));
    pos = Math.max(pos, marke.to);
  }
  text += state.doc.sliceString(pos, bis);
  // Durchgestrichenes `~~…~~` zählt im Kern als Text, der Editor kennt es nicht.
  const klein = text.replace(/~~(.+?)~~/g, "$1").trim().toLowerCase();
  return klein.startsWith("werkstatt") || klein.startsWith("anmerkungen");
}

/** Trennzeile einer Tabelle ohne Leerraum am Rand: Zellen aus `-` mit `:` an den Rändern, durch `|` getrennt. */
const TABELLENTRENNER = /^\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?$/;

/** Zellen einer Zeile: durch `|` getrennt, ohne `\|` und ohne die Striche am Rand. */
function zellen(zeile: string): number {
  const innen = zeile.trim().replace(/^\|/, "").replace(/(?<!\\)\|$/, "");
  return innen.split(/(?<!\\)\|/).length;
}

/**
 * Ob der Absatz `from` bis `to` eine Tabelle ist: unter der Kopfzeile, noch im
 * Absatz, eine Trennzeile mit gleich vielen Zellen, in einer der beiden ein `|`.
 */
function istTabelle(state: EditorState, from: number, to: number): boolean {
  const kopf = state.doc.lineAt(from);
  if (kopf.to >= to) return false;
  const zeile = state.doc.line(kopf.number + 1);
  if (zeile.to > to) return false;
  const trenner = zeile.text.trim();
  if (!kopf.text.includes("|") && !trenner.includes("|")) return false;
  return TABELLENTRENNER.test(trenner) && zellen(kopf.text) === zellen(trenner);
}

/**
 * Anfang der Werkstatt (Anfang ihrer Überschrift) oder `null`, wenn das Kapitel
 * keine hat. Ohne `tree` parst die Funktion kurz bis zum Textende.
 */
export function werkstattAnfang(state: EditorState, tree = baum(state)): number | null {
  const fmEnde = frontMatterEnde(state.doc);
  let absatzGesehen = false;
  const cursor = tree.topNode.cursor();
  if (!cursor.firstChild()) return null;
  do {
    const { name, from, to } = cursor;
    // Was im Front Matter endet, zählt nicht.
    if (to <= fmEnde) continue;
    if (name === "Paragraph") {
      // Der Editor kennt keine Tabellen und liest sie als Absatz, der Kern nicht.
      if (!istTabelle(state, from, to)) absatzGesehen = true;
    } else if (absatzGesehen && (name === "ATXHeading2" || name === "SetextHeading2")) {
      const marken: { from: number; to: number }[] = [];
      tree.iterate({
        from,
        to,
        enter(kind) {
          if (kind.from >= from && kind.to <= to && OHNE_TEXT.test(kind.name)) marken.push({ from: kind.from, to: kind.to });
        },
      });
      marken.sort((a, b) => a.from - b.from);
      if (beginntWerkstatt(state, from, to, marken)) return from;
    }
  } while (cursor.nextSibling());
  return null;
}

function dekorationen(view: EditorView): DecorationSet {
  // Der vorhandene Baum: Parst der Editor weiter, ändert er sich und die Zeilen kommen neu.
  const anfang = werkstattAnfang(view.state, syntaxTree(view.state));
  if (anfang === null) return Decoration.none;
  const { doc } = view.state;
  const ranges: Range<Decoration>[] = [];
  for (const { from, to } of view.visibleRanges) {
    if (to < anfang) continue;
    let n = doc.lineAt(Math.max(from, anfang)).number;
    const letzte = doc.lineAt(to).number;
    for (; n <= letzte; n++) ranges.push(werkstattZeile.range(doc.line(n).from));
  }
  return Decoration.set(ranges, true);
}

const werkstattPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = dekorationen(view);
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged || syntaxTree(update.state) !== syntaxTree(update.startState)) {
        this.decorations = dekorationen(update.view);
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

/** Zeilenklasse `cm-werkstatt` ab der Überschrift der Werkstatt bis zum Textende. */
export function werkstatt(): Extension {
  return werkstattPlugin;
}
