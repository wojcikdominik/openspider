// M4-N01 C3: Aktionen von U01 (Kostenbestätigung „Starten“, Einwilligung „Bestätigen“ und Widerruf) sind für einen fremd
// geführten und für einen unterbrochenen Crawl deaktiviert, mit dem Hinweis aus AGENT-020 bzw. AI-020 (08 AI-020, Kriterium
// „Fremder Writer“; „Kein KI-Lauf auf einem unterbrochenen Crawl“). Fixture: MockCore mit `ai.consentStatus`/`ai.costEstimate`
// in der Form des Kerns; der Crawl des Fensters steht in der Sitzung (`CrawlStatus` mit Besitzer).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { requestConsent } from "../consent/ConsentDialog";
import { DataFlowOverview } from "../consent/Overview";
import type { ConsentView } from "../settings/api";
import { requestCostConfirmation } from "./EstimateDialog";
import { area } from "./index";
import { aiCrawlLock } from "./lock";

const COLUMNS = ["Task", "Provider", "Model", "Host", "Region", "Fields Sent", "Max Chars", "Images", "Redaction", "Training Use (per provider policy)", "Stored by Provider", "Consent Given At"];
const ROW = {
  key: { provider: "openai", task: "suggest-title", fields: ["url", "title"] },
  cells: ["suggest-title", "openai", "gpt-6-luna", "api.openai.com", "", "URL, Title", "", "no", "off", "no", "no (store: false)", "2026-11-26T09:00:00Z"],
  piiNotice: false,
  consentGiven: true,
};
const CONSENT: ConsentView = {
  columns: COLUMNS,
  rows: [ROW],
  requests: [{ row: { ...ROW, consentGiven: false }, previousFields: null, addedFields: ["url", "title"], piiNotice: false }],
  redaction: false,
  policy: "unrestricted",
  consentedProviders: ["openai"],
  csv: `${COLUMNS.join(",")}\r\n`,
};

function crawl(phase: CrawlStatus["phase"], owner: CrawlStatus["owner"]): CrawlStatus {
  return { crawlId: "c1", phase, mode: "spider", crawled: 3, queued: 0, discovered: 3, percent: 100, rate: 0, avgRate: 0, elapsedS: 1, pausedS: 0, activeThreads: 0, owner } as CrawlStatus;
}
const FOREIGN = crawl("running", { kind: "cli", pid: 4242, live: true, controllable: false });
const INTERRUPTED = crawl("incomplete", { kind: "app", pid: 77, live: false, controllable: true });
const OWN_PAUSED = crawl("paused", { kind: "app", pid: 1, live: true, controllable: true });

let core: MockCore;
let calls: string[];
beforeEach(() => {
  calls = [];
  core = new MockCore();
  core.handlers.set("ai.consentStatus", () => {
    calls.push("ai.consentStatus");
    return CONSENT;
  });
  core.handlers.set("ai.costEstimate", () => {
    calls.push("ai.costEstimate");
    return { sections: [], totals: { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 }, budget: { budgetMicroUsd: null, consumedMicroUsd: 0, remainingMicroUsd: null, halted: false }, confirmationRequired: true, thresholdMicroUsd: 1_000_000 };
  });
  core.handlers.set("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: null, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  setClient(createClient(core.transport("lock-n01")));
});
afterEach(async () => {
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null });
  await act(async () => {
    await setLanguage("en");
  });
});

describe("KI-Aktionen von U01 bei fremdem Writer und unterbrochenem Crawl", () => {
  // spec: AI-020 [M4]
  it("leitet die Sperre aus Besitzer und Zustand des Crawls ab", () => {
    expect(aiCrawlLock(FOREIGN)).toEqual({ reason: "foreign", kind: "cli", pid: "4242" });
    expect(aiCrawlLock(crawl("completed", { kind: "mcp", pid: 9, live: true, controllable: false }))).toEqual({ reason: "foreign", kind: "mcp-stdio", pid: "9" });
    expect(aiCrawlLock(INTERRUPTED)).toEqual({ reason: "interrupted" });
    expect(aiCrawlLock(OWN_PAUSED)).toBeNull();
    expect(aiCrawlLock(crawl("completed", { kind: "app", pid: null, live: false, controllable: false }))).toBeNull();
    expect(aiCrawlLock(null)).toBeNull();
  });

  // spec: AI-020 [M4]
  it("fremder Writer: keine Einwilligung und keine Kostenbestätigung, kein Aufruf des Kerns", async () => {
    useSession.setState({ crawl: FOREIGN });
    expect(await requestConsent()).toBe(false);
    expect(await requestCostConfirmation()).toBe(false);
    expect(calls).toEqual([]);
  });

  // spec: AI-020 [M4]
  it("fremder Writer: Widerruf deaktiviert mit dem Hinweis aus AGENT-020 (de und en)", async () => {
    useSession.setState({ crawl: FOREIGN });
    render(<DataFlowOverview />);
    const revoke = await screen.findByRole("button", { name: "Revoke consent for OpenAI" });
    expect(revoke).toBeDisabled();
    expect(screen.getByRole("note")).toHaveTextContent("started by cli (PID 4242) – control only there");
    await act(async () => {
      await setLanguage("de");
    });
    expect(screen.getByRole("note")).toHaveTextContent("gestartet von cli (PID 4242) – Steuerung nur dort");
  });

  // spec: AI-020 [M4]
  it("unterbrochener Crawl: Hinweis im Bereich Kosten, Bestätigungen abgelehnt", async () => {
    useSession.setState({ crawl: INTERRUPTED });
    render(<area.Component />);
    expect(await screen.findByRole("note")).toHaveTextContent("Crawl was interrupted – resume or stop it first");
    expect(await requestConsent()).toBe(false);
    expect(await requestCostConfirmation()).toBe(false);
    expect(calls).toEqual([]);
  });

  // spec: AI-020 [M4]
  it("eigener pausierter Crawl: bedienbar wie bisher", async () => {
    useSession.setState({ crawl: OWN_PAUSED });
    render(<DataFlowOverview />);
    const revoke = await screen.findByRole("button", { name: "Revoke consent for OpenAI" });
    expect(revoke).not.toBeDisabled();
    expect(screen.queryByRole("note")).toBeNull();
    await waitFor(() => expect(calls).toContain("ai.consentStatus"));
  });
});
