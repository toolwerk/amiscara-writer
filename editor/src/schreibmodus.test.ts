import { EditorState, Text, type Transaction, type TransactionSpec } from "@codemirror/state";
import { describe, expect, test } from "vitest";
import type { Schreibmodus } from "./protocol";
import {
  absatzUm,
  fokusBereich,
  fokusDekorationen,
  ohneZentrieren,
  satzUm,
  schreibmodus,
  schreibmodusConfig,
} from "./schreibmodus";
import { erwarteLineareZeit } from "./testzeit";

function zustand(doc: string, modus: Partial<Schreibmodus>, anchor = 0, head = anchor) {
  return EditorState.create({
    doc,
    selection: { anchor, head },
    extensions: [schreibmodus(), schreibmodusConfig.of({ fokus: "aus", schreibmaschine: false, ...modus })],
  });
}

/** Der Rollauftrag einer Transaktion: Stelle und senkrechte Lage, sonst `null`. */
function rollauftrag(tr: Transaction): { head: number; y: string } | null {
  for (const effect of tr.effects) {
    const value = effect.value as { range?: { head: number }; y?: string } | undefined;
    if (value?.range && value.y) return { head: value.range.head, y: value.y };
  }
  return null;
}

describe("absatzUm", () => {
  const doc = Text.of(["Eins a", "Eins b", "", "Zwei", "   ", "Drei"]);

  test("fasst zusammenhängende Zeilen bis zur Leerzeile", () => {
    expect(absatzUm(doc, 0)).toEqual({ from: 0, to: 13 });
    expect(absatzUm(doc, 9)).toEqual({ from: 0, to: 13 });
    expect(absatzUm(doc, 13)).toEqual({ from: 0, to: 13 });
  });

  test("nimmt in einer Leerzeile nur diese Zeile", () => {
    expect(absatzUm(doc, 14)).toEqual({ from: 14, to: 14 });
  });

  test("zählt eine Zeile aus Leerraum als Leerzeile", () => {
    expect(absatzUm(doc, 15)).toEqual({ from: 15, to: 19 });
    expect(absatzUm(doc, 21)).toEqual({ from: 20, to: 23 });
    expect(absatzUm(doc, 26)).toEqual({ from: 24, to: 28 });
  });

  test("kommt mit einem leeren Text zurecht", () => {
    expect(absatzUm(Text.of([""]), 0)).toEqual({ from: 0, to: 0 });
  });
});

describe("satzUm", () => {
  const satz = (text: string, offset: number) => {
    const { from, to } = satzUm(text, offset);
    return text.slice(from, to);
  };

  test("trennt an Punkt, Ausrufezeichen und Fragezeichen vor Leerraum", () => {
    const text = "Er kam. Sah er sie? Nein! Dann ging er";
    expect(satz(text, 0)).toBe("Er kam.");
    expect(satz(text, 6)).toBe("Er kam.");
    expect(satz(text, 8)).toBe("Sah er sie?");
    expect(satz(text, 22)).toBe("Nein!");
    expect(satz(text, text.length)).toBe("Dann ging er");
  });

  test("nimmt im Leerraum zwischen zwei Sätzen den Satz davor", () => {
    expect(satz("Er kam. Sie ging.", 7)).toBe("Er kam.");
    expect(satz("Er kam. ", 8)).toBe("Er kam.");
  });

  test("zählt schließende Anführungszeichen und Klammern zum Satz", () => {
    const text = "„Komm her!“ Er kam (langsam.) »Gut.« Und *dann.* Ende.";
    expect(satz(text, 3)).toBe("„Komm her!“");
    expect(satz(text, 14)).toBe("Er kam (langsam.)");
    expect(satz(text, 32)).toBe("»Gut.«");
    expect(satz(text, 40)).toBe("Und *dann.*");
  });

  test("zählt einen Fußnotenverweis nach dem Satzzeichen zum Satz", () => {
    const text = "Er ging.[^1] Sie blieb![^lang][^2] Ende.";
    expect(satz(text, 2)).toBe("Er ging.[^1]");
    expect(satz(text, 15)).toBe("Sie blieb![^lang][^2]");
    expect(satz(text, text.length)).toBe("Ende.");
  });

  test("lässt in der Marke eines Fußnotenverweises Satzzeichen zu", () => {
    const text = "Satz.[^anm.1] Weiter![^S.12][^2] Ende.";
    expect(satz(text, 2)).toBe("Satz.[^anm.1]");
    expect(satz(text, 16)).toBe("Weiter![^S.12][^2]");
  });

  test("trennt nicht, wo kein Leerraum folgt", () => {
    const text = "„Komm!“, rief er um 12.30 Uhr.";
    expect(satz(text, 2)).toBe(text);
  });

  test("hält Auslassungspunkte zusammen", () => {
    const text = "Er wartete ... Nichts. Und dann… Stille.";
    expect(satz(text, 0)).toBe("Er wartete ...");
    expect(satz(text, 16)).toBe("Nichts.");
    expect(satz(text, 25)).toBe("Und dann…");
  });

  test("bleibt bei einer langen Folge von Satzzeichen ohne Leerraum danach schnell", () => {
    erwarteLineareZeit(64_000, (anzahl) => {
      const text = `${".".repeat(anzahl)}x Ende.`;
      expect(satz(text, 5)).toBe(text);
    });
  });

  test("bleibt bei vielen angefangenen Fußnotenverweisen nach Satzzeichen schnell", () => {
    for (const stueck of [".[^a", ".[^a.b", ".[^a]", ".[^a][^b]", ".)*_"]) {
      erwarteLineareZeit(64_000, (anzahl) => {
        const text = `${stueck.repeat(anzahl)}x`;
        expect(satz(text, 5)).toBe(text);
      });
    }
  });

  test("geht über einen Zeilenwechsel im Absatz", () => {
    const text = "Der Satz geht\nweiter. Der nächste.";
    expect(satz(text, 15)).toBe("Der Satz geht\nweiter.");
  });

  test("lässt Leerraum am Rand weg und kommt mit Leerem zurecht", () => {
    expect(satzUm("  Eins. ", 0)).toEqual({ from: 2, to: 7 });
    expect(satzUm("", 0)).toEqual({ from: 0, to: 0 });
    expect(satzUm("   ", 1)).toEqual({ from: 0, to: 0 });
  });
});

describe("fokusBereich", () => {
  const doc = "Eins a. Eins b.\n\nZwei a. Zwei b.";

  test("liefert zum Cursor Absatz und Satz", () => {
    expect(fokusBereich(zustand(doc, {}, 10), "absatz")).toEqual({ absatz: { from: 0, to: 15 }, satz: null });
    expect(fokusBereich(zustand(doc, {}, 10), "satz")).toEqual({ absatz: { from: 0, to: 15 }, satz: { from: 8, to: 15 } });
  });

  test("spannt bei einer Auswahl von ihrem Anfang bis zu ihrem Ende, in beiden Richtungen", () => {
    const erwartet = { absatz: { from: 0, to: 32 }, satz: { from: 8, to: 24 } };
    expect(fokusBereich(zustand(doc, {}, 10, 20), "satz")).toEqual(erwartet);
    expect(fokusBereich(zustand(doc, {}, 20, 10), "satz")).toEqual(erwartet);
  });
});

describe("Fokusmodus", () => {
  const doc = "Eins a. Eins b.\nnoch Eins.\n\nZwei.";

  function dekorationen(state: EditorState) {
    const liste: { from: number; to: number; klasse: string }[] = [];
    const cursor = fokusDekorationen(state).iter();
    for (; cursor.value; cursor.next()) {
      liste.push({ from: cursor.from, to: cursor.to, klasse: (cursor.value.spec as { class: string }).class });
    }
    return liste;
  }

  test("ist ohne Einstellung aus", () => {
    const state = EditorState.create({ doc, extensions: schreibmodus() });
    expect(dekorationen(state)).toEqual([]);
  });

  test("Stufe Absatz kennzeichnet die Zeilen des Absatzes mit dem Cursor", () => {
    expect(dekorationen(zustand(doc, { fokus: "absatz" }, 18))).toEqual([
      { from: 0, to: 0, klasse: "cm-fokus-zeile" },
      { from: 16, to: 16, klasse: "cm-fokus-zeile" },
    ]);
  });

  test("Stufe Satz nimmt dazu den Rest des Absatzes zurück", () => {
    expect(dekorationen(zustand(doc, { fokus: "satz" }, 10))).toEqual([
      { from: 0, to: 0, klasse: "cm-fokus-zeile" },
      { from: 0, to: 8, klasse: "cm-fokus-blass" },
      { from: 15, to: 26, klasse: "cm-fokus-blass" },
      { from: 16, to: 16, klasse: "cm-fokus-zeile" },
    ]);
  });

  test("folgt dem Cursor und dem Text", () => {
    let state = zustand(doc, { fokus: "absatz" }, 0);
    state = state.update({ selection: { anchor: 30 } }).state;
    expect(dekorationen(state)).toEqual([{ from: 28, to: 28, klasse: "cm-fokus-zeile" }]);
    state = state.update({ changes: { from: 27, to: 28 } }).state;
    expect(dekorationen(state).map((d) => d.from)).toEqual([0, 16, 27]);
  });

  test("ändert den Text nicht", () => {
    expect(zustand(doc, { fokus: "satz", schreibmaschine: true }, 10).doc.toString()).toBe(doc);
  });
});

describe("Schreibmaschine", () => {
  const doc = "Zeile\n".repeat(20);
  const an = (spec: TransactionSpec) => zustand(doc, { schreibmaschine: true }).update(spec);

  test("rollt die Zeile mit dem Cursor nach dem Tippen in die Mitte", () => {
    const tr = an({ changes: { from: 3, insert: "x" }, selection: { anchor: 4 }, userEvent: "input.type" });
    expect(rollauftrag(tr)).toEqual({ head: 4, y: "center" });
  });

  test("rollt nach einer Cursorbewegung mit der Tastatur", () => {
    expect(rollauftrag(an({ selection: { anchor: 40 }, userEvent: "select" }))).toEqual({ head: 40, y: "center" });
  });

  test("nimmt bei einer Auswahl ihren Kopf", () => {
    expect(rollauftrag(an({ selection: { anchor: 40, head: 12 } }))).toEqual({ head: 12, y: "center" });
  });

  test("rollt nicht bei Klick und Ziehen mit der Maus", () => {
    expect(rollauftrag(an({ selection: { anchor: 40 }, userEvent: "select.pointer" }))).toBeNull();
  });

  test("rollt nicht beim Ablegen von gezogenem Text", () => {
    expect(rollauftrag(an({ changes: { from: 3, insert: "x" }, selection: { anchor: 4 }, userEvent: "input.drop" }))).toBeNull();
    expect(rollauftrag(an({ changes: { from: 3, to: 4 }, userEvent: "move.drop" }))).toBeNull();
  });

  test("lässt Suche und gekennzeichnete Transaktionen in Ruhe", () => {
    expect(rollauftrag(an({ selection: { anchor: 40 }, userEvent: "select.search" }))).toBeNull();
    expect(rollauftrag(an({ selection: { anchor: 40 }, annotations: ohneZentrieren.of(true) }))).toBeNull();
  });

  test("rollt nicht ohne Änderung von Text oder Auswahl", () => {
    expect(rollauftrag(an({}))).toBeNull();
  });

  test("rollt nicht, wenn sie aus ist", () => {
    const tr = zustand(doc, { fokus: "satz" }).update({ selection: { anchor: 40 } });
    expect(rollauftrag(tr)).toBeNull();
  });
});
