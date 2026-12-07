import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test } from "vitest";
import { absatzsatz } from "./absatz";
import { fussnotenMarkdown } from "./fussnoten";

/** Klassen je Zeile, `-` für keine. */
function klassen(doc: string): string[] {
  const parent = document.body.appendChild(document.createElement("div"));
  const view = new EditorView({ state: EditorState.create({ doc, extensions: [fussnotenMarkdown(), absatzsatz()] }), parent });
  ensureSyntaxTree(view.state, view.state.doc.length, 1000);
  // Ein leerer Schritt nach dem Parsen, damit das Feld den fertigen Baum sieht.
  view.dispatch({});
  return [...parent.querySelectorAll(".cm-line")].map((line) =>
    [...line.classList].filter((c) => c !== "cm-line" && c !== "cm-activeLine").join(" ") || "-",
  );
}

afterEach(() => void document.body.replaceChildren());

describe("absatzsatz", () => {
  test("zieht ab dem zweiten Absatz ein, die Leerzeile davor ist schmal", () => {
    expect(klassen("Erster\nZeile zwei\n\nZweiter\n\n\nDritter")).toEqual([
      "-",
      "-",
      "cm-absatz-luecke",
      "cm-absatz-einzug",
      "cm-absatz-luecke",
      "cm-absatz-luecke",
      "cm-absatz-einzug",
    ]);
  });

  test.each([
    ["Überschrift", "# Titel\n\nText", ["-", "-", "-"]],
    ["Trenner", "Vorher\n\n---\n\nText", ["-", "-", "cm-szenenwechsel", "-", "-"]],
    ["Liste", "- Punkt\n\nText", ["-", "-", "-"]],
    ["Codeblock", "```\nx\n```\n\nText", ["-", "-", "-", "-", "-"]],
  ])("kein Einzug nach %s", (_name, doc, erwartet) => {
    expect(klassen(doc)).toEqual(erwartet);
  });

  test("Zitat: jede Zeile abgesetzt, kein Einzug darin und danach", () => {
    expect(klassen("Vorher\n\n> Eins\n>\n> Zwei\n\nDanach\n\nWeiter")).toEqual([
      "-",
      "-",
      "cm-zitat",
      "cm-zitat",
      "cm-zitat",
      "-",
      "-",
      "cm-absatz-luecke",
      "cm-absatz-einzug",
    ]);
  });

  test("Szenenwechsel: nur ein Trenner im Text, nicht das Front Matter und nicht im Zitat", () => {
    expect(klassen("---\ntitel: x\n---\n\nEins\n\n***\n\n> ---\n\nZwei")).toEqual([
      "-",
      "-",
      "-",
      "-",
      "-",
      "-",
      "cm-szenenwechsel",
      "-",
      "cm-zitat",
      "-",
      "-",
    ]);
  });

  test("Front Matter zählt nicht, der erste Absatz danach bleibt ohne Einzug", () => {
    expect(klassen("---\ntitel: x\n---\n\nErster\n\nZweiter")).toEqual([
      "-",
      "-",
      "-",
      "-",
      "-",
      "cm-absatz-luecke",
      "cm-absatz-einzug",
    ]);
  });

  test("Absätze im Front Matter bekommen keinen Einzug", () => {
    expect(klassen("---\na: 1\n\nb: 2\n\n---\n\nText")).toEqual(["-", "-", "-", "-", "-", "-", "-", "-"]);
  });

  test("Fußnotendefinition zwischen zwei Absätzen: abgesetzt, der Absatz danach eingezogen", () => {
    expect(klassen("Erster.[^1]\n\n[^1]: Notiz\n    weiter\n\nZweiter")).toEqual([
      "-",
      "cm-absatz-luecke",
      "cm-fussnote",
      "cm-fussnote",
      "cm-absatz-luecke",
      "cm-absatz-einzug",
    ]);
  });

  test("Fußnote mit zweitem Absatz: alle Zeilen abgesetzt, ohne Einzug", () => {
    expect(klassen("[^1]: Eins\n\n    Zwei\n\nText")).toEqual(["cm-fussnote", "cm-fussnote", "cm-fussnote", "-", "-"]);
  });

  test("passt die Klassen beim Tippen an", () => {
    const parent = document.body.appendChild(document.createElement("div"));
    const view = new EditorView({
      state: EditorState.create({ doc: "Eins", extensions: [fussnotenMarkdown(), absatzsatz()] }),
      parent,
    });
    view.dispatch({ changes: { from: 4, insert: "\n\nZwei" } });
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
    view.dispatch({});
    expect(parent.querySelectorAll(".cm-absatz-einzug")).toHaveLength(1);
    expect(view.state.doc.toString()).toBe("Eins\n\nZwei");
  });
});
