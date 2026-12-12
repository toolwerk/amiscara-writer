import { type EditorState, type Extension, MapMode, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView } from "@codemirror/view";
import type { Fund } from "./protocol";

/**
 * Funde der Prüfungen im Text: Die Hülle nennt Zeilen mit dem Text des Funds
 * (Nachricht `findings`), die Fläche zeichnet jede dieser Zeilen aus. Nur eine
 * Klasse und ein Hinweis an der Zeile, der Text ändert sich nie. Die
 * Markierung wandert beim Tippen mit ihrer Zeile mit.
 */

/** Eine markierte Zeile: wo sie heute beginnt und womit sie kam. */
type Marke = {
  /** Stelle im Text, an der die Zeile bei der Ankunft begann, mit den Änderungen seither verschoben. */
  pos: number;
  /** Zeile ab 1, mit der die Hülle den Fund nannte. */
  zeile: number;
  text: string;
};

/** Ersetzt alle Funde; eine leere Liste nimmt die Markierungen weg. */
export const setzeFunde = StateEffect.define<readonly Fund[]>();

const fundFeld = StateField.define<readonly Marke[]>({
  create: () => [],
  update(marken, tr) {
    let stand = marken;
    if (tr.docChanged && stand.length > 0) {
      const verschoben: Marke[] = [];
      for (const marke of stand) {
        // Fällt der Zeilenanfang mitten in Gelöschtes, ist die Zeile weg und der Fund mit ihr.
        const pos = tr.changes.mapPos(marke.pos, 1, MapMode.TrackDel);
        if (pos !== null) verschoben.push({ ...marke, pos });
      }
      stand = verschoben;
    }
    for (const effect of tr.effects) {
      if (!effect.is(setzeFunde)) continue;
      const doc = tr.state.doc;
      // Zeilen hinter dem Textende gibt es nicht (mehr), ihr Fund fällt weg.
      stand = effect.value
        .filter((fund) => fund.zeile >= 1 && fund.zeile <= doc.lines)
        .map((fund) => ({ pos: doc.line(fund.zeile).from, zeile: fund.zeile, text: fund.text }));
    }
    return stand;
  },
});

/** Zeilenklasse `cm-fund` mit den Texten der Funde als `title`, mehrere untereinander. */
const fundZeilen = EditorView.decorations.compute([fundFeld], (state) => {
  const jeZeile = new Map<number, string[]>();
  for (const marke of state.field(fundFeld)) {
    // Nach dem Tippen am Zeilenanfang steht die Stelle hinter dem Getippten: zurück an den Anfang.
    const anfang = state.doc.lineAt(marke.pos).from;
    const texte = jeZeile.get(anfang);
    if (texte) texte.push(marke.text);
    else jeZeile.set(anfang, [marke.text]);
  }
  const ranges: Range<Decoration>[] = [];
  for (const [anfang, texte] of [...jeZeile].sort((a, b) => a[0] - b[0])) {
    ranges.push(Decoration.line({ class: "cm-fund", attributes: { title: texte.join("\n") } }).range(anfang));
  }
  return Decoration.set(ranges);
});

/** Markierung der Zeilen mit Funden. */
export function funde(): Extension {
  return [fundFeld, fundZeilen];
}

/**
 * Wo die Zeile heute beginnt, die die Hülle als `zeile` nannte: der Anfang der
 * Zeile mit der Markierung, die mit dieser Zeile kam, sonst der Anfang der
 * Zeile selbst, begrenzt auf den Text.
 */
export function fundStelle(state: EditorState, zeile: number): number {
  const marke = state.field(fundFeld, false)?.find((m) => m.zeile === zeile);
  if (marke) return state.doc.lineAt(marke.pos).from;
  return state.doc.line(Math.min(Math.max(zeile, 1), state.doc.lines)).from;
}
