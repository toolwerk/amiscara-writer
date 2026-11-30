import { defaultKeymap, history, historyKeymap, isolateHistory } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { searchKeymap } from "@codemirror/search";
import { EditorState, type Extension } from "@codemirror/state";
import { drawSelection, EditorView, keymap } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import type { BridgeEditor } from "./bridge";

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
]);

export function createEditor(parent: HTMLElement): BridgeEditor {
  let onDocChange = () => {};

  const extensions: Extension[] = [
    history(),
    drawSelection(),
    keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap]),
    markdown(),
    EditorView.lineWrapping,
    syntaxHighlighting(markdownHighlight),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) onDocChange();
    }),
  ];

  const createState = (doc: string) => EditorState.create({ doc, extensions });
  const view = new EditorView({ state: createState(""), parent });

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
      view.dispatch({ changes: change, userEvent: "input.format", annotations: isolateHistory.of("full") });
    },
    getSelection() {
      const { head, anchor } = view.state.selection.main;
      return { cursor: head, anchor };
    },
    setCursor(position) {
      view.dispatch({ selection: { anchor: position }, scrollIntoView: true });
    },
    focus: () => view.focus(),
    onChange(listener) {
      onDocChange = listener;
    },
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
