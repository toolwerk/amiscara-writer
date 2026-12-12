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
    ]);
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
    editor.setFunde([{ zeile: 1, text: "Fund" }]);
    expect(geaendert).toBe(0);
    expect(view.state.doc.toString()).toBe("eins");
  });

  test("setzt mehrere Funde einer Zeile untereinander", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([
      { zeile: 2, text: "Erster" },
      { zeile: 2, text: "Zweiter" },
    ]);
    expect(markiert()).toEqual([["zwei", "Erster\nZweiter"]]);
  });

  test("lässt Zeilen hinter dem Textende weg", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([
      { zeile: 2, text: "da" },
      { zeile: 3, text: "weg" },
    ]);
    expect(markiert()).toEqual([["zwei", "da"]]);
  });

  test("eine neue Liste ersetzt die alte, eine leere nimmt alles weg", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([{ zeile: 1, text: "alt" }]);
    editor.setFunde([{ zeile: 2, text: "neu" }]);
    expect(markiert()).toEqual([["zwei", "neu"]]);
    editor.setFunde([]);
    expect(markiert()).toEqual([]);
  });

  test("die Markierung wandert mit ihrer Zeile", () => {
    const { editor, view, markiert } = setup("eins\nzwei\ndrei");
    editor.setFunde([{ zeile: 2, text: "Fund" }]);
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
    editor.setFunde([{ zeile: 2, text: "Fund" }]);
    view.dispatch({ changes: { from: view.state.doc.line(2).from, insert: "\n" } });
    expect(markiert()).toEqual([["zwei", "Fund"]]);
  });

  test("mit der gelöschten Zeile fällt die Markierung weg", () => {
    const { editor, view, markiert } = setup("eins\nzwei\ndrei");
    editor.setFunde([{ zeile: 2, text: "Fund" }]);
    // Von mitten in Zeile 1 bis mitten in Zeile 3.
    view.dispatch({ changes: { from: 2, to: 11 } });
    expect(view.state.doc.toString()).toBe("eirei");
    expect(markiert()).toEqual([]);
  });

  test("setText nimmt die Markierungen weg, replaceText lässt sie wandern", () => {
    const { editor, markiert } = setup("eins\nzwei");
    editor.setFunde([{ zeile: 2, text: "Fund" }]);
    editor.replaceText("null\neins\nzwei");
    expect(markiert()).toEqual([["zwei", "Fund"]]);
    editor.setText("eins\nzwei");
    expect(markiert()).toEqual([]);
  });

  test("markiert auch bei Schreibschutz", () => {
    const { editor, markiert } = setup("eins");
    editor.setSchreibschutz(true);
    editor.setFunde([{ zeile: 1, text: "Fund" }]);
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
    editor.setFunde([{ zeile: 2, text: "Fund" }]);
    view.dispatch({ changes: { from: 0, insert: "null\n" } });
    editor.springeZuZeile(2);
    // Die Zeile "zwei" ist jetzt die dritte.
    expect(editor.getSelection().cursor).toBe(view.state.doc.line(3).from);
    // Eine Zeile ohne Markierung zählt wie genannt.
    editor.springeZuZeile(1);
    expect(editor.getSelection().cursor).toBe(0);
  });
});
