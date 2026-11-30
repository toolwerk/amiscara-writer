import { describe, expect, test } from "vitest";
import { parseHostMessage, PROTOCOL_VERSION } from "./protocol";

describe("parseHostMessage", () => {
  test("kennt Protokollversion 1", () => {
    expect(PROTOCOL_VERSION).toBe(1);
  });

  test.each([
    { type: "load", text: "Hallo" },
    { type: "load", text: "", cursor: 0 },
    { type: "load", text: "Hallo", cursor: -3 },
    { type: "replace", text: "Neu", version: 4 },
    { type: "getText" },
    { type: "focus" },
  ])("liest $type als Objekt und als JSON-String", (message) => {
    expect(parseHostMessage(message)).toEqual({ message });
    expect(parseHostMessage(JSON.stringify(message))).toEqual({ message });
  });

  test("lässt unbekannte Felder weg", () => {
    expect(parseHostMessage({ type: "getText", extra: 1 })).toEqual({ message: { type: "getText" } });
    expect(parseHostMessage({ type: "load", text: "a", extra: 1 })).toEqual({
      message: { type: "load", text: "a" },
    });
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
    ["replace ohne text", { type: "replace", version: 0 }, "replace braucht das Feld text als String"],
    ["replace ohne version", { type: "replace", text: "a" }, "replace braucht version als ganze Zahl"],
    ["replace mit version als String", { type: "replace", text: "a", version: "0" }, "replace braucht version als ganze Zahl"],
    ["replace mit halber version", { type: "replace", text: "a", version: 1.5 }, "replace braucht version als ganze Zahl"],
  ])("meldet einen Fehler: %s", (_name, raw, error) => {
    expect(parseHostMessage(raw)).toEqual({ error });
  });
});
