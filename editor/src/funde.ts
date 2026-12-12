import { type EditorState, type Extension, MapMode, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView } from "@codemirror/view";
import type { Fund } from "./protocol";

/**
 * Funde der Prüfungen im Text: Die Hülle nennt Zeilen mit dem Text des Funds
 * (Nachricht `findings`), die Fläche zeichnet jede dieser Zeilen aus. Nur eine
 * Klasse und ein Hinweis an der Zeile, der Text ändert sich nie. Die
 * Markierung wandert beim Tippen mit ihrer Zeile mit. Die Zeilennummern der
 * Hülle gelten nur für den Text, zu dem sie kamen; danach kennt allein die
 * Fläche die Stellen, deshalb blendet die Hülle Funde mit `behalten` aus und
 * ein, statt sie neu zu setzen.
 */

/** Eine Zeile mit Fund: wo sie heute beginnt und womit sie kam. */
type Marke = {
  /** Stelle im Text, an der die Zeile bei der Ankunft begann, mit den Änderungen seither verschoben. */
  pos: number;
  /** Zeile ab 1, mit der die Hülle den Fund nannte. */
  zeile: number;
  text: string;
  /** Die Stelle bleibt gemerkt, die Zeile ist aber nicht ausgezeichnet. */
  verborgen: boolean;
};

/**
 * Setzt die Funde. Ohne `behalten` ersetzt die Liste alles, jeder Fund steht an
 * seiner Zeile. Mit `behalten` bleiben die Stellen, wie sie seit der letzten
 * Liste gewandert sind: Übrig bleibt, was die neue Liste mit gleicher Zeile und
 * gleichem Text nennt, mit deren `verborgen`; was sie sonst nennt, entfällt.
 */
export const setzeFunde = StateEffect.define<{ funde: readonly Fund[]; behalten: boolean }>();

const fundFeld = StateField.define<readonly Marke[]>({
  create: () => [],
  update(marken, tr) {
    let stand = marken;
    if (tr.docChanged && stand.length > 0) {
      const alt = tr.startState.doc;
      const verschoben: Marke[] = [];
      for (const marke of stand) {
        // Fällt der Zeilenanfang mitten in Gelöschtes, ist die Zeile weg und der Fund mit ihr.
        const pos = tr.changes.mapPos(marke.pos, 1, MapMode.TrackDel);
        if (pos === null) continue;
        // Ebenso, wenn der ganze Text der Zeile gelöscht oder ersetzt wurde.
        const zeile = alt.lineAt(marke.pos);
        let ersetzt = false;
        if (zeile.length > 0) {
          tr.changes.iterChangedRanges((von, bis) => {
            if (von <= zeile.from && bis >= zeile.to) ersetzt = true;
          });
        }
        if (ersetzt) continue;
        verschoben.push({ ...marke, pos });
      }
      stand = verschoben;
    }
    for (const effect of tr.effects) {
      if (!effect.is(setzeFunde)) continue;
      const doc = tr.state.doc;
      if (effect.value.behalten) {
        const frei = [...stand];
        const bleibt: Marke[] = [];
        for (const fund of effect.value.funde) {
          const treffer = frei.findIndex((m) => m.zeile === fund.zeile && m.text === fund.text);
          if (treffer < 0) continue;
          bleibt.push({ ...frei[treffer], verborgen: fund.verborgen === true });
          frei.splice(treffer, 1);
        }
        stand = bleibt;
        continue;
      }
      // Zeilen hinter dem Textende gibt es nicht (mehr), ihr Fund fällt weg.
      stand = effect.value.funde
        .filter((fund) => fund.zeile >= 1 && fund.zeile <= doc.lines)
        .map((fund) => ({
          pos: doc.line(fund.zeile).from,
          zeile: fund.zeile,
          text: fund.text,
          verborgen: fund.verborgen === true,
        }));
    }
    return stand;
  },
});

/** Zeilenklasse `cm-fund` mit den Texten der Funde als `title`, mehrere untereinander. */
const fundZeilen = EditorView.decorations.compute([fundFeld], (state) => {
  const jeZeile = new Map<number, string[]>();
  for (const marke of state.field(fundFeld)) {
    if (marke.verborgen) continue;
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
 * Zeile mit dem Fund, der mit dieser Zeile kam (auch verborgen), sonst der
 * Anfang der Zeile selbst, begrenzt auf den Text.
 */
export function fundStelle(state: EditorState, zeile: number): number {
  const marke = state.field(fundFeld, false)?.find((m) => m.zeile === zeile);
  if (marke) return state.doc.lineAt(marke.pos).from;
  return state.doc.line(Math.min(Math.max(zeile, 1), state.doc.lines)).from;
}
