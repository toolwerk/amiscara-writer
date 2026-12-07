import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { afterEach, describe, expect, test } from "vitest";
import { fussnotenMarkdown } from "./fussnoten";
import type { Typografie } from "./protocol";
import { frontMatterEnde, typografie, typografieConfig } from "./typografie";

const DEUTSCH: Typografie = { anfuehrungszeichen: "deutsch", gedankenstrich: "halbgeviert" };

function setup(regeln?: Partial<Typografie>, doc = "") {
  const extensions = [fussnotenMarkdown(), typografie()];
  if (regeln) extensions.push(typografieConfig.of({ anfuehrungszeichen: "aus", gedankenstrich: "aus", ...regeln }));
  const view = new EditorView({
    state: EditorState.create({ doc, extensions, selection: { anchor: doc.length } }),
    parent: document.body.appendChild(document.createElement("div")),
  });
  return view;
}

/** Tippt `text` Zeichen für Zeichen wie die Tastatur: erst die Input-Handler, sonst einfügen. */
function tippe(view: EditorView, text: string) {
  for (const zeichen of text) {
    const { from, to } = view.state.selection.main;
    const insert = () => view.state.update({ changes: { from, to, insert: zeichen } });
    const handled = view.state.facet(EditorView.inputHandler).some((h) => h(view, from, to, zeichen, insert));
    if (!handled) {
      view.dispatch({
        changes: { from, to, insert: zeichen },
        selection: { anchor: from + zeichen.length },
        userEvent: "input.type",
      });
    }
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
  }
}

function ruecktaste(view: EditorView) {
  const event = new KeyboardEvent("keydown", { key: "Backspace", code: "Backspace" });
  return runScopeHandlers(view, event, "editor");
}

afterEach(() => void document.body.replaceChildren());

describe("Standard", () => {
  test.each([[undefined], [{}]])("wandelt ohne Einstellung nichts um (%s)", (regeln) => {
    const view = setup(regeln);
    tippe(view, `"Ja", sagte sie - geht's? Und -- 'so'.`);
    expect(view.state.doc.toString()).toBe(`"Ja", sagte sie - geht's? Und -- 'so'.`);
  });

  test("Gedankenstrich allein lässt Anführungszeichen und Apostroph gerade", () => {
    const view = setup({ gedankenstrich: "halbgeviert" });
    tippe(view, `"Ja" - geht's`);
    expect(view.state.doc.toString()).toBe(`"Ja" – geht's`);
  });

  test("Anführungszeichen allein lassen den Strich", () => {
    const view = setup({ anfuehrungszeichen: "deutsch" });
    tippe(view, `"Ja" - so -- da`);
    expect(view.state.doc.toString()).toBe(`„Ja“ - so -- da`);
  });
});

describe("Anführungszeichen", () => {
  test.each([
    ["deutsch", `„Ja“, sagte sie – geht’s? „Sie sagte ‚a‘.“`],
    ["franzoesisch", `»Ja«, sagte sie – geht’s? »Sie sagte ›a‹.«`],
    ["schweizerisch", `«Ja», sagte sie – geht’s? «Sie sagte ‹a›.»`],
  ] as const)("%s", (stil, erwartet) => {
    const view = setup({ anfuehrungszeichen: stil, gedankenstrich: "halbgeviert" });
    tippe(view, `"Ja", sagte sie - geht's? "Sie sagte 'a'."`);
    expect(view.state.doc.toString()).toBe(erwartet);
  });

  test.each([
    ["Zeilenanfang", "", "„"],
    ["Leerzeichen", "a ", "„"],
    ["Klammer", "(", "„"],
    ["eckige Klammer", "[", "„"],
    ["geschweifte Klammer", "{", "„"],
    ["Schrägstrich", "/", "„"],
    ["Bindestrich", "a-", "„"],
    ["Halbgeviertstrich", "a–", "„"],
    ["Geviertstrich", "a—", "„"],
    ["öffnendes doppeltes", "„", "„"],
    ["öffnendes einfaches", "‚", "„"],
    ["Kursiv am Zeilenanfang", "*", "„"],
    ["Kursiv nach Leerzeichen", "a _", "„"],
    ["Buchstabe", "Wort", "“"],
    ["Punkt", "Wort.", "“"],
    ["Kursiv nach Buchstabe", "*Wort*", "“"],
  ])("doppelt nach %s", (_name, davor, erwartet) => {
    const view = setup(DEUTSCH, davor);
    tippe(view, '"');
    expect(view.state.doc.toString()).toBe(davor + erwartet);
  });

  test.each([
    ["Apostroph nach Buchstabe", "geht", "’"],
    ["Apostroph nach Ziffer", "die 90", "’"],
    ["schließend bei offenem einfachen", "‚so", "‘"],
    ["Apostroph nach geschlossenem einfachen", "‚so‘ und geht", "’"],
    ["öffnend nach Leerzeichen", "er sagte ", "‚"],
    ["öffnend am Zeilenanfang", "", "‚"],
    ["öffnend nach doppeltem", "„", "‚"],
    ["offenes einfaches aus einem früheren Absatz zählt nicht", "‚so\n\ngeht", "’"],
    ["schließend nach Satzzeichen", "‚Geht’s?", "‘"],
    ["öffnend nach Satzzeichen ohne offenes", "Na.", "‚"],
  ])("einfach: %s", (_name, davor, erwartet) => {
    const view = setup(DEUTSCH, davor);
    tippe(view, "'");
    expect(view.state.doc.toString()).toBe(davor + erwartet);
  });
});

describe("Gedankenstrich", () => {
  test.each([
    ["halbgeviert", "–"],
    ["geviert", "—"],
  ] as const)("%s aus ' - ' und '--'", (stil, strich) => {
    const view = setup({ gedankenstrich: stil });
    tippe(view, "sie - geht");
    expect(view.state.doc.toString()).toBe(`sie ${strich} geht`);
    tippe(view, "\n\nsie--geht");
    expect(view.state.doc.toString()).toBe(`sie ${strich} geht\n\nsie${strich}geht`);
  });

  test.each([
    ["Listenzeichen", "- Punkt"],
    ["eingerücktes Listenzeichen", "  - Punkt"],
    ["Listenzeichen im Zitat", "> - Punkt"],
    ["Trenner", "---"],
    ["Trenner mit Leerzeichen", "- - -"],
    ["Trenner im Zitat", "> ---"],
    ["Bindestrich im Wort", "Reichs-Dienst"],
    ["Bindestrich am Wortende", "Haus- und Hof"],
  ])("lässt %s", (_name, text) => {
    const view = setup(DEUTSCH);
    tippe(view, text);
    expect(view.state.doc.toString()).toBe(text);
  });

  test("Strich im Zitat nach Text", () => {
    const view = setup(DEUTSCH);
    tippe(view, "> sie - geht");
    expect(view.state.doc.toString()).toBe("> sie – geht");
  });
});

describe("Rücktaste", () => {
  test.each([
    ['Wort"', 'Wort"'],
    ["geht'", "geht'"],
    ["a - ", "a - "],
    ["a--", "a--"],
  ])("direkt nach der Umwandlung stellt %s wieder her", (getippt, erwartet) => {
    const view = setup(DEUTSCH);
    tippe(view, getippt);
    expect(view.state.doc.toString()).not.toBe(erwartet);
    expect(ruecktaste(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(erwartet);
    expect(view.state.selection.main.head).toBe(erwartet.length);
  });

  test("löscht normal, wenn danach etwas anderes geschah", () => {
    const view = setup(DEUTSCH);
    tippe(view, 'Wort"a');
    expect(ruecktaste(view)).toBe(false);
    tippe(view, 'Wort"');
    view.dispatch({ selection: { anchor: 0 } });
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(ruecktaste(view)).toBe(false);
  });
});

describe("Ausnahmen", () => {
  // Der Knoten ist schon geschlossen: Text davor, Ende danach, Cursor dazwischen.
  test.each([
    ["Inline-Code", "`a ", '"', "`"],
    ["Codeblock", "```\na ", '"', "\n```"],
    ["Codeblock mit Strich", "```\na -", " ", "\n```"],
    ["eingerückter Code", "    a ", '"', ""],
    ["Link-Text", "[a ", '"', "](x)"],
    ["Link-Adresse", "[a](x", "'", ")"],
    ["spitze Adresse", "<https://x.de/a", "'", ">"],
    ["HTML-Tag", "<span title=", '"', "a>"],
    ["HTML-Block", "<div>\na ", '"', "\n</div>"],
    ["Kommentar", "<!-- a ", '"', " -->"],
    ["Bild-Text", "![a ", '"', "](x.png)"],
    ["Referenzdefinition", '[k]: url "a', "'", ' b"'],
  ])("%s bleibt unverändert", (_name, davor, zeichen, ende) => {
    const view = setup(DEUTSCH, davor + ende);
    view.dispatch({ selection: { anchor: davor.length } });
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
    tippe(view, zeichen);
    expect(view.state.doc.toString()).toBe(davor + zeichen + ende);
  });

  test.each([
    ["Link", "„siehe [Kapitel](k.md)", '"', "„siehe [Kapitel](k.md)\u201C"],
    ["Inline-Code", "der Befehl `ls`", '"', "der Befehl `ls`\u201C"],
    ["Link mit einfachem Zeichen", "[Anna](a.md)", "'", "[Anna](a.md)\u201A"],
    ["Link mit Strich", "[Anna](a.md) -", " ", "[Anna](a.md) \u2013 "],
  ])("direkt hinter %s wird umgewandelt", (_name, davor, zeichen, erwartet) => {
    const view = setup(DEUTSCH, davor);
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
    tippe(view, zeichen);
    expect(view.state.doc.toString()).toBe(erwartet);
  });

  test.each([
    ["Kommentar", "a <!-- Notiz --> b"],
    ["Inline-Code", 'x `y = "a" - b` z'],
    ["Link-Titel", '[a](url "Titel")'],
    ["Tag", '<span title="x">'],
    ["Autolink", "<https://x.de/a'b>"],
  ])("%s von links nach rechts getippt bleibt", (_name, text) => {
    const view = setup(DEUTSCH);
    tippe(view, text);
    expect(view.state.doc.toString()).toBe(text);
  });

  test("Front Matter von oben getippt bleibt", () => {
    const view = setup(DEUTSCH);
    tippe(view, '---\ntitel: "X" - y\n---\n\n"b"');
    expect(view.state.doc.toString()).toBe('---\ntitel: "X" - y\n---\n\n\u201Eb\u201C');
  });

  test("nach geschlossenem Code wird wieder umgewandelt", () => {
    const view = setup(DEUTSCH);
    tippe(view, 'mit `ls` "a"');
    expect(view.state.doc.toString()).toBe("mit `ls` \u201Ea\u201C");
  });

  test("Kommentar-Block bleibt", () => {
    const view = setup(DEUTSCH, "<!--\na \n-->");
    view.dispatch({ selection: { anchor: 7 } });
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
    tippe(view, '"');
    expect(view.state.doc.toString()).toBe('<!--\na "\n-->');
  });

  test("Front Matter bleibt, Text danach wird umgewandelt", () => {
    const view = setup(DEUTSCH, "---\ntitel: \n---\n\n");
    view.dispatch({ selection: { anchor: 11 } });
    tippe(view, `"a" - b`);
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    tippe(view, `"b"`);
    expect(view.state.doc.toString()).toBe(`---\ntitel: "a" - b\n---\n\n„b“`);
  });

  test("ohne Schlusszeile gibt es kein Front Matter", () => {
    const view = setup(DEUTSCH);
    expect(frontMatterEnde(view.state.doc)).toBe(-1);
    view.dispatch({ changes: { from: 0, insert: "---\na: 1\n---\nText" } });
    expect(frontMatterEnde(view.state.doc)).toBe(12);
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "---\na: 1" } });
    expect(frontMatterEnde(view.state.doc)).toBe(-1);
  });

  test("Leerraum hinter der Schlusszeile ändert nichts", () => {
    const view = setup(DEUTSCH, "---\na: 1\n--- \t\nText\n\n---\n");
    expect(frontMatterEnde(view.state.doc)).toBe(14);
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "---\na: 1\n--- x\n" } });
    expect(frontMatterEnde(view.state.doc)).toBe(-1);
    // Direkt unter der ersten Zeile beginnt eine solche Zeile nur das YAML-Dokument.
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "---\n--- \na: 1\n---" } });
    expect(frontMatterEnde(view.state.doc)).toBe(17);
  });

  test("Eingefügtes und vorhandener Text bleiben", () => {
    const view = setup(DEUTSCH, `"Bestand" - alt`);
    const { from } = view.state.selection.main;
    const insert = () => view.state.update({ changes: { from, insert: `"neu" - x` } });
    // Einfügen geht nicht über den Input-Handler mit einem Zeichen.
    const handled = view.state.facet(EditorView.inputHandler).some((h) => h(view, from, from, `"neu" - x`, insert));
    expect(handled).toBe(false);
    view.dispatch({ changes: { from, insert: `"neu" - x` }, userEvent: "input.paste" });
    expect(view.state.doc.toString()).toBe(`"Bestand" - alt"neu" - x`);
  });

  test("mit Auswahl wird nicht umgewandelt", () => {
    const view = setup(DEUTSCH, "Wort");
    view.dispatch({ selection: { anchor: 0, head: 4 } });
    const handled = view.state.facet(EditorView.inputHandler).some((h) =>
      h(view, 0, 4, '"', () => view.state.update({ changes: { from: 0, to: 4, insert: '"' } })),
    );
    expect(handled).toBe(false);
  });
});

describe("beim Tippen offenes Markup", () => {
  test.each([
    ["Kommentar mit Pfeil", 'a <!-- Anna -> "Berta" - x -->'],
    ["Kommentar über zwei Zeilen", 'a <!-- Notiz\n"x" - y -->'],
    ["Tag mit > im Attribut", '<span title="a>b" data-x="c">'],
    ["Link mit Klammern in der Adresse", '[a](https://de.wikipedia.org/wiki/X_(Y) "Titel")'],
    ["Link-Titel auf der Folgezeile", '[a](url\n"Titel")'],
    ["Bild", '![Anna "B"](a.png "Titel")'],
    ["Kommentar-Block bis zum Zeilenende", '<!-- x --> "c"'],
    ["Referenzdefinition", '[k]: kapitel.md "Titel"'],
    ["Referenzdefinition mit Titel auf der Folgezeile", '[k]: kapitel.md\n"Titel"'],
    ["Adresse mit --", "https://xn--bcher-kva.de"],
    ["Adresse mit - und Apostroph", "Siehe www.a--b.de/x'y"],
    ["doppelte Backticks", '`` a "b" ` c ``'],
    ["Inline-Code über zwei Zeilen", 'x `a\n"b" - c`'],
    ["maskiertes Anführungszeichen", 'ein \\"a\\" b'],
  ])("%s bleibt unverändert", (_name, text) => {
    const view = setup(DEUTSCH);
    tippe(view, text);
    expect(view.state.doc.toString()).toBe(text);
  });

  test("Front Matter ohne Schlusszeile: alle Zeilen bis zur ersten Leerzeile", () => {
    const view = setup(DEUTSCH);
    const fm = '---\nschlüssel: "x"\nliste:\n  - "a" - b\neltern:\n  kind: \'y\'\n---';
    tippe(view, fm);
    tippe(view, '\n\n"b"');
    expect(view.state.doc.toString()).toBe(`${fm}\n\n\u201Eb\u201C`);
  });

  test("eingerückte Codezeile bleibt ab dem ersten Zeichen", () => {
    const view = setup(DEUTSCH);
    tippe(view, 'Text\n\n    "a" - b');
    expect(view.state.doc.toString()).toBe('Text\n\n    "a" - b');
  });

  test.each([
    ["nach geschlossenem Code mit <", "x `a<b` ", "x `a<b` \u201Ec\u201C"],
    ["nach < ohne Leerraum davor", "a<b und ", "a<b und \u201Ec\u201C"],
    ["nach < mit Leerzeichen", "a < b ", "a < b \u201Ec\u201C"],
    ["nach geschlossenem Kommentar", "a <!-- x --> ", "a <!-- x --> \u201Ec\u201C"],
    ["nach geschlossenem Tag", "<b>x</b> ", "<b>x</b> \u201Ec\u201C"],
    ["nach geschlossenem Link", "[a](b) ", "[a](b) \u201Ec\u201C"],
    ["nach Kurz-Link", "[sic] ", "[sic] \u201Ec\u201C"],
    ["nach Doppelpunkt", "Er sagte: ", "Er sagte: \u201Ec\u201C"],
    ["nach Trenner und Leerzeile am Kapitelanfang", "---\n\nBetreff: ", "---\n\nBetreff: \u201Ec\u201C"],
    ["nach Adresse in Anführungszeichen", "\u201Ehttps://x.de", "\u201Ehttps://x.de\u201C"],
  ])("Prosa %s wird umgewandelt", (_name, davor, erwartet) => {
    const view = setup(DEUTSCH);
    tippe(view, davor);
    tippe(view, erwartet.endsWith("\u201Ec\u201C") ? '"c"' : '"');
    expect(view.state.doc.toString()).toBe(erwartet);
  });
});

describe("Apostroph im einfachen Zitat", () => {
  test.each([
    ["deutsch", "\u201AWie geht\u2019s dir?\u2018"],
    ["franzoesisch", "\u203AWie geht\u2019s dir?\u2039"],
    ["schweizerisch", "\u2039Wie geht\u2019s dir?\u203A"],
  ] as const)("%s: Schlusszeichen vor Buchstabe wird Apostroph", (stil, erwartet) => {
    const view = setup({ anfuehrungszeichen: stil });
    tippe(view, "'Wie geht's dir?'");
    expect(view.state.doc.toString()).toBe(erwartet);
  });

  test("Schlusszeichen vor Satzzeichen oder Leerzeichen bleibt", () => {
    const view = setup(DEUTSCH);
    tippe(view, "'so' und 'da'.");
    expect(view.state.doc.toString()).toBe("\u201Aso\u2018 und \u201Ada\u2018.");
  });

  test("vorhandenes Schlusszeichen wird beim Weitertippen nicht geändert", () => {
    const view = setup(DEUTSCH, "\u201Aso\u2018");
    tippe(view, "s");
    expect(view.state.doc.toString()).toBe("\u201Aso\u2018s");
  });

  test("'ne am Wortanfang bekommt das öffnende Zeichen, die Rücktaste stellt es her", () => {
    const view = setup(DEUTSCH, "so ");
    tippe(view, "'");
    expect(view.state.doc.toString()).toBe("so \u201A");
    expect(ruecktaste(view)).toBe(true);
    tippe(view, "ne");
    expect(view.state.doc.toString()).toBe("so 'ne");
  });
});

describe("Fußnoten sind Prosa", () => {
  test.each([
    [
      "eine Zeile",
      '[^1]: Sie dachte: "Eine Tochter." Mehr nicht - nichts.',
      "[^1]: Sie dachte: \u201EEine Tochter.\u201C Mehr nicht \u2013 nichts.",
    ],
    ["Folgezeile ohne Einrückung", '[^1]: Sie\nweiter "x" - y', "[^1]: Sie\nweiter \u201Ex\u201C \u2013 y"],
    ["eingerückte Folgezeile", '[^1]: Sie\n    weiter "x" - y', "[^1]: Sie\n    weiter \u201Ex\u201C \u2013 y"],
    ["zweiter Absatz der Fußnote", '[^1]: Sie\n\n    weiter "x"', "[^1]: Sie\n\n    weiter \u201Ex\u201C"],
    ["im Zitat", '> [^1]: Sie "x"', "> [^1]: Sie \u201Ex\u201C"],
  ])("%s", (_name, getippt, erwartet) => {
    const view = setup(DEUTSCH);
    tippe(view, getippt);
    expect(view.state.doc.toString()).toBe(erwartet);
  });
});

describe("Markup in Fußnoten", () => {
  test.each([
    ["Inline-Code", "[^1]: Mit `a ", '"', "` b"],
    ["Inline-Code in eingerückter Folgezeile", "[^1]: Eins\n    mit `a ", '"', "` b"],
    ["Inline-Code im zweiten Absatz", "[^1]: Eins\n\n    mit `a ", '"', "` b"],
    ["Link-Text", "[^1]: Siehe [a ", '"', "](k.md)"],
    ["Link-Adresse in eingerückter Folgezeile", "[^1]: Eins\n    [a](k", "'", ".md)"],
    ["Kommentar", "[^1]: Text <!-- a ", '"', " -->"],
    ["Kommentar in eingerückter Folgezeile", "[^1]: Eins\n    <!-- a ", "-", " -->"],
  ])("%s bleibt unverändert", (_name, davor, zeichen, ende) => {
    const view = setup(DEUTSCH, davor + ende);
    view.dispatch({ selection: { anchor: davor.length } });
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
    tippe(view, zeichen);
    tippe(view, zeichen === "-" ? " " : "");
    expect(view.state.doc.toString()).toBe(davor + zeichen + (zeichen === "-" ? " " : "") + ende);
  });

  test.each([
    ["Inline-Code", '[^1]: Befehl `ls "a" - b`'],
    ["Inline-Code in eingerückter Folgezeile", '[^1]: Eins\n    Befehl `ls "a" - b`'],
    ["Link", '[^1]: Siehe [a](k.md "Titel")'],
    ["Kommentar in eingerückter Folgezeile", '[^1]: Eins\n    <!-- "a" - b -->'],
  ])("%s von links nach rechts getippt bleibt", (_name, text) => {
    const view = setup(DEUTSCH);
    tippe(view, text);
    expect(view.state.doc.toString()).toBe(text);
  });

  test("eingerückter Code im zweiten Absatz der Fußnote bleibt ab dem ersten Zeichen", () => {
    const view = setup(DEUTSCH);
    tippe(view, '[^1]: Eins\n\n        "a" - b');
    expect(view.state.doc.toString()).toBe('[^1]: Eins\n\n        "a" - b');
  });

  test("eine Fußnote direkt nach Text beginnt einen eigenen Absatz", () => {
    const view = setup(DEUTSCH);
    tippe(view, 'Er sagte `x.\n[^1]: "Ja" - so');
    expect(view.state.doc.toString()).toBe("Er sagte `x.\n[^1]: \u201EJa\u201C \u2013 so");
  });

  test("Prosa nach Code in der Fußnote wird umgewandelt", () => {
    const view = setup(DEUTSCH);
    tippe(view, '[^1]: Mit `ls` "a" - b');
    expect(view.state.doc.toString()).toBe("[^1]: Mit `ls` \u201Ea\u201C \u2013 b");
  });

  test("direkt hinter einem Verweis wird umgewandelt", () => {
    const view = setup(DEUTSCH);
    tippe(view, 'Er ging.[^1] "Ja"');
    expect(view.state.doc.toString()).toBe("Er ging.[^1] \u201EJa\u201C");
  });
});

describe("Referenzdefinitionen", () => {
  test("direkt unter einer Überschrift bleibt sie unverändert", () => {
    const view = setup(DEUTSCH);
    tippe(view, '# H\n[k]: kapitel.md "Titel"');
    expect(view.state.doc.toString()).toBe('# H\n[k]: kapitel.md "Titel"');
  });

  test.each([
    ["Ziel auf der Folgezeile", '[k]:\nkapitel.md "Titel"'],
    ["Ziel und Titel je auf eigener Zeile", '[k]:\n<kapitel.md>\n"Titel"'],
    ["Titel auf der Folgezeile in Klammern", "[k]: kapitel.md\n(Titel 'x' - y)"],
    ["Titel über zwei Zeilen", '[k]: kapitel.md "Titel\nüber \'zwei\' - Zeilen"'],
    ["Titel mit maskiertem Zeichen", '[k]: kapitel.md "a \\" b" - c'],
    ["im Zitat", '> [k]:\n> kapitel.md\n> "Titel"'],
    ["eingerückt", '[k]:\n   kapitel.md\n   "Titel"'],
  ])("%s bleibt unverändert", (_name, text) => {
    const view = setup(DEUTSCH);
    tippe(view, text);
    expect(view.state.doc.toString()).toBe(text);
  });

  test.each([
    ["nach Titel auf der Folgezeile", '[k]: kapitel.md\n"Titel"\nText "c"', '[k]: kapitel.md\n"Titel"\nText \u201Ec\u201C'],
    ["nach Titel über zwei Zeilen", '[k]: url "a\nb"\nText "c"', '[k]: url "a\nb"\nText \u201Ec\u201C'],
    ["nach Ziel auf der Folgezeile", "[k]:\nurl\nText \"c\"", "[k]:\nurl\nText \u201Ec\u201C"],
  ])("Prosa %s wird umgewandelt", (_name, getippt, erwartet) => {
    const view = setup(DEUTSCH);
    tippe(view, getippt);
    expect(view.state.doc.toString()).toBe(erwartet);
  });

  test("Prosa in der Zeile nach einer Definition wird umgewandelt", () => {
    const view = setup(DEUTSCH);
    tippe(view, '[k]: url\nText "c"');
    expect(view.state.doc.toString()).toBe("[k]: url\nText \u201Ec\u201C");
  });
});

/** Je ein Fall, der nur an einem Ausschluss hängt. */
describe("einzelne Ausschlüsse", () => {
  test.each([
    // Die Regex für Referenzdefinitionen erkennt ein maskiertes `]` im Label nicht, der Parser schon.
    ["LinkReference", '[a\\]b]: kapitel.md "Ti', "'", 'tel"'],
    // Tilden statt Backticks: kein Auslöser im Absatz.
    ["FencedCode", "~~~\na ", '"', "\n~~~"],
    // `<pre>` reicht über die Leerzeile, der Absatz davor enthält kein `<`.
    ["HTMLBlock", "<pre>\n\na ", '"', "\n</pre>"],
  ])("%s", (_name, davor, zeichen, ende) => {
    const view = setup(DEUTSCH, davor + ende);
    view.dispatch({ selection: { anchor: davor.length } });
    ensureSyntaxTree(view.state, view.state.doc.length, 1000);
    tippe(view, zeichen);
    expect(view.state.doc.toString()).toBe(davor + zeichen + ende);
  });

  test("Image: nach einem geschlossenen Bild wird umgewandelt", () => {
    const view = setup(DEUTSCH);
    tippe(view, 'Bild ![a](x.png) "c"');
    expect(view.state.doc.toString()).toBe("Bild ![a](x.png) \u201Ec\u201C");
  });

  test("Escape: nach einem maskierten Backtick wird umgewandelt", () => {
    const view = setup(DEUTSCH);
    tippe(view, 'ein \\` Backtick "c"');
    expect(view.state.doc.toString()).toBe("ein \\` Backtick \u201Ec\u201C");
  });

  test("ListMark: Listenzeichen nach einem Listenzeichen bleibt", () => {
    const view = setup(DEUTSCH);
    tippe(view, "* - Punkt");
    expect(view.state.doc.toString()).toBe("* - Punkt");
  });
});

describe("eingerückter Code", () => {
  test.each([
    ["ohne Leerzeile davor ist es Prosa", "Text\n    ", "Text\n    \u201Ea\u201C"],
    ["drei Leerzeichen sind keine Code-Einrückung", "Text\n\n   ", "Text\n\n   \u201Ea\u201C"],
  ])("%s", (_name, davor, erwartet) => {
    const view = setup(DEUTSCH);
    tippe(view, davor);
    tippe(view, '"a"');
    expect(view.state.doc.toString()).toBe(erwartet);
  });

  test.each([
    ["in der ersten Zeile", '    "a"'],
    ["nach einer Leerzeile", 'Text\n\n    "a"'],
    ["mit Tab", 'Text\n\n\t"a"'],
    ["als Fortsetzung eines Codeblocks ohne Leerzeile", 'Text\n\n    code\n    "a"'],
  ])("bleibt %s", (_name, text) => {
    const view = setup(DEUTSCH);
    tippe(view, text);
    expect(view.state.doc.toString()).toBe(text);
  });
});

