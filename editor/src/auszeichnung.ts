import { EditorSelection, type EditorState, type StateCommand, type Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";

/**
 * Kursiv und Fett als Markdown-Zeichen: ⌘I und ⌘B schalten `*` bzw. `**`
 * um die Auswahl um, `*` oder `_` mit Auswahl umschließen sie.
 */

/** Anzahl gleicher Zeichen `c` direkt vor (`richtung` -1) bzw. nach (+1) `pos`. */
function lauf(doc: Text, pos: number, c: string, richtung: -1 | 1): number {
  let n = 0;
  for (let i = pos; richtung < 0 ? i > 0 : i < doc.length; i += richtung) {
    const zeichen = richtung < 0 ? doc.sliceString(i - 1, i) : doc.sliceString(i, i + 1);
    if (zeichen !== c) break;
    n++;
  }
  return n;
}

/** Ob `marke` direkt um `from`-`to` steht; `*` zählt nicht als Teil von `**`. */
function umschlossen(doc: Text, from: number, to: number, marke: string): boolean {
  const c = marke[0];
  const davor = lauf(doc, from, c, -1);
  const danach = lauf(doc, to, c, 1);
  if (marke.length === 1) return davor % 2 === 1 && danach % 2 === 1;
  return davor >= marke.length && danach >= marke.length;
}

function umschliessen(state: EditorState, marke: string, umschalten: boolean) {
  const m = marke.length;
  return state.changeByRange((range) => {
    // Leerraum und Zeilenumbrüche am Rand der Auswahl bleiben außerhalb der Marken.
    let { from, to } = range;
    while (from < to && /\s/.test(state.doc.sliceString(from, from + 1))) from++;
    while (to > from && /\s/.test(state.doc.sliceString(to - 1, to))) to--;
    if (umschalten && from >= m && umschlossen(state.doc, from, to, marke)) {
      return {
        changes: [
          { from: from - m, to: from },
          { from: to, to: to + m },
        ],
        range: EditorSelection.range(from - m, to - m),
      };
    }
    return {
      changes: [
        { from, insert: marke },
        { from: to, insert: marke },
      ],
      range: EditorSelection.range(from + m, to + m),
    };
  });
}

/** Schaltet `marke` um jeden Auswahlbereich um; leere Auswahl fügt das Paar ein, Cursor dazwischen. */
export function umschalten(marke: string): StateCommand {
  return ({ state, dispatch }) => {
    if (state.readOnly) return false;
    dispatch(state.update(umschliessen(state, marke, true), { userEvent: "input", scrollIntoView: true }));
    return true;
  };
}

export const kursiv = umschalten("*");
export const fett = umschalten("**");

/** `*` oder `_` bei nicht leerer Auswahl umschließt sie; der innere Text bleibt ausgewählt. */
export const auszeichnungEingabe = EditorView.inputHandler.of((view, _from, _to, text) => {
  if (view.state.readOnly || (text !== "*" && text !== "_")) return false;
  if (view.state.selection.ranges.some((r) => r.empty)) return false;
  view.dispatch(view.state.update(umschliessen(view.state, text, false), { userEvent: "input.type" }));
  return true;
});
