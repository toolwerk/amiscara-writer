import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test } from "vitest";
import { createEditor } from "./editor";

function setup(text: string) {
  const parent = document.body.appendChild(document.createElement("div"));
  const editor = createEditor(parent);
  const view = EditorView.findFromDOM(parent.querySelector<HTMLElement>(".cm-editor")!)!;
  editor.setText(text);
  /** Text und Hinweis jeder markierten Zeile. */
  const markiert = () =>
    [...parent.querySelectorAll<HTMLElement>(".cm-line.cm-fund")].map((zeile) => [zeile.textContent, zeile.title]);
  return { editor, view, markiert };
}

afterEach(() => void document.body.replaceChildren());

describe("Funde im Text", () => {
  test("markiert die genannten Zeilen mit dem Fund als Hinweis", () => {
    const { editor, markiert } = setup("eins\nzwei\ndrei");
    editor.setFunde([
      { zeile: 3, text: "Fund C" },
      { zeile: 1, text: "Fund A" },
    ], false);
    expect(markiert()).toEqual([
      ["eins", "Fund A"],
      ["drei", "Fund C"],
    ]);
    expect(editor.getText()).toBe("eins\nzwei\ndrei");
  });

  test("meldet keine Änderung und lässt den Verlauf leer", () => {
    const { editor, view } = setup("eins");
    let geaendert = 0;
    editor.onChange(() => geaendert++);
    editor.setFunde([{ zeile: 1, text: "Fund" }], false);
    editor.setFunde([{ zeile: 1, text: "Fund", verborgen: true }], true);
    editor.springeZuZeile(1);
    expect(geaendert).toBe(0);
    expect(view.state.doc.toString()).toBe("eins");
    // Kein Schritt für Rückgängig.
    expect(undo(view)).toBe(false);
  });

  test("setzt mehrere Funde einer Zeile untereinander", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([
      { zeile: 2, text: "Erster" },
      { zeile: 2, text: "Zweiter" },
    ], false);
    expect(markiert()).toEqual([["zwei", "Erster\nZweiter"]]);
  });

  test("lässt Zeilen hinter dem Textende weg", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([
      { zeile: 2, text: "da" },
      { zeile: 3, text: "weg" },
    ], false);
    expect(markiert()).toEqual([["zwei", "da"]]);
  });

  test("eine neue Liste ersetzt die alte, eine leere nimmt alles weg", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([{ zeile: 1, text: "alt" }], false);
    editor.setFunde([{ zeile: 2, text: "neu" }], false);
    expect(markiert()).toEqual([["zwei", "neu"]]);
    editor.setFunde([], false);
    expect(markiert()).toEqual([]);
  });

  test("die Markierung wandert mit ihrer Zeile", () => {
    const { editor, view, markiert } = setup("eins\nzwei\ndrei");
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    // Zeilen davor einfügen.
    view.dispatch({ changes: { from: 0, insert: "null\n\n" } });
    expect(markiert()).toEqual([["zwei", "Fund"]]);
    // Am Anfang der Zeile tippen.
    const anfang = view.state.doc.line(4).from;
    view.dispatch({ changes: { from: anfang, insert: "Und " } });
    expect(markiert()).toEqual([["Und zwei", "Fund"]]);
    // In der Zeile tippen.
    view.dispatch({ changes: { from: anfang + 8, insert: "!" } });
    expect(markiert()).toEqual([["Und zwei!", "Fund"]]);
  });

  test("ein Umbruch am Zeilenanfang lässt die Markierung beim Text", () => {
    const { editor, view, markiert } = setup("eins\nzwei");
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    view.dispatch({ changes: { from: view.state.doc.line(2).from, insert: "\n" } });
    expect(markiert()).toEqual([["zwei", "Fund"]]);
  });

  test("mit der gelöschten Zeile fällt die Markierung weg", () => {
    const { editor, view, markiert } = setup("eins\nzwei\ndrei");
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    // Von mitten in Zeile 1 bis mitten in Zeile 3.
    view.dispatch({ changes: { from: 2, to: 11 } });
    expect(view.state.doc.toString()).toBe("eirei");
    expect(markiert()).toEqual([]);
  });

  test("mit der ganzen Zeile samt Umbruch fällt die Markierung weg", () => {
    const { editor, view, markiert } = setup("eins\nzwei\ndrei");
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    // Vom Anfang der Zeile 2 bis zum Anfang der Zeile 3.
    view.dispatch({ changes: { from: 5, to: 10 } });
    expect(view.state.doc.toString()).toBe("eins\ndrei");
    expect(markiert()).toEqual([]);
  });

  test("wird der Text der Zeile ersetzt, fällt die Markierung weg", () => {
    const { editor, view, markiert } = setup("eins\nzwei\ndrei");
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    view.dispatch({ changes: { from: 5, to: 9, insert: "neu" } });
    expect(markiert()).toEqual([]);
    // Ein Teil der Zeile reicht dafür nicht.
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    view.dispatch({ changes: { from: 5, to: 7, insert: "N" } });
    expect(markiert()).toEqual([["Nu", "Fund"]]);
  });

  test("behalten lässt die Funde an ihrer gewanderten Stelle und blendet aus und ein", () => {
    const { editor, view, markiert } = setup("eins\nzwei\ndrei\nvier");
    const a = { zeile: 2, text: "Fund A" };
    const b = { zeile: 4, text: "Fund B" };
    editor.setFunde([a, b], false);
    view.dispatch({ changes: { from: 0, insert: "null\n\n" } });
    // Fund A ist erledigt: Er verschwindet, Fund B bleibt bei seiner Zeile.
    editor.setFunde([{ ...a, verborgen: true }, b], true);
    expect(markiert()).toEqual([["vier", "Fund B"]]);
    // Der Sprung findet auch die verborgene Stelle.
    editor.springeZuZeile(2);
    expect(editor.getSelection().cursor).toBe(view.state.doc.line(4).from);
    // Zurückgenommen: Fund A steht wieder an seiner gewanderten Zeile.
    editor.setFunde([a, b], true);
    expect(markiert()).toEqual([
      ["zwei", "Fund A"],
      ["vier", "Fund B"],
    ]);
    // Was die Liste nicht mehr nennt, entfällt; Unbekanntes kommt mit behalten nicht dazu.
    editor.setFunde([b, { zeile: 1, text: "Neu" }], true);
    expect(markiert()).toEqual([["vier", "Fund B"]]);
    editor.setFunde([a, b], true);
    expect(markiert()).toEqual([["vier", "Fund B"]]);
  });

  test("behalten hält zwei gleiche Funde einer Zeile auseinander", () => {
    const { editor, markiert } = setup("eins");
    const fund = { zeile: 1, text: "Fund" };
    editor.setFunde([fund, fund], false);
    editor.setFunde([fund, { ...fund, verborgen: true }], true);
    expect(markiert()).toEqual([["eins", "Fund"]]);
    editor.setFunde([fund, fund], true);
    expect(markiert()).toEqual([["eins", "Fund\nFund"]]);
  });

  test("verborgene Funde sind nicht ausgezeichnet", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([{ zeile: 1, text: "Fund", verborgen: true }, { zeile: 2, text: "offen" }], false);
    expect(markiert()).toEqual([["zwei", "offen"]]);
  });

  test("setText nimmt die Markierungen weg, replaceText lässt sie wandern", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    editor.replaceText("null\neins\nzwei");
    expect(markiert()).toEqual([["zwei", "Fund"]]);
    editor.setText("eins\nzwei");
    expect(markiert()).toEqual([]);
  });

  test("markiert auch bei Schreibschutz", () => {
    const { editor, markiert } = setup("eins");
    editor.setSchreibschutz(true);
    editor.setFunde([{ zeile: 1, text: "Fund" }], false);
    expect(markiert()).toEqual([["eins", "Fund"]]);
  });
});

describe("springeZuZeile", () => {
  test("setzt den Cursor an den Anfang der Zeile, begrenzt auf den Text", () => {
    const { editor } = setup("eins\nzwei\ndrei");
    editor.springeZuZeile(2);
    expect(editor.getSelection()).toEqual({ cursor: 5, anchor: 5 });
    editor.springeZuZeile(99);
    expect(editor.getSelection()).toEqual({ cursor: 10, anchor: 10 });
    editor.springeZuZeile(-4);
    expect(editor.getSelection()).toEqual({ cursor: 0, anchor: 0 });
  });

  test("folgt der Markierung, die mit der Zeile kam", () => {
    const { editor, view } = setup("eins\nzwei\ndrei");
    editor.setFunde([{ zeile: 2, text: "Fund" }], false);
    view.dispatch({ changes: { from: 0, insert: "null\n" } });
    editor.springeZuZeile(2);
    // Die Zeile "zwei" ist jetzt die dritte.
    expect(editor.getSelection().cursor).toBe(view.state.doc.line(3).from);
    // Eine Zeile ohne Markierung zählt wie genannt.
    editor.springeZuZeile(1);
    expect(editor.getSelection().cursor).toBe(0);
  });
});
