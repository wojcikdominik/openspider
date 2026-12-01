// Unabhängige Abnahme M4-D02b (Oberfläche): Leiste „KI-Lauf“ im Tab „AI Decisions“ (KI-Analyse starten mit deaktivierten
// Zuständen und Hinweisen, Stoppen, Kostenbestätigung während des Crawls, automatische Ausführung, Budget erhöhen und
// fortsetzen), Kontextmenü „KI → …“ und Hinweis „<Anbieter> pausiert bis <Uhrzeit> (Rate-Limit)“ in der API-Fortschrittsanzeige.
// Erwartungen ausschließlich aus 08 AI-039 (Nachtrag 26.11.2026 K4-13), AI-020 („Crawl in einem fremden Writer-Prozess“:
// „gestartet von <cli|mcp-stdio> (PID <n>) – Steuerung nur dort“; „Kein KI-Lauf auf einem unterbrochenen Crawl“: „Crawl ist
// unterbrochen – zuerst fortsetzen oder stoppen“ / „Crawl was interrupted – resume or stop it first“; „Fehlgeschlagene
// erneut anfragen“), AI-013, AI-015, AI-038, AI-017 (Hinweis in der API-Fortschrittsanzeige), AI-012 (Voranschlag derselben
// Auswahl) und 05 UI-004 (Schalter „KI (Vorschau)“ aus: nichts von der KI sichtbar) sowie den Auflagen E14 (1) und (2).
// Die IPC-Aufrufe sind Attrappen; ob ein Request hinausgeht, prüfen die Rust-Abnahmetests gegen ai-mock.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../consent/ConsentDialog", () => ({ requestConsent: vi.fn(async () => true) }));
vi.mock("../../cost/EstimateDialog", () => ({ requestCostConfirmation: vi.fn(async () => true) }));

import { tabContextEntries } from "../../../../app/mainRegions";
import { makeT, setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { CrawlStatus } from "../../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { ApiProgress } from "../../../integrations/ApiProgress";
import { requestCostConfirmation } from "../../cost/EstimateDialog";
import { setAiPreview } from "../../preview";
import { DecisionsRunBar, decisionsContextEntries, registerDecisionsRun } from "./index";

const confirmation = vi.mocked(requestCostConfirmation);

type Owner = { kind: string; pid: number | null; live: boolean; controllable: boolean };
const OWN: Owner = { kind: "app", pid: 1, live: true, controllable: true };

function crawlStatus(phase: string, owner: Owner = OWN): CrawlStatus {
  return {
    crawlId: "d02b-acceptance", phase, mode: "spider", crawled: 10, queued: 0, discovered: 10, percent: 100, rate: 0,
    avgRate: 0, elapsedS: 1, pausedS: 0, activeThreads: 0, owner,
  } as unknown as CrawlStatus;
}

const LIMITS = { crawl: 5_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 };
const SETTINGS = {
  budget: LIMITS,
  crawlBudget: LIMITS,
  tasks: [
    {
      task: "decision",
      effectiveModel: { provider: "openai", model: "gpt-6-luna", endpoint: "decisions" },
      models: [
        { provider: "openai", model: "gpt-6-luna", endpoint: "decisions", assignable: true },
        { provider: "openai", model: "gpt-6-luna", endpoint: "responses", assignable: true },
        { provider: "openai", model: "gpt-unpriced", endpoint: "responses", assignable: false },
      ],
    },
  ],
};

let core: MockCore;
let status: { running: boolean; awaitingConfirmation: boolean; pauses: { provider: string; reason: string; untilUnixMillis: number }[] };

const argsOf = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args as Record<string, unknown>);

beforeEach(async () => {
  vi.clearAllMocks();
  core = new MockCore();
  status = { running: false, awaitingConfirmation: false, pauses: [] };
  core.handlers.set("ai.runStatus", () => status);
  core.handlers.set("config.get", () => ({ schemaVersion: 1, generator: "acceptance-d02b", config: { ai: { enabled: true } } }));
  core.handlers.set("config.set", (a) => ({ config: a }));
  core.handlers.set("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 5_000_000, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  core.handlers.set("ai.decisionsRun", () => ({ opId: "op-d02b", labelKey: "op-ai-decisions", cancellable: true }));
  core.handlers.set("crawl.stop", () => null);
  core.handlers.set("api.status", () => []);
  core.handlers.set("ai.settingsGet", () => SETTINGS);
  core.handlers.set("ai.settingsSet", () => ({ lifted: true }));
  setClient(createClient(core.transport("acceptance-d02b")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setAiPreview(true);
  });
  useSession.setState({ crawl: crawlStatus("completed"), ops: {} });
});

afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null, ops: {} });
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

const startButton = () => screen.getByRole("button", { name: "Start AI analysis" });
const raiseButton = () => screen.getByRole("button", { name: "Raise budget and continue …" });

describe("KI-Analyse starten: aktive und deaktivierte Zustände (AI-039 K4-13, AI-020)", () => {
  // spec: AI-039 [M4]
  // spec: AI-020 [M4]
  it.each(["completed", "paused"])("Crawl %s: Starten und die KI-Aktionen sind aktiv", async (phase) => {
    useSession.setState({ crawl: crawlStatus(phase) });
    render(<DecisionsRunBar />);
    expect(startButton()).toBeEnabled();
    expect(raiseButton()).toBeEnabled();
    const entries = decisionsContextEntries();
    expect(entries.map((e) => e.isDisabled)).toEqual([false, false, false]);
  });

  // spec: AI-039 [M4]
  // spec: AI-020 [M4]
  it("laufender Crawl: Starten und alle KI-Aktionen deaktiviert; ein Klick startet nichts", async () => {
    useSession.setState({ crawl: crawlStatus("running") });
    render(<DecisionsRunBar />);
    expect(startButton()).toBeDisabled();
    expect(raiseButton()).toBeDisabled();
    fireEvent.click(startButton());
    for (const e of decisionsContextEntries()) expect(e.isDisabled, e.label).toBe(true);
    await new Promise((r) => setTimeout(r, 50));
    expect(argsOf("ai.decisionsRun")).toHaveLength(0);
  });

  // spec: AI-020 [M4]
  // spec: AI-039 [M4]
  it("unterbrochener Crawl: deaktiviert mit dem Hinweis aus AI-020 (en/de)", async () => {
    useSession.setState({ crawl: crawlStatus("incomplete") });
    render(<DecisionsRunBar />);
    expect(startButton()).toBeDisabled();
    expect(raiseButton()).toBeDisabled();
    expect(screen.getByText("Crawl was interrupted – resume or stop it first")).toBeInTheDocument();
    for (const e of decisionsContextEntries()) {
      expect(e.isDisabled).toBe(true);
      expect(e.disabledReason).toBe("Crawl was interrupted – resume or stop it first");
    }
    await act(async () => {
      await setLanguage("de");
    });
    expect(await screen.findByText("Crawl ist unterbrochen – zuerst fortsetzen oder stoppen")).toBeInTheDocument();
    expect(decisionsContextEntries(makeT("de"))[0].disabledReason).toBe("Crawl ist unterbrochen – zuerst fortsetzen oder stoppen");
  });

  // spec: AI-020 [M4]
  // spec: AGENT-020
  it.each([
    ["cli", "cli"],
    ["mcp", "mcp-stdio"],
  ])("fremder Writer (%s): deaktiviert mit „gestartet von … – Steuerung nur dort“ (en/de)", async (kind, shown) => {
    useSession.setState({ crawl: crawlStatus("completed", { kind, pid: 4242, live: true, controllable: false }) });
    render(<DecisionsRunBar />);
    expect(startButton()).toBeDisabled();
    expect(raiseButton()).toBeDisabled();
    expect(screen.getByText(`started by ${shown} (PID 4242) – control only there`)).toBeInTheDocument();
    for (const e of decisionsContextEntries()) expect(e.isDisabled).toBe(true);
    await act(async () => {
      await setLanguage("de");
    });
    expect(await screen.findByText(`gestartet von ${shown} (PID 4242) – Steuerung nur dort`)).toBeInTheDocument();
  });
});

describe("Aktionen lösen den Lauf mit der passenden Auswahl aus; Voranschlag derselben Auswahl (AI-012)", () => {
  // spec: AI-039 [M4]
  // spec: AI-012 [M4]
  it("KI-Analyse starten → Voranschlag und ai.decisionsRun mit Auswahl „open“ und Bestätigung", async () => {
    render(<DecisionsRunBar />);
    fireEvent.click(startButton());
    await waitFor(() => expect(argsOf("ai.decisionsRun")).toHaveLength(1));
    const run = argsOf("ai.decisionsRun")[0];
    expect(run).toMatchObject({ confirmed: true });
    expect(run.selection ?? "open").toBe("open");
    const est = confirmation.mock.calls[0][0] as unknown as Record<string, unknown>;
    expect(est.selection ?? "open").toBe(run.selection ?? "open");
    expect(est.model ?? null).toEqual(run.model ?? null);
  });

  // spec: AI-013 [M4]
  // spec: AI-012 [M4]
  it("Budget erhöhen und fortsetzen → erst raiseBudget mit dem neuen Betrag, dann nur `Budget exceeded` (Auswahl budgetExceeded)", async () => {
    render(<DecisionsRunBar />);
    fireEvent.click(raiseButton());
    const field = await screen.findByRole("textbox", { name: "Paid API budget per crawl (USD)" });
    // Erst nach dem Laden der aktuellen Grenzen (die Schaltfläche ist bis dahin gesperrt) eingeben.
    await waitFor(() => expect(screen.getByRole("button", { name: "Raise and continue" })).toBeEnabled());
    fireEvent.change(field, { target: { value: "12.5" } });
    fireEvent.click(screen.getByRole("button", { name: "Raise and continue" }));
    await waitFor(() => expect(argsOf("ai.decisionsRun")).toHaveLength(1));
    const order = core.calls.map((c) => c.cmd).filter((c) => c === "ai.settingsSet" || c === "ai.decisionsRun");
    expect(order).toEqual(["ai.settingsSet", "ai.decisionsRun"]);
    expect(argsOf("ai.settingsSet")[0]).toMatchObject({ raiseBudget: { crawl: 12_500_000 } });
    expect(argsOf("ai.decisionsRun")[0]).toMatchObject({ selection: "budgetExceeded", confirmed: true });
    expect((confirmation.mock.calls[0][0] as unknown as Record<string, unknown>).selection).toBe("budgetExceeded");
  });

  // spec: AI-020 [M4]
  // spec: AI-015 [M4]
  // spec: AI-038 [M4]
  it("Kontextmenü: drei Einträge KI → …; je Eintrag die passende Auswahl, mit anderem Modell über den Dialog", async () => {
    render(<DecisionsRunBar />);
    const entries = decisionsContextEntries();
    expect(entries.map((e) => e.label)).toEqual([
      "AI → Retry failed requests",
      "AI → Retry refusals",
      "AI → Retry refusals with another model …",
    ]);
    act(() => entries[0].onAction?.());
    await waitFor(() => expect(argsOf("ai.decisionsRun")).toHaveLength(1));
    expect(argsOf("ai.decisionsRun")[0]).toMatchObject({ selection: "failed", confirmed: true });
    act(() => entries[1].onAction?.());
    await waitFor(() => expect(argsOf("ai.decisionsRun")).toHaveLength(2));
    expect(argsOf("ai.decisionsRun")[1]).toMatchObject({ selection: "refusals", confirmed: true });
    expect(argsOf("ai.decisionsRun")[1].model ?? null).toBeNull();
    act(() => entries[2].onAction?.());
    const option = await screen.findByRole("radio", { name: "openai · gpt-6-luna (responses)" });
    expect(screen.queryByRole("radio", { name: "openai · gpt-6-luna (decisions)" })).toBeNull();
    fireEvent.click(option);
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(argsOf("ai.decisionsRun")).toHaveLength(3));
    expect(argsOf("ai.decisionsRun")[2]).toMatchObject({
      selection: "refusals",
      confirmed: true,
      model: { provider: "openai", model: "gpt-6-luna", endpoint: "responses" },
    });
    expect((confirmation.mock.calls[2][0] as unknown as Record<string, unknown>).model).toEqual({ provider: "openai", model: "gpt-6-luna", endpoint: "responses" });
  });

  // spec: AI-039 [M4]
  it("Option der automatischen Ausführung: Standard an; Ausschalten speichert ai.auto_run = false", async () => {
    render(<DecisionsRunBar />);
    const box = await screen.findByRole("checkbox", { name: "Run AI questions automatically during the crawl" });
    await waitFor(() => expect(box).toBeChecked());
    fireEvent.click(box);
    await waitFor(() => expect(argsOf("config.set")).toHaveLength(1));
    const saved = argsOf("config.set")[0] as { config: { ai: { auto_run: boolean } } };
    expect(saved.config.ai.auto_run).toBe(false);
  });
});

describe("E14 (1) und (2): Bestätigung während des Crawls, Stoppen nach dem Crawl-Ende", () => {
  // spec: AI-012 [M4]
  // spec: AI-020 [M4]
  it("laufender Crawl wartet auf die Bestätigung → Schaltfläche zur Bestätigung; erst der Klick sendet ai.decisionsRun", async () => {
    useSession.setState({ crawl: crawlStatus("running") });
    status = { running: false, awaitingConfirmation: true, pauses: [] };
    render(<DecisionsRunBar />);
    const confirm = await screen.findByRole("button", { name: "Confirm cost estimate …" });
    await new Promise((r) => setTimeout(r, 100));
    expect(argsOf("ai.decisionsRun")).toHaveLength(0);
    fireEvent.click(confirm);
    await waitFor(() => expect(argsOf("ai.decisionsRun")).toHaveLength(1));
    expect(argsOf("ai.decisionsRun")[0]).toMatchObject({ confirmed: true });
  });

  // spec: AI-012 [M4]
  it("ohne wartende Einträge keine Bestätigung", async () => {
    useSession.setState({ crawl: crawlStatus("running") });
    render(<DecisionsRunBar />);
    await waitFor(() => expect(argsOf("ai.runStatus").length).toBeGreaterThan(0));
    expect(screen.queryByRole("button", { name: "Confirm cost estimate …" })).toBeNull();
  });

  // spec: AI-020 [M4]
  // spec: AI-071 [M4]
  it("Crawl fertig, KI läuft noch → „Stop“ ruft crawl.stop", async () => {
    status = { running: true, awaitingConfirmation: false, pauses: [] };
    render(<DecisionsRunBar />);
    const stop = await screen.findByRole("button", { name: "Stop" });
    fireEvent.click(stop);
    await waitFor(() => expect(argsOf("crawl.stop")).toHaveLength(1));
  });
});

describe("Schalter „KI (Vorschau)“ aus (UI-004) und Kontextmenü der übrigen Tabs", () => {
  // spec: UI-004 [M4]
  it("Schalter aus: keine Leiste, keine Kontextmenüeinträge, kein ai.runStatus, kein Pausenhinweis", async () => {
    status = { running: true, awaitingConfirmation: true, pauses: [{ provider: "openai", reason: "rateLimit", untilUnixMillis: Date.now() + 60_000 }] };
    await act(async () => {
      await setAiPreview(false);
    });
    const { container } = render(
      <>
        <DecisionsRunBar />
        <ApiProgress />
      </>,
    );
    await new Promise((r) => setTimeout(r, 200));
    expect(container).toBeEmptyDOMElement();
    expect(decisionsContextEntries()).toEqual([]);
    const off = registerDecisionsRun();
    expect(tabContextEntries("AI Decisions")).toEqual([]);
    off();
    expect(argsOf("ai.runStatus")).toHaveLength(0);
  });

  // spec: AI-020 [M4]
  // spec: UI-004 [M4]
  it("KI-Einträge nur am Tab AI Decisions; andere Tabs ohne Zusatz; nach dem Abmelden keiner", () => {
    const off = registerDecisionsRun();
    expect(tabContextEntries("AI Decisions").map((e) => e.label)).toEqual([
      "AI → Retry failed requests",
      "AI → Retry refusals",
      "AI → Retry refusals with another model …",
    ]);
    for (const tab of ["Internal", "External", "Page Titles", "Images", "AI", "AI Suggestions", "AI Search"]) {
      expect(tabContextEntries(tab), tab).toEqual([]);
    }
    off();
    expect(tabContextEntries("AI Decisions")).toEqual([]);
  });
});

describe("Hinweis „<Anbieter> pausiert bis <Uhrzeit> (Rate-Limit)“ in der API-Fortschrittsanzeige (AI-017, INTEG-007)", () => {
  // spec: AI-017 [M4]
  it("zwei Anbieter: je ein eigener Hinweis mit Anbieter und Uhrzeit (en/de)", async () => {
    const until = Date.now() + 60_000;
    status = {
      running: true,
      awaitingConfirmation: false,
      pauses: [
        { provider: "openai", reason: "rateLimit", untilUnixMillis: until },
        { provider: "anthropic", reason: "rateLimit", untilUnixMillis: until + 60_000 },
      ],
    };
    render(<ApiProgress />);
    const hint = await screen.findByText(/paused until/);
    const text = hint.textContent ?? "";
    expect(text).toMatch(/OpenAI paused until \d{1,2}:\d{2}(:\d{2})?( [AP]M)? \(rate limit\)/);
    expect(text).toMatch(/Anthropic paused until \d{1,2}:\d{2}(:\d{2})?( [AP]M)? \(rate limit\)/);
    expect(text.match(/\(rate limit\)/g)).toHaveLength(2);
    await act(async () => {
      await setLanguage("de");
    });
    const d = new Date(until);
    const hhmm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    await waitFor(() => expect(screen.getByText(/pausiert bis/).textContent ?? "").toContain(`OpenAI pausiert bis ${hhmm}`));
    expect(screen.getByText(/pausiert bis/).textContent ?? "").toMatch(/Anthropic pausiert bis \d{2}:\d{2}(:\d{2})? \(Rate-Limit\)/);
  });

  // spec: AI-017 [M4]
  it("abgelaufene Pause: kein Hinweis; laufende verschwindet nach ihrem Ende", async () => {
    status = { running: true, awaitingConfirmation: false, pauses: [{ provider: "openai", reason: "rateLimit", untilUnixMillis: Date.now() - 1_000 }] };
    const view = render(<ApiProgress />);
    await waitFor(() => expect(argsOf("ai.runStatus").length).toBeGreaterThan(0));
    await new Promise((r) => setTimeout(r, 100));
    expect(screen.queryByText(/paused until/)).toBeNull();
    view.unmount();
    status = { running: true, awaitingConfirmation: false, pauses: [{ provider: "openai", reason: "rateLimit", untilUnixMillis: Date.now() + 1_500 }] };
    render(<ApiProgress />);
    expect(await screen.findByText(/OpenAI paused until/)).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText(/paused until/)).toBeNull(), { timeout: 6_000 });
  });
});
