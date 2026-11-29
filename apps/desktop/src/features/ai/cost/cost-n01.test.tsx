// M4-N01 C1: Das Statusleistenfeld `Kosten` nimmt Warnung und Sperre aus dem Ledger der Crawl-Datei (`ai.costBudget` mit
// `warning`/`halted`), nicht aus der Warnschwelle der Fensterkonfiguration – auch wenn die Grenzen der Crawl-Datei vom
// Profil abweichen. Fixture: MockCore mit `config.get` (Warnschwelle 80 %) und `ai.costBudget`.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { AiCostSnapshot } from "../../../ipc/gen/AiCostSnapshot";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../preview";
import { AiCostField } from "./CostField";

let core: MockCore;
let snapshot: AiCostSnapshot;

beforeEach(async () => {
  core = new MockCore();
  const config = { ai: { enabled: true, active_questions: [], suggestions: { title: true }, budget: { warning_percent: 80 } } };
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "mock", config }));
  core.handlers.set("ai.costBudget", () => snapshot);
  setClient(createClient(core.transport("cost-n01")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setAiPreview(true);
  });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Feld Kosten: Warnung und Sperre aus der Crawl-Datei", () => {
  // spec: UI-013 [M4]
  // spec: AI-013 [M4]
  it("Warnung aus dem Ledger, obwohl die Warnschwelle des Profils (80 %) nicht erreicht ist", async () => {
    // Crawl-Datei mit Warnschwelle 50 %: 3,21 von 5,00 USD sind 64 %.
    snapshot = { spentMicroUsd: 3_210_000, budgetMicroUsd: 5_000_000, aiMicroUsd: 3_210_000, dataForSeoMicroUsd: 0, reservedMicroUsd: 0, warning: true, halted: false };
    render(<AiCostField />);
    await waitFor(() => expect(screen.getByTestId("ai-cost")).toHaveAttribute("data-warning", "true"));
    expect(screen.getByTestId("ai-cost")).not.toHaveAttribute("data-halted");
  });

  // spec: UI-013 [M4]
  // spec: AI-013 [M4]
  it("keine Warnung, wenn der Ledger keine meldet, obwohl 80 % des Budgets erreicht sind", async () => {
    // Crawl-Datei mit Warnschwelle 95 %: 4,20 von 5,00 USD sind 84 %.
    snapshot = { spentMicroUsd: 4_200_000, budgetMicroUsd: 5_000_000, aiMicroUsd: 4_200_000, dataForSeoMicroUsd: 0, reservedMicroUsd: 0, warning: false, halted: false };
    render(<AiCostField />);
    await waitFor(() => expect(screen.getByTestId("ai-cost")).toHaveTextContent("Cost: 4.2000 / 5.0000 USD"));
    expect(screen.getByTestId("ai-cost")).not.toHaveAttribute("data-warning");
  });

  // spec: AI-013 [M4]
  it("Sperre aus dem Ledger: gekennzeichnet und hervorgehoben, ohne Warnschwelle", async () => {
    snapshot = { spentMicroUsd: 1_000_000, budgetMicroUsd: 5_000_000, aiMicroUsd: 1_000_000, dataForSeoMicroUsd: 0, reservedMicroUsd: 0, warning: false, halted: true };
    render(<AiCostField />);
    await waitFor(() => expect(screen.getByTestId("ai-cost")).toHaveAttribute("data-halted", "true"));
    expect(screen.getByTestId("ai-cost")).not.toHaveAttribute("data-warning");
    expect(screen.getByTestId("ai-cost")).toHaveClass("os-status-cost-warning");
  });
});
