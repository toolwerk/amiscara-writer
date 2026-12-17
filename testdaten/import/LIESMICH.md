# Quellen für den Import

Erfundene Notizen einer erfundenen Reihe, wie ein Autor sie vor Writer geführt haben könnte: eine Figurendatei, eine Tabelle mit denselben Figuren, ein Lexikon und eine Sammlung von Nebenfiguren. Die Tests des Imports (`crates/writer-model/tests/import.rs`) lesen sie in eine leere Reihe ein.

Die Dateien decken ab: Überschrift mit Rolle hinter dem Strich und Kürzel in Klammern, Feldzeilen, Abschnitte mit und ohne Typ, Text ohne Eintrag, eine Zelle über mehrere Zeilen, einen Widerspruch zwischen zwei Quellen und einen Namen, der doppelt vorkommt.

`nebenfiguren.md` führt Einträge als Absätze und Listenpunkte mit fettem Anfang: unter einer Überschrift der Eintragsebene, die nur solche Absätze hat, und frei in einem Abschnitt ohne solche Überschriften, dazu einen Absatz mit drei fetten Namen und eine Feldzeile, auf die Text folgt.

`verweise.md` verweist auf Einträge der anderen Dateien: auf ganze Überschriften, deren Name beim Import kürzer wird, auch mit Abschnitt und Anzeigetext, auf einen Namen, auf eine Notiz außerhalb des Imports, auf eine Quelldatei des Imports und auf einen Namen, den in den Tests zwei Einträge der Reihe tragen.
