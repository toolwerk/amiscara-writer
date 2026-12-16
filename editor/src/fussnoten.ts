import { isolateHistory } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, StateCommand } from "@codemirror/state";
import { Tag, tags as t } from "@lezer/highlight";
import type { MarkdownConfig } from "@lezer/markdown";
import { frontMatterEnde } from "./typografie";

/**
 * Fußnoten als Markdown: Verweis `[^1]` im Text, Definition `[^1]: Text`
 * als eigener Block. Folgezeilen und weitere Absätze einer Definition sind um
 * vier Spalten eingerückt, eine Folgezeile direkt nach Text auch ohne. Eine
 * Definition beendet einen Absatz direkt davor, wie im Kern. Die Datei bleibt
 * reines Markdown, der Editor liest nur mehr daraus.
 */

/** Tag für Verweise, die Klasse vergibt die Hervorhebung in `editor.ts`. */
export const fussnoteTag = Tag.define();

/**
 * Anfang einer Definition ab der ersten Spalte nach dem Einzug: `[^label]:`.
 * Ohne `[` im Label, sonst liefe die Suche in `[^[^[^…` quadratisch.
 */
const DEFINITION = /^\[\^([^\]\s[]+)\]:/;

/** Verweis ab `[`: `[^label]`; mit `lastIndex` an der Stelle im Text des Abschnitts. */
const VERWEIS = /\[\^([^\]\s[]+)\]/y;

export const fussnotenSyntax: MarkdownConfig = {
  defineNodes: [
    {
      name: "FootnoteDefinition",
      block: true,
      // Leerzeilen setzen die Definition fort, Text nur um vier Spalten eingerückt.
      composite(_cx, line) {
        if (line.pos === line.text.length) return true;
        if (line.indent < line.baseIndent + 4) return false;
        line.moveBaseColumn(line.baseIndent + 4);
        return true;
      },
    },
    { name: "FootnoteDefinitionMark", style: t.processingInstruction },
    { name: "FootnoteReference", style: fussnoteTag },
  ],
  parseBlock: [
    {
      name: "FootnoteDefinition",
      // Vor den Referenzdefinitionen, die `[^1]:` sonst für sich nähmen.
      before: "LinkReference",
      parse(cx, line) {
        if (line.indent - line.baseIndent > 3) return false;
        const treffer = DEFINITION.exec(line.text.slice(line.pos));
        if (!treffer) return false;
        const start = cx.lineStart + line.pos;
        cx.startComposite("FootnoteDefinition", line.pos);
        cx.addElement(cx.elt("FootnoteDefinitionMark", start, start + treffer[0].length));
        line.moveBase(line.skipSpace(line.pos + treffer[0].length));
        return null;
      },
      // Wie im Kern beginnt eine Definition auch direkt nach einer Textzeile.
      endLeaf: (_cx, line) => DEFINITION.test(line.text.slice(line.pos)),
    },
  ],
  parseInline: [
    {
      name: "FootnoteReference",
      // Vor dem Link, der aus `[` sonst einen Link-Anfang macht.
      before: "Link",
      parse(cx, next, pos) {
        if (next !== 91 /* [ */ || cx.char(pos + 1) !== 94 /* ^ */) return -1;
        VERWEIS.lastIndex = pos - cx.offset;
        const treffer = VERWEIS.exec(cx.text);
        if (!treffer) return -1;
        const ende = pos + treffer[0].length;
        // `[^1](x)` und `[^1][x]` bleiben Links, `[^1][^2]` sind zwei Verweise.
        const danach = cx.char(ende);
        if (danach === 40 /* ( */ || (danach === 91 /* [ */ && cx.char(ende + 1) !== 94) /* ^ */) return -1;
        return cx.addElement(cx.elt("FootnoteReference", pos, ende));
      },
    },
  ],
};

/** Markdown mit Fußnoten, Ersatz für `markdown()`. */
export function fussnotenMarkdown(): Extension {
  return markdown({ extensions: fussnotenSyntax });
}

export type Verweis = { label: string; from: number; to: number };
/** `textFrom` ist der Anfang des Fußnotentexts hinter Marke und Leerraum. */
export type Definition = { label: string; from: number; textFrom: number; to: number };

/** Der ganze Baum, solange er sich in kurzer Zeit parsen lässt, sonst der vorhandene. */
function baum(state: EditorState): ReturnType<typeof syntaxTree> {
  return ensureSyntaxTree(state, state.doc.length, 200) ?? syntaxTree(state);
}

/** Labels vergleichen ohne Unterschied von Groß- und Kleinschreibung. */
const schluessel = (label: string) => label.toLowerCase();

/** Alle Verweise und Definitionen im Text, in Textreihenfolge. */
export function findeFussnoten(state: EditorState): { verweise: Verweis[]; definitionen: Definition[] } {
  const verweise: Verweis[] = [];
  const definitionen: Definition[] = [];
  baum(state).iterate({
    enter(node) {
      if (node.name === "FootnoteReference") {
        verweise.push({ label: state.doc.sliceString(node.from + 2, node.to - 1), from: node.from, to: node.to });
      } else if (node.name === "FootnoteDefinition") {
        const marke = node.node.getChild("FootnoteDefinitionMark");
        if (!marke) return;
        const zeile = state.doc.lineAt(marke.to);
        const rest = state.doc.sliceString(marke.to, zeile.to);
        const textFrom = marke.to + (rest.length - rest.trimStart().length);
        definitionen.push({
          label: state.doc.sliceString(marke.from + 2, marke.to - 2),
          from: node.from,
          textFrom,
          to: node.to,
        });
      }
    },
  });
  return { verweise, definitionen };
}

/**
 * Sprung zwischen Verweis und Definition: Vom Verweis an den Anfang des
 * Fußnotentexts, aus der Definition hinter ihren ersten Verweis. Ohne Ziel
 * passiert nichts.
 */
export const springeZuFussnote: StateCommand = ({ state, dispatch }) => {
  const { head } = state.selection.main;
  const { verweise, definitionen } = findeFussnoten(state);
  let ziel: number | undefined;
  const verweis = verweise.find((v) => v.from <= head && head <= v.to);
  if (verweis) {
    ziel = definitionen.find((d) => schluessel(d.label) === schluessel(verweis.label))?.textFrom;
  } else {
    const definition = definitionen.find((d) => d.from <= head && head <= d.to);
    if (definition) ziel = verweise.find((v) => schluessel(v.label) === schluessel(definition.label))?.to;
  }
  if (ziel === undefined) return false;
  dispatch(state.update({ selection: { anchor: ziel }, scrollIntoView: true, userEvent: "select" }));
  return true;
};

/** Knoten, in denen keine Fußnote angelegt wird, bis einschließlich ihrer Ränder. */
const GESPERRT = new Set([
  "FencedCode",
  "CodeBlock",
  "HTMLBlock",
  "CommentBlock",
  "FootnoteDefinition",
  "LinkReference",
  "HorizontalRule",
  "URL",
  "LinkTitle",
]);

/** Inline-Knoten, in denen keine Fußnote angelegt wird; direkt davor und dahinter schon. */
const GESPERRT_INNEN = new Set(["InlineCode", "Comment"]);

/**
 * Blockzeichen, vor (`1`) bzw. hinter (`-1`) denen kein Verweis stehen darf:
 * `#`, `-` und `>` verlören sonst ihre Wirkung. Hinter `>` ohne Leerzeichen
 * bleibt das Zitat.
 */
const BLOCKZEICHEN = {
  [1]: new Set(["HeaderMark", "ListMark", "QuoteMark"]),
  [-1]: new Set(["HeaderMark", "ListMark"]),
};

/**
 * Neue Fußnote: Verweis mit der nächsten Nummer am Cursor, Definition unter
 * dem Absatz hinter den dort schon stehenden Definitionen, Cursor in deren
 * Text. Ein Schritt für Rückgängig. In Code, Front Matter, HTML, Kommentaren,
 * Link-Adressen, Referenzdefinitionen, Definitionen, an Blockzeichen und auf
 * Leerzeilen (auch im Zitat) passiert nichts, ebenso vor eingerücktem Code,
 * den die neue Definition sonst als ihren Text läse, und bei Schreibschutz.
 */
export const fuegeFussnoteEin: StateCommand = ({ state, dispatch }) => {
  if (state.readOnly) return false;
  const tree = baum(state);
  const { verweise, definitionen } = findeFussnoten(state);
  let pos = state.selection.main.to;
  const verweis = verweise.find((v) => v.from < pos && pos < v.to);
  if (verweis) pos = verweis.to;
  if (pos <= frontMatterEnde(state.doc)) return false;
  // Auf einer Leerzeile verbände der Verweis zwei Absätze, auch in Listen und Zitaten.
  if (/^[\s>]*$/.test(state.doc.lineAt(pos).text)) return false;
  for (const seite of [-1, 1] as const) {
    if (BLOCKZEICHEN[seite].has(tree.resolveInner(pos, seite).name)) return false;
  }

  let gesperrt = false;
  tree.iterate({
    from: pos,
    to: pos,
    enter(node) {
      if (node.from > pos || node.to < pos) return;
      if (GESPERRT.has(node.name) || (GESPERRT_INNEN.has(node.name) && node.from < pos && pos < node.to)) gesperrt = true;
    },
  });
  if (gesperrt) return false;

  const nummern = [...verweise, ...definitionen].map((f) => f.label).filter((l) => /^\d+$/.test(l)).map(Number);
  const n = nummern.length ? Math.max(...nummern) + 1 : 1;

  // Oberster Block um den Cursor, dahinter schon stehende Definitionen überspringen.
  let block = tree.topNode.firstChild;
  while (block && !(block.from <= pos && pos <= block.to)) block = block.nextSibling;
  if (!block) return false;
  while (block.nextSibling?.name === "FootnoteDefinition") block = block.nextSibling;
  // Eingerückter Code direkt danach würde zum Text der neuen Definition.
  if (block.nextSibling?.name === "CodeBlock") return false;
  const einfuegen = block.to;

  const marke = `[^${n}]`;
  const kopf = `\n\n${marke}: `;
  // Steht direkt danach Text (etwa ein Absatz unter einer Überschrift), trennt ihn eine Leerzeile von der Definition.
  const zeile = state.doc.lineAt(einfuegen);
  const textDanach = zeile.number < state.doc.lines && !/^[\s>]*$/.test(state.doc.line(zeile.number + 1).text);
  const definition = kopf + (textDanach ? "\n" : "");
  const changes =
    einfuegen === pos
      ? [{ from: pos, insert: marke + definition }]
      : [
          { from: pos, insert: marke },
          { from: einfuegen, insert: definition },
        ];
  dispatch(
    state.update({
      changes,
      selection: { anchor: einfuegen + marke.length + kopf.length },
      scrollIntoView: true,
      userEvent: "input.footnote",
      annotations: isolateHistory.of("full"),
    }),
  );
  return true;
};
