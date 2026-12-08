// M4-D02a, Schwellwertfelder (08 AI-037): Eine Eingabe, die eintrifft, nachdem das Feld im DOM steht, aber bevor React die
// Effekte dieses Renderns ausgeführt hat, darf nicht verworfen werden. Bis 04.12.2026 setzte ein Effekt beim Einhängen den
// Entwurf auf den gespeicherten Wert zurück; auf ausgelasteten Runnern (Windows-CI) gingen so Eingaben verloren
// (Bericht docs/plan/M4-reports/fix-decisions-threshold-race.md).
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { setLanguage } from "../../../i18n";
import { useSession } from "../../../state/session";

const api = vi.hoisted(() => ({
  config: {} as Record<string, unknown>,
  saved: [] as { id: string; patch: Record<string, unknown> }[],
  storedCalls: 0,
  slowRender: false,
}));

vi.mock("./api", () => ({
  loadConfig: async () => ({ schema_version: 2, generator: "test", config: api.config }),
  saveThresholds: async (id: string, patch: Record<string, unknown>) => {
    api.saved.push({ id, patch });
    return { schema_version: 2, generator: "test", config: api.config };
  },
  // Läuft im Effekt `useOutdated` des Bereichs: Zähler zeigt, ob die Effekte des Renderns schon gelaufen sind.
  storedVersions: async () => {
    api.storedCalls += 1;
    return [];
  },
  urlCells: async () => null,
}));

// Ein Rendern, das länger dauert als ein Zeitabschnitt des React-Schedulers (5 ms), wie auf einem ausgelasteten Runner:
// React gibt danach die Kontrolle ab und führt die Effekte erst in einer eigenen Aufgabe aus.
vi.mock("./model", async (importOriginal) => {
  const original = await importOriginal<typeof import("./model")>();
  return {
    ...original,
    activeQuestions: (...args: Parameters<typeof original.activeQuestions>) => {
      const out = original.activeQuestions(...args);
      if (api.slowRender && out.length) {
        const until = Date.now() + 30;
        while (Date.now() < until) {
          // bewusst blockierend
        }
      }
      return out;
    },
  };
});

import { DecisionsPanel } from "./DecisionsPanel";

const PRED = { id: "d2a-pred", version: "2.0.0", name: "D2A Pred", type: "predicate", instructions: "Test", subject: "page", inputs: ["url"] };

beforeEach(() => {
  api.config = { ai: { enabled: true, active_questions: [PRED.id], questions: [PRED] } };
  api.saved = [];
  api.storedCalls = 0;
  api.slowRender = true;
  useSession.setState({ crawl: { crawlId: "c-draft" } as never, ops: {} });
});
afterEach(() => {
  cleanup();
  api.slowRender = false;
});

// spec: AI-037 [M4]
it("Eingabe direkt nach dem Erscheinen des Felds (Effekte noch ausstehend) wird gespeichert", async () => {
  await setLanguage("de");
  const label = "D2A Pred: true ab";
  let effectsBeforeInput: number | null = null;
  // Eingabe im selben Moment, in dem das Feld ins DOM kommt: der MutationObserver meldet sich nach dem Commit, vor der
  // nächsten Scheduler-Aufgabe mit den Effekten.
  const observer = new MutationObserver(() => {
    // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
    const field = document.querySelector<HTMLInputElement>(`input[type=text][aria-label="${label}"]`);
    if (!field || effectsBeforeInput !== null) return;
    effectsBeforeInput = api.storedCalls;
    fireEvent.change(field, { target: { value: "0.45" } });
    fireEvent.keyDown(field, { key: "Enter" });
  });
  observer.observe(document.body, { childList: true, subtree: true });
  try {
    render(<DecisionsPanel />);
    // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
    const field = await screen.findByRole("textbox", { name: label });
    // Vorbedingung: die Eingabe kam wirklich vor den Effekten des Renderns an.
    expect(effectsBeforeInput).toBe(0);
    await waitFor(() => expect(api.saved).toEqual([{ id: PRED.id, patch: { true_at: 0.45 } }]));
    expect((field as HTMLInputElement).value).toBe("0.45");
  } finally {
    observer.disconnect();
  }
});

// spec: AI-037 [M4]
it("ein neu geladener gespeicherter Wert ersetzt den Entwurf weiterhin", async () => {
  api.slowRender = false;
  await setLanguage("de");
  render(<DecisionsPanel />);
  // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
  const field = await screen.findByRole<HTMLInputElement>("textbox", { name: "D2A Pred: true ab" });
  expect(field.value).toBe("0,50");
  // Die gespeicherte Konfiguration (z. B. aus einem anderen Fenster) enthält einen anderen Wert als den eingegebenen.
  api.config = { ...api.config, ai: { ...(api.config.ai as object), thresholds: { [PRED.id]: { true_at: 0.4 } } } };
  fireEvent.change(field, { target: { value: "0.3" } });
  fireEvent.keyDown(field, { key: "Enter" });
  // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
  await waitFor(() => expect(field.value).toBe("0,40"));
  expect(api.saved).toEqual([{ id: PRED.id, patch: { true_at: 0.3 } }]);
});
