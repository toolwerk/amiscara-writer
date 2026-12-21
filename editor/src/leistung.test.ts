/// <reference types="node" />
import { readFileSync } from "node:fs";
import { EditorView } from "@codemirror/view";
import { expect, test } from "vitest";
import { createEditor } from "./editor";

// Misst die Editor-Fläche mit dem größten Kapitel der Messreihe gegen die Grenzen aus
// docs/leistung.md. Läuft nur über scripts/leistung.sh. happy-dom zeichnet nicht: Gemessen
// wird, was die Erweiterungen je Tastendruck rechnen.
const kapitel = process.env.LEISTUNG_KAPITEL;
// Zusatz hinter dem Namen jeder Zeile, etwa wenn nebenher ein Index entsteht.
const zusatz = process.env.LEISTUNG_ZUSATZ ?? "";

const LAEUFE = 5;
const TASTEN = 50;
const LADEN_MS = 100;
const TASTE_MS = 16;

function dauer(schritt: () => void): number {
  const beginn = performance.now();
  schritt();
  return performance.now() - beginn;
}

test.skipIf(!kapitel)("das größte Kapitel bleibt beim Tippen flüssig", () => {
  const text = readFileSync(kapitel!, "utf8");
  const parent = document.body.appendChild(document.createElement("div"));
  const editor = createEditor(parent);
  const view = EditorView.findFromDOM(parent.querySelector<HTMLElement>(".cm-editor")!)!;

  const sortiert = (zeiten: number[]) => zeiten.sort((a, b) => a - b);
  const laden = sortiert(
    Array.from({ length: LAEUFE }, () => {
      editor.setText("");
      return dauer(() => editor.setText(text));
    }),
  );
  expect(editor.getText()).toBe(text);

  const mitte = Math.floor(text.length / 2);
  const lauf = (_: unknown, nr: number) => {
    const zeiten = Array.from({ length: TASTEN }, (_, n) => {
      const from = mitte + nr * TASTEN + n;
      return dauer(() =>
        view.dispatch({
          changes: { from, insert: "a" },
          selection: { anchor: from + 1 },
          userEvent: "input.type",
        }),
      );
    });
    return sortiert(zeiten)[Math.ceil(TASTEN * 0.95) - 1];
  };
  const tasten = sortiert(Array.from({ length: LAEUFE }, lauf));
  expect(editor.getText().length).toBe(text.length + LAEUFE * TASTEN);

  const mittlerer = Math.floor(LAEUFE / 2);
  const zeilen: [string, number, number, number][] = [
    [`Größtes Kapitel in den Editor${zusatz}`, laden[mittlerer], laden[0], LADEN_MS],
    [`Tastendruck im Editor (95. Perzentil)${zusatz}`, tasten[mittlerer], tasten[0], TASTE_MS],
  ];
  const s = (ms: number) => (ms / 1000).toFixed(4);
  console.log(
    [
      "| Messpunkt | Median s | Schnellster s | Grenze s | Ergebnis |",
      "|---|---|---|---|---|",
      ...zeilen.map(
        ([name, wert, bester, grenze]) =>
          `| ${name} | ${s(wert)} | ${s(bester)} | ${grenze / 1000} | ${wert <= grenze ? "ok" : "über"} |`,
      ),
    ].join("\n"),
  );
  expect(zeilen.filter(([, wert, , grenze]) => wert > grenze).map(([name]) => name)).toEqual([]);
});
