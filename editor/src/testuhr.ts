// Vorbereitung aller Tests (siehe `vite.config.ts`).
//
// Der Editor liest einen neuen Text nur 20 ms lang sofort ein und den Rest später im
// Hintergrund. Auf einem ausgelasteten Rechner vergehen die 20 ms, bevor der Parser
// auch nur einen kurzen Text gelesen hat, und einem Test, der gleich danach hinsieht,
// fehlt die Auszeichnung. Der Parser misst mit `Date.now`: Steht diese Uhr, liest er
// immer den ganzen Text.
const jetzt = Date.now();
Date.now = () => jetzt;
