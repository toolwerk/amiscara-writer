import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test } from "vitest";
import { createEditor } from "./editor";
import { karteDom, markenIn, nameAmCursor } from "./namen";
import type { NamenKarte, NamenMarke, NeueMarke } from "./protocol";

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
  const stellen: unknown[] = [];
  editor.onCursorNames((eintraege, sicher, stelle) => {
    gemeldet.push([eintraege, sicher]);
    stellen.push(stelle);
  });
  const neuGemeldet: [string, string][] = [];
  editor.onCursorNew((name, art) => neuGemeldet.push([name, art]));
  /** Text und Klassen jeder Marke im DOM. */
  const markiert = () =>
    [...parent.querySelectorAll<HTMLElement>(".cm-name")].map((m) => [m.textContent, m.className]);
  /** Die Marken als Text mit ihren Einträgen. */
  const marken = () =>
    markenIn(view.state).map((m) => [view.state.sliceDoc(m.von, m.bis), m.eintraege.join(","), m.sicher]);
  const tippe = (pos: number, insert: string, bis = pos) =>
    view.dispatch({ changes: { from: pos, to: bis, insert }, selection: { anchor: pos + insert.length }, userEvent: "input.type" });
  return { editor, view, markiert, marken, gemeldet, stellen, neuGemeldet, tippe };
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
  test("meldet die Stelle eines Vorschlags, auch bei gleichen Einträgen an einer anderen Stelle", () => {
    const text = "Tann sah Tann.";
    const { editor, view, gemeldet, stellen, markiert } = setup(text);
    const zwei = ["figure:greta", "figure:jost"];
    editor.setNamen(
      0,
      [
        { ...marke(0, 4, zwei, false), stelle: "x:1:Tann" },
        { ...marke(9, 13, ["figure:jost"]), stelle: "x:2:Tann", bestaetigt: true },
      ],
      karten,
    );
    view.dispatch({ selection: { anchor: 10 } });
    expect(gemeldet).toEqual([
      [zwei, false],
      [["figure:jost"], true],
    ]);
    expect(stellen).toEqual([{ stelle: "x:1:Tann" }, { stelle: "x:2:Tann", bestaetigt: true }]);
    // Bestätigt ist durchgezogen wie ein sicherer Name.
    expect(markiert()).toEqual([
      ["Tann", "cm-name cm-name-vorschlag"],
      ["Tann", "cm-name"],
    ]);
  });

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

describe("Datum der Szene", () => {
  const ZWEI = "Merle am Kai.\n\n---\n\nMerle kam zurück.";
  const zweite = ZWEI.lastIndexOf("Merle");
  const mitStaenden: NamenKarte = {
    ...merle,
    staende: [
      { datum: 0, alter: "Alter 31", werte: [{ aussage: "Beruf", wert: "Schreiberin" }] },
      { datum: 1, alter: "Alter 33 oder 34", werte: [{ aussage: "Beruf", wert: "Rätin", unsicher: true }] },
    ],
  };
  const daten = ["2. April 1488", "1. Januar 1491 bis 31. Dezember 1491"];
  const datiert = (von: number, datum: number): NamenMarke => ({ ...marke(von, von + 5, ["figure:merle"]), datum });

  test("meldet dieselbe Figur in einer anderen Szene erneut, mit dem Datum als Text", () => {
    const { editor, gemeldet, stellen } = setup(ZWEI);
    editor.setNamen(0, [datiert(0, 0), datiert(zweite, 1)], [mitStaenden], [], daten);
    expect(gemeldet).toEqual([[["figure:merle"], true]]);
    expect(stellen).toEqual([{ datum: daten[0] }]);
    editor.setCursor(zweite + 2);
    expect(gemeldet).toHaveLength(2);
    expect(stellen.at(-1)).toEqual({ datum: daten[1] });
    editor.setCursor(2);
    expect(stellen).toEqual([{ datum: daten[0] }, { datum: daten[1] }, { datum: daten[0] }]);
  });

  test("meldet ein geändertes Datum nach der nächsten Erkennung, auch an derselben Marke", () => {
    const { editor, stellen } = setup(ZWEI);
    editor.setNamen(0, [datiert(0, 0)], [mitStaenden], [], daten);
    editor.setNamen(0, [datiert(0, 0)], [mitStaenden], [], ["3. April 1488"]);
    expect(stellen).toEqual([{ datum: daten[0] }, { datum: "3. April 1488" }]);
  });

  test("ein geändertes Datum kommt an, auch wenn der Cursor nicht mehr im Namen steht", () => {
    const { editor, stellen, tippe } = setup(ZWEI);
    editor.setNamen(0, [datiert(0, 0), datiert(zweite, 1)], [mitStaenden], [], daten);
    editor.setCursor(zweite + 2);
    // Der Autor ändert das Datum über dem Namen; der Cursor bleibt in der Zeile davor.
    tippe(zweite - 2, "!");
    editor.merkeStand(1);
    const verschoben = zweite + 1;
    editor.setNamen(1, [datiert(0, 0), datiert(verschoben, 1)], [mitStaenden], [], [daten[0], "1492"]);
    expect(stellen.at(-1)).toEqual({ datum: "1492" });
    // Eine Erkennung ohne Änderung an dieser Marke meldet nichts neu.
    const anzahl = stellen.length;
    editor.merkeStand(2);
    editor.setNamen(2, [datiert(0, 0), datiert(verschoben, 1)], [mitStaenden], [], [daten[0], "1492"]);
    expect(stellen).toHaveLength(anzahl);
  });

  test("ein überschriebener Name meldet nach dem Wegklicken keinen anderen an seiner Stelle", () => {
    const { editor, gemeldet, tippe } = setup(ZWEI);
    editor.setNamen(0, [datiert(0, 0), datiert(zweite, 1)], [mitStaenden], [], daten);
    editor.setCursor(zweite + 2);
    // Der Autor ersetzt den Namen und klickt vor der Erkennung in die erste Zeile.
    tippe(zweite, "Merit", zweite + 5);
    editor.setCursor(9);
    editor.merkeStand(1);
    const anzahl = gemeldet.length;
    // An derselben Stelle erkennt sie etwas anderes, hier mit dem Datum der ersten Szene.
    editor.setNamen(1, [datiert(0, 0), datiert(zweite, 0)], [mitStaenden], [], daten);
    expect(gemeldet).toHaveLength(anzahl);
  });

  test("das Datum wandert beim Tippen mit der Marke", () => {
    const { editor, view, tippe } = setup(ZWEI);
    editor.setNamen(0, [datiert(0, 0), datiert(zweite, 1)], [mitStaenden], [], daten);
    tippe(6, "dort ");
    expect(markenIn(view.state).map((m) => [view.state.sliceDoc(m.von, m.bis), m.datum])).toEqual([
      ["Merle", daten[0]],
      ["Merle", daten[1]],
    ]);
  });

  test("die Karte zeigt Datum, Alter und Werte der Szene, unsichere markiert", () => {
    const karten = new Map([[merle.schluessel, mitStaenden]]);
    const dom = karteDom({ eintraege: ["figure:merle"], sicher: true, datum: daten[1] }, karten, daten)!;
    expect(dom.querySelector(".cm-namenkarte-datum")?.textContent).toBe(`Stand am ${daten[1]}`);
    expect(dom.querySelector(".cm-namenkarte-alter")?.textContent).toBe("Alter 33 oder 34");
    expect([...dom.querySelectorAll(".cm-namenkarte-stand dt, .cm-namenkarte-stand dd")].map((e) => e.textContent)).toEqual([
      "Beruf",
      "Rätin (unsicher)",
    ]);
    // Die Felder des Eintrags bleiben darunter.
    expect([...dom.querySelectorAll("dd")].map((e) => e.textContent)).toEqual(["Rätin (unsicher)", "Schreiberin"]);
  });

  test("ohne Datum oder ohne Stand an diesem Datum bleibt die Karte wie bisher", () => {
    const karten = new Map([[merle.schluessel, mitStaenden]]);
    for (const datum of [undefined, "1500"]) {
      const dom = karteDom({ eintraege: ["figure:merle"], sicher: true, datum }, karten, daten)!;
      expect(dom.querySelector(".cm-namenkarte-stand")).toBeNull();
      expect([...dom.querySelectorAll("dd")].map((e) => e.textContent)).toEqual(["Schreiberin"]);
    }
  });

  test("ohne Alter nur die Werte", () => {
    const ohneAlter: NamenKarte = { ...merle, staende: [{ datum: 0, werte: [{ aussage: "Rang", wert: "Gehilfin" }] }] };
    const dom = karteDom({ eintraege: ["figure:merle"], sicher: true, datum: daten[0] }, new Map([[merle.schluessel, ohneAlter]]), daten)!;
    expect(dom.querySelector(".cm-namenkarte-alter")).toBeNull();
    expect(dom.querySelector(".cm-namenkarte-datum")?.textContent).toBe(`Stand am ${daten[0]}`);
  });
});

const NEU_TEXT = "Merle traf Quastenfels in Ödwald.";

function neu(von: number, bis: number, name: string, art: NeueMarke["art"] = "figure"): NeueMarke {
  return { von, bis, name, art };
}

describe("Neue Namen", () => {
  test("markiert neue Namen gestrichelt neben den bekannten und ändert keinen Text", () => {
    const { editor, markiert, view } = setup(NEU_TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten, [neu(11, 22, "Quastenfels"), neu(26, 32, "Ödwald", "place")]);
    expect(markiert()).toEqual([
      ["Merle", "cm-name"],
      ["Quastenfels", "cm-name cm-name-neu"],
      ["Ödwald", "cm-name cm-name-neu"],
    ]);
    expect(editor.getText()).toBe(NEU_TEXT);
    expect(undo(view)).toBe(false);
  });

  test("mischt nach dem Anfang und lässt überlappende weg", () => {
    const { editor, marken } = setup(NEU_TEXT);
    editor.setNamen(0, [marke(11, 22, ["figure:jost"])], karten, [neu(0, 5, "Merle"), neu(15, 25, "Quasten"), neu(26, 32, "Ödwald")]);
    expect(marken()).toEqual([
      ["Merle", "", false],
      ["Quastenfels", "figure:jost", true],
      ["Ödwald", "", false],
    ]);
  });

  test("wandern beim Tippen mit, berührte fallen weg", () => {
    const { editor, marken, tippe } = setup(NEU_TEXT);
    tippe(0, "Da ");
    editor.setNamen(0, [], karten, [neu(11, 22, "Quastenfels"), neu(26, 32, "Ödwald", "place")]);
    expect(marken()).toEqual([
      ["Quastenfels", "", false],
      ["Ödwald", "", false],
    ]);
    tippe(25, "x");
    expect(marken()).toEqual([["Ödwald", "", false]]);
  });

  test("meldet einen neuen Namen unter dem Cursor einmal, bekannte wie bisher", () => {
    const { editor, gemeldet, neuGemeldet } = setup(NEU_TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten, [neu(11, 22, "Quastenfels"), neu(26, 32, "Ödwald", "place")]);
    editor.setCursor(13);
    editor.setCursor(15);
    expect(neuGemeldet).toEqual([["Quastenfels", "figure"]]);
    editor.setCursor(30);
    expect(neuGemeldet.at(-1)).toEqual(["Ödwald", "place"]);
    editor.setCursor(2);
    expect(gemeldet.at(-1)).toEqual([["figure:merle"], true]);
    editor.setCursor(12);
    expect(neuGemeldet).toHaveLength(3);
  });

  test("der Hinweis nennt Name und Kürzel nur als Text", () => {
    const dom = karteDom({ eintraege: [], sicher: false, neu: { name: "<b>Quastenfels</b>", art: "figure" } }, new Map())!;
    expect(dom.querySelector("strong")?.textContent).toBe("<b>Quastenfels</b>");
    expect(dom.querySelector("b")).toBeNull();
    expect(dom.querySelector(".cm-namenkarte-art")?.textContent).toBe("Neuer Name");
    expect(dom.querySelector(".cm-namenkarte-kuerzel")?.textContent).toBe("⌃⌘N Figur, ⌃⌥⌘N Ort anlegen");
  });
});

describe("Name am Cursor", () => {
  test("nimmt die Auswahl mit einfachem Leerraum und ohne Zeichen außen", () => {
    const { view } = setup("Er sah „Reichsarchiv  der\nVerstorbenen“, dann ging er.\n\nNeu");
    const von = view.state.doc.toString().indexOf("„");
    const bis = view.state.doc.toString().indexOf(",");
    view.dispatch({ selection: { anchor: bis + 1, head: von } });
    expect(nameAmCursor(view.state)).toBe("Reichsarchiv der Verstorbenen");
  });

  test("ohne Auswahl der neue Name am Cursor, sonst nichts", () => {
    const { editor, view } = setup(NEU_TEXT);
    editor.setNamen(0, [marke(0, 5, ["figure:merle"])], karten, [neu(11, 22, "Quastenfels")]);
    editor.setCursor(22);
    expect(nameAmCursor(view.state)).toBe("Quastenfels");
    editor.setCursor(2);
    expect(nameAmCursor(view.state)).toBeNull();
    editor.setCursor(8);
    expect(nameAmCursor(view.state)).toBeNull();
  });

  test("keine Auswahl über einen Absatz, aus Satzzeichen oder zu lang", () => {
    const { view } = setup(`Eins.\n\nZwei. ...\n${"x".repeat(130)}`);
    const text = view.state.doc.toString();
    view.dispatch({ selection: { anchor: 0, head: 10 } });
    expect(nameAmCursor(view.state)).toBeNull();
    view.dispatch({ selection: { anchor: text.indexOf("..."), head: text.indexOf("...") + 3 } });
    expect(nameAmCursor(view.state)).toBeNull();
    view.dispatch({ selection: { anchor: text.length - 130, head: text.length } });
    expect(nameAmCursor(view.state)).toBeNull();
    view.dispatch({ selection: { anchor: text.length - 120, head: text.length } });
    expect(nameAmCursor(view.state)).toBe("x".repeat(120));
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
