import { syntaxTree } from "@codemirror/language";
import { type EditorState, type Extension, type Range, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView } from "@codemirror/view";
import { frontMatterEnde } from "./typografie";

/**
 * Absatzsatz: Ab dem zweiten von aufeinanderfolgenden Absätzen ist die erste
 * Zeile eingezogen, die Leerzeile dazwischen wird schmal gezeichnet.
 * Blockzitate stehen abgesetzt. Nur Klassen an den Zeilen, der Text bleibt.
 */

const einzug = Decoration.line({ class: "cm-absatz-einzug" });
const luecke = Decoration.line({ class: "cm-absatz-luecke" });
const zitat = Decoration.line({ class: "cm-zitat" });

function dekorationen(state: EditorState): DecorationSet {
  const { doc } = state;
  const fmEnde = frontMatterEnde(doc);
  const ranges: Range<Decoration>[] = [];
  let vorher: { name: string; to: number } | null = null;
  const cursor = syntaxTree(state).topNode.cursor();
  if (cursor.firstChild()) {
    do {
      const { name, from, to } = cursor;
      // Was im Front Matter endet, zählt nicht.
      if (to <= fmEnde) continue;
      if (name === "Paragraph" && vorher?.name === "Paragraph") {
        const erste = doc.lineAt(from);
        for (let n = doc.lineAt(vorher.to).number + 1; n < erste.number; n++) {
          ranges.push(luecke.range(doc.line(n).from));
        }
        ranges.push(einzug.range(erste.from));
      } else if (name === "Blockquote") {
        const letzte = doc.lineAt(to).number;
        for (let n = doc.lineAt(from).number; n <= letzte; n++) ranges.push(zitat.range(doc.line(n).from));
      }
      vorher = { name, to };
    } while (cursor.nextSibling());
  }
  return Decoration.set(ranges, true);
}

const absatzFeld = StateField.define<DecorationSet>({
  create: dekorationen,
  update(value, tr) {
    if (tr.docChanged || syntaxTree(tr.state) !== syntaxTree(tr.startState)) return dekorationen(tr.state);
    return value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** Zeilenklassen für Absatzeinzug, schmale Leerzeilen und Blockzitate. */
export function absatzsatz(): Extension {
  return absatzFeld;
}
