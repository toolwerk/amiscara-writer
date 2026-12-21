import { expect } from "vitest";

const TEILE = 32;

/**
 * Prüft, dass `schritt` in linearer Zeit läuft: einmal mit `laenge` höchstens zwölfmal so
 * lang wie 32-mal nacheinander mit einem 32stel davon. Linear dauert beides etwa gleich
 * lang, quadratisch das Ganze 32-mal so lang wie die Teile.
 *
 * Verglichen wird, statt eine feste Höchstzeit zu setzen, weil ein ausgelasteter Rechner
 * beides bremst. Es zählt je der kürzeste Lauf: Andere Arbeit macht einen Lauf nur länger.
 * Reicht das nicht, folgen weitere Läufe. Der Abstand ist groß, weil kurze Läufe öfter
 * ohne Unterbrechung durchkommen als ein langer.
 */
export function erwarteLineareZeit(laenge: number, schritt: (laenge: number) => void): void {
  const dauer = (anzahl: number, teil: number) => {
    const beginn = performance.now();
    for (let i = 0; i < anzahl; i++) schritt(teil);
    return performance.now() - beginn;
  };
  let teile = Infinity;
  let ganzes = Infinity;
  for (let lauf = 1; lauf <= 10; lauf++) {
    teile = Math.min(teile, dauer(TEILE, laenge / TEILE));
    ganzes = Math.min(ganzes, dauer(1, laenge));
    if (lauf >= 3 && ganzes < teile * 12) return;
  }
  expect(ganzes).toBeLessThan(teile * 12);
}
