import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test, vi } from "vitest";
import type { EditorMessage } from "./protocol";
import { type EditorWindow, start } from "./start";

const win = window as EditorWindow;

function page() {
  document.body.appendChild(document.createElement("div")).id = "editor";
}

function host() {
  const sent: EditorMessage[] = [];
  win.amiscaraHost = { postMessage: (message) => sent.push(message) };
  return sent;
}

afterEach(() => {
  delete win.amiscaraHost;
  delete win.amiscaraEditor;
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

describe("start", () => {
  test("meldet ready mit der Protokollversion, wenn receive schon da ist", () => {
    page();
    const seen: boolean[] = [];
    const sent: EditorMessage[] = [];
    win.amiscaraHost = {
      postMessage(message) {
        seen.push(typeof win.amiscaraEditor?.receive === "function");
        sent.push(message);
      },
    };
    start(win);
    expect(sent).toEqual([{ type: "ready", protocol: 5 }]);
    expect(seen).toEqual([true]);
  });

  test("zeigt den geladenen Text im Editor und gibt ihn unverändert zurück", () => {
    page();
    const sent = host();
    start(win);
    const text = "# Test\n\nÄrger über „Zitate“";
    win.amiscaraEditor!.receive({ type: "load", text });
    expect(document.querySelector("#editor .cm-content")!.textContent).toContain("Ärger über „Zitate“");
    win.amiscaraEditor!.receive({ type: "getText" });
    expect(sent.at(-1)).toEqual({ type: "text", version: 0, text, cursor: 0, anchor: 0 });
  });

  test("begrenzt den Cursor auf den Text, auch bei Zeilenenden mit \\r\\n", () => {
    page();
    const sent = host();
    const api = start(win);
    api.receive({ type: "load", text: "a\r\nb", cursor: 99 });
    api.receive({ type: "getText" });
    expect(sent.at(-1)).toEqual({ type: "text", version: 0, text: "a\nb", cursor: 3, anchor: 3 });
  });

  test("meldet eine Ersetzung als Änderung und dann den Text", () => {
    page();
    const sent = host();
    const api = start(win);
    api.receive({ type: "load", text: "alt" });
    sent.length = 0;
    api.receive({ type: "replace", text: "neu", version: 0 });
    expect(sent).toEqual([
      { type: "changed", version: 1 },
      { type: "text", version: 1, text: "neu", cursor: 0, anchor: 0 },
    ]);
  });

  test("gibt dem Editor auf focus den Fokus", () => {
    page();
    host();
    const api = start(win);
    api.receive({ type: "focus" });
    expect(document.activeElement).toBe(document.querySelector("#editor .cm-content"));
  });

  test("wandelt nach settings getippte Zeichen um, auch nach load", () => {
    page();
    const sent = host();
    const api = start(win);
    api.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch", gedankenstrich: "halbgeviert" } });
    api.receive({ type: "load", text: "Er sagte " });
    const view = EditorView.findFromDOM(document.querySelector<HTMLElement>("#editor .cm-editor")!)!;
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    for (const zeichen of `"Ja" - geht's`) {
      const { from, to } = view.state.selection.main;
      const insert = () => view.state.update({ changes: { from, to, insert: zeichen } });
      if (!view.state.facet(EditorView.inputHandler).some((h) => h(view, from, to, zeichen, insert))) {
        view.dispatch({ changes: { from, insert: zeichen }, selection: { anchor: from + 1 }, userEvent: "input.type" });
      }
    }
    api.receive({ type: "getText" });
    expect(sent.at(-1)).toMatchObject({ type: "text", text: "Er sagte \u201EJa\u201C \u2013 geht\u2019s" });
  });

  test("load und replace bleiben bei eingeschalteter Typografie unverändert", () => {
    page();
    const sent = host();
    const api = start(win);
    api.receive({ type: "settings", typografie: { anfuehrungszeichen: "deutsch", gedankenstrich: "geviert" } });
    const text = `"Bestand" - alt -- 'so'`;
    api.receive({ type: "load", text });
    api.receive({ type: "getText" });
    expect(sent.at(-1)).toMatchObject({ type: "text", text });
    const neu = `"Neu" - von 'außen'`;
    api.receive({ type: "replace", text: neu, version: 0 });
    expect(sent.at(-1)).toMatchObject({ type: "text", text: neu });
  });

  test("beantwortet Ungültiges mit error", () => {
    page();
    const sent = host();
    const api = start(win);
    api.receive("kein JSON");
    expect(sent.at(-1)).toEqual({ type: "error", message: "Nachricht ist kein gültiges JSON" });
  });

  test("schreibt ohne Hülle in die Konsole", () => {
    page();
    const debug = vi.spyOn(console, "debug").mockImplementation(() => {});
    start(win);
    expect(debug).toHaveBeenCalledWith("amiscara-writer", { type: "ready", protocol: 5 });
  });

  test("bricht ohne #editor mit klarer Meldung ab", () => {
    expect(() => start(win)).toThrow("Element #editor fehlt");
  });
});
