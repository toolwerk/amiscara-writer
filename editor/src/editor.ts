import { defaultKeymap, history, historyKeymap, isolateHistory } from "@codemirror/commands";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { searchKeymap } from "@codemirror/search";
import { Annotation, Compartment, EditorState, type Extension } from "@codemirror/state";
import { drawSelection, EditorView, keymap } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { absatzsatz } from "./absatz";
import { auszeichnungEingabe, fett, kursiv } from "./auszeichnung";
import type { BridgeEditor } from "./bridge";
import { funde, fundStelle, setzeFunde } from "./funde";
import { merkeStand, nameAmCursor, namen, setzeNamen } from "./namen";
import { fuegeFussnoteEin, fussnotenMarkdown, fussnoteTag, springeZuFussnote } from "./fussnoten";
import { type CursorName, type NeueMarke, type Schreibmodus, SCHREIBMODUS_AUS, type Typografie, TYPOGRAFIE_AUS } from "./protocol";
import { ohneZentrieren, schreibmodus, schreibmodusConfig, zentriere } from "./schreibmodus";
import { typografie, typografieConfig } from "./typografie";
import { werkstatt } from "./werkstatt";

/**
 * Hervorhebung im Quelltext: jedes Token bekommt eine Klasse `tok-<name>`,
 * Aussehen und Farben stehen in `style.css`.
 */
const markdownHighlight = HighlightStyle.define([
  { tag: t.heading1, class: "tok-heading tok-h1" },
  { tag: t.heading2, class: "tok-heading tok-h2" },
  { tag: t.heading3, class: "tok-heading tok-h3" },
  { tag: t.heading4, class: "tok-heading tok-h4" },
  { tag: t.heading5, class: "tok-heading tok-h5" },
  { tag: t.heading6, class: "tok-heading tok-h6" },
  { tag: t.emphasis, class: "tok-emphasis" },
  { tag: t.strong, class: "tok-strong" },
  { tag: t.link, class: "tok-link" },
  { tag: t.url, class: "tok-url" },
  { tag: t.quote, class: "tok-quote" },
  { tag: t.list, class: "tok-list" },
  { tag: t.monospace, class: "tok-monospace" },
  { tag: t.processingInstruction, class: "tok-mark" },
  { tag: t.contentSeparator, class: "tok-hr" },
  { tag: t.labelName, class: "tok-labelName" },
  { tag: t.string, class: "tok-string" },
  { tag: t.comment, class: "tok-comment" },
  { tag: fussnoteTag, class: "tok-fussnote" },
]);

/** Kennzeichnet Änderungen der Hülle (`replace`), die auch bei Schreibschutz gelten. */
const vonHuelle = Annotation.define<boolean>();

/**
 * Schreibschutz für alle Wege: `EditorState.readOnly` hält nur die Eingabe
 * des Browsers und Befehle auf, die ihn prüfen. Befehle und Handler, die selbst
 * `dispatch` aufrufen (auch die aus `@codemirror/lang-markdown`, etwa Enter in
 * Listen oder das Einfügen einer Adresse als Link), verwirft dieser Filter.
 */
const schreibschutzFilter = EditorState.transactionFilter.of((tr) =>
  tr.docChanged && tr.startState.readOnly && !tr.annotation(vonHuelle) ? [] : tr,
);

export function createEditor(parent: HTMLElement): BridgeEditor {
  let onDocChange = () => {};
  let onCursorNames: (eintraege: readonly string[], sicher: boolean, stelle: CursorName) => void = () => {};
  let onCursorNew: (name: string, art: NeueMarke["art"]) => void = () => {};
  // Die Regeln der Reihe gelten auch nach `setText`, das einen neuen State baut.
  let typografieStand: Typografie = TYPOGRAFIE_AUS;
  const typografieFach = new Compartment();
  // Wie die Typografie: Der Schreibschutz übersteht `setText`.
  let schreibschutz = false;
  const schreibschutzFach = new Compartment();
  // Auch die Schreibmodi überstehen `setText`.
  let schreibmodusStand: Schreibmodus = SCHREIBMODUS_AUS;
  const schreibmodusFach = new Compartment();

  const extensions: Extension[] = [
    history(),
    drawSelection(),
    // Vor `defaultKeymap`: Dort ist Mod-i die Auswahl des umgebenden Knotens.
    keymap.of([
      { key: "Mod-i", run: kursiv },
      { key: "Mod-b", run: fett },
      { key: "Mod-Alt-n", run: fuegeFussnoteEin },
      { key: "Mod-Alt-j", run: springeZuFussnote },
      ...defaultKeymap,
      ...historyKeymap,
      ...searchKeymap,
    ]),
    fussnotenMarkdown(),
    werkstatt(),
    typografie(),
    auszeichnungEingabe,
    absatzsatz(),
    schreibmodus(),
    funde(),
    namen(
      (eintraege, sicher, stelle) => onCursorNames(eintraege, sicher, stelle),
      (name, art) => onCursorNew(name, art),
    ),
    schreibschutzFilter,
    EditorView.lineWrapping,
    syntaxHighlighting(markdownHighlight),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) onDocChange();
    }),
  ];

  const createState = (doc: string) =>
    EditorState.create({
      doc,
      extensions: [
        extensions,
        typografieFach.of(typografieConfig.of(typografieStand)),
        schreibschutzFach.of(EditorState.readOnly.of(schreibschutz)),
        schreibmodusFach.of(schreibmodusConfig.of(schreibmodusStand)),
      ],
    });
  const view = new EditorView({ state: createState(""), parent });

  const springeZu = (position: number) => {
    // Die Schreibmaschine hält auch die angesprungene Zeile in der Mitte.
    const rollen = schreibmodusStand.schreibmaschine ? zentriere(position) : EditorView.scrollIntoView(position, { y: "start" });
    view.dispatch({ selection: { anchor: position }, effects: rollen, annotations: ohneZentrieren.of(true) });
  };

  return {
    getText: () => view.state.doc.toString(),
    setText(text) {
      // Neuer State: Der Verlauf ist leer, der Listener feuert nicht.
      view.setState(createState(text));
      // Die Rollposition gehört zum alten Text und bliebe sonst stehen.
      view.scrollDOM.scrollTop = 0;
    },
    replaceText(text) {
      // Wie der Editor selbst mit `\n` rechnen, sonst entstünden aus `\r\n` zusätzliche Zeilen.
      const change = minimalChange(view.state.doc.toString(), text.replace(/\r\n?/g, "\n"));
      if (!change) return;
      // Eigener Schritt im Verlauf: Tippen davor und danach hängt sich nicht an.
      view.dispatch({
        changes: change,
        userEvent: "input.format",
        // Text von außen rollt nicht, auch nicht im Schreibmaschinenmodus.
        annotations: [isolateHistory.of("full"), vonHuelle.of(true), ohneZentrieren.of(true)],
      });
    },
    getSelection() {
      const { head, anchor } = view.state.selection.main;
      return { cursor: head, anchor };
    },
    setCursor(position) {
      view.dispatch({ selection: { anchor: position }, scrollIntoView: true });
    },
    springeZu,
    springeZuZeile(zeile) {
      // Die Zeile eines Funds ist seit dem Prüflauf vielleicht gewandert.
      springeZu(fundStelle(view.state, zeile));
    },
    setFunde(liste, behalten) {
      view.dispatch({ effects: setzeFunde.of({ funde: liste, behalten }) });
    },
    setTypografie(regeln) {
      typografieStand = regeln;
      view.dispatch({ effects: typografieFach.reconfigure(typografieConfig.of(regeln)) });
    },
    setSchreibschutz(an) {
      schreibschutz = an;
      view.dispatch({ effects: schreibschutzFach.reconfigure(EditorState.readOnly.of(an)) });
    },
    setSchreibmodus(modus) {
      const eingeschaltet = modus.schreibmaschine && !schreibmodusStand.schreibmaschine;
      schreibmodusStand = modus;
      const effects = [schreibmodusFach.reconfigure(schreibmodusConfig.of(modus))];
      // Beim Einschalten steht die Zeile mit dem Cursor sofort in der Mitte.
      if (eingeschaltet) effects.push(zentriere(view.state.selection.main.head));
      view.dispatch({ effects });
    },
    focus: () => view.focus(),
    onChange(listener) {
      onDocChange = listener;
    },
    merkeStand(version) {
      view.dispatch({ effects: merkeStand.of(version) });
    },
    setNamen(version, marken, karten, neue = [], daten = []) {
      view.dispatch({ effects: setzeNamen.of({ version, marken, karten, neue, daten }) });
    },
    onCursorNames(listener) {
      onCursorNames = listener;
    },
    onCursorNew(listener) {
      onCursorNew = listener;
    },
    nameAmCursor: () => nameAmCursor(view.state),
  };
}

/**
 * Kleinste einzelne Änderung von `before` zu `after`: der Teil zwischen
 * gleichem Anfang und gleichem Ende, damit Cursor und Auswahl daneben stehen
 * bleiben. `null`, wenn beide gleich sind.
 */
function minimalChange(before: string, after: string): { from: number; to: number; insert: string } | null {
  if (before === after) return null;
  const max = Math.min(before.length, after.length);
  let start = 0;
  while (start < max && before.charCodeAt(start) === after.charCodeAt(start)) start++;
  // Ein Zeichen aus zwei UTF-16-Einheiten nicht teilen.
  if (start > 0 && isHighSurrogate(before.charCodeAt(start - 1))) start--;
  let end = 0;
  while (
    end < max - start &&
    before.charCodeAt(before.length - 1 - end) === after.charCodeAt(after.length - 1 - end)
  ) {
    end++;
  }
  if (end > 0 && isLowSurrogate(before.charCodeAt(before.length - end))) end--;
  return { from: start, to: before.length - end, insert: after.slice(start, after.length - end) };
}

const isHighSurrogate = (code: number) => code >= 0xd800 && code <= 0xdbff;
const isLowSurrogate = (code: number) => code >= 0xdc00 && code <= 0xdfff;
