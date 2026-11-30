import "@testing-library/jest-dom/vitest";
import "vitest-canvas-mock";
import { configure } from "@testing-library/react";

// Wartefrist von `waitFor`/`findBy…`: 5 s statt der Vorgabe von 1 s. Auf ausgelasteten CI-Runnern liefen zwei Tests in die
// Vorgabe (Windows, 30.11.2026, Lauf 46466547797: review.test.tsx und OverviewChart.test.tsx nach 1 228 bzw. 1 230 ms; im
// nächsten Durchgang grün). Das ist eine Obergrenze fürs Warten, kein Zeitbudget: Tests mit gemessener Dauer gegen eine
// feste Grenze stehen in `*.zeitbudget.test.ts` (CLAUDE.md, Zeitbudgets).
configure({ asyncUtilTimeout: 5000 });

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
