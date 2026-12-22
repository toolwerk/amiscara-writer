import { describe, expect, test } from "vitest";
import { parseHostMessage, PROTOCOL_VERSION } from "./protocol";

describe("parseHostMessage", () => {
  test("kennt Protokollversion 9", () => {
    expect(PROTOCOL_VERSION).toBe(9);
  });

  test.each([
    { type: "load", text: "Hallo" },
    { type: "load", text: "", cursor: 0 },
    { type: "load", text: "Hallo", cursor: -3 },
    { type: "select", cursor: 0 },
    { type: "select", cursor: 12 },
    { type: "replace", text: "Neu", version: 4 },
    { type: "getText" },
    { type: "focus" },
    { type: "findings", funde: [] },
    { type: "findings", funde: [{ zeile: 1, text: "Fund" }, { zeile: 12, text: "" }] },
    { type: "findings", funde: [{ zeile: 3, text: "Fund", verborgen: true }], behalten: true },
    { type: "findings", funde: [{ zeile: 3, text: "Fund", verborgen: false }], behalten: false },
    { type: "selectLine", zeile: 3 },
    { type: "selectLine", zeile: -1 },
    { type: "settings" },
    { type: "settings", typografie: {} },
    { type: "settings", typografie: { anfuehrungszeichen: "deutsch", gedankenstrich: "halbgeviert" } },
    { type: "settings", typografie: { anfuehrungszeichen: "franzoesisch" } },
    { type: "settings", typografie: { anfuehrungszeichen: "schweizerisch", gedankenstrich: "geviert" } },
    { type: "settings", typografie: { anfuehrungszeichen: "aus", gedankenstrich: "aus" } },
    { type: "settings", schreibgeschuetzt: true },
    { type: "settings", schreibgeschuetzt: false },
    { type: "settings", typografie: { gedankenstrich: "geviert" }, schreibgeschuetzt: true },
    { type: "settings", schreibmodus: {} },
    { type: "settings", schreibmodus: { fokus: "aus", schreibmaschine: false } },
    { type: "settings", schreibmodus: { fokus: "absatz" } },
    { type: "settings", schreibmodus: { fokus: "satz", schreibmaschine: true } },
    { type: "settings", schreibgeschuetzt: false, schreibmodus: { schreibmaschine: true } },
    { type: "names", version: 0, marken: [], karten: [], neue: [] },
    {
      type: "names",
      version: 4,
      marken: [
        { von: 0, bis: 5, eintraege: ["figure:merle"], sicher: true },
        { von: 9, bis: 18, eintraege: ["place:a", "group:a"], sicher: false },
      ],
      karten: [
        { schluessel: "figure:merle", name: "Merle", art: "Figur", entwurf: true, zeilen: [{ label: "Beruf", wert: "Schreiberin" }], text: "Kurz." },
        { schluessel: "place:a", name: "A", art: "Ort", zeilen: [] },
      ],
      neue: [
        { von: 20, bis: 31, name: "Quastenfels", art: "figure" },
        { von: 40, bis: 46, name: "Ödwald", art: "place" },
      ],
    },
    {
      type: "names",
      version: 5,
      marken: [
        { von: 0, bis: 5, eintraege: ["figure:merle"], sicher: true, datum: 1 },
        { von: 9, bis: 18, eintraege: ["place:a"], sicher: false },
      ],
      karten: [
        {
          schluessel: "figure:merle",
          name: "Merle",
          art: "Figur",
          zeilen: [],
          staende: [
            { datum: 0, werte: [] },
            { datum: 1, alter: "Alter 31", werte: [{ aussage: "Beruf", wert: "Rätin", unsicher: true }, { aussage: "Rang", wert: "Gehilfin" }] },
          ],
        },
      ],
      neue: [],
      daten: ["1488", "2. April 1488"],
    },
    { type: "askName", anfrage: 0 },
    { type: "askName", anfrage: 12 },
  ])("liest $type als Objekt und als JSON-String", (message) => {
    expect(parseHostMessage(message)).toEqual({ message });
    expect(parseHostMessage(JSON.stringify(message))).toEqual({ message });
  });

  test("lässt unbekannte Felder eines Funds weg", () => {
    expect(parseHostMessage({ type: "findings", funde: [{ zeile: 2, text: "a", art: "alter" }] })).toEqual({
      message: { type: "findings", funde: [{ zeile: 2, text: "a" }] },
    });
  });

  test("lässt unbekannte Felder weg", () => {
    expect(parseHostMessage({ type: "getText", extra: 1 })).toEqual({ message: { type: "getText" } });
    expect(parseHostMessage({ type: "load", text: "a", extra: 1 })).toEqual({
      message: { type: "load", text: "a" },
    });
    expect(
      parseHostMessage({ type: "settings", typografie: { gedankenstrich: "geviert", silbentrennung: true }, extra: 1 }),
    ).toEqual({ message: { type: "settings", typografie: { gedankenstrich: "geviert" } } });
  });

  test.each([
    ["kaputtes JSON", "{type:", "Nachricht ist kein gültiges JSON"],
    ["leerer String", "", "Nachricht ist kein gültiges JSON"],
    ["null", null, "Nachricht ist kein Objekt"],
    ["undefined", undefined, "Nachricht ist kein Objekt"],
    ["Zahl", 7, "Nachricht ist kein Objekt"],
    ["Liste", [{ type: "getText" }], "Nachricht ist kein Objekt"],
    ["JSON-String ohne Objekt", '"getText"', "Nachricht ist kein Objekt"],
    ["JSON null", "null", "Nachricht ist kein Objekt"],
    ["ohne type", {}, "Nachricht braucht das Feld type als String"],
    ["type als Zahl", { type: 1 }, "Nachricht braucht das Feld type als String"],
    ["type ohne Textform", '{"type":{"toString":1,"valueOf":1}}', "Nachricht braucht das Feld type als String"],
    ["unbekannter type", { type: "save" }, "Unbekannter Typ: save"],
    ["geerbter Name", { type: "constructor" }, "Unbekannter Typ: constructor"],
    ["load ohne text", { type: "load" }, "load braucht das Feld text als String"],
    ["load mit text als Zahl", { type: "load", text: 1 }, "load braucht das Feld text als String"],
    ["load mit cursor als String", { type: "load", text: "a", cursor: "1" }, "load braucht cursor als ganze Zahl"],
    ["load mit cursor null", { type: "load", text: "a", cursor: null }, "load braucht cursor als ganze Zahl"],
    ["load mit halbem cursor", { type: "load", text: "a", cursor: 0.5 }, "load braucht cursor als ganze Zahl"],
    ["load mit cursor NaN", { type: "load", text: "a", cursor: Number.NaN }, "load braucht cursor als ganze Zahl"],
    ["select ohne cursor", { type: "select" }, "select braucht cursor als ganze Zahl"],
    ["select mit cursor als String", { type: "select", cursor: "3" }, "select braucht cursor als ganze Zahl"],
    ["select mit halbem cursor", { type: "select", cursor: 1.5 }, "select braucht cursor als ganze Zahl"],
    ["findings ohne funde", { type: "findings" }, "findings braucht das Feld funde als Liste"],
    ["findings mit funde als Objekt", { type: "findings", funde: {} }, "findings braucht das Feld funde als Liste"],
    ["findings mit Fund als Zahl", { type: "findings", funde: [1] }, "findings braucht jeden Fund als Objekt"],
    ["findings mit Zeile 0", { type: "findings", funde: [{ zeile: 0, text: "a" }] }, "findings braucht zeile als ganze Zahl ab 1"],
    ["findings mit halber Zeile", { type: "findings", funde: [{ zeile: 1.5, text: "a" }] }, "findings braucht zeile als ganze Zahl ab 1"],
    ["findings ohne text", { type: "findings", funde: [{ zeile: 1 }] }, "findings braucht text als String"],
    [
      "findings mit verborgen als Zahl",
      { type: "findings", funde: [{ zeile: 1, text: "a", verborgen: 1 }] },
      "findings braucht verborgen als Boolean",
    ],
    ["findings mit behalten als String", { type: "findings", funde: [], behalten: "ja" }, "findings braucht behalten als Boolean"],
    [
      "findings mit zu vielen Funden",
      { type: "findings", funde: Array.from({ length: 1001 }, () => ({ zeile: 1, text: "a" })) },
      "findings nimmt höchstens 1000 Funde",
    ],
    ["names ohne version", { type: "names", marken: [], karten: [] }, "names braucht version als ganze Zahl ab 0"],
    ["names mit negativer version", { type: "names", version: -1, marken: [], karten: [] }, "names braucht version als ganze Zahl ab 0"],
    ["names ohne marken", { type: "names", version: 0, karten: [] }, "names braucht marken und karten als Liste"],
    ["names ohne karten", { type: "names", version: 0, marken: [] }, "names braucht marken und karten als Liste"],
    ["names mit Marke als Zahl", { type: "names", version: 0, marken: [1], karten: [] }, "names braucht jede Marke als Objekt"],
    [
      "names mit leerer Marke",
      { type: "names", version: 0, marken: [{ von: 2, bis: 2, eintraege: ["a"], sicher: true }], karten: [] },
      "names braucht von und bis als ganze Zahlen mit 0 ≤ von < bis",
    ],
    [
      "names mit negativer Marke",
      { type: "names", version: 0, marken: [{ von: -1, bis: 2, eintraege: ["a"], sicher: true }], karten: [] },
      "names braucht von und bis als ganze Zahlen mit 0 ≤ von < bis",
    ],
    [
      "names ohne Einträge",
      { type: "names", version: 0, marken: [{ von: 0, bis: 2, eintraege: [], sicher: true }], karten: [] },
      "names braucht eintraege als nicht leere Liste von Strings",
    ],
    [
      "names mit Eintrag als Zahl",
      { type: "names", version: 0, marken: [{ von: 0, bis: 2, eintraege: [1], sicher: true }], karten: [] },
      "names braucht eintraege als nicht leere Liste von Strings",
    ],
    [
      "names ohne sicher",
      { type: "names", version: 0, marken: [{ von: 0, bis: 2, eintraege: ["a"] }], karten: [] },
      "names braucht sicher als Boolean",
    ],
    [
      "names mit zu vielen Marken",
      { type: "names", version: 0, marken: Array.from({ length: 20001 }, () => ({})), karten: [] },
      "names nimmt höchstens 20000 Marken und Karten",
    ],
    ["names mit Karte als Liste", { type: "names", version: 0, marken: [], karten: [[]] }, "names braucht jede Karte als Objekt"],
    [
      "names mit Karte ohne name",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", art: "Ort", zeilen: [] }] },
      "names braucht schluessel, name und art einer Karte als String",
    ],
    [
      "names mit entwurf als String",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", entwurf: "ja", zeilen: [] }] },
      "names braucht entwurf als Boolean",
    ],
    [
      "names mit text als Zahl",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [], text: 1 }] },
      "names braucht text als String",
    ],
    [
      "names ohne zeilen",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort" }] },
      "names braucht zeilen als Liste",
    ],
    [
      "names mit Zeile ohne wert",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [{ label: "Art" }] }] },
      "names braucht jede Zeile mit label und wert als String",
    ],
    ["names ohne neue", { type: "names", version: 0, marken: [], karten: [] }, "names braucht neue als Liste"],
    ["names mit daten als Zahl", { type: "names", version: 0, marken: [], karten: [], neue: [], daten: 1 }, "names braucht daten als Liste von höchstens 20000 Strings"],
    [
      "names mit zu vielen daten",
      { type: "names", version: 0, marken: [], karten: [], neue: [], daten: Array.from({ length: 20001 }, () => "") },
      "names braucht daten als Liste von höchstens 20000 Strings",
    ],
    [
      "names mit datum einer Marke außerhalb von daten",
      { type: "names", version: 0, marken: [{ von: 0, bis: 2, eintraege: ["a"], sicher: true, datum: 1 }], karten: [], neue: [], daten: ["1488"] },
      "names braucht datum einer Marke als Index in daten",
    ],
    [
      "names mit datum einer Marke ohne daten",
      { type: "names", version: 0, marken: [{ von: 0, bis: 2, eintraege: ["a"], sicher: true, datum: 0 }], karten: [], neue: [] },
      "names braucht datum einer Marke als Index in daten",
    ],
    [
      "names mit staende als Objekt",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [], staende: {} }], neue: [] },
      "names braucht staende als Liste",
    ],
    [
      "names mit Stand außerhalb von daten",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [], staende: [{ datum: 0.5, werte: [] }] }], neue: [], daten: ["1488"] },
      "names braucht datum eines Stands als Index in daten",
    ],
    [
      "names mit alter als Zahl",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [], staende: [{ datum: 0, alter: 31, werte: [] }] }], neue: [], daten: ["1488"] },
      "names braucht alter als String",
    ],
    [
      "names mit Stand ohne werte",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [], staende: [{ datum: 0 }] }], neue: [], daten: ["1488"] },
      "names braucht werte eines Stands als Liste",
    ],
    [
      "names mit Wert ohne aussage",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [], staende: [{ datum: 0, werte: [{ wert: "x" }] }] }], neue: [], daten: ["1488"] },
      "names braucht jeden Wert mit aussage und wert als String",
    ],
    [
      "names mit unsicher als String",
      { type: "names", version: 0, marken: [], karten: [{ schluessel: "a", name: "A", art: "Ort", zeilen: [], staende: [{ datum: 0, werte: [{ aussage: "a", wert: "x", unsicher: "ja" }] }] }], neue: [], daten: ["1488"] },
      "names braucht unsicher als Boolean",
    ],
    [
      "names mit zu vielen Ständen",
      {
        type: "names",
        version: 0,
        marken: [],
        karten: [
          { schluessel: "a", name: "A", art: "Ort", zeilen: [], staende: Array.from({ length: 10000 }, () => ({ datum: 0, werte: [] })) },
          { schluessel: "b", name: "B", art: "Ort", zeilen: [], staende: Array.from({ length: 10001 }, () => ({ datum: 0, werte: [] })) },
        ],
        neue: [],
        daten: ["1488"],
      },
      "names nimmt höchstens 20000 Stände",
    ],
    [
      "names mit neuem Namen als Zahl",
      { type: "names", version: 0, marken: [], karten: [], neue: [1] },
      "names braucht jeden neuen Namen als Objekt",
    ],
    [
      "names mit leerem neuen Namen",
      { type: "names", version: 0, marken: [], karten: [], neue: [{ von: 3, bis: 3, name: "A", art: "figure" }] },
      "names braucht von und bis eines neuen Namens als ganze Zahlen mit 0 ≤ von < bis",
    ],
    [
      "names mit neuem Namen ohne name",
      { type: "names", version: 0, marken: [], karten: [], neue: [{ von: 0, bis: 3, name: "", art: "figure" }] },
      "names braucht name eines neuen Namens als String mit 1 bis 200 Zeichen",
    ],
    [
      "names mit zu langem neuen Namen",
      { type: "names", version: 0, marken: [], karten: [], neue: [{ von: 0, bis: 3, name: "x".repeat(201), art: "figure" }] },
      "names braucht name eines neuen Namens als String mit 1 bis 200 Zeichen",
    ],
    [
      "names mit unbekannter Art",
      { type: "names", version: 0, marken: [], karten: [], neue: [{ von: 0, bis: 3, name: "A", art: "term" }] },
      "names braucht art eines neuen Namens als einen dieser Werte: figure, place",
    ],
    [
      "names mit zu vielen neuen Namen",
      { type: "names", version: 0, marken: [], karten: [], neue: Array.from({ length: 20001 }, () => ({})) },
      "names nimmt höchstens 20000 neue Namen",
    ],
    ["askName ohne anfrage", { type: "askName" }, "askName braucht anfrage als ganze Zahl ab 0"],
    ["askName mit negativer anfrage", { type: "askName", anfrage: -1 }, "askName braucht anfrage als ganze Zahl ab 0"],
    ["askName mit anfrage als String", { type: "askName", anfrage: "1" }, "askName braucht anfrage als ganze Zahl ab 0"],
    ["selectLine ohne zeile", { type: "selectLine" }, "selectLine braucht zeile als ganze Zahl"],
    ["selectLine mit zeile als String", { type: "selectLine", zeile: "3" }, "selectLine braucht zeile als ganze Zahl"],
    ["replace ohne text", { type: "replace", version: 0 }, "replace braucht das Feld text als String"],
    ["replace ohne version", { type: "replace", text: "a" }, "replace braucht version als ganze Zahl"],
    ["replace mit version als String", { type: "replace", text: "a", version: "0" }, "replace braucht version als ganze Zahl"],
    ["replace mit halber version", { type: "replace", text: "a", version: 1.5 }, "replace braucht version als ganze Zahl"],
    ["settings mit typografie als String", { type: "settings", typografie: "deutsch" }, "settings braucht typografie als Objekt"],
    ["settings mit typografie null", { type: "settings", typografie: null }, "settings braucht typografie als Objekt"],
    ["settings mit typografie als Liste", { type: "settings", typografie: [] }, "settings braucht typografie als Objekt"],
    [
      "unbekannte Anführungszeichen",
      { type: "settings", typografie: { anfuehrungszeichen: "schweiz" } },
      "typografie.anfuehrungszeichen muss einer dieser Werte sein: aus, deutsch, franzoesisch, schweizerisch",
    ],
    [
      "Anführungszeichen als Zahl",
      { type: "settings", typografie: { anfuehrungszeichen: 1 } },
      "typografie.anfuehrungszeichen muss einer dieser Werte sein: aus, deutsch, franzoesisch, schweizerisch",
    ],
    [
      "unbekannter Gedankenstrich",
      { type: "settings", typografie: { anfuehrungszeichen: "deutsch", gedankenstrich: "lang" } },
      "typografie.gedankenstrich muss einer dieser Werte sein: aus, halbgeviert, geviert",
    ],
    ["schreibmodus als String", { type: "settings", schreibmodus: "satz" }, "settings braucht schreibmodus als Objekt"],
    ["schreibmodus null", { type: "settings", schreibmodus: null }, "settings braucht schreibmodus als Objekt"],
    ["schreibmodus als Liste", { type: "settings", schreibmodus: [] }, "settings braucht schreibmodus als Objekt"],
    [
      "unbekannte Stufe des Fokus",
      { type: "settings", schreibmodus: { fokus: "wort" } },
      "schreibmodus.fokus muss einer dieser Werte sein: aus, absatz, satz",
    ],
    [
      "Fokus als Boolean",
      { type: "settings", schreibmodus: { fokus: true } },
      "schreibmodus.fokus muss einer dieser Werte sein: aus, absatz, satz",
    ],
    [
      "Schreibmaschine als String",
      { type: "settings", schreibmodus: { schreibmaschine: "an" } },
      "schreibmodus.schreibmaschine muss ein Boolean sein",
    ],
    ["schreibgeschuetzt als String", { type: "settings", schreibgeschuetzt: "true" }, "settings braucht schreibgeschuetzt als Boolean"],
    ["schreibgeschuetzt als Zahl", { type: "settings", schreibgeschuetzt: 1 }, "settings braucht schreibgeschuetzt als Boolean"],
    ["schreibgeschuetzt null", { type: "settings", schreibgeschuetzt: null }, "settings braucht schreibgeschuetzt als Boolean"],
    [
      "geerbter Name als Wert",
      { type: "settings", typografie: { gedankenstrich: "toString" } },
      "typografie.gedankenstrich muss einer dieser Werte sein: aus, halbgeviert, geviert",
    ],
  ])("meldet einen Fehler: %s", (_name, raw, error) => {
    expect(parseHostMessage(raw)).toEqual({ error });
  });
});
