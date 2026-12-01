// M4-D02b: Laufsteuerung des Tabs „AI Decisions“ – „KI-Analyse starten“ mit deaktivierten Zuständen und Hinweisen (08 AI-039,
// Nachtrag 26.11.2026; AI-020: laufender Crawl, fremder Writer, unterbrochener Crawl), Start nur über `startAiRun` mit der
// Auswahl der Einträge (AI-013, AI-015, AI-020, AI-038), Voranschlag derselben Auswahl (AI-012), „Stoppen“ (E14 (2)),
// Kostenbestätigung während des Crawls (E14 (1)), automatische Ausführung (`ai.auto_run`), „Budget erhöhen und fortsetzen“,
// „Neu analysieren“ (AI-031) und die Kontextmenüeinträge „KI → …“; alles nur mit Schalter „KI (Vorschau)“.
// Fixture: MockCore in der Form des Kerns (`crates/os-app/src/commands/{ai_run,ai_cost,ai_consent,ai_settings}.rs`).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { tabContextEntries } from "../../../../app/mainRegions";
import { makeT, setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { IpcError, localError } from "../../../../ipc/errors";
import type { CrawlStatus } from "../../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { setAiPreview } from "../../preview";
import { useAiRunMessage } from "../../run";
import { DECISIONS_TAB } from "../model";
import { DecisionsRunBar, decisionsContextEntries, registerDecisionsRun } from "./index";
import { availability, microToUsd, usdToMicro } from "./model";
import { useRunDialogs } from "./store";

type Json = Record<string, unknown>;
let core: MockCore;
let config: Json;
let calls: string[];
let runs: Json[];
let estimates: Json[];
let raised: Json[];
let status: { running: boolean; awaitingConfirmation: boolean; pauses: unknown[] };

const ESTIMATE = {
  sections: [{ id: "ai", rows: [], totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 } }],
  totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 },
  budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false },
  thresholdMicroUsd: 1_000_000_000,
  confirmationRequired: false,
};
const LIMITS = { crawl: 5_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 };
const MODELS = [
  { provider: "openai", model: "gpt-6-luna", endpoint: "decisions", assignable: true },
  { provider: "openai", model: "gpt-6-luna", endpoint: "responses", assignable: true },
  { provider: "anthropic", model: "claude-x", endpoint: "messages", assignable: false },
];

function crawl(phase: CrawlStatus["phase"], owner: Partial<CrawlStatus["owner"]> = {}): CrawlStatus {
  return { crawlId: "c1", phase, owner: { kind: "app", pid: 1, live: true, controllable: true, ...owner } } as CrawlStatus;
}

beforeEach(async () => {
  core = new MockCore();
  calls = [];
  runs = [];
  estimates = [];
  raised = [];
  status = { running: false, awaitingConfirmation: false, pauses: [] };
  config = { ai: { enabled: true, active_questions: ["t-q"], questions: [{ id: "t-q", version: "1.0.0", name: "Product", type: "predicate", subject: "page" }] } };
  const track = (name: string, f: (args: unknown) => unknown) => core.handlers.set(name, (args) => { calls.push(name); return f(args); });
  track("config.get", () => ({ schemaVersion: 1, generator: "test", config: structuredClone(config) }));
  track("config.set", (args) => { config = (args as { config: Json }).config; return { invalidatedSteps: [], deferred: [] }; });
  track("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 5_000_000, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  track("ai.consentStatus", () => ({ columns: [], rows: [], requests: [], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" }));
  track("ai.costEstimate", (args) => { estimates.push(args as Json); return ESTIMATE; });
  track("ai.decisionsRun", (args) => { runs.push(args as Json); return { opId: "op-1", labelKey: "op-ai-decisions", cancellable: true }; });
  track("ai.runStatus", () => status);
  track("crawl.stop", () => null);
  track("ai.settingsGet", () => ({ budget: LIMITS, crawlBudget: { ...LIMITS, crawl: 10_000 },
    tasks: [{ task: "decision", effectiveModel: { provider: "openai", model: "gpt-6-luna", endpoint: "decisions" }, models: MODELS }] }));
  track("ai.settingsSet", (args) => { raised.push(args as Json); return { lifted: true }; });
  track("view.open", () => { throw new Error("keine Ansicht"); });
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => { await setAiPreview(true); await setLanguage("en"); });
  useSession.setState({ ops: {}, crawl: crawl("completed") });
});

afterEach(async () => {
  cleanup();
  setClient(null);
  useSession.setState({ ops: {}, crawl: null });
  useAiRunMessage.setState({ message: null, error: null });
  useRunDialogs.setState({ budget: false, model: false });
});

const startButton = () => screen.getByRole("button", { name: "Start AI analysis" });

describe("Zustände", () => {
  // spec: AI-039 [M4]
  // spec: AI-020 [M4]
  // Nachtrag 26.11.2026 (K4-13): aktiv bei pausiertem und beendetem Crawl, nicht bei laufendem; fremder Writer und
  // unterbrochener Crawl deaktiviert mit Hinweis (de/en).
  it("bestimmt Aktivierung und Hinweis aus Phase und Besitzer", async () => {
    const en = makeT("en");
    const de = makeT("de");
    expect(availability(crawl("completed"), en)).toEqual({ enabled: true, reason: null });
    expect(availability(crawl("paused"), en)).toEqual({ enabled: true, reason: null });
    expect(availability(crawl("running"), en)).toEqual({ enabled: false, reason: "While the crawl is running, AI works along automatically." });
    expect(availability(crawl("incomplete"), en).reason).toBe("Crawl was interrupted – resume or stop it first");
    expect(availability(crawl("incomplete"), de).reason).toBe("Crawl ist unterbrochen – zuerst fortsetzen oder stoppen");
    expect(availability(crawl("completed", { kind: "cli", pid: 4711, controllable: false }), de).reason)
      .toBe("gestartet von cli (PID 4711) – Steuerung nur dort");
    expect(availability(crawl("completed", { kind: "mcp", pid: 12, controllable: false }), en).reason)
      .toBe("started by mcp-stdio (PID 12) – control only there");
    expect(availability(null, en).enabled).toBe(false);
  });

  // spec: AI-039 [M4]
  // spec: AI-020 [M4]
  it("deaktiviert die Schaltfläche bei laufendem, unterbrochenem und fremd geführtem Crawl, ohne Aufruf des Kerns", async () => {
    for (const c of [crawl("running"), crawl("incomplete"), crawl("completed", { kind: "cli", pid: 4711, controllable: false })]) {
      useSession.setState({ crawl: c });
      render(<DecisionsRunBar />);
      expect(startButton()).toBeDisabled();
      expect(screen.getByRole("button", { name: "Raise budget and continue …" })).toBeDisabled();
      expect(screen.getByRole("status")).toHaveTextContent(availability(c, makeT("en")).reason!);
      fireEvent.click(startButton());
      cleanup();
    }
    expect(runs).toEqual([]);
    expect(calls).not.toContain("ai.costEstimate");
  });

  // spec: UI-004 [M4]
  // Ohne Schalter „KI (Vorschau)“ keine Oberfläche dieses Pakets und keine Kontextmenüeinträge, in keinem Tab.
  it("zeigt ohne Schalter nichts und registriert keine Einträge", async () => {
    await act(async () => { await setAiPreview(false); });
    const { container } = render(<DecisionsRunBar />);
    expect(container).toBeEmptyDOMElement();
    const off = registerDecisionsRun();
    for (const tab of [DECISIONS_TAB, "Internal", "AI Suggestions", "AI", "AI Search"]) expect(tabContextEntries(tab)).toEqual([]);
    off();
    expect(calls).not.toContain("ai.runStatus");
  });
});

describe("Start über startAiRun", () => {
  // spec: AI-039 [M4]
  // spec: AI-012 [M4]
  it("„KI-Analyse starten“: Voranschlag und Lauf mit der offenen Auswahl, confirmed", async () => {
    render(<DecisionsRunBar />);
    await waitFor(() => expect(startButton()).toBeEnabled());
    fireEvent.click(startButton());
    await waitFor(() => expect(runs).toHaveLength(1));
    expect(runs[0]).toMatchObject({ tasks: [], selection: "open", model: null, confirmed: true });
    expect(estimates[0]).toMatchObject({ tasks: [], selection: "open", model: null });
  });

  // spec: AI-020 [M4]
  // spec: AI-015 [M4]
  // spec: AI-038 [M4]
  // Kontextmenü „KI → …“ am Tab „AI Decisions“: Auswahl `failed` bzw. `refusals`, mit anderem Modell nach der Modellwahl;
  // Voranschlag und Lauf mit derselben Auswahl.
  it("Kontextmenü: Fehlgeschlagene, Refusals und Refusals mit anderem Modell", async () => {
    const off = registerDecisionsRun();
    const entries = tabContextEntries(DECISIONS_TAB);
    expect(entries.map((e) => e.label)).toEqual(["AI → Retry failed requests", "AI → Retry refusals", "AI → Retry refusals with another model …"]);
    expect(entries.every((e) => !e.isDisabled)).toBe(true);
    expect(tabContextEntries("Internal")).toEqual([]);
    entries[0]!.onAction!();
    await waitFor(() => expect(runs).toHaveLength(1));
    entries[1]!.onAction!();
    await waitFor(() => expect(runs).toHaveLength(2));
    expect(runs.map((r) => r.selection)).toEqual(["failed", "refusals"]);
    expect(estimates.map((r) => r.selection)).toEqual(["failed", "refusals"]);

    render(<DecisionsRunBar />);
    act(() => entries[2]!.onAction!());
    await act(async () => { await new Promise((r) => setTimeout(r, 0)); });
    const dialog = await screen.findByRole("dialog", { name: "Retry refusals with another model" });
    // Nur zuweisbare Modelle außer dem aktuellen.
    await within(dialog).findByRole("radio", { name: "openai · gpt-6-luna (responses)" });
    expect(within(dialog).getAllByRole("radio")).toHaveLength(1);
    fireEvent.click(within(dialog).getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(runs).toHaveLength(3));
    expect(runs[2]).toMatchObject({ selection: "refusals", model: { provider: "openai", model: "gpt-6-luna", endpoint: "responses" }, confirmed: true });
    expect(estimates[2]).toMatchObject({ selection: "refusals", model: { provider: "openai", model: "gpt-6-luna", endpoint: "responses" } });
    off();
  });

  // spec: AI-020 [M4]
  // „Fremder Writer“: alle genannten KI-Aktionen dieses Pakets deaktiviert mit dem Hinweis.
  it("Kontextmenü bei fremdem Writer und laufendem Crawl ausgegraut", async () => {
    useSession.setState({ crawl: crawl("completed", { kind: "cli", pid: 4711, controllable: false }) });
    const entries = decisionsContextEntries(makeT("en"));
    expect(entries.every((e) => e.isDisabled && e.disabledReason === "started by cli (PID 4711) – control only there")).toBe(true);
    useSession.setState({ crawl: crawl("running") });
    expect(decisionsContextEntries(makeT("en")).every((e) => e.isDisabled)).toBe(true);
  });

  // spec: AI-013 [M4]
  // „Budget erhöhen und fortsetzen“: neues Crawl-Budget über `ai.settingsSet { raiseBudget }` (übrige Grenzen unverändert),
  // danach Lauf mit der Auswahl `budgetExceeded`.
  it("Budget erhöhen und fortsetzen", async () => {
    render(<DecisionsRunBar />);
    fireEvent.click(await screen.findByRole("button", { name: "Raise budget and continue …" }));
    const dialog = await screen.findByRole("dialog", { name: "Raise budget and continue" });
    const field = within(dialog).getByRole("textbox", { name: "Paid API budget per crawl (USD)" });
    await waitFor(() => expect(field).toHaveValue("0.0100"));
    fireEvent.change(field, { target: { value: "-1" } });
    expect(within(dialog).getByRole("button", { name: "Raise and continue" })).toBeDisabled();
    fireEvent.change(field, { target: { value: "2.5" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Raise and continue" }));
    await waitFor(() => expect(runs).toHaveLength(1));
    expect(raised[0]).toEqual({ raiseBudget: { ...LIMITS, crawl: 2_500_000 } });
    expect(runs[0]).toMatchObject({ selection: "budgetExceeded", confirmed: true });
    expect(estimates[0]).toMatchObject({ selection: "budgetExceeded" });
  });

  // spec: AI-013 [M4]
  it("rechnet USD-Eingaben in Mikro-USD um", () => {
    expect(usdToMicro("2,5")).toBe(2_500_000);
    expect(usdToMicro("0.000001")).toBe(1);
    expect(usdToMicro("-1")).toBeNull();
    expect(usdToMicro("abc")).toBeNull();
    expect(microToUsd(10_000, "de")).toBe("0,0100");
  });
});

describe("Laufzustand", () => {
  // spec: AI-020 [M4]
  // spec: AI-071 [M4]
  // E14 (2): „Stoppen“, solange nur noch ein KI-Lauf auf dem abgeschlossenen Crawl läuft (Operation bzw. `ai.runStatus`);
  // der Weg ist `crawl.stop`. Während der Crawl selbst läuft, zeigt die Leiste keinen eigenen Stopp.
  it("Stoppen während eines KI-Laufs ruft crawl.stop", async () => {
    status = { running: true, awaitingConfirmation: false, pauses: [] };
    render(<DecisionsRunBar />);
    const stop = await screen.findByRole("button", { name: "Stop" });
    expect(startButton()).toBeDisabled();
    fireEvent.click(stop);
    await waitFor(() => expect(calls).toContain("crawl.stop"));
    cleanup();
    status = { running: false, awaitingConfirmation: false, pauses: [] };
    useSession.setState({ ops: { "op-1": { opId: "op-1", labelKey: "op-ai-suggest", done: 0, total: null, state: "running" } } });
    render(<DecisionsRunBar />);
    expect(await screen.findByRole("button", { name: "Stop" })).toBeEnabled();
    cleanup();
    useSession.setState({ ops: {}, crawl: crawl("running") });
    status = { running: true, awaitingConfirmation: false, pauses: [] };
    render(<DecisionsRunBar />);
    await waitFor(() => expect(calls.filter((c) => c === "ai.runStatus").length).toBeGreaterThan(2));
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  });

  // spec: AI-012 [M4]
  // spec: AI-039 [M4]
  // E14 (1): Wartet die KI-Warteschlange des laufenden Crawls auf die Kostenbestätigung, bietet die Leiste die Bestätigung an;
  // sie geht über `startAiRun` (Voranschlag, dann `ai.decisionsRun` mit `confirmed: true`).
  it("Kostenbestätigung während des Crawls", async () => {
    useSession.setState({ crawl: crawl("running") });
    status = { running: true, awaitingConfirmation: true, pauses: [] };
    render(<DecisionsRunBar />);
    fireEvent.click(await screen.findByRole("button", { name: "Confirm cost estimate …" }));
    await waitFor(() => expect(runs).toHaveLength(1));
    expect(runs[0]).toMatchObject({ confirmed: true, selection: "open" });
    expect(startButton()).toBeDisabled();
  });

  // spec: AI-039 [M4]
  // Option der automatischen Ausführung (`ai.auto_run`, Standard an) im Profil der Crawl-Datei.
  it("schaltet die automatische Ausführung im Profil", async () => {
    render(<DecisionsRunBar />);
    const box = await screen.findByRole("checkbox", { name: "Run AI questions automatically during the crawl" });
    await waitFor(() => expect(box).toBeEnabled());
    expect(box).toBeChecked();
    fireEvent.click(box);
    await waitFor(() => expect((config.ai as Json).auto_run).toBe(false));
    expect((config.ai as Json).active_questions).toEqual(["t-q"]);
  });

  // spec: AI-020 [M4]
  // Ablehnung des Kerns (z. B. `ai.enabled` aus: keine aktiven Fragen) erscheint als Meldung, nicht stumm.
  it("zeigt die Meldung, wenn der Kern den Start ablehnt", async () => {
    core.handlers.set("ai.decisionsRun", () => { throw new IpcError(localError("InvalidInput", "err-ai-run-no-questions")); });
    render(<DecisionsRunBar />);
    fireEvent.click(startButton());
    expect(await screen.findByRole("alert")).toHaveTextContent("No AI questions are active for this crawl.");
  });
});
