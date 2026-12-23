import "@testing-library/jest-dom/vitest";
import "vitest-canvas-mock";
import { cleanup, configure } from "@testing-library/react";
import { afterAll, afterEach } from "vitest";

// Wartefrist von `waitFor`/`findBy…`: 5 s statt der Vorgabe von 1 s. Auf ausgelasteten CI-Runnern liefen zwei Tests in die
// Vorgabe (Windows, 30.11.2026, Lauf 46466547797: review.test.tsx und OverviewChart.test.tsx nach 1 228 bzw. 1 230 ms; im
// nächsten Durchgang grün). Das ist eine Obergrenze fürs Warten, kein Zeitbudget: Tests mit gemessener Dauer gegen eine
// feste Grenze stehen in `*.zeitbudget.test.ts` (CLAUDE.md, Zeitbudgets).
configure({ asyncUtilTimeout: 5000 });

// Vitest läuft ohne `globals`, deshalb räumt die Testing Library nicht von selbst auf. Eine stehen gebliebene Oberfläche antwortet
// weiter auf Datenquellen und Beobachter; React rendert dann womöglich erst, wenn jsdom schon abgebaut ist, und Vitest meldet
// „window is not defined“ für die ganze Datei (zuletzt DataGrid.test.tsx, 23.12.2026). Darum nach jedem Test abbauen (das
// Aufräumen einer Testdatei läuft vorher) und am Ende der Datei die Schritte laufen lassen, die React schon eingereiht hat
// (`setImmediate`). Zwischen den Tests bewusst nicht: Dort liefe Nacharbeit in den gemeinsamen Zustand des nächsten Tests.
const realSetImmediate = setImmediate; // Vor Testuhren (`vi.useFakeTimers`) gesichert.
afterEach(() => cleanup());
afterAll(() => new Promise<void>((resolve) => {
  realSetImmediate(() => resolve());
}));

// jsdom kennt diese Browser-APIs nicht; React Aria und die Aussehen-Logik nutzen sie.
if (typeof window.matchMedia !== "function") {
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      addListener: () => undefined,
      removeListener: () => undefined,
      dispatchEvent: () => false,
    }) as MediaQueryList;
}

if (typeof globalThis.ResizeObserver === "undefined") {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
}

if (!Element.prototype.scrollIntoView) Element.prototype.scrollIntoView = () => undefined;
