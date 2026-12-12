import { describe, expect, test } from "vitest";
import { parseHostMessage, PROTOCOL_VERSION } from "./protocol";

describe("parseHostMessage", () => {
  test("kennt Protokollversion 6", () => {
    expect(PROTOCOL_VERSION).toBe(6);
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
