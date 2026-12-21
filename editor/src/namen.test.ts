import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test } from "vitest";
import { createEditor } from "./editor";
import { karteDom, markenIn } from "./namen";
import type { NamenKarte, NamenMarke } from "./protocol";

const merle: NamenKarte = {
  schluessel: "figure:merle",
  name: "Merle Fanholt",
  art: "Figur",
  entwurf: true,
  zeilen: [{ label: "Beruf", wert: "Schreiberin" }],
  text: "Schreibt <b>Anträge</b>.",
};
const tannA: NamenKarte = { schluessel: "figure:greta", name: "Greta Tann", art: "Figur", zeilen: [] };
const tannB: NamenKarte = { schluessel: "figure:jost", name: "Jost Tann", art: "Figur", zeilen: [] };
const karten = [merle, tannA, tannB];

function marke(von: number, bis: number, eintraege: string[], sicher = true): NamenMarke {
  return { von, bis, eintraege, sicher };
}

function setup(text: string) {
  const parent = document.body.appendChild(document.createElement("div"));
  const editor = createEditor(parent);
  const view = EditorView.findFromDOM(parent.querySelector<HTMLElement>(".cm-editor")!)!;
  editor.setText(text);
  editor.merkeStand(0);
  const gemeldet: [readonly string[], boolean][] = [];
  editor.onCursorNames((eintraege, sicher) => gemeldet.push([eintraege, sicher]));
  /** Text und Klassen jeder Marke im DOM. */
  const markiert = () =>
    [...parent.querySelectorAll<HTMLElement>(".cm-name")].map((m) => [m.textContent, m.className]);
  /** Die Marken als Text mit ihren Einträgen. */
  const marken = () =>
    markenIn(view.state).map((m) => [view.state.sliceDoc(m.von, m.bis), m.eintraege.join(","), m.sicher]);
  const tippe = (pos: number, insert: string, bis = pos) =>
    view.dispatch({ changes: { from: pos, to: bis, insert }, selection: { anchor: pos + insert.length }, userEvent: "input.type" });
  return { editor, view, markiert, marken, gemeldet, tippe };
}

afterEach(() => void document.body.replaceChildren());

const TEXT = "Merle sah Tann.";

describe("Namen im Text", () => {
  test("markiert sichere Namen und Vorschläge mit eigenen Klassen", () => {
    const { editor, markiert } = setup(TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"]), marke(10, 14, ["figure:greta", "figure:jost"], false)], karten);
    expect(markiert()).toEqual([
      ["Merle", "cm-name"],
      ["Tann", "cm-name cm-name-vorschlag"],
    ]);
    expect(editor.getText()).toBe(TEXT);
  });

  test("ändert keinen Text und lässt den Verlauf leer", () => {
    const { editor, view } = setup(TEXT);
    let geaendert = 0;
    editor.onChange(() => geaendert++);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten);
    expect(geaendert).toBe(0);
    expect(undo(view)).toBe(false);
  });

  test("verschiebt Namen eines älteren Stands über das seither Getippte", () => {
    const { editor, marken, tippe } = setup(TEXT);
    tippe(6, "da ");
    editor.setNamen(0, [marke(0, 5, ["figure:merle"]), marke(10, 14, ["figure:greta", "figure:jost"], false)], karten);
    expect(marken()).toEqual([
      ["Merle", "figure:merle", true],
      ["Tann", "figure:greta,figure:jost", false],
    ]);
  });

  test("lässt Namen weg, in oder an denen seither getippt wurde", () => {
    const { editor, marken, tippe } = setup(TEXT);
    tippe(5, "s");
    editor.setNamen(0, [marke(0, 5, ["figure:merle"]), marke(10, 14, ["figure:jost"])], karten);
    expect(marken()).toEqual([["Tann", "figure:jost", true]]);
  });

  test("beim Tippen wandern die Marken mit, berührte fallen weg", () => {
    const { editor, marken, tippe } = setup(TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"]), marke(10, 14, ["figure:jost"])], karten);
    tippe(6, "nicht ");
    expect(marken()).toEqual([
      ["Merle", "figure:merle", true],
      ["Tann", "figure:jost", true],
    ]);
    tippe(20, "e");
    expect(marken()).toEqual([["Merle", "figure:merle", true]]);
  });

  test("verwirft Namen zu einem Stand, den die Fläche nicht kennt", () => {
    const { editor, marken } = setup(TEXT);
    editor.setNamen(5, [marke(0, 5, ["figure:merle"])], karten);
    expect(marken()).toEqual([]);
  });

  test("verwirft ältere Antworten nach einer neueren, derselbe Stand gilt erneut", () => {
    const { editor, marken, tippe } = setup(TEXT);
    tippe(TEXT.length, " Ja");
    editor.merkeStand(1);
    editor.setNamen(1, [marke(10, 14, ["figure:jost"])], karten);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten);
    expect(marken()).toEqual([["Tann", "figure:jost", true]]);
    editor.setNamen(1, [marke(0, 5, ["figure:merle"])], karten);
    expect(marken()).toEqual([["Merle", "figure:merle", true]]);
  });

  test("merkt sich höchstens vier Stände", () => {
    const { editor, marken, tippe } = setup(TEXT);
    for (let n = 1; n <= 4; n++) {
      tippe(TEXT.length + n - 1, "!");
      editor.merkeStand(n);
    }
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten);
    expect(marken()).toEqual([]);
    editor.setNamen(1, [marke(0, 5, ["figure:merle"])], karten);
    expect(marken()).toEqual([["Merle", "figure:merle", true]]);
  });

  test("ein neuer Text nimmt die Marken und gemerkten Stände weg", () => {
    const { editor, marken } = setup(TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten);
    editor.setText("Merle kam.");
    expect(marken()).toEqual([]);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten);
    expect(marken()).toEqual([]);
  });

  test("lässt Marken hinter dem Text und überlappende weg", () => {
    const { editor, marken } = setup(TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"]), marke(3, 8, ["figure:jost"]), marke(10, 99, ["figure:jost"])], karten);
    expect(marken()).toEqual([["Merle", "figure:merle", true]]);
  });
});

describe("Cursor an einem Namen", () => {
  test("meldet die Einträge, wenn der Cursor in oder an eine Marke kommt", () => {
    const { editor, view, gemeldet } = setup(TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"]), marke(10, 14, ["figure:greta", "figure:jost"], false)], karten);
    // Der Cursor steht am Anfang, also an Merle.
    expect(gemeldet).toEqual([[["figure:merle"], true]]);
    editor.setCursor(3);
    editor.setCursor(7);
    expect(gemeldet).toHaveLength(1);
    editor.setCursor(14);
    expect(gemeldet.at(-1)).toEqual([["figure:greta", "figure:jost"], false]);
    view.dispatch({ selection: { anchor: 12 } });
    expect(gemeldet).toHaveLength(2);
    editor.setCursor(2);
    expect(gemeldet.at(-1)).toEqual([["figure:merle"], true]);
  });

  test("nach einem neuen Text meldet derselbe Name erneut", () => {
    const { editor, gemeldet } = setup(TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten);
    editor.setText(TEXT);
    editor.merkeStand(0);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten);
    expect(gemeldet).toEqual([
      [["figure:merle"], true],
      [["figure:merle"], true],
    ]);
  });
});

describe("Karteikarte", () => {
  test("zeigt Name, Art, Entwurf, Felder und Text nur als Text", () => {
    const dom = karteDom({ eintraege: ["figure:merle"], sicher: true }, new Map(karten.map((k) => [k.schluessel, k])))!;
    expect(dom.querySelector("strong")?.textContent).toBe("Merle Fanholt");
    expect(dom.querySelector(".cm-namenkarte-art")?.textContent).toBe("Figur");
    expect(dom.querySelector(".cm-namenkarte-entwurf")?.textContent).toBe("Entwurf");
    expect([...dom.querySelectorAll("dt, dd")].map((e) => e.textContent)).toEqual(["Beruf", "Schreiberin"]);
    expect(dom.querySelector("p")?.textContent).toBe("Schreibt <b>Anträge</b>.");
    expect(dom.querySelector("b")).toBeNull();
    expect(dom.querySelector(".cm-namenkarte-vorschlag")).toBeNull();
  });

  test("zeigt bei einem Vorschlag alle möglichen Einträge", () => {
    const dom = karteDom(
      { eintraege: ["figure:greta", "figure:jost", "figure:fehlt"], sicher: false },
      new Map(karten.map((k) => [k.schluessel, k])),
    )!;
    expect(dom.querySelector(".cm-namenkarte-vorschlag")?.textContent).toBe("Vorschlag: 2 mögliche Einträge");
    expect([...dom.querySelectorAll("strong")].map((e) => e.textContent)).toEqual(["Greta Tann", "Jost Tann"]);
    expect(dom.querySelector(".cm-namenkarte-entwurf")).toBeNull();
  });

  test("ohne bekannte Karte gibt es keine", () => {
    expect(karteDom({ eintraege: ["figure:fehlt"], sicher: true }, new Map())).toBeNull();
  });
});
