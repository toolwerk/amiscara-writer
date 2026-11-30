import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, test } from "vitest";
import { auszeichnungEingabe, fett, kursiv } from "./auszeichnung";

/** Editor mit `doc`; `[` und `]` markieren die Auswahl, `|` den Cursor. */
function setup(doc: string) {
  const anker = doc.indexOf("[") >= 0 ? doc.indexOf("[") : doc.indexOf("|");
  const text = doc.replace(/[[\]|]/g, "");
  const kopf = doc.indexOf("]") >= 0 ? doc.indexOf("]") - 1 : anker;
  return new EditorView({
    state: EditorState.create({
      doc: text,
      selection: EditorSelection.single(anker, kopf),
      extensions: [auszeichnungEingabe, EditorState.allowMultipleSelections.of(true)],
    }),
    parent: document.body.appendChild(document.createElement("div")),
  });
}

/** Text mit Auswahl in derselben Schreibweise wie `setup`. */
function zeige(view: EditorView): string {
  const { from, to } = view.state.selection.main;
  const doc = view.state.doc.toString();
  return from === to ? `${doc.slice(0, from)}|${doc.slice(from)}` : `${doc.slice(0, from)}[${doc.slice(from, to)}]${doc.slice(to)}`;
}

function tippe(view: EditorView, zeichen: string) {
  const { from, to } = view.state.selection.main;
  const insert = () => view.state.update({ changes: { from, to, insert: zeichen } });
  return view.state.facet(EditorView.inputHandler).some((h) => h(view, from, to, zeichen, insert));
}

afterEach(() => void document.body.replaceChildren());

describe("kursiv und fett", () => {
  test.each([
    ["umschließt die Auswahl", kursiv, "ein [Wort] hier", "ein *[Wort]* hier"],
    ["entfernt die Marke", kursiv, "ein *[Wort]* hier", "ein [Wort] hier"],
    ["Fett umschließt", fett, "ein [Wort] hier", "ein **[Wort]** hier"],
    ["Fett entfernt", fett, "ein **[Wort]** hier", "ein [Wort] hier"],
    ["Kursiv in Fett", kursiv, "**[Wort]**", "***[Wort]***"],
    ["Kursiv aus Fett-Kursiv", kursiv, "***[Wort]***", "**[Wort]**"],
    ["Fett aus Fett-Kursiv", fett, "***[Wort]***", "*[Wort]*"],
    ["Fett um Kursiv", fett, "*[Wort]*", "***[Wort]***"],
    ["leere Auswahl fügt das Paar ein", kursiv, "a |b", "a *|*b"],
    ["leeres Paar wird entfernt", kursiv, "a *|*b", "a |b"],
    ["leeres Fett-Paar", fett, "a |", "a **|**"],
    ["am Textanfang", kursiv, "[Wort]", "*[Wort]*"],
    ["Leerzeichen am Ende bleibt außen", kursiv, "ein [Wort ]hier", "ein *[Wort]* hier"],
    ["Leerraum am Anfang bleibt außen", fett, "ein[ Wort] hier", "ein **[Wort]** hier"],
    ["Zeilenumbruch am Ende bleibt außen", kursiv, "[Erste Zeile.\n]Zweite.", "*[Erste Zeile.]*\nZweite."],
    ["nur Leerraum fügt das Paar ein", kursiv, "a[ ]b", "a *|*b"],
  ])("%s", (_name, befehl, vorher, nachher) => {
    const view = setup(vorher);
    expect(befehl(view)).toBe(true);
    expect(zeige(view)).toBe(nachher);
  });

  test("zweimal umschalten stellt den Text wieder her", () => {
    const view = setup("ein [Wort] hier");
    kursiv(view);
    kursiv(view);
    expect(zeige(view)).toBe("ein [Wort] hier");
  });

  test("jeder Auswahlbereich für sich", () => {
    const view = setup("a b");
    view.dispatch({ selection: EditorSelection.create([EditorSelection.range(0, 1), EditorSelection.range(2, 3)]) });
    kursiv(view);
    expect(view.state.doc.toString()).toBe("*a* *b*");
  });
});

describe("Eingabe mit Auswahl", () => {
  test.each([
    ["*", "ein [Wort]", "ein *[Wort]*"],
    ["*", "[Erste Zeile.\n]Zweite.", "*[Erste Zeile.]*\nZweite."],
    ["_", "ein [Wort]", "ein _[Wort]_"],
  ])("%s umschließt die Auswahl", (zeichen, vorher, nachher) => {
    const view = setup(vorher);
    expect(tippe(view, zeichen)).toBe(true);
    expect(zeige(view)).toBe(nachher);
  });

  test("zweimal * ergibt Fett", () => {
    const view = setup("[Wort]");
    tippe(view, "*");
    tippe(view, "*");
    expect(zeige(view)).toBe("**[Wort]**");
  });

  test("ohne Auswahl und bei anderen Zeichen bleibt es beim Tippen", () => {
    expect(tippe(setup("a |"), "*")).toBe(false);
    expect(tippe(setup("[Wort]"), "x")).toBe(false);
  });
});
