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

/** Blöcke, in denen nichts umgewandelt wird, bis einschließlich ihres Endes. */
const BLOECKE = new Set([
  "FencedCode",
  "CodeBlock",
  "LinkReference",
  "HTMLBlock",
  "CommentBlock",
  "ProcessingInstructionBlock",
]);

/** Inline-Knoten, in denen nichts umgewandelt wird; direkt dahinter schon. */
const INLINE = new Set([
  "InlineCode",
  "Link",
  "Image",
  "Autolink",
  "URL",
  "HTMLTag",
  "Comment",
  "ProcessingInstruction",
  "FootnoteReference",
]);

/** Dazu für Striche: Listenzeichen und Trenner. Ein `*"` am Zeilenanfang ist dagegen Kursiv, keine Liste. */
const STRUKTUR = new Set(["ListMark", "HorizontalRule"]);

/** Knoten, in denen ein Auslöser wie `` ` `` oder `<` schon erledigt (geschlossen oder maskiert) ist. */
const ERLEDIGT = new Set([...BLOECKE, ...INLINE, "Escape"]);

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
 * Zeilenende der nächsten Zeile, die genau `---` ist. Ab Zeile 3 dürfen dahinter
 * Leerzeichen und Tabulatoren stehen, wie im Kern. Ohne Schlusszeile -1.
 */
export function frontMatterEnde(doc: Text): number {
  if (doc.line(1).text !== "---") return -1;
  for (let n = 2; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (line.text === "---" || (n > 2 && /^---[ \t]+$/.test(line.text))) return line.to;
  }
  return -1;
}

/**
 * Ob `pos` im Front Matter liegt. Ohne Schlusszeile gilt es als offen, solange
 * nach dem `---` der ersten Zeile keine Leerzeile kam: Wer es gerade tippt,
 * schreibt dort noch keine Prosa.
 */
function imFrontMatter(state: EditorState, pos: number): boolean {
  const { doc } = state;
  const ende = frontMatterEnde(doc);
  if (ende >= 0) return pos <= ende;
  if (doc.line(1).text !== "---") return false;
  const zeile = doc.lineAt(pos).number;
  if (zeile === 1) return false;
  for (let n = 2; n < zeile; n++) if (doc.line(n).text.trim() === "") return false;
  return true;
}

/** Anfang einer Referenzdefinition `[k]:`, ohne Fußnoten. */
const REFERENZ = /^ {0,3}(?:> ?)*\[(?!\^)[^\]]*\]:/;

/** Ob der Knoten an `pos` (Zeichen davor) oder einer seiner Vorfahren die Umwandlung sperrt. */
function imMarkup(state: EditorState, pos: number, strich: boolean): boolean {
  let node = syntaxTree(state).resolveInner(pos, -1);
  for (;;) {
    if (BLOECKE.has(node.name) || (INLINE.has(node.name) && node.to > pos)) return true;
    if (strich && STRUKTUR.has(node.name)) return true;
    if (!node.parent) return false;
    node = node.parent;
  }
}

/** Ob das Zeichen an `pos` in einem Knoten liegt, der es erledigt. */
function erledigt(state: EditorState, pos: number): boolean {
  for (let node: { name: string; parent: unknown } | null = syntaxTree(state).resolveInner(pos, 1); node; ) {
    if (ERLEDIGT.has(node.name)) return true;
    node = node.parent as typeof node;
  }
  return false;
}

/**
 * Ob im Absatz vor `pos` Code, ein Tag, Kommentar oder Link begonnen, aber für
 * den Parser noch nicht geschlossen ist. Auslöser sind `` ` ``, ein `<` vor
 * Buchstabe, `!`, `/` oder `?` (am Anfang oder nach Leerraum), `](` und `![`; jeder
 * zählt, solange ihn kein Knoten erledigt. Im Zweifel wird nicht umgewandelt.
 */
function offenesMarkup(state: EditorState, pos: number): boolean {
  const anfang = absatzAnfang(state, pos);
  const absatz = state.doc.sliceString(anfang, pos);
  if (inReferenz(absatz)) return true;
  const ausloeser = /`|(?:^|(?<=[\s(]))<[A-Za-z!/?]|\]\(|!\[/g;
  for (const treffer of absatz.matchAll(ausloeser)) {
    // Bei `](` zählt die Klammer: `[a]` allein ist schon ein Link-Knoten.
    const stelle = anfang + treffer.index + (treffer[0] === "](" ? 1 : 0);
    if (!erledigt(state, stelle)) return true;
  }
  return false;
}

/**
 * Ob `absatz` (Text bis zum Cursor) in einer Referenzdefinition
 * `[k]: ziel "Titel"` endet. Ziel und Titel dürfen je auf der nächsten Zeile
 * stehen, der Titel über mehrere Zeilen gehen. Nach dem Titel gehört nur der
 * Rest seiner Zeile dazu.
 */
function inReferenz(absatz: string): boolean {
  const zeilen = absatz.split("\n");
  let start = -1;
  for (let i = zeilen.length - 1; i >= 0 && start < 0; i--) if (REFERENZ.test(zeilen[i])) start = i;
  if (start < 0) return false;
  // Ab dem Label: Einzug und `>` jeder Zeile zählen nicht.
  const erste = zeilen[start].replace(REFERENZ, "");
  const text = [erste, ...zeilen.slice(start + 1).map((z) => z.replace(/^\s*(?:> ?)*/, ""))].join("\n");
  let i = 0;
  /** Leerraum mit höchstens einem Umbruch; `false`, wenn ein zweiter folgt. */
  const leerraum = () => {
    let umbrueche = 0;
    while (i < text.length && /\s/.test(text[i])) {
      if (text[i] === "\n" && ++umbrueche > 1) return false;
      i++;
    }
    return true;
  };
  if (!leerraum()) return false;
  if (i >= text.length) return true;
  // Ziel: `<…>` oder Zeichen ohne Leerraum.
  if (text[i] === "<") {
    const zu = text.indexOf(">", i);
    if (zu < 0) return true;
    i = zu + 1;
  } else {
    while (i < text.length && !/\s/.test(text[i])) i++;
  }
  if (i >= text.length) return true;
  if (!leerraum()) return false;
  if (i >= text.length) return true;
  const auf = text[i];
  if (auf !== '"' && auf !== "'" && auf !== "(") return false;
  const zu = auf === "(" ? ")" : auf;
  for (i++; i < text.length; i++) {
    if (text[i] === "\\") i++;
    else if (text[i] === zu) return !text.slice(i + 1).includes("\n");
  }
  return true;
}

/** Ob die Zeile bis `pos` nur aus Einrückung für einen Codeblock besteht (vier Spalten nach einer Leerzeile). */
function codeEinrueckung(state: EditorState, pos: number): boolean {
  const line = state.doc.lineAt(pos);
  const davor = state.doc.sliceString(line.from, pos);
  // Nach einer Fußnote setzen vier Spalten sie fort, Code beginnt erst bei acht.
  const basis = nachFussnote(state, line.number) ? 8 : 4;
  if (!/^\s*$/.test(davor) || davor.replace(/\t/g, "    ").length < basis) return false;
  return line.number === 1 || state.doc.line(line.number - 1).text.trim() === "" || imMarkup(state, line.from - 1, false);
}

/**
 * Ob die letzte nicht leere Zeile vor Zeile `n` zu einer Fußnotendefinition
 * gehört: Dann setzt eine um vier Spalten eingerückte Zeile die Fußnote fort.
 */
function nachFussnote(state: EditorState, n: number): boolean {
  for (let i = n - 1; i >= 1; i--) {
    const line = state.doc.line(i);
    if (line.text.trim() === "") continue;
    let node = syntaxTree(state).resolveInner(line.to, -1);
    for (;;) {
      if (node.name === "FootnoteDefinition") return true;
      if (!node.parent) return false;
      node = node.parent;
    }
  }
  return false;
}

/** Das Wort vor `pos` sieht aus wie eine Adresse (`https://…`, `www.…`, `mailto:`). */
function adresse(state: EditorState, pos: number): boolean {
  const line = state.doc.lineAt(pos);
  // Ohne die Sperre davor liefe die Suche bei einem sehr langen Wort quadratisch.
  const wort = /(?<!\S)\S*$/.exec(state.doc.sliceString(line.from, pos))![0];
  return /:\/\/|^<?www\.|^<?mailto:/i.test(wort);
}

/** Ob an `pos` nichts umgewandelt werden darf. */
function ausgenommen(state: EditorState, pos: number, text: string): boolean {
  const strich = text === "-" || text === " ";
  if (state.doc.sliceString(pos - 1, pos) === "\\") return true;
  if (imFrontMatter(state, pos) || imMarkup(state, pos, strich) || offenesMarkup(state, pos)) return true;
  if (codeEinrueckung(state, pos)) return true;
  return text !== '"' && adresse(state, pos);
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

/** Anfang einer Fußnotendefinition `[^k]:`; sie beginnt auch direkt nach Text einen neuen Block. */
const FUSSNOTE = /^ {0,3}(?:> ?)*\[\^[^\]\s[]+\]:/;

/** Anfang des Absatzes um `pos`: nach der letzten Leerzeile davor oder am Anfang einer Fußnote. */
function absatzAnfang(state: EditorState, pos: number): number {
  let line = state.doc.lineAt(pos);
  while (line.number > 1 && !FUSSNOTE.test(line.text)) {
    const davor = state.doc.line(line.number - 1);
    if (davor.text.trim() === "") break;
    line = davor;
  }
  return line.from;
}

/** Ob ein Anführungszeichen nach `davor` öffnet. */
function oeffnet(davor: string, z: Zeichen): boolean {
  return davor === "" || /\s/.test(davor) || "([{/".includes(davor) || STRICHE.includes(davor) ||
    davor === z.doppeltAuf || davor === z.einfachAuf;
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
      insert = oeffnet(davor, z) ? z.doppeltAuf : z.doppeltZu;
    } else if (oeffnet(davor, z)) {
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

/**
 * Ein gerade zum Schlusszeichen gewordenes einfaches Anführungszeichen, auf das
 * direkt ein Buchstabe folgt, war ein Apostroph (`geht's` in einem Zitat).
 */
function nachkorrektur(view: EditorView, pos: number, text: string): boolean {
  if (!/^\p{L}$/u.test(text)) return false;
  const u = view.state.field(letzteUmwandlung, false);
  const regeln = view.state.facet(typografieConfig);
  if (!u || u.getippt !== "'" || u.to !== pos || regeln.anfuehrungszeichen === "aus") return false;
  if (view.state.sliceDoc(pos - 1, pos) !== ZEICHEN[regeln.anfuehrungszeichen].einfachZu) return false;
  view.dispatch({
    changes: { from: pos - 1, to: pos, insert: APOSTROPH + text },
    selection: { anchor: pos + text.length },
    userEvent: "input.type",
    scrollIntoView: true,
  });
  return true;
}

const eingabe = EditorView.inputHandler.of((view, from, to, text) => {
  if (view.composing || view.state.readOnly || from !== to) return false;
  const { ranges, main } = view.state.selection;
  if (ranges.length !== 1 || !main.empty || main.head !== from) return false;
  if (nachkorrektur(view, from, text)) return true;
  if (!['"', "'", "-", " "].includes(text)) return false;
  const u = umwandlung(view.state, from, text);
  // Der Knoten vor dem Cursor enthält auch den Bindestrich davor.
  if (!u || ausgenommen(view.state, from, text)) return false;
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
        if (!u || view.state.readOnly || ranges.length !== 1 || !main.empty || main.head !== u.to) return false;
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
