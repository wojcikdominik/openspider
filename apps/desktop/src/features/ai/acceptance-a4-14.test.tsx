// acceptance: independent
// Unabhängige Abnahme A4-14 (Oberfläche): Hinweis bei Sperre nach überschrittener Reservierung in den Bereichen
// „KI-Entscheidungen“ und „KI-Vorschläge“. Erwartungen ausschließlich aus 08 AI-013, Nachtrag 08.12.2026 („Hinweis bei
// Sperre“: Meldet der Ledger die Sperre (`halted`, dasselbe Kennzeichen wie im Statusleistenfeld `Kosten` und im
// Kostenvoranschlag), zeigen beide Bereiche bei den Schaltflächen des Laufs den Hinweis „Eine Antwort hat ihre
// Reservierung überschritten. Bezahlte Anfragen starten erst wieder, wenn ein Budget erhöht wird.“; ohne Sperre nicht).
// Der Kostenstand kommt über die IPC-Attrappe (MockCore) als `AiCostSnapshot` aus `ai.costBudget` – wie beim
// Statusleistenfeld `Kosten`; der Kostenvoranschlag (`ai.costEstimate`) meldet dieselbe Sperre, damit der Test nicht davon
// abhängt, über welchen der beiden Wege die Bereiche den Ledger-Stand lesen. Geprüft wird der sichtbare deutsche Text.
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import type { AiCostSnapshot } from "../../ipc/gen/AiCostSnapshot";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import { MockCore } from "../../ipc/transport/mock";
import { usePrefs } from "../../state/prefs";
import { useSession } from "../../state/session";
import { useTabs } from "../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../ui/tokens/theme";
import { useDetailSelection } from "../detail/frame/selection";
import { DecisionsHost } from "./decisions/host";
import { setAiPreview } from "./preview";
import { SuggestionsReviewHost } from "./suggestions/host";

const HINT = "Eine Antwort hat ihre Reservierung überschritten. Bezahlte Anfragen starten erst wieder, wenn ein Budget erhöht wird.";

const LIMITS = { crawl: 1_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 };
const SETTINGS = {
  budget: LIMITS,
  crawlBudget: LIMITS,
  tasks: [
    {
      task: "decision",
      effectiveModel: { provider: "openai", model: "gpt-6-luna", endpoint: "decisions" },
      models: [{ provider: "openai", model: "gpt-6-luna", endpoint: "decisions", assignable: true }],
    },
  ],
};

let core: MockCore;
let halted = false;
const ORIGINAL_SELECT = useTabs.getState().select;

/** Kostenstand des Ledgers in der Form `AiCostSnapshot` (Stand nach dem Befund: 0,0136 von 1,00 USD). */
function snapshot(): AiCostSnapshot {
  return { spentMicroUsd: 13_600, budgetMicroUsd: 1_000_000, aiMicroUsd: 13_600, dataForSeoMicroUsd: 0, reservedMicroUsd: 0, warning: false, halted };
}

function crawl(): CrawlStatus {
  return {
    crawlId: "c-a4-14", phase: "completed", mode: "spider", crawled: 150, queued: 0, discovered: 150, percent: 100, rate: 0,
    avgRate: 0, elapsedS: 1, pausedS: 0, activeThreads: 0, owner: { kind: "app", pid: 1, live: true, controllable: true },
  } as unknown as CrawlStatus;
}

beforeEach(async () => {
  halted = false;
  core = new MockCore();
  core.handlers.set("ai.costBudget", () => snapshot());
  core.handlers.set("ai.costEstimate", () => ({
    sections: [],
    totals: { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 },
    budget: { budgetMicroUsd: 1_000_000, consumedMicroUsd: 13_600, remainingMicroUsd: 986_400, warning: false, halted },
    confirmationRequired: false,
    thresholdMicroUsd: 1_000_000,
  }));
  core.handlers.set("ai.runStatus", () => ({ running: false, awaitingConfirmation: false, pauses: [] }));
  core.handlers.set("ai.settingsGet", () => SETTINGS);
  core.handlers.set("api.status", () => []);
  core.handlers.set("config.get", () => ({ schemaVersion: 1, generator: "acceptance-a4-14", config: { ai: { enabled: true, suggestions: { title: true } } } }));
  core.handlers.set("ai.suggestPlan", () => ({ elements: [], expectedMicroUsd: 0, confirmationRequired: false }));
  core.handlers.set("ai.suggestDetail", (args) => ({ urlId: (args as { urlId: number }).urlId, address: null, elements: [] }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setLanguage("de");
    await setAiPreview(true);
  });
  useSession.setState({ crawl: crawl(), ops: {} });
  useDetailSelection.getState().setSelection({ urlIds: [] });
});

afterEach(async () => {
  cleanup();
  useTabs.setState({ select: ORIGINAL_SELECT });
  useSession.setState({ crawl: null, ops: {} });
  useDetailSelection.getState().setSelection({ urlIds: [] });
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

/** Wartet, bis der Bereich einen Kostenstand gelesen haben kann, ohne einen bestimmten Weg vorauszusetzen. */
async function settle(): Promise<void> {
  await waitFor(() => expect(core.calls.some((c) => c.cmd === "ai.costBudget" || c.cmd === "ai.costEstimate")).toBe(true), { timeout: 500 }).catch(() => undefined);
  await act(async () => {
    await new Promise((r) => setTimeout(r, 50));
  });
}

const AREAS = [
  { name: "KI-Entscheidungen", tab: "AI Decisions", region: /KI-Entscheidungen/, Host: DecisionsHost },
  { name: "KI-Vorschläge", tab: "AI Suggestions", region: /KI-Vorschläge/, Host: SuggestionsReviewHost },
] as const;

describe("Hinweis bei Sperre nach überschrittener Reservierung (AI-013, Nachtrag 08.12.2026)", () => {
  for (const area of AREAS) {
    // spec: AI-013
    it(`Bereich „${area.name}“: Kostenstand halted = true → Hinweis sichtbar`, async () => {
      halted = true;
      useTabs.setState({ active: area.tab });
      render(<area.Host />);
      const region = await screen.findByRole("complementary", { name: area.region });
      await waitFor(() => expect(within(region).getByText(HINT)).toBeVisible());
    });

    // spec: AI-013
    it(`Bereich „${area.name}“: Kostenstand halted = false → kein Hinweis`, async () => {
      halted = false;
      useTabs.setState({ active: area.tab });
      render(<area.Host />);
      await screen.findByRole("complementary", { name: area.region });
      await settle();
      expect(screen.queryByText(HINT)).toBeNull();
      expect(document.body.textContent).not.toContain("Reservierung überschritten");
    });
  }
});
