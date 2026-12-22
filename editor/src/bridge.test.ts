import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { type BridgeEditor, createBridge } from "./bridge";
import type { CursorName, EditorMessage } from "./protocol";

/** Editor ohne Seite: hält Text und Auswahl, `type` ahmt Tippen nach. */
function fakeEditor() {
  let text = "";
  let selection = { cursor: 0, anchor: 0 };
  let listener = () => {};
  let cursorListener: (eintraege: readonly string[], sicher: boolean, stelle?: CursorName) => void = () => {};
  let neuListener: (name: string, art: "figure" | "place") => void = () => {};
  let amCursor: string | null = null;
  const editor = {
    getText: () => text,
    setText: vi.fn((next: string) => {
      text = next;
      selection = { cursor: 0, anchor: 0 };
    }),
    replaceText: vi.fn((next: string) => {
      if (next === text) return;
      text = next;
      listener();
    }),
    getSelection: () => selection,
    setCursor: vi.fn((position: number) => {
      selection = { cursor: position, anchor: position };
    }),
    springeZu: vi.fn((position: number) => {
      selection = { cursor: position, anchor: position };
    }),
    springeZuZeile: vi.fn(),
    setFunde: vi.fn(),
    focus: vi.fn(),
    setTypografie: vi.fn(),
    setSchreibschutz: vi.fn(),
    setSchreibmodus: vi.fn(),
    onChange: (next: () => void) => {
      listener = next;
    },
    merkeStand: vi.fn(),
    setNamen: vi.fn(),
    onCursorNames: (next: (eintraege: readonly string[], sicher: boolean, stelle?: CursorName) => void) => {
      cursorListener = next;
    },
    cursorAnName(eintraege: string[], sicher: boolean, stelle?: CursorName) {
      cursorListener(eintraege, sicher, stelle);
    },
    onCursorNew: (next: (name: string, art: "figure" | "place") => void) => {
      neuListener = next;
    },
    cursorAnNeuem(name: string, art: "figure" | "place") {
      neuListener(name, art);
    },
    nameAmCursor: vi.fn((): string | null => amCursor),
    setzeNameAmCursor(name: string | null) {
      amCursor = name;
    },
    type(more: string) {
      text += more;
      selection = { cursor: text.length, anchor: text.length };
      listener();
    },
    select(anchor: number, cursor: number) {
      selection = { cursor, anchor };
    },
  } satisfies BridgeEditor & Record<string, unknown>;
  return editor;
}

function setup(options?: { debounceMs: number }) {
  const editor = fakeEditor();
  const sent: EditorMessage[] = [];
  const bridge = createBridge(editor, (message) => sent.push(message), options);
  return { editor, sent, bridge };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("Änderungen", () => {
  test("meldet jede Änderung sofort mit steigender Version", () => {
    const { editor, sent } = setup();
    editor.type("a");
    editor.type("b");
    expect(sent).toEqual([
      { type: "changed", version: 1 },
      { type: "changed", version: 2 },
    ]);
  });

  test("meldet den ganzen Text 300 ms nach der letzten Änderung", () => {
    const { editor, sent } = setup();
    editor.type("Hal");
    vi.advanceTimersByTime(299);
    editor.type("lo");
    vi.advanceTimersByTime(299);
    expect(sent.filter((m) => m.type === "text")).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(sent.at(-1)).toEqual({ type: "text", version: 2, text: "Hallo", cursor: 5, anchor: 5 });
    vi.runAllTimers();
    expect(sent.filter((m) => m.type === "text")).toHaveLength(1);
  });

  test("die Pause ist einstellbar", () => {
    const { editor, sent } = setup({ debounceMs: 20 });
    editor.type("a");
    vi.advanceTimersByTime(20);
    expect(sent.at(-1)).toMatchObject({ type: "text", version: 1 });
  });

  test("ein getText schon während der Änderungsmeldung lässt keinen Timer zurück", () => {
    const editor = fakeEditor();
    const sent: EditorMessage[] = [];
    const bridge = createBridge(editor, (message) => {
      sent.push(message);
      if (message.type === "changed") bridge.receive({ type: "getText" });
    });
    editor.type("a");
    vi.runAllTimers();
    expect(sent.map((m) => m.type)).toEqual(["changed", "text"]);
  });
});

describe("load", () => {
  test("setzt den Text und die Version zurück, ohne etwas zu melden", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "load", text: "Kapitel" });
    vi.runAllTimers();
    expect(editor.setText).toHaveBeenCalledWith("Kapitel");
    expect(sent).toEqual([]);

    editor.type("!");
    bridge.receive({ type: "load", text: "Neu" });
    bridge.receive({ type: "getText" });
    expect(sent.at(-1)).toEqual({ type: "text", version: 0, text: "Neu", cursor: 0, anchor: 0 });
  });

  test("verwirft eine ausstehende Textmeldung", () => {
    const { editor, sent, bridge } = setup();
    editor.type("alt");
    bridge.receive({ type: "load", text: "neu" });
    vi.runAllTimers();
    expect(sent).toEqual([{ type: "changed", version: 1 }]);
  });

  test.each([
    [undefined, 0],
    [0, 0],
    [-1, 0],
  ])("setzt cursor %s an den Anfang, ohne zu rollen", (cursor, expected) => {
    const { editor, bridge } = setup();
    bridge.receive({ type: "load", text: "Kapitel", cursor });
    expect(editor.setCursor).toHaveBeenLastCalledWith(expected);
    expect(editor.springeZu).not.toHaveBeenCalled();
  });

  test.each([
    [3, 3],
    [7, 7],
    [8, 7],
  ])("springt zu cursor %s, begrenzt auf %i", (cursor, expected) => {
    const { editor, bridge } = setup();
    bridge.receive({ type: "load", text: "Kapitel", cursor });
    expect(editor.springeZu).toHaveBeenLastCalledWith(expected);
    expect(editor.setCursor).not.toHaveBeenCalled();
  });
});

describe("findings und selectLine", () => {
  test("reicht die Funde an den Editor und meldet nichts", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "load", text: "a\nb" });
    bridge.receive({ type: "findings", funde: [{ zeile: 2, text: "Fund" }] });
    expect(editor.setFunde).toHaveBeenCalledWith([{ zeile: 2, text: "Fund" }], false);
    bridge.receive({ type: "findings", funde: [{ zeile: 2, text: "Fund", verborgen: true }], behalten: true });
    expect(editor.setFunde).toHaveBeenLastCalledWith([{ zeile: 2, text: "Fund", verborgen: true }], true);
    bridge.receive({ type: "selectLine", zeile: 2 });
    expect(editor.springeZuZeile).toHaveBeenCalledWith(2);
    expect(sent).toEqual([]);
    expect(editor.getText()).toBe("a\nb");
  });

  test("meldet eine falsche Liste als Fehler und ändert nichts", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "findings", funde: [{ zeile: 0, text: "Fund" }] });
    expect(editor.setFunde).not.toHaveBeenCalled();
    expect(sent).toEqual([{ type: "error", message: "findings braucht zeile als ganze Zahl ab 1" }]);
  });
});

describe("select", () => {
  test.each([
    [4, 4],
    [0, 0],
    [99, 7],
    [-2, 0],
  ])("springt zu cursor %s, begrenzt auf %i, ohne den Text zu ändern", (cursor, expected) => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "load", text: "Kapitel" });
    bridge.receive({ type: "select", cursor });
    expect(editor.springeZu).toHaveBeenLastCalledWith(expected);
    expect(editor.setText).toHaveBeenCalledTimes(1);
    expect(sent).toEqual([]);
  });

  test("behält die Version, Getipptes bleibt", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "load", text: "Kapitel" });
    editor.type("!");
    bridge.receive({ type: "select", cursor: 2 });
    bridge.receive({ type: "getText" });
    expect(sent.at(-1)).toEqual({ type: "text", version: 1, text: "Kapitel!", cursor: 2, anchor: 2 });
  });
});

describe("replace", () => {
  test("ersetzt bei passender Version und meldet sofort den Text", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "load", text: "alt" });
    bridge.receive({ type: "replace", text: "neu", version: 0 });
    expect(editor.replaceText).toHaveBeenCalledWith("neu");
    expect(sent).toEqual([
      { type: "changed", version: 1 },
      { type: "text", version: 1, text: "neu", cursor: 0, anchor: 0 },
    ]);
    vi.runAllTimers();
    expect(sent).toHaveLength(2);
  });

  test("verwirft eine veraltete Ersetzung und meldet den Stand", () => {
    const { editor, sent, bridge } = setup();
    editor.type("getippt");
    sent.length = 0;
    bridge.receive({ type: "replace", text: "veraltet", version: 0 });
    expect(editor.replaceText).not.toHaveBeenCalled();
    expect(sent).toEqual([{ type: "text", version: 1, text: "getippt", cursor: 7, anchor: 7 }]);
    vi.runAllTimers();
    expect(sent).toHaveLength(1);
  });

  test("meldet bei gleichem Text nur den Text", () => {
    const { sent, bridge } = setup();
    bridge.receive({ type: "load", text: "gleich" });
    bridge.receive({ type: "replace", text: "gleich", version: 0 });
    expect(sent).toEqual([{ type: "text", version: 0, text: "gleich", cursor: 0, anchor: 0 }]);
  });
});

describe("getText und focus", () => {
  test("getText antwortet sofort und verwirft den Timer", () => {
    const { editor, sent, bridge } = setup();
    editor.type("Text");
    editor.select(3, 1);
    bridge.receive('{"type":"getText"}');
    expect(sent.at(-1)).toEqual({ type: "text", version: 1, text: "Text", cursor: 1, anchor: 3 });
    vi.runAllTimers();
    expect(sent).toHaveLength(2);
  });

  test("focus gibt dem Editor den Fokus, ohne Meldung", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "focus" });
    expect(editor.focus).toHaveBeenCalledOnce();
    expect(sent).toEqual([]);
  });
});

describe("settings", () => {
  test("setzt die Typografie ohne Antwort und mischt fehlende Felder aus dem Stand", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch" } });
    expect(editor.setTypografie).toHaveBeenLastCalledWith({ anfuehrungszeichen: "deutsch", gedankenstrich: "aus" });
    bridge.receive({ type: "settings", typografie: { gedankenstrich: "geviert" } });
    expect(editor.setTypografie).toHaveBeenLastCalledWith({ anfuehrungszeichen: "deutsch", gedankenstrich: "geviert" });
    bridge.receive({ type: "settings" });
    expect(editor.setTypografie).toHaveBeenLastCalledWith({ anfuehrungszeichen: "deutsch", gedankenstrich: "geviert" });
    vi.runAllTimers();
    expect(sent).toEqual([]);
  });

  test("der Stand gilt über load hinweg", () => {
    const { editor, bridge } = setup();
    bridge.receive({ type: "settings", typografie: { anfuehrungszeichen: "franzoesisch" } });
    bridge.receive({ type: "load", text: "Neu" });
    expect(editor.setTypografie).toHaveBeenCalledOnce();
    bridge.receive({ type: "settings", typografie: { gedankenstrich: "halbgeviert" } });
    expect(editor.setTypografie).toHaveBeenLastCalledWith({
      anfuehrungszeichen: "franzoesisch",
      gedankenstrich: "halbgeviert",
    });
  });

  test("schaltet den Schreibschutz nur mit vorhandenem Feld", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch" } });
    expect(editor.setSchreibschutz).not.toHaveBeenCalled();
    bridge.receive({ type: "settings", schreibgeschuetzt: true });
    expect(editor.setSchreibschutz).toHaveBeenLastCalledWith(true);
    bridge.receive({ type: "load", text: "Neu" });
    expect(editor.setSchreibschutz).toHaveBeenCalledOnce();
    bridge.receive({ type: "settings", schreibgeschuetzt: false });
    expect(editor.setSchreibschutz).toHaveBeenLastCalledWith(false);
    vi.runAllTimers();
    expect(sent).toEqual([]);
  });

  test("ungültiger Schreibschutz ändert nichts", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch" }, schreibgeschuetzt: "ja" });
    expect(editor.setSchreibschutz).not.toHaveBeenCalled();
    expect(editor.setTypografie).not.toHaveBeenCalled();
    expect(sent.map((m) => m.type)).toEqual(["error"]);
  });

  test("setzt die Schreibmodi nur mit vorhandenem Feld und mischt fehlende Felder aus dem Stand", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch" }, schreibgeschuetzt: true });
    expect(editor.setSchreibmodus).not.toHaveBeenCalled();
    bridge.receive({ type: "settings", schreibmodus: { fokus: "satz" } });
    expect(editor.setSchreibmodus).toHaveBeenLastCalledWith({ fokus: "satz", schreibmaschine: false });
    // Die anderen Einstellungen bleiben, wie sie sind.
    expect(editor.setTypografie).toHaveBeenLastCalledWith({ anfuehrungszeichen: "deutsch", gedankenstrich: "aus" });
    expect(editor.setSchreibschutz).toHaveBeenCalledOnce();
    bridge.receive({ type: "load", text: "Neu" });
    bridge.receive({ type: "settings", schreibmodus: { schreibmaschine: true } });
    expect(editor.setSchreibmodus).toHaveBeenLastCalledWith({ fokus: "satz", schreibmaschine: true });
    bridge.receive({ type: "settings", schreibmodus: {} });
    expect(editor.setSchreibmodus).toHaveBeenLastCalledWith({ fokus: "satz", schreibmaschine: true });
    vi.runAllTimers();
    expect(sent).toEqual([]);
  });

  test("ungültige Schreibmodi ändern nichts", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch" }, schreibmodus: { fokus: "wort" } });
    expect(editor.setSchreibmodus).not.toHaveBeenCalled();
    expect(editor.setTypografie).not.toHaveBeenCalled();
    expect(sent.map((m) => m.type)).toEqual(["error"]);
  });

  test("ungültige settings ändern den Stand nicht", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "settings", typografie: { anfuehrungszeichen: "schweiz" } });
    expect(editor.setTypografie).not.toHaveBeenCalled();
    expect(sent.map((m) => m.type)).toEqual(["error"]);
  });
});

describe("ungültige Nachrichten", () => {
  test("werden mit error beantwortet und ändern nichts", () => {
    const { editor, sent, bridge } = setup();
    editor.type("bleibt");
    sent.length = 0;
    for (const raw of [null, "{", { type: "save" }, { type: "load" }, { type: "replace", text: "x" }]) {
      expect(() => bridge.receive(raw)).not.toThrow();
    }
    expect(sent.map((m) => m.type)).toEqual(["error", "error", "error", "error", "error"]);
    expect(editor.getText()).toBe("bleibt");
    expect(editor.setText).not.toHaveBeenCalled();
    expect(editor.replaceText).not.toHaveBeenCalled();
    // Die ausstehende Textmeldung bleibt bestehen.
    vi.runAllTimers();
    expect(sent.at(-1)).toMatchObject({ type: "text", version: 1, text: "bleibt" });
  });
});

describe("names und cursorNames", () => {
  const marken = [{ von: 0, bis: 5, eintraege: ["figure:merle"], sicher: true }];
  const karten = [{ schluessel: "figure:merle", name: "Merle", art: "Figur", zeilen: [] }];

  test("merkt sich jeden gemeldeten Stand, auch den nach load", () => {
    const { editor, bridge } = setup();
    bridge.receive({ type: "load", text: "Merle" });
    expect(editor.merkeStand).toHaveBeenLastCalledWith(0);
    editor.type(" kam");
    vi.runAllTimers();
    expect(editor.merkeStand).toHaveBeenLastCalledWith(1);
    bridge.receive({ type: "getText" });
    expect(editor.merkeStand).toHaveBeenCalledTimes(3);
  });

  const neue = [{ von: 9, bis: 20, name: "Quastenfels", art: "figure" }];

  test("reicht die Namen an den Editor und meldet nichts", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "names", version: 3, marken, karten, neue });
    expect(editor.setNamen).toHaveBeenCalledWith(3, marken, karten, neue, []);
    vi.runAllTimers();
    expect(sent).toEqual([]);
  });

  test("reicht die Daten der Szenen und die Stände an den Editor", () => {
    const { editor, bridge } = setup();
    const datiert = [{ ...marken[0], datum: 1 }];
    const mitStand = [{ ...karten[0], staende: [{ datum: 1, alter: "Alter 31", werte: [{ aussage: "Beruf", wert: "Rätin", unsicher: true }] }] }];
    const daten = ["1488", "2. April 1488"];
    bridge.receive({ type: "names", version: 3, marken: datiert, karten: mitStand, neue, daten });
    expect(editor.setNamen).toHaveBeenCalledWith(3, datiert, mitStand, neue, daten);
  });

  test("meldet falsche Namen als Fehler und ändert nichts", () => {
    const { editor, sent, bridge } = setup();
    bridge.receive({ type: "names", version: 0, marken: [{ von: 3, bis: 3, eintraege: ["a"], sicher: true }], karten: [], neue: [] });
    bridge.receive({ type: "names", version: 0, marken: [], karten: [] });
    expect(editor.setNamen).not.toHaveBeenCalled();
    expect(sent.map((m) => m.type)).toEqual(["error", "error"]);
  });

  test("meldet den neuen Namen unter dem Cursor", () => {
    const { editor, sent } = setup();
    editor.cursorAnNeuem("Ödwald", "place");
    expect(sent).toEqual([{ type: "cursorNew", name: "Ödwald", art: "place" }]);
  });

  test("beantwortet askName mit dem Namen am Cursor oder null", () => {
    const { editor, sent, bridge } = setup();
    editor.setzeNameAmCursor("Quastenfels");
    bridge.receive({ type: "askName", anfrage: 4 });
    editor.setzeNameAmCursor(null);
    bridge.receive({ type: "askName", anfrage: 5 });
    expect(sent).toEqual([
      { type: "nameAtCursor", anfrage: 4, name: "Quastenfels" },
      { type: "nameAtCursor", anfrage: 5, name: null },
    ]);
    expect(editor.getText()).toBe("");
  });

  test("meldet die Einträge unter dem Cursor", () => {
    const { editor, sent } = setup();
    editor.cursorAnName(["place:a", "place:b"], false);
    expect(sent).toEqual([{ type: "cursorNames", eintraege: ["place:a", "place:b"], sicher: false }]);
  });

  test("meldet mit den Einträgen das Datum der Szene als Text", () => {
    const { editor, sent } = setup();
    editor.cursorAnName(["figure:merle"], true, { datum: "2. April 1488" });
    expect(sent).toEqual([{ type: "cursorNames", eintraege: ["figure:merle"], sicher: true, datum: "2. April 1488" }]);
  });

  test("meldet die Stelle eines Vorschlags und einer bestätigten Stelle", () => {
    const { editor, sent } = setup();
    editor.cursorAnName(["place:a", "place:b"], false, { stelle: "abc:1:A" });
    editor.cursorAnName(["place:a"], true, { stelle: "abc:1:A", bestaetigt: true });
    expect(sent).toEqual([
      { type: "cursorNames", eintraege: ["place:a", "place:b"], sicher: false, stelle: "abc:1:A" },
      { type: "cursorNames", eintraege: ["place:a"], sicher: true, stelle: "abc:1:A", bestaetigt: true },
    ]);
  });

  test("nimmt Stelle und Bestätigung an und weist falsche ab", () => {
    const { editor, sent, bridge } = setup();
    const mit = [{ von: 0, bis: 4, eintraege: ["figure:a"], sicher: true, stelle: "x:1:Tann", bestaetigt: true }];
    bridge.receive({ type: "names", version: 1, marken: mit, karten: [], neue: [] });
    expect(editor.setNamen).toHaveBeenCalledWith(1, mit, [], [], []);
    bridge.receive({ type: "names", version: 1, marken: [{ ...mit[0], stelle: 3 }], karten: [], neue: [] });
    bridge.receive({ type: "names", version: 1, marken: [{ ...mit[0], bestaetigt: "ja" }], karten: [], neue: [] });
    expect(sent.map((m) => m.type)).toEqual(["error", "error"]);
  });
});
