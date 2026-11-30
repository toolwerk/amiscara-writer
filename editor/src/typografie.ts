import { syntaxTree } from "@codemirror/language";
import { type EditorState, type Extension, Facet, Prec, StateEffect, StateField, type Text } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { type Typografie, TYPOGRAFIE_AUS } from "./protocol";

/**
 * Typografie beim Tippen: Gerade getippte Anführungszeichen, Apostrophe und
 * Striche werden nach den Regeln der Reihe umgewandelt. Nur das gerade
 * Getippte, nie vorhandener oder eingefügter Text; die Rücktaste direkt
 * danach stellt das Getippte wieder her.
 */

/** Regeln der Reihe; ohne Angabe wird nichts umgewandelt. */
export const typografieConfig = Facet.define<Typografie, Typografie>({
  combine: (values) => values.at(-1) ?? TYPOGRAFIE_AUS,
});

type Zeichen = { doppeltAuf: string; doppeltZu: string; einfachAuf: string; einfachZu: string };

const ZEICHEN: Record<Exclude<Typografie["anfuehrungszeichen"], "aus">, Zeichen> = {
  deutsch: { doppeltAuf: "„", doppeltZu: "“", einfachAuf: "‚", einfachZu: "‘" },
  franzoesisch: { doppeltAuf: "»", doppeltZu: "«", einfachAuf: "›", einfachZu: "‹" },
  schweizerisch: { doppeltAuf: "«", doppeltZu: "»", einfachAuf: "‹", einfachZu: "›" },
};

const APOSTROPH = "’";

const STRICH: Record<Exclude<Typografie["gedankenstrich"], "aus">, string> = {
  halbgeviert: "–",
  geviert: "—",
};

/** Bindestrich, Halbgeviert- und Geviertstrich. */
const STRICHE = "-–—";

/** Knoten, in denen nichts umgewandelt wird. Blöcke zählen bis einschließlich ihres Endes. */
const AUSGENOMMEN = new Set([
  "FencedCode",
  "CodeBlock",
  "LinkReference",
  "HTMLBlock",
  "CommentBlock",
  "ProcessingInstructionBlock",
]);

/** Inline-Knoten zählen nur, wenn das Zeichen in ihnen steht, nicht direkt dahinter. */
const AUSGENOMMEN_INLINE = new Set(["InlineCode", "CodeText", "Link", "Image", "Autolink", "URL", "HTMLTag", "Comment"]);

/** Dazu für Striche: Listenzeichen und Trenner. Ein `*"` am Zeilenanfang ist dagegen Kursiv, keine Liste. */
const AUSGENOMMEN_STRICH = new Set([...AUSGENOMMEN, "ListMark", "HorizontalRule"]);

/** Die letzte Umwandlung: `from`-`to` ist der neue Text, `getippt` das, was dort stand bzw. getippt wurde. */
type Umwandlung = { from: number; to: number; getippt: string };

const setzeUmwandlung = StateEffect.define<Umwandlung>();

const letzteUmwandlung = StateField.define<Umwandlung | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setzeUmwandlung)) return effect.value;
    // Transaktionen ohne Änderung und ohne Cursorbewegung (etwa vom Parser) lassen sie stehen.
    return tr.docChanged || tr.selection ? null : value;
  },
});

/**
 * Ende des Front Matters: Die erste Zeile ist genau `---`, das Ende ist das
 * Zeilenende der nächsten Zeile, die genau `---` ist. Ohne Schlusszeile -1.
 */
export function frontMatterEnde(doc: Text): number {
  if (doc.line(1).text !== "---") return -1;
  for (let n = 2; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (line.text === "---") return line.to;
  }
  return -1;
}

/** Ob an `pos` (Zeichen davor) nichts umgewandelt werden darf. */
function ausgenommen(state: EditorState, pos: number, namen: Set<string>): boolean {
  if (pos <= frontMatterEnde(state.doc)) return true;
  let node = syntaxTree(state).resolveInner(pos, -1);
  for (;;) {
    if (namen.has(node.name) || (AUSGENOMMEN_INLINE.has(node.name) && node.to > pos)) return true;
    if (!node.parent) return false;
    node = node.parent;
  }
}

/**
 * Ob `pos` in Code, einem Tag, Kommentar, Link-Ziel oder Front Matter liegt,
 * die gerade erst getippt werden und für den Parser noch nicht geschlossen sind.
 */
function offenesKonstrukt(state: EditorState, pos: number): boolean {
  const line = state.doc.lineAt(pos);
  const zeile = state.doc.sliceString(line.from, pos);
  // Inline-Code: ungerade viele Backticks davor auf der Zeile.
  if ((zeile.match(/`/g)?.length ?? 0) % 2 === 1) return true;
  // Link-Ziel samt Titel: `](` ohne schließende Klammer.
  if (zeile.lastIndexOf("](") > zeile.lastIndexOf(")")) return true;
  // Tag, Autolink oder Kommentar: `<` gefolgt von Buchstabe, `/` oder `!`, noch ohne `>`.
  const absatz = state.doc.sliceString(absatzAnfang(state, pos), pos);
  const tag = absatz.lastIndexOf("<");
  if (tag >= 0 && tag > absatz.lastIndexOf(">") && /^<[A-Za-z/!]/.test(absatz.slice(tag))) return true;
  // Front Matter ohne Schlusszeile: Zeilen der Form `schluessel:` nach einem `---` am Anfang.
  if (line.number > 1 && frontMatterEnde(state.doc) < 0 && state.doc.line(1).text === "---") {
    return /^[\w-]+:/.test(zeile);
  }
  return false;
}

/** Ob vor dem Bindestrich auf der Zeile Text steht, nicht nur Einrückung, `>` und weitere Striche. */
const textVorStrich = (rest: string) => /[^\s-]/.test(rest);

/** Text der Zeile vor `pos`, ohne Einrückung und Zeichen von Blockzitaten. */
function textDavor(state: EditorState, pos: number): string {
  const line = state.doc.lineAt(pos);
  return state.doc.sliceString(line.from, pos).replace(/^[\s>]*/, "");
}

/** Das Zeichen vor `pos` auf derselben Zeile, über `*` und `_` hinweg; "" am Zeilenanfang. */
function zeichenDavor(state: EditorState, pos: number): string {
  const line = state.doc.lineAt(pos);
  let i = pos;
  while (i > line.from && "*_".includes(state.doc.sliceString(i - 1, i))) i--;
  return i > line.from ? state.doc.sliceString(i - 1, i) : "";
}

/** Anfang des Absatzes um `pos`: nach der letzten Leerzeile davor. */
function absatzAnfang(state: EditorState, pos: number): number {
  let line = state.doc.lineAt(pos);
  while (line.number > 1) {
    const davor = state.doc.line(line.number - 1);
    if (davor.text.trim() === "") break;
    line = davor;
  }
  return line.from;
}

/** Ersatz für die Eingabe `text` an `pos` oder `null`, wenn sie bleibt, wie sie ist. */
function umwandlung(state: EditorState, pos: number, text: string): Umwandlung & { insert: string } | null {
  const regeln = state.facet(typografieConfig);
  if (text === '"' || text === "'") {
    if (regeln.anfuehrungszeichen === "aus") return null;
    const z = ZEICHEN[regeln.anfuehrungszeichen];
    const davor = zeichenDavor(state, pos);
    let insert: string;
    if (text === '"') {
      const oeffnend = davor === "" || /\s/.test(davor) || "([{/".includes(davor) || STRICHE.includes(davor) ||
        davor === z.doppeltAuf || davor === z.einfachAuf;
      insert = oeffnend ? z.doppeltAuf : z.doppeltZu;
    } else if (davor === "" || /\s/.test(davor) || "([{/".includes(davor) || STRICHE.includes(davor) ||
      davor === z.doppeltAuf || davor === z.einfachAuf) {
      insert = z.einfachAuf;
    } else {
      // Nach Buchstabe, Ziffer oder Satzzeichen: schließend, wenn im Absatz ein einfaches offen ist.
      const absatz = state.doc.sliceString(absatzAnfang(state, pos), pos);
      const offen = absatz.lastIndexOf(z.einfachAuf) > absatz.lastIndexOf(z.einfachZu);
      insert = offen ? z.einfachZu : /[\p{L}\p{N}]/u.test(davor) ? APOSTROPH : z.einfachAuf;
    }
    return { from: pos, to: pos + insert.length, getippt: text, insert };
  }
  if (regeln.gedankenstrich === "aus" || pos < 1) return null;
  const strich = STRICH[regeln.gedankenstrich];
  const vorher = state.doc.sliceString(pos - 1, pos);
  if (vorher !== "-") return null;
  const rest = textDavor(state, pos - 1);
  if (text === " ") {
    // ` -` und ein Leerzeichen: Der Bindestrich wird Strich, außer er ist ein Listenzeichen.
    if (!rest.endsWith(" ") || !textVorStrich(rest)) return null;
    return { from: pos - 1, to: pos + 1, getippt: "- ", insert: `${strich} ` };
  }
  if (text === "-") {
    // `--` wird Strich, außer am Zeilenanfang (Trenner `---`).
    if (!textVorStrich(rest)) return null;
    return { from: pos - 1, to: pos, getippt: "--", insert: strich };
  }
  return null;
}

const eingabe = EditorView.inputHandler.of((view, from, to, text) => {
  if (view.composing || from !== to || !['"', "'", "-", " "].includes(text)) return false;
  const { ranges, main } = view.state.selection;
  if (ranges.length !== 1 || !main.empty || main.head !== from) return false;
  const u = umwandlung(view.state, from, text);
  // Der Knoten vor dem Cursor enthält auch den Bindestrich davor.
  const namen = text === '"' || text === "'" ? AUSGENOMMEN : AUSGENOMMEN_STRICH;
  if (!u || ausgenommen(view.state, from, namen) || offenesKonstrukt(view.state, from)) {
    return false;
  }
  view.dispatch({
    changes: { from: u.from, to: from, insert: u.insert },
    selection: { anchor: u.to },
    effects: setzeUmwandlung.of({ from: u.from, to: u.to, getippt: u.getippt }),
    userEvent: "input.type",
    scrollIntoView: true,
  });
  return true;
});

const ruecktaste = Prec.high(
  keymap.of([
    {
      key: "Backspace",
      run(view) {
        const u = view.state.field(letzteUmwandlung, false);
        const { ranges, main } = view.state.selection;
        if (!u || ranges.length !== 1 || !main.empty || main.head !== u.to) return false;
        view.dispatch({
          changes: { from: u.from, to: u.to, insert: u.getippt },
          selection: { anchor: u.from + u.getippt.length },
          userEvent: "delete.backward",
          scrollIntoView: true,
        });
        return true;
      },
    },
  ]),
);

/** Umwandlung beim Tippen; die Regeln kommen über `typografieConfig`. */
export function typografie(): Extension {
  return [letzteUmwandlung, eingabe, ruecktaste];
}
