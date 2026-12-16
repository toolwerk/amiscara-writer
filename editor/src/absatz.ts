import { syntaxTree } from "@codemirror/language";
import { type EditorState, type Extension, type Range, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView } from "@codemirror/view";
import { frontMatterEnde } from "./typografie";

/**
 * Absatzsatz: Ab dem zweiten von aufeinanderfolgenden Absätzen ist die erste
 * Zeile eingezogen, die Leerzeile dazwischen wird schmal gezeichnet.
 * Blockzitate stehen abgesetzt, Fußnotendefinitionen kleiner und ohne
 * Einzug; der Absatz danach zählt, als stünde die Definition nicht da. Ein
 * Trenner (Szenenwechsel) steht abgesetzt in der Mitte. Nur Klassen an den
 * Zeilen, der Text bleibt.
 */

const einzug = Decoration.line({ class: "cm-absatz-einzug" });
const luecke = Decoration.line({ class: "cm-absatz-luecke" });
const zitat = Decoration.line({ class: "cm-zitat" });
const fussnote = Decoration.line({ class: "cm-fussnote" });
const szenenwechsel = Decoration.line({ class: "cm-szenenwechsel" });

function dekorationen(state: EditorState): DecorationSet {
  const { doc } = state;
  const fmEnde = frontMatterEnde(doc);
  const ranges: Range<Decoration>[] = [];
  let vorher: { name: string; to: number } | null = null;
  const fussnotenZeilen = new Set<number>();
  const cursor = syntaxTree(state).topNode.cursor();
  if (cursor.firstChild()) {
    do {
      const { name, from, to } = cursor;
      // Was im Front Matter endet, zählt nicht.
      if (to <= fmEnde) continue;
      if (name === "Paragraph" && vorher?.name === "Paragraph") {
        const erste = doc.lineAt(from);
        // Dazwischen können Fußnotendefinitionen stehen, schmal werden nur die Leerzeilen.
        for (let n = doc.lineAt(vorher.to).number + 1; n < erste.number; n++) {
          const zeile = doc.line(n);
          if (zeile.text.trim() === "" && !fussnotenZeilen.has(n)) ranges.push(luecke.range(zeile.from));
        }
        ranges.push(einzug.range(erste.from));
      } else if (name === "HorizontalRule") {
        ranges.push(szenenwechsel.range(doc.lineAt(from).from));
      } else if (name === "Blockquote") {
        const letzte = doc.lineAt(to).number;
        for (let n = doc.lineAt(from).number; n <= letzte; n++) ranges.push(zitat.range(doc.line(n).from));
      } else if (name === "FootnoteDefinition") {
        const letzte = doc.lineAt(to).number;
        for (let n = doc.lineAt(from).number; n <= letzte; n++) {
          fussnotenZeilen.add(n);
          ranges.push(fussnote.range(doc.line(n).from));
        }
        // Die Definition unterbricht die Folge der Absätze nicht.
        continue;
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

/** Zeilenklassen für Absatzeinzug, schmale Leerzeilen, Blockzitate und Szenenwechsel. */
export function absatzsatz(): Extension {
  return absatzFeld;
}
