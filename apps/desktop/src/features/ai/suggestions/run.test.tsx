// M4-N01 (C2): Start eines Vorschlagslaufs (`startSuggestRun`) – Einwilligung → Kostenbestätigung → `ai.suggestRun` mit
// `confirmed`; ohne „Starten“ kein Lauf (AI-012); Ablehnung des Kerns als Meldung (AI-020). Fixture: MockCore in der Form des
// Kerns (`crates/os-app/src/commands/{ai_suggest,ai_cost,ai_consent}.rs`).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { CostEstimateDialog } from "../cost/EstimateDialog";
import { useAiRunMessage } from "../run";
import { startSuggestRun } from "./run";

const ESTIMATE = (required: boolean) => ({
  sections: [{ id: "ai", rows: [], totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 } }],
  totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 },
  budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false },
  thresholdMicroUsd: 100,
  confirmationRequired: required,
});

let core: MockCore;
let calls: string[];
let runArgs: unknown[];
let estimateArgs: unknown[];
let required: boolean;
let refuse: boolean;

beforeEach(() => {
  calls = [];
  runArgs = [];
  estimateArgs = [];
  required = false;
  refuse = false;
  core = new MockCore();
  const track = (name: string, f: (args: unknown) => unknown) =>
    core.handlers.set(name, (args) => {
      calls.push(name);
      return f(args);
    });
  track("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 5_000_000, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  track("ai.suggestPlan", () => ({ elements: [], expectedMicroUsd: 0, confirmationRequired: false, candidates: 3, repairRounds: 2 }));
  track("ai.consentStatus", () => ({ columns: [], rows: [], requests: [], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" }));
  track("ai.costEstimate", (args) => {
    estimateArgs.push(args);
    return ESTIMATE(required);
  });
  track("ai.suggestRun", (args) => {
    if (refuse) {
      throw new IpcError(localError("InvalidInput", "err-ai-run-interrupted"));
    }
    runArgs.push(args);
    return { opId: "op-1", labelKey: "op-ai-suggest", cancellable: true };
  });
  setClient(createClient(core.transport("ai-suggest-run")));
});

afterEach(async () => {
  cleanup();
  setClient(null);
  useAiRunMessage.setState({ message: null, error: null });
  await act(async () => {
    await setLanguage("en");
  });
});

describe("startSuggestRun", () => {
  // spec: AI-012 [M4]
  // spec: AI-070 [M4]
  it("ohne Bestätigungspflicht: Einwilligung, Voranschlag der Vorschlagsaufgabe, dann ai.suggestRun mit confirmed", async () => {
    const result = await startSuggestRun({ tasks: ["suggest-title"], scope: { kind: "selected", urlIds: [1, 2] } });
    expect(result.state).toBe("started");
    expect(calls).toEqual(["ai.costBudget", "ai.suggestPlan", "ai.consentStatus", "ai.costEstimate", "ai.suggestRun"]);
    expect(estimateArgs[0]).toMatchObject({ tasks: ["suggest-title"] });
    expect(runArgs[0]).toMatchObject({ tasks: ["suggest-title"], scope: { kind: "selected", urlIds: [1, 2] }, confirmed: true });
  });

  // spec: AI-012 [M4]
  it("über der Schwelle: Dialog; ohne „Starten“ kein Lauf, mit „Starten“ der Lauf", async () => {
    required = true;
    render(<CostEstimateDialog />);
    const cancelled = startSuggestRun();
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(await cancelled).toEqual({ state: "declined", step: "confirmation" });
    expect(calls).not.toContain("ai.suggestRun");
    const started = startSuggestRun();
    fireEvent.click(await screen.findByRole("button", { name: "Start" }));
    expect((await started).state).toBe("started");
    expect(runArgs).toHaveLength(1);
  });

  // spec: AI-020 [M4]
  it("unterbrochener Crawl: Ablehnung des Kerns als Meldung, kein Lauf", async () => {
    refuse = true;
    const result = await startSuggestRun();
    expect(result.state).toBe("failed");
    expect(useAiRunMessage.getState().message).toBe("Crawl was interrupted – resume or stop it first");
    expect(runArgs).toHaveLength(0);
  });
});
