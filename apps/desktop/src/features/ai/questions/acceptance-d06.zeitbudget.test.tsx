// Zeitbudget-Spur (fix-budget-lane, Entscheidung des Nutzers vom 30.11.2026): Diese Datei misst eine Wanduhr-Dauer gegen eine feste
// Grenze und läuft deshalb nicht in `npm run test`, sondern seriell in `npm run test:zeitbudget` (vitest.zeitbudget.config.ts).
// Der Test stand bisher unverändert in acceptance-d06.test.tsx (unabhängige Abnahme M4-D06, 05 UI-125, Nachtrag 29.11.2026:
// Schließen wartet höchstens 3 s auf die Bestätigung des Kerns und schließt danach in jedem Fall).
// acceptance: independent
import { describe, expect, it } from "vitest";
import { fireEvent, waitFor, within } from "@testing-library/react";
import { button, calls, core, libraryDialog, openLibrary, previewOn, rowOf, useD06Core } from "./acceptance-d06.support";

useD06Core();

describe("Schließen (UI-125)", () => {
  // spec: UI-125
  // acceptance: independent
  it("ohne Bestätigung schließt der Dialog spätestens nach 3 s", async () => {
    core.handlers.set("ai.questionsActivate", () => new Promise(() => {}));
    await previewOn();
    await openLibrary();
    fireEvent.click(within(rowOf("page-type")).getByRole("checkbox"));
    await waitFor(() => expect(calls("ai.questionsActivate")).toHaveLength(1));
    const t0 = Date.now();
    fireEvent.click(button(libraryDialog(), "Close"));
    await waitFor(() => expect(document.querySelector("[data-ai-question-library]")).toBeNull(), { timeout: 4500 });
    expect(Date.now() - t0).toBeLessThan(4000);
  }, 10_000);
});
