import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test } from "vitest";
import faelleText from "../../crates/writer-model/tests/werkstatt-faelle.json?raw";
import { fussnotenMarkdown } from "./fussnoten";
import { werkstatt, werkstattAnfang } from "./werkstatt";

/** Die Fälle, die auch der Kern prüft (`crates/writer-model/tests/werkstatt_faelle.rs`). */
const faelle = JSON.parse(faelleText) as { name: string; text: string; anfang: number | null }[];

function ansicht(doc: string): EditorView {
  const parent = document.body.appendChild(document.createElement("div"));
  const view = new EditorView({ state: EditorState.create({ doc, extensions: [fussnotenMarkdown(), werkstatt()] }), parent });
  ensureSyntaxTree(view.state, view.state.doc.length, 1000);
  // Ein leerer Schritt nach dem Parsen, damit das Plugin den fertigen Baum sieht.
  view.dispatch({});
  return view;
}

/** Je Zeile, ob sie zur Werkstatt gehört. */
const werkstattZeilen = (view: EditorView) =>
  [...view.dom.querySelectorAll(".cm-line")].map((line) => line.classList.contains("cm-werkstatt"));

afterEach(() => void document.body.replaceChildren());

describe("werkstattAnfang", () => {
  test("es gibt genug gemeinsame Fälle", () => {
    expect(faelle.length).toBeGreaterThanOrEqual(12);
  });

  test.each(faelle.map((f) => [f.name, f.text, f.anfang] as const))("%s", (_name, text, anfang) => {
    const state = EditorState.create({ doc: text, extensions: [fussnotenMarkdown()] });
    expect(werkstattAnfang(state)).toBe(anfang);
  });
});

describe("werkstatt", () => {
  test("Zeilen ab der Überschrift bis zum Ende tragen die Klasse, davor nicht", () => {
    const view = ansicht("# Kapitel\n\nText.\n\n## Werkstatt\n\n- Notiz\n");
    expect(werkstattZeilen(view)).toEqual([false, false, false, false, true, true, true, true]);
  });

  test("ohne Absatz davor gibt es keine Werkstatt, ein getippter Absatz schaltet sie ein", () => {
    const view = ansicht("# Kapitel\n\n## Anmerkungen\n\nNotiz\n");
    expect(werkstattZeilen(view)).toEqual([false, false, false, false, false, false]);
    view.dispatch({ changes: { from: 10, insert: "\nText.\n" } });
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
    view.dispatch({});
    expect(view.state.doc.toString()).toBe("# Kapitel\n\nText.\n\n## Anmerkungen\n\nNotiz\n");
    expect(werkstattZeilen(view)).toEqual([false, false, false, false, true, true, true, true]);
  });

  test("Text in der Werkstatt lässt sich ändern", () => {
    const view = ansicht("Text.\n\n## Werkstatt\n\nNotiz\n");
    const notiz = view.state.doc.toString().indexOf("Notiz");
    view.dispatch({ changes: { from: notiz, to: notiz + 5, insert: "Neue Notiz" } });
    expect(view.state.doc.toString()).toBe("Text.\n\n## Werkstatt\n\nNeue Notiz\n");
    expect(werkstattZeilen(view)).toEqual([false, false, true, true, true, true]);
  });
});
