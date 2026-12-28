// M4-M01: Segmente mit ausstehenden Zahlen (01 CRAWL-134) stehen in der Meldung des Laufs, nie still als 0 im Plan.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

vi.mock("../consent/ConsentDialog", () => ({ requestConsent: vi.fn(async () => true) }));
vi.mock("../cost/EstimateDialog", () => ({ requestCostConfirmation: vi.fn(async () => true) }));

import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { AuditBody } from "./AuditView";

let core: MockCore;

beforeEach(async () => {
  core = new MockCore();
  core.handlers.set("ai.auditGet", () => ({ segments: ["Shop"], plan: null }));
  core.handlers.set("ai.auditPlan", () => null);
  core.handlers.set("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 5_000_000, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  setClient(createClient(core.transport("main")));
  await act(async () => { await setLanguage("de"); });
});
afterEach(async () => {
  cleanup();
  useSession.setState({ ops: {} });
  setClient(null);
  await act(async () => { await setLanguage("en"); });
});

async function start(op: Record<string, unknown>) {
  core.handlers.set("ai.auditRun", () => ({ opId: "op-audit", label: "op-ai-audit" }));
  useSession.setState({ ops: { "op-audit": { opId: "op-audit", ...op } } as never });
  render(<AuditBody />);
  fireEvent.click(await screen.findByRole("button", { name: "Plan erstellen" }));
}

// spec: AI-106
// spec: CRAWL-134
it("nennt nach dem Lauf die Segmente ohne Zahlen", async () => {
  await start({ state: "done", result: { end: "Completed", requests: 1, statuses: { Success: 1 }, removedNumbers: 0, created: true, commitErrors: [], pendingSegments: ["Shop", "Blog"] } });
  const text = (await screen.findByText(/Plan fertig/)).textContent!.replace(/[\u2068\u2069]/g, "");
  expect(text).toBe("Plan fertig. Gesendete Anfragen: 1. Ohne Zahlen, weil Crawl-Analyse oder API-Daten fehlen: Segmente Shop, Blog.");
});

// spec: AI-106
// spec: CRAWL-134
it("erklärt, warum ein ausstehendes Segment keinen Plan ergibt", async () => {
  await start({ state: "failed", error: localError("InvalidInput", "err-ai-audit-segment-pending") });
  expect((await screen.findByRole("alert")).textContent).toContain("Führe zuerst die Crawl-Analyse");
});
