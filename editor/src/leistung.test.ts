/// <reference types="node" />
import { existsSync, readFileSync } from "node:fs";
import { EditorView } from "@codemirror/view";
import { expect, test } from "vitest";
import { createEditor } from "./editor";

// Misst die Editor-Fläche mit dem größten Kapitel der Messreihe gegen die Grenzen aus
// docs/leistung.md. Läuft nur über scripts/leistung.sh. happy-dom zeichnet nicht: Gemessen
// wird, was die Erweiterungen je Tastendruck rechnen.
const kapitel = process.env.LEISTUNG_KAPITEL;
// Zusatz hinter dem Namen jeder Zeile, etwa wenn nebenher ein Index entsteht.
const zusatz = process.env.LEISTUNG_ZUSATZ ?? "";
// Ordner, in dem scripts/leistung.sh nebenher den Index aufbaut: Die Schleife zählt dort
// begonnene und fertige Aufbauten. Am Anfang und am Ende der Messung muss einer laufen.
const aufbau = process.env.LEISTUNG_AUFBAU;

function zeilen(datei: string): number {
  return existsSync(datei) ? readFileSync(datei, "utf8").split("\n").length - 1 : 0;
}

function aufbauLaeuft(): boolean {
  return !aufbau || zeilen(`${aufbau}/begonnen`) > zeilen(`${aufbau}/laeufe`);
}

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
  // Höchstens 5 s auf den nächsten Aufbau warten; zwischen zwei Aufbauten liegen nur
  // Millisekunden.
  for (const ende = Date.now() + 5000; !aufbauLaeuft() && Date.now() < ende; );
  expect(aufbauLaeuft(), "kein Aufbau des Index zu Beginn der Messung").toBe(true);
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

  // Mit einer Marke je Satz (jeder Satz der Messreihe hat einen Verweis) und vier
  // gemerkten Ständen, die jeder Tastendruck mitführt.
  editor.setText(text);
  const marken = [...text.matchAll(/\[\[[^\]]+\]\]/g)].map((treffer, n) => ({
    von: treffer.index,
    bis: treffer.index + treffer[0].length,
    eintraege: [`figure:figur-${n % 500}`],
    sicher: n % 7 !== 0,
  }));
  expect(marken.length).toBeGreaterThan(1000);
  editor.merkeStand(0);
  editor.setNamen(0, marken, []);
  for (let stand = 1; stand <= 3; stand++) editor.merkeStand(stand);
  expect(parent.querySelector(".cm-name")).not.toBeNull();
  const mitNamen = sortiert(Array.from({ length: LAEUFE }, lauf));
  expect(parent.querySelector(".cm-name")).not.toBeNull();

  // Dazu ein neuer Name je Satz: das Wort hinter dem Verweis.
  editor.setText(text);
  const neue = [...text.matchAll(/\]\] ([^\s.,]+)/g)].map((treffer) => {
    const von = treffer.index + 3;
    return { von, bis: von + treffer[1].length, name: treffer[1], art: "figure" as const };
  });
  expect(neue.length).toBeGreaterThan(1000);
  editor.merkeStand(0);
  editor.setNamen(0, marken, [], neue);
  for (let stand = 1; stand <= 3; stand++) editor.merkeStand(stand);
  expect(parent.querySelector(".cm-name-neu")).not.toBeNull();
  const mitNeuen = sortiert(Array.from({ length: LAEUFE }, lauf));
  expect(parent.querySelector(".cm-name-neu")).not.toBeNull();

  expect(aufbauLaeuft(), "kein Aufbau des Index am Ende der Messung").toBe(true);

  const mittlerer = Math.floor(LAEUFE / 2);
  const zeilen: [string, number, number, number][] = [
    [`Größtes Kapitel in den Editor${zusatz}`, laden[mittlerer], laden[0], LADEN_MS],
    [`Tastendruck im Editor (95. Perzentil)${zusatz}`, tasten[mittlerer], tasten[0], TASTE_MS],
    [`Tastendruck mit Namen im Text (95. Perzentil)${zusatz}`, mitNamen[mittlerer], mitNamen[0], TASTE_MS],
    [`Tastendruck mit neuen Namen im Text (95. Perzentil)${zusatz}`, mitNeuen[mittlerer], mitNeuen[0], TASTE_MS],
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
