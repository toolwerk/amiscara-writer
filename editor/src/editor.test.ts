import { redo, undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test, vi } from "vitest";
import { createEditor } from "./editor";
import { typografieConfig } from "./typografie";

function setup() {
  const parent = document.body.appendChild(document.createElement("div"));
  const editor = createEditor(parent);
  const view = EditorView.findFromDOM(parent.querySelector<HTMLElement>(".cm-editor")!)!;
  const changed = vi.fn();
  editor.onChange(changed);
  const type = (insert: string) => {
    const from = view.state.doc.length;
    view.dispatch({
      changes: { from, insert },
      selection: { anchor: from + insert.length },
      userEvent: "input.type",
    });
  };
  return { parent, editor, view, changed, type };
}

afterEach(() => void document.body.replaceChildren());

describe("createEditor", () => {
  test("setText meldet keine Änderung und leert den Verlauf", () => {
    const { editor, view, changed, type } = setup();
    type("alt");
    changed.mockClear();
    editor.setText("neu");
    expect(changed).not.toHaveBeenCalled();
    expect(undo(view)).toBe(false);
    expect(editor.getText()).toBe("neu");
  });

  test("setText beginnt oben, nicht an der alten Rollposition", () => {
    const { editor, view } = setup();
    editor.setText("lang\n".repeat(200));
    view.scrollDOM.scrollTop = 500;
    editor.setText("neu");
    expect(view.scrollDOM.scrollTop).toBe(0);
  });

  test("meldet auch nach setText jede Änderung", () => {
    const { editor, changed, type } = setup();
    editor.setText("a");
    type("b");
    expect(changed).toHaveBeenCalledOnce();
  });

  test("replaceText ist ein eigener Schritt für Rückgängig", () => {
    const { editor, view, changed, type } = setup();
    editor.setText("Der Saal");
    type(" war leer");
    // Die Ersetzung reicht bis ans Ende, das Tippen danach grenzt also direkt an.
    editor.replaceText("Der Saal war voll");
    type(" besetzt");
    expect(changed).toHaveBeenCalledTimes(3);

    undo(view);
    expect(editor.getText()).toBe("Der Saal war voll");
    undo(view);
    expect(editor.getText()).toBe("Der Saal war leer");
    redo(view);
    expect(editor.getText()).toBe("Der Saal war voll");
  });

  test("replaceText lässt den Cursor neben der Änderung stehen", () => {
    const { editor } = setup();
    editor.setText("eins zwei drei");
    editor.setCursor(12);
    editor.replaceText("eins 2 drei");
    expect(editor.getSelection()).toEqual({ cursor: 9, anchor: 9 });
  });

  test("getSelection unterscheidet Kopf und Anker der Auswahl", () => {
    const { editor, view } = setup();
    editor.setText("Kapitel");
    view.dispatch({ selection: { anchor: 4, head: 1 } });
    expect(editor.getSelection()).toEqual({ cursor: 1, anchor: 4 });
  });

  test("Mod-z nimmt das Getippte zurück", () => {
    const { editor, view, type } = setup();
    editor.setText("a");
    type("b");
    // `Mod` ist auf dem Mac die Befehlstaste, sonst Strg.
    const mac = /Mac/.test(navigator.platform);
    view.contentDOM.dispatchEvent(
      new KeyboardEvent("keydown", { key: "z", code: "KeyZ", metaKey: mac, ctrlKey: !mac, bubbles: true }),
    );
    expect(editor.getText()).toBe("a");
  });

  test("replaceText mit gleichem Text meldet nichts", () => {
    const { editor, changed } = setup();
    editor.setText("a\nb");
    editor.replaceText("a\r\nb");
    expect(changed).not.toHaveBeenCalled();
  });

  test("rechnet Zeilenenden in \\n um, ohne Zeilen zu verdoppeln", () => {
    const { editor } = setup();
    editor.setText("a\r\nb\rc");
    expect(editor.getText()).toBe("a\nb\nc");
    editor.replaceText("a\r\nb\r\nc\r\nd");
    expect(editor.getText()).toBe("a\nb\nc\nd");
  });

  test("replaceText hängt an, wo Anfang und Ende sich überschneiden", () => {
    const { editor } = setup();
    editor.setText("aa");
    editor.replaceText("aaa");
    expect(editor.getText()).toBe("aaa");
  });

  test.each([
    ["erste", "😀", "😁"],
    ["zweite", "\u{1F600}", "\u{1F200}"],
  ])("replaceText teilt kein Zeichen, dessen %s UTF-16-Einheit gleich bleibt", (_unit, before, after) => {
    const { editor, view } = setup();
    editor.setText(`a${before}b`);
    const dispatch = vi.spyOn(view, "dispatch");
    editor.replaceText(`a${after}b`);
    expect(dispatch).toHaveBeenCalledWith(
      expect.objectContaining({ changes: { from: 1, to: 3, insert: after } }),
    );
    expect(editor.getText()).toBe(`a${after}b`);
  });

  test("hebt Markdown mit eigenen Klassen hervor, die Zeichen bleiben sichtbar", () => {
    const { parent, editor } = setup();
    editor.setText("# Titel\n\n*kursiv* und **fett**");
    const content = parent.querySelector(".cm-content")!;
    expect(content.textContent).toContain("# Titel");
    expect(content.textContent).toContain("*kursiv* und **fett**");
    expect(content.querySelector(".tok-h1")).not.toBeNull();
    expect(content.querySelector(".tok-emphasis")).not.toBeNull();
    expect(content.querySelector(".tok-strong")).not.toBeNull();
    expect(content.querySelector(".tok-mark")).not.toBeNull();
  });

  test("bricht Zeilen weich um und zeigt keine Zeilennummern", () => {
    const { parent } = setup();
    expect(parent.querySelector(".cm-content.cm-lineWrapping")).not.toBeNull();
    expect(parent.querySelector(".cm-gutters")).toBeNull();
  });

  test("Mod-i und Mod-b schalten Kursiv und Fett um", () => {
    const { editor, view } = setup();
    editor.setText("ein Wort");
    view.dispatch({ selection: { anchor: 4, head: 8 } });
    const mac = /Mac/.test(navigator.platform);
    const taste = (key: string) =>
      view.contentDOM.dispatchEvent(
        new KeyboardEvent("keydown", { key, code: `Key${key.toUpperCase()}`, metaKey: mac, ctrlKey: !mac, bubbles: true }),
      );
    taste("i");
    expect(editor.getText()).toBe("ein *Wort*");
    taste("i");
    expect(editor.getText()).toBe("ein Wort");
    taste("b");
    expect(editor.getText()).toBe("ein **Wort**");
  });

  test("setTypografie gilt auch nach setText", () => {
    const { editor, view } = setup();
    expect(view.state.facet(typografieConfig)).toEqual({ anfuehrungszeichen: "aus", gedankenstrich: "aus" });
    const regeln = { anfuehrungszeichen: "deutsch", gedankenstrich: "geviert" } as const;
    editor.setTypografie(regeln);
    expect(view.state.facet(typografieConfig)).toEqual(regeln);
    editor.setText("neu");
    expect(view.state.facet(typografieConfig)).toEqual(regeln);
  });

  test("setzt Absatzeinzug und Zitat als Zeilenklassen, getText bleibt reines Markdown", () => {
    const { parent, editor } = setup();
    const text = "Erster Absatz.\n\nZweiter Absatz.\n\n> Zitat\n\nDritter.";
    editor.setText(text);
    expect(parent.querySelectorAll(".cm-absatz-einzug")).toHaveLength(1);
    expect(parent.querySelector(".cm-absatz-einzug")!.textContent).toBe("Zweiter Absatz.");
    expect(parent.querySelector(".cm-zitat")!.textContent).toBe("> Zitat");
    expect(editor.getText()).toBe(text);
  });

  test("* mit Auswahl umschließt sie, die Rücktaste nach einer Umwandlung stellt das Getippte her", () => {
    const { editor, view } = setup();
    editor.setText("ein Wort");
    view.dispatch({ selection: { anchor: 4, head: 8 } });
    const tippe = (zeichen: string) => {
      const { from, to } = view.state.selection.main;
      const insert = () => view.state.update({ changes: { from, to, insert: zeichen } });
      if (!view.state.facet(EditorView.inputHandler).some((h) => h(view, from, to, zeichen, insert))) {
        view.dispatch({ changes: { from, to, insert: zeichen }, selection: { anchor: from + 1 }, userEvent: "input.type" });
      }
    };
    tippe("*");
    expect(editor.getText()).toBe("ein *Wort*");

    editor.setTypografie({ anfuehrungszeichen: "deutsch", gedankenstrich: "aus" });
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    tippe('"');
    expect(editor.getText()).toBe("ein *Wort*\u201C");
    // Echter Tastendruck: Die eigene Rücktaste muss vor der des Standards laufen.
    view.contentDOM.dispatchEvent(new KeyboardEvent("keydown", { key: "Backspace", code: "Backspace", bubbles: true }));
    expect(editor.getText()).toBe('ein *Wort*"');
  });
});
