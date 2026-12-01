import { history, undo } from "@codemirror/commands";
import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState, type StateCommand } from "@codemirror/state";
import { describe, expect, test } from "vitest";
import { findeFussnoten, fuegeFussnoteEin, fussnotenMarkdown, springeZuFussnote } from "./fussnoten";

/** `|` im Text markiert den Cursor. */
function zustand(text: string): EditorState {
  const cursor = text.indexOf("|");
  const doc = cursor < 0 ? text : text.slice(0, cursor) + text.slice(cursor + 1);
  const state = EditorState.create({
    doc,
    selection: { anchor: cursor < 0 ? doc.length : cursor },
    extensions: [fussnotenMarkdown(), history()],
  });
  ensureSyntaxTree(state, doc.length, 1000);
  return state;
}

/** Text mit `|` am Cursor. */
const mitCursor = (state: EditorState) => {
  const { head } = state.selection.main;
  const doc = state.doc.toString();
  return doc.slice(0, head) + "|" + doc.slice(head);
};

/** Führt `befehl` aus; der neue Zustand oder `null`, wenn er nichts tat. */
function fuehreAus(state: EditorState, befehl: StateCommand): EditorState | null {
  let neu: EditorState | null = null;
  const ok = befehl({ state, dispatch: (tr) => void (neu = tr.state) });
  expect(ok).toBe(neu !== null);
  return neu;
}

/** Text der Knoten `name` in Textreihenfolge. */
function knoten(text: string, name: string): string[] {
  const state = zustand(text);
  const out: string[] = [];
  ensureSyntaxTree(state, state.doc.length, 1000)!.iterate({
    enter(node) {
      if (node.name === name) out.push(state.doc.sliceString(node.from, node.to));
    },
  });
  return out;
}

describe("Definitionen", () => {
  test.each([
    ["eine Zeile", "Text.\n\n[^1]: Eine Notiz.", ["[^1]: Eine Notiz."]],
    ["faule Folgezeile", "[^1]: Eine\nNotiz.", ["[^1]: Eine\nNotiz."]],
    ["eingerückte Folgezeile", "[^1]: Eine\n    Notiz.", ["[^1]: Eine\n    Notiz."]],
    ["zweiter Absatz", "[^1]: Eins\n\n    Zwei\n\nDanach", ["[^1]: Eins\n\n    Zwei"]],
    ["im Zitat", "> [^1]: Im Zitat", ["[^1]: Im Zitat"]],
    ["zwei direkt untereinander", "[^1]: Eins\n[^2]: Zwei", ["[^1]: Eins", "[^2]: Zwei"]],
    // Wie im Kern: Die Definition beendet den Absatz davor.
    ["direkt nach einer Absatzzeile", "Text.\n[^1]: Notiz", ["[^1]: Notiz"]],
  ])("%s", (_name, text, erwartet) => {
    expect(knoten(text, "FootnoteDefinition")).toEqual(erwartet);
  });

  test("Text danach ohne Einzug gehört nicht mehr dazu", () => {
    expect(knoten("[^1]: Notiz\n\nWeiter.", "Paragraph")).toEqual(["Notiz", "Weiter."]);
  });

  test("eingerückte Folgezeile ist Text, kein Code", () => {
    expect(knoten("[^1]: Eins\n\n    Zwei", "CodeBlock")).toEqual([]);
  });

  test("Referenzdefinitionen bleiben, was sie sind", () => {
    expect(knoten("[k]: kapitel.md", "LinkReference")).toEqual(["[k]: kapitel.md"]);
    expect(knoten("[k]: kapitel.md", "FootnoteDefinition")).toEqual([]);
  });
});

describe("Verweise", () => {
  test.each([
    ["nach Punkt", "Er ging.[^1] Weiter", ["[^1]"]],
    ["nach Anführungszeichen", "„Ja.“[^1]", ["[^1]"]],
    ["Buchstaben im Label", "Text[^k3a].", ["[^k3a]"]],
    ["zwei hintereinander", "Text[^1][^2].", ["[^1]", "[^2]"]],
    ["ohne Definition", "Siehe [^9] dort.", ["[^9]"]],
    ["mit Klammer danach ist es ein Link", "Text[^1](x)", []],
    ["mit eckiger Klammer danach ist es ein Link", "Text[^1][x]\n\n[x]: y", []],
    ["mit Leerzeichen im Label nicht", "Text[^a b]", []],
    ["in Inline-Code nicht", "Text `[^1]`", []],
    ["mit [ im Label nicht", "Text[^a[^1]", ["[^1]"]],
  ])("%s", (_name, text, erwartet) => {
    expect(knoten(text, "FootnoteReference")).toEqual(erwartet);
  });

  test("ein langer Absatz aus `[^` ohne Schluss parst in linearer Zeit", () => {
    const text = "[^".repeat(100_000);
    const start = performance.now();
    expect(knoten(text, "FootnoteReference")).toEqual([]);
    // Quadratisch wären es viele Sekunden.
    expect(performance.now() - start).toBeLessThan(2000);
  });

  test("findeFussnoten liefert Labels und den Anfang des Fußnotentexts", () => {
    const state = zustand("A[^1] B[^X].\n\n[^1]:   Eins\n\n[^x]: Zwei");
    const { verweise, definitionen } = findeFussnoten(state);
    expect(verweise.map((v) => v.label)).toEqual(["1", "X"]);
    expect(definitionen.map((d) => [d.label, state.doc.sliceString(d.textFrom, d.to)])).toEqual([
      ["1", "Eins"],
      ["x", "Zwei"],
    ]);
  });
});

describe("Sprung ⌘⌥J", () => {
  const text = "Er ging.[^1] Sie blieb.[^2]\n\n[^1]: Erste Notiz.\n\n[^2]: Zweite\n    Notiz.";

  test.each([
    ["vom Anfang des Verweises", 8],
    ["aus der Mitte des Verweises", 10],
    ["vom Ende des Verweises", 12],
  ])("%s zum Text der Definition", (_name, cursor) => {
    const state = fuehreAus(zustand(text.slice(0, cursor) + "|" + text.slice(cursor)), springeZuFussnote)!;
    expect(mitCursor(state)).toContain("[^1]: |Erste Notiz.");
  });

  test("aus der Definition zurück hinter den ersten Verweis", () => {
    const start = zustand(text.replace("Zweite\n    Not", "Zweite\n    Not|"));
    expect(mitCursor(fuehreAus(start, springeZuFussnote)!)).toContain("blieb.[^2]|");
  });

  test("hin und zurück", () => {
    const hin = fuehreAus(zustand(text.replace("[^2]\n", "[^|2]\n")), springeZuFussnote)!;
    expect(mitCursor(hin)).toContain("[^2]: |Zweite");
    expect(mitCursor(fuehreAus(hin, springeZuFussnote)!)).toContain("blieb.[^2]|\n");
  });

  test("Labels ohne Unterschied von Groß- und Kleinschreibung", () => {
    const state = fuehreAus(zustand("A[^|K].\n\n[^k]: Notiz"), springeZuFussnote)!;
    expect(mitCursor(state)).toBe("A[^K].\n\n[^k]: |Notiz");
  });

  test.each([
    ["Verweis ohne Definition", "Siehe [^|9]."],
    ["Definition ohne Verweis", "Text.\n\n[^1]: No|tiz"],
    ["Cursor im Text", "Te|xt[^1].\n\n[^1]: Notiz"],
  ])("%s: nichts", (_name, text) => {
    expect(fuehreAus(zustand(text), springeZuFussnote)).toBeNull();
  });
});

describe("Neue Fußnote ⌘⌥N", () => {
  test("mitten im Absatz: Verweis am Cursor, Definition unter dem Absatz", () => {
    const state = fuehreAus(zustand("Er ging| weiter.\nZweite Zeile.\n\nNächster Absatz."), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("Er ging[^1] weiter.\nZweite Zeile.\n\n[^1]: |\n\nNächster Absatz.");
  });

  test("am Ende des Absatzes", () => {
    const state = fuehreAus(zustand("Er ging.|"), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("Er ging.[^1]\n\n[^1]: |");
  });

  test("hinter die Definitionen, die schon unter dem Absatz stehen, mit der nächsten Nummer", () => {
    const text = "Eins[^1] und| zwei.\n\n[^1]: Erste.\n\n[^2]: Aus\n    zwei Zeilen.\n\nWeiter[^2].";
    expect(mitCursor(fuehreAus(zustand(text), fuegeFussnoteEin)!)).toBe(
      "Eins[^1] und[^3] zwei.\n\n[^1]: Erste.\n\n[^2]: Aus\n    zwei Zeilen.\n\n[^3]: |\n\nWeiter[^2].",
    );
  });

  test("Buchstaben-Labels zählen nicht mit", () => {
    const state = fuehreAus(zustand("A[^k3a] B|.\n\n[^k3a]: Notiz"), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("A[^k3a] B[^1].\n\n[^k3a]: Notiz\n\n[^1]: |");
  });

  test("Nummern von Verweisen ohne Definition zählen mit", () => {
    const state = fuehreAus(zustand("A[^1][^7] B|.\n\n[^1]: Notiz"), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("A[^1][^7] B[^8].\n\n[^1]: Notiz\n\n[^8]: |");
  });

  test("unter einer Überschrift mit Text direkt darunter: Leerzeile hinter der Definition", () => {
    const state = fuehreAus(zustand("## Titel|\nDer Absatz darunter.\n\nWeiter."), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("## Titel[^1]\n\n[^1]: |\n\nDer Absatz darunter.\n\nWeiter.");
    // Getippter Text bleibt in der Fußnote, der Absatz darunter bleibt ein eigener Absatz.
    const getippt = state.update({ changes: { from: state.selection.main.head, insert: "Notiz" } }).state;
    ensureSyntaxTree(getippt, getippt.doc.length, 1000);
    expect(findeFussnoten(getippt).definitionen.map((d) => getippt.doc.sliceString(d.textFrom, d.to))).toEqual(["Notiz"]);
  });

  test("im Zitat hinter dem Zeichen ohne Leerzeichen", () => {
    const state = fuehreAus(zustand(">|Zitat."), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe(">[^1]Zitat.\n\n[^1]: |");
  });

  test("hinter einem Link", () => {
    const state = fuehreAus(zustand("Siehe [Karte](karte.md)|."), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("Siehe [Karte](karte.md)[^1].\n\n[^1]: |");
  });

  test("direkt hinter einem Kommentar im Absatz", () => {
    const state = fuehreAus(zustand("Text <!-- x -->| weiter"), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("Text <!-- x -->[^1] weiter\n\n[^1]: |");
  });

  test("im Verweis kommt der neue dahinter", () => {
    const state = fuehreAus(zustand("A[^|1].\n\n[^1]: Notiz"), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("A[^1][^2].\n\n[^1]: Notiz\n\n[^2]: |");
  });

  test("vor Trenner und Anmerkungen bleibt die Definition beim Absatz", () => {
    const state = fuehreAus(zustand("Text|.\n\n---\n\n## Anmerkungen\n\nSiehe [^k1-2]."), fuegeFussnoteEin)!;
    expect(mitCursor(state)).toBe("Text[^1].\n\n[^1]: |\n\n---\n\n## Anmerkungen\n\nSiehe [^k1-2].");
  });

  test("ein Schritt Rückgängig nimmt beides zurück", () => {
    const text = "Er ging weiter.\n\nDanach.";
    const vorher = zustand("Er ging| weiter.\n\nDanach.");
    const nachher = fuehreAus(vorher, fuegeFussnoteEin)!;
    let zurueck: EditorState | null = null;
    undo({ state: nachher, dispatch: (tr) => void (zurueck = tr.state) });
    expect(zurueck!.doc.toString()).toBe(text);
  });

  test.each([
    ["Front Matter", "---\ntitel: |x\n---\n\nText"],
    ["Inline-Code", "Text `a|b` c"],
    ["Codeblock", "```\nco|de\n```"],
    ["eingerückter Code", "Text\n\n    co|de"],
    ["HTML", "<div>\nx|y\n</div>"],
    ["Kommentar", "<!--\nno|tiz\n-->"],
    ["Fußnotendefinition", "A[^1].\n\n[^1]: No|tiz"],
    ["einer Leerzeile zwischen Absätzen", "Eins.\n|\nZwei.\n\n## Anmerkungen"],
    ["einer Leerzeile in einer Liste", "- a\n|\n- b"],
    ["einer Leerzeile in einem Listenpunkt", "- a\n|\n  b"],
    ["einem Kommentar im Absatz", "Text <!-- no|tiz --> weiter"],
    ["einem Absatz vor eingerücktem Code", "Sa|tz eins.\n\n    code\n\nWeiter"],
    ["einer leeren Zitatzeile", "> Eins.\n>|\n> Zwei."],
    ["einer leeren Zitatzeile mit Leerzeichen", "> Eins.\n> |\n> Zwei."],
    ["einer Link-Adresse", "Siehe [Karte](ka|rte.md)."],
    ["einer Link-Adresse an ihrem Ende", "Siehe [Karte](karte.md|)."],
    ["einem Link-Titel", 'Siehe [Karte](karte.md "Ti|tel").'],
    ["einer Adresse in spitzen Klammern", "Siehe <https://x.de/a|b>."],
    ["einer Referenzdefinition", "[k]: kapitel.md|"],
    ["einer Zeile vor dem `##` einer Überschrift", "Text.\n\n|## Titel"],
    ["einer Überschrift direkt hinter `##`", "##| Titel"],
    ["einer Zeile vor dem `-` eines Listenpunkts", "|- Punkt"],
    ["einem Listenpunkt direkt hinter `-`", "-| Punkt"],
    ["einer Zeile vor dem `>` eines Zitats", "|> Zitat"],
    ["einem Trenner", "Text.\n\n--|-\n\nWeiter."],
  ])("in %s: nichts", (_name, text) => {
    const state = zustand(text);
    expect(fuehreAus(state, fuegeFussnoteEin)).toBeNull();
  });
});
