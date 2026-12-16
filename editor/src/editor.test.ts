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

  test("springeZu setzt den Cursor und rollt seine Zeile nach oben", () => {
    const { editor, view } = setup();
    editor.setText("Zeile\n".repeat(50));
    const dispatch = vi.spyOn(view, "dispatch");
    editor.springeZu(60);
    expect(editor.getSelection()).toEqual({ cursor: 60, anchor: 60 });
    // Die Wirkung selbst: genau ein Rollauftrag an die Stelle, die Zeile an den oberen Rand.
    const [spec] = dispatch.mock.calls[0] as [{ effects?: { value?: { range?: { head: number }; y?: string } } }];
    expect(spec.effects?.value?.range?.head).toBe(60);
    expect(spec.effects?.value?.y).toBe("start");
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

describe("Schreibschutz", () => {
  const mac = /Mac/.test(navigator.platform);
  const taste = (view: EditorView, key: string, extra: KeyboardEventInit = {}) =>
    view.contentDOM.dispatchEvent(
      new KeyboardEvent("keydown", {
        key,
        code: key.length === 1 ? `Key${key.toUpperCase()}` : key,
        metaKey: mac,
        ctrlKey: !mac,
        bubbles: true,
        ...extra,
      }),
    );
  /** Wie eine Eingabe des Nutzers: erst die Input-Handler, sonst der Standard. */
  const tippe = (view: EditorView, zeichen: string) => {
    const { from, to } = view.state.selection.main;
    const insert = () => view.state.update({ changes: { from, to, insert: zeichen } });
    if (view.state.facet(EditorView.inputHandler).some((h) => h(view, from, to, zeichen, insert))) return;
    if (!view.state.readOnly) view.dispatch(insert());
  };

  test("gesperrt ändern Eingabe, Einfügen, Auszeichnung, Fußnote und Rückgängig nichts", () => {
    const { editor, view, changed, type } = setup();
    editor.setText("ein Wort");
    type(" mehr");
    editor.setTypografie({ anfuehrungszeichen: "deutsch", gedankenstrich: "halbgeviert" });
    editor.setSchreibschutz(true);
    changed.mockClear();
    view.dispatch({ selection: { anchor: 4, head: 8 } });

    tippe(view, "*");
    tippe(view, "_");
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    tippe(view, '"');
    tippe(view, "x");
    taste(view, "i");
    taste(view, "b");
    taste(view, "n", { code: "KeyN", altKey: true });
    taste(view, "z");
    taste(view, "Backspace", { metaKey: false, ctrlKey: false });
    const paste = new Event("paste", { bubbles: true }) as ClipboardEvent;
    Object.defineProperty(paste, "clipboardData", { value: { getData: () => "eingefügt" } });
    view.contentDOM.dispatchEvent(paste);

    expect(editor.getText()).toBe("ein Wort mehr");
    expect(changed).not.toHaveBeenCalled();
    expect(view.contentDOM.getAttribute("aria-readonly")).toBe("true");
  });

  test.each([
    ["Enter in einer Liste", "- Punkt", "- Punkt".length, "Enter"],
    ["Enter in einem Zitat", "> Zitat", "> Zitat".length, "Enter"],
    ["Rücktaste hinter dem Listenzeichen", "- Punkt", 2, "Backspace"],
    ["Rücktaste hinter dem Zitatzeichen", "> Zitat", 2, "Backspace"],
  ])("gesperrt ändert %s nichts", (_name, text, cursor, key) => {
    const { editor, view, changed } = setup();
    editor.setText(text);
    editor.setSchreibschutz(true);
    view.dispatch({ selection: { anchor: cursor } });
    taste(view, key, { code: key, metaKey: false, ctrlKey: false });
    expect(editor.getText()).toBe(text);
    expect(changed).not.toHaveBeenCalled();
  });

  test("gesperrt macht eine eingefügte Adresse keinen Link aus der Auswahl", () => {
    const { editor, view, changed } = setup();
    editor.setText("ein Wort");
    editor.setSchreibschutz(true);
    view.dispatch({ selection: { anchor: 4, head: 8 } });
    const paste = new Event("paste", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(paste, "clipboardData", { value: { getData: () => "https://example.org" } });
    view.contentDOM.dispatchEvent(paste);
    expect(editor.getText()).toBe("ein Wort");
    expect(changed).not.toHaveBeenCalled();
  });

  test("entsperrt setzen Enter in der Liste und die eingefügte Adresse weiter Markdown", () => {
    const { editor, view } = setup();
    editor.setText("- Punkt");
    view.dispatch({ selection: { anchor: "- Punkt".length } });
    taste(view, "Enter", { code: "Enter", metaKey: false, ctrlKey: false });
    expect(editor.getText()).toBe("- Punkt\n- ");
    editor.setText("ein Wort");
    view.dispatch({ selection: { anchor: 4, head: 8 } });
    const paste = new Event("paste", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(paste, "clipboardData", { value: { getData: () => "https://example.org" } });
    view.contentDOM.dispatchEvent(paste);
    expect(editor.getText()).toBe("ein [Wort](https://example.org)");
  });

  test("die Rücktaste nimmt eine frühere Umwandlung gesperrt nicht zurück", () => {
    const { editor, view } = setup();
    editor.setTypografie({ anfuehrungszeichen: "deutsch", gedankenstrich: "aus" });
    editor.setText("Wort ");
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    tippe(view, '"');
    expect(editor.getText()).toBe("Wort „");
    editor.setSchreibschutz(true);
    taste(view, "Backspace", { metaKey: false, ctrlKey: false });
    expect(editor.getText()).toBe("Wort „");
  });

  test("der Schutz übersteht setText, setText und replaceText wirken trotzdem", () => {
    const { editor, view, changed } = setup();
    editor.setSchreibschutz(true);
    editor.setText("neu");
    expect(view.state.readOnly).toBe(true);
    expect(editor.getText()).toBe("neu");
    editor.replaceText("ersetzt");
    expect(editor.getText()).toBe("ersetzt");
    expect(changed).toHaveBeenCalledOnce();
  });

  test("Suche, Auswahl und Fußnotensprung bleiben", () => {
    const { editor, view } = setup();
    editor.setText("Text[^1] weiter\n\n[^1]: Fußnote");
    editor.setSchreibschutz(true);
    view.dispatch({ selection: { anchor: 6 } });
    taste(view, "j", { code: "KeyJ", altKey: true });
    expect(view.state.selection.main.head).toBe("Text[^1] weiter\n\n[^1]: ".length);
    taste(view, "f");
    expect(view.dom.querySelector(".cm-search")).not.toBeNull();
    expect(editor.getText()).toBe("Text[^1] weiter\n\n[^1]: Fußnote");
  });

  test("entsperrt lässt sich wieder schreiben", () => {
    const { editor, view } = setup();
    editor.setText("ein Wort");
    editor.setSchreibschutz(true);
    editor.setSchreibschutz(false);
    view.dispatch({ selection: { anchor: 4, head: 8 } });
    taste(view, "i");
    expect(editor.getText()).toBe("ein *Wort*");
    expect(view.state.readOnly).toBe(false);
  });

});

describe("Schreibmodi", () => {
  const zeilen = (parent: HTMLElement) =>
    [...parent.querySelectorAll<HTMLElement>(".cm-line")].map((zeile) => zeile.classList.contains("cm-fokus-zeile"));
  /** Die Rollaufträge eines `dispatch`: senkrechte Lage und Stelle. */
  const rollauftraege = (dispatch: { mock: { calls: unknown[][] } }) =>
    dispatch.mock.calls.flatMap(([spec]) => {
      const effects = (spec as { effects?: unknown }).effects;
      return (Array.isArray(effects) ? effects : [effects])
        .map((effect) => (effect as { value?: { range?: { head: number }; y?: string } } | undefined)?.value)
        .filter((value) => value?.range && value.y)
        .map((value) => ({ head: value!.range!.head, y: value!.y }));
    });

  test("der Fokus kennzeichnet den Editor und den Absatz mit dem Cursor, ohne den Text zu ändern", () => {
    const { parent, editor, changed } = setup();
    editor.setText("Eins.\n\nZwei a. Zwei b.\n\nDrei.");
    editor.setCursor(10);
    editor.setSchreibmodus({ fokus: "absatz", schreibmaschine: false });
    const flaeche = parent.querySelector(".cm-editor")!;
    expect(flaeche.classList.contains("cm-fokusmodus")).toBe(true);
    expect(flaeche.classList.contains("cm-schreibmaschine")).toBe(false);
    expect(zeilen(parent)).toEqual([false, false, true, false, false]);
    expect(parent.querySelector(".cm-fokus-blass")).toBeNull();
    editor.setSchreibmodus({ fokus: "satz", schreibmaschine: false });
    expect([...parent.querySelectorAll(".cm-fokus-blass")].map((teil) => teil.textContent)).toEqual([" Zwei b."]);
    editor.setSchreibmodus({ fokus: "aus", schreibmaschine: false });
    expect(flaeche.classList.contains("cm-fokusmodus")).toBe(false);
    expect(zeilen(parent)).toEqual([false, false, false, false, false]);
    expect(editor.getText()).toBe("Eins.\n\nZwei a. Zwei b.\n\nDrei.");
    expect(changed).not.toHaveBeenCalled();
  });

  test("die Schreibmodi gelten auch nach setText", () => {
    const { parent, editor } = setup();
    editor.setSchreibmodus({ fokus: "absatz", schreibmaschine: true });
    editor.setText("Neu.\n\nZwei.");
    const flaeche = parent.querySelector(".cm-editor")!;
    expect(flaeche.classList.contains("cm-fokusmodus")).toBe(true);
    expect(flaeche.classList.contains("cm-schreibmaschine")).toBe(true);
    expect(zeilen(parent)).toEqual([true, false, false]);
  });

  test("die Schreibmaschine rollt beim Einschalten und beim Springen in die Mitte", () => {
    const { editor, view } = setup();
    editor.setText("Zeile\n".repeat(50));
    editor.setCursor(30);
    const dispatch = vi.spyOn(view, "dispatch");
    editor.setSchreibmodus({ fokus: "aus", schreibmaschine: true });
    expect(rollauftraege(dispatch)).toEqual([{ head: 30, y: "center" }]);
    dispatch.mockClear();
    // Derselbe Stand noch einmal rollt nicht.
    editor.setSchreibmodus({ fokus: "absatz", schreibmaschine: true });
    expect(rollauftraege(dispatch)).toEqual([]);
    editor.springeZu(60);
    expect(rollauftraege(dispatch)).toEqual([{ head: 60, y: "center" }]);
    dispatch.mockClear();
    editor.setSchreibmodus({ fokus: "aus", schreibmaschine: false });
    editor.springeZu(90);
    expect(rollauftraege(dispatch)).toEqual([{ head: 90, y: "start" }]);
  });

  test("Text von außen rollt auch mit Schreibmaschine nicht", () => {
    const { editor, view } = setup();
    editor.setText("Zeile\n".repeat(50));
    editor.setSchreibmodus({ fokus: "aus", schreibmaschine: true });
    const update = vi.spyOn(view, "update");
    editor.replaceText("Zeile\n".repeat(50) + "mehr");
    expect(editor.getText().endsWith("mehr")).toBe(true);
    const effekte = update.mock.calls.flatMap(([transaktionen]) => transaktionen.flatMap((tr) => [...tr.effects]));
    expect(update).toHaveBeenCalledOnce();
    expect(effekte).toEqual([]);
  });
});
