import { Annotation, EditorState, type Extension, Facet, type Range, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView } from "@codemirror/view";
import { type Schreibmodus, SCHREIBMODUS_AUS } from "./protocol";

/**
 * Schreibmodi: Der Fokusmodus nimmt alles außer dem Absatz oder Satz mit dem
 * Cursor zurück, der Schreibmaschinenmodus hält die Zeile mit dem Cursor in
 * der Mitte des Fensters. Beide ändern nur Klassen und die Rollposition, nie
 * den Text. Das Aussehen steht in `style.css`.
 */

/** Stelle von `from` bis `to`, in UTF-16-Einheiten. */
export type Bereich = { from: number; to: number };

/** Die geltenden Schreibmodi; ohne Angabe sind beide aus. */
export const schreibmodusConfig = Facet.define<Schreibmodus, Schreibmodus>({
  combine: (werte) => werte[0] ?? SCHREIBMODUS_AUS,
});

/** Kennzeichnet Transaktionen, die selbst rollen oder nicht rollen sollen: Die Schreibmaschine lässt sie in Ruhe. */
export const ohneZentrieren = Annotation.define<boolean>();

const istLeer = (text: string) => text.trim() === "";

/**
 * Der Absatz um `pos`: die zusammenhängenden Zeilen ohne Leerzeile. Steht
 * `pos` in einer Leerzeile, ist es nur diese Zeile.
 */
export function absatzUm(doc: Text, pos: number): Bereich {
  const zeile = doc.lineAt(pos);
  if (istLeer(zeile.text)) return { from: zeile.from, to: zeile.to };
  let erste = zeile;
  while (erste.number > 1) {
    const davor = doc.line(erste.number - 1);
    if (istLeer(davor.text)) break;
    erste = davor;
  }
  let letzte = zeile;
  while (letzte.number < doc.lines) {
    const danach = doc.line(letzte.number + 1);
    if (istLeer(danach.text)) break;
    letzte = danach;
  }
  return { from: erste.from, to: letzte.to };
}

/**
 * Satzende: Punkt, Ausrufezeichen, Fragezeichen oder Auslassungspunkte, danach
 * schließende Anführungszeichen, Klammern, Auszeichnung und Fußnotenverweise
 * `[^1]`, wenn Leerraum oder das Textende folgt. Abkürzungen kennt die Regel
 * nicht. Die Suche setzt nur am Anfang einer Folge von Satzzeichen an, sonst
 * kostete eine lange Folge ohne Leerraum danach quadratisch viel Zeit. Aus
 * demselben Grund enthält die Marke eines Fußnotenverweises hier weder `[`
 * noch Satzzeichen: Sonst liefe sie über die nächsten Satzenden hinweg.
 */
const SATZENDE = /(?<![.!?…])[.!?…]+["'“”‘’»«›‹)\]*_]*(?:\[\^[^\]\s[.!?…]+\])*(?=\s|$)/g;

/**
 * Der Satz um `offset` im Text eines Absatzes, ohne Leerraum am Rand. Im
 * Leerraum zwischen zwei Sätzen gilt der Satz davor, vor dem ersten der erste.
 */
export function satzUm(text: string, offset: number): Bereich {
  const saetze: Bereich[] = [];
  let beginn = 0;
  const merke = (ende: number) => {
    const from = beginn + (text.slice(beginn, ende).match(/^\s*/)?.[0].length ?? 0);
    if (from < ende) saetze.push({ from, to: ende });
    beginn = ende;
  };
  for (const treffer of text.matchAll(SATZENDE)) merke(treffer.index + treffer[0].length);
  // Der angefangene Satz am Ende, ohne den Leerraum danach.
  merke(text.trimEnd().length);
  let satz = saetze[0];
  if (!satz) return { from: 0, to: 0 };
  for (const kandidat of saetze) {
    if (kandidat.from > offset) break;
    satz = kandidat;
  }
  return satz;
}

/**
 * Was der Fokusmodus hervorhebt: der Absatz und bei `satz` darin der Satz mit
 * dem Cursor. Eine Auswahl spannt von ihrem Anfang bis zu ihrem Ende.
 */
export function fokusBereich(state: EditorState, art: "absatz" | "satz"): { absatz: Bereich; satz: Bereich | null } {
  const { from, to } = state.selection.main;
  const erster = absatzUm(state.doc, from);
  const letzter = to === from ? erster : absatzUm(state.doc, to);
  const absatz = { from: erster.from, to: letzter.to };
  if (art === "absatz") return { absatz, satz: null };
  const anfang = satzUm(state.doc.sliceString(erster.from, erster.to), from - erster.from);
  const ende = to === from ? anfang : satzUm(state.doc.sliceString(letzter.from, letzter.to), to - letzter.from);
  return { absatz, satz: { from: erster.from + anfang.from, to: letzter.from + ende.to } };
}

const fokusZeile = Decoration.line({ class: "cm-fokus-zeile" });
const blass = Decoration.mark({ class: "cm-fokus-blass" });

/** Dekorationen des Fokusmodus: Klasse an den Zeilen des Absatzes, bei `satz` der Rest des Absatzes blass. */
export function fokusDekorationen(state: EditorState): DecorationSet {
  const { fokus } = state.facet(schreibmodusConfig);
  if (fokus === "aus") return Decoration.none;
  const { absatz, satz } = fokusBereich(state, fokus);
  const ranges: Range<Decoration>[] = [];
  const letzte = state.doc.lineAt(absatz.to).number;
  for (let n = state.doc.lineAt(absatz.from).number; n <= letzte; n++) {
    ranges.push(fokusZeile.range(state.doc.line(n).from));
  }
  if (satz) {
    if (absatz.from < satz.from) ranges.push(blass.range(absatz.from, satz.from));
    if (satz.to < absatz.to) ranges.push(blass.range(satz.to, absatz.to));
  }
  return Decoration.set(ranges, true);
}

const fokusFeld = StateField.define<DecorationSet>({
  create: fokusDekorationen,
  update(value, tr) {
    const geaendert = tr.startState.facet(schreibmodusConfig) !== tr.state.facet(schreibmodusConfig);
    return tr.docChanged || tr.selection || geaendert ? fokusDekorationen(tr.state) : value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/** Klassen am Editor, an denen `style.css` die Modi erkennt. */
const klassen = EditorView.editorAttributes.compute([schreibmodusConfig], (state) => {
  const { fokus, schreibmaschine } = state.facet(schreibmodusConfig);
  const namen = [fokus === "aus" ? "" : "cm-fokusmodus", schreibmaschine ? "cm-schreibmaschine" : ""];
  return { class: namen.filter(Boolean).join(" ") };
});

/** Rollt so, dass die Zeile von `position` in der Mitte steht. */
export const zentriere = (position: number) => EditorView.scrollIntoView(position, { y: "center" });

/** Klick, Ziehen und Ablegen mit der Maus und die Suche: Hier rollt die Schreibmaschine nicht. */
const OHNE_ROLLEN = ["select.pointer", "move.drop", "input.drop", "select.search"];

/**
 * Schreibmaschine: Nach jeder Änderung von Text oder Auswahl steht die Zeile
 * mit dem Cursor in der Mitte. Klick, Ziehen und Ablegen mit der Maus rollen
 * nicht, sonst liefe der Text unter dem Zeiger weg; die Suche rollt wie sonst
 * selbst zu ihrem Treffer.
 */
const schreibmaschine = EditorState.transactionExtender.of((tr) => {
  if (!tr.startState.facet(schreibmodusConfig).schreibmaschine) return null;
  if (!tr.docChanged && !tr.selection) return null;
  if (tr.annotation(ohneZentrieren) || OHNE_ROLLEN.some((ereignis) => tr.isUserEvent(ereignis))) return null;
  return { effects: zentriere(tr.newSelection.main.head) };
});

/** Fokus- und Schreibmaschinenmodus; der Stand kommt aus `schreibmodusConfig`. */
export function schreibmodus(): Extension {
  return [fokusFeld, klassen, schreibmaschine];
}
