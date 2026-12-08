// Fix A4-14 (08 AI-013, Nachtrag 08.12.2026): Hinweis bei Sperre in den Bereichen „KI-Entscheidungen“ und „KI-Vorschläge“ bei den
// Schaltflächen des Laufs, sobald der Kostenstand `halted` meldet – derselbe Text wie im Kostenvoranschlag (`ai-estimate-halted`),
// auch nach dem Öffnen einer gesperrten Crawl-Datei; nach „Budget erhöhen und fortsetzen“ verschwindet er; ohne Sperre erscheint er
// nicht. Quelle ist der Kostenstand des Statusleistenfelds `Kosten` (`ai.costBudget`).
// Fixture: MockCore in der Form des Kerns (`crates/os-app/src/commands/{ai_run,ai_cost,ai_settings}.rs`), Konfiguration mit aktiver
// Frage (KI-Aufgaben aktiv, Feld `Kosten` sichtbar).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { makeT, setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { AiCostSnapshot } from "../../../ipc/gen/AiCostSnapshot";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useDetailSelection } from "../../detail/frame/selection";
import { DecisionsHost, DECISIONS_TAB } from "../decisions/host";
import { useRunDialogs } from "../decisions/run/store";
import { setAiPreview } from "../preview";
import { useAiRunMessage } from "../run";
import { SuggestionsReviewHost } from "../suggestions/host";
import { SUGGESTIONS_TAB } from "../suggestions/model";
import { closeSuggestStart } from "../suggestions/start";
import { AiCostField } from "./CostField";
import { CostHaltedHint, publishCostSnapshot, setFieldCrawl, useCostState } from "./halted";

type Json = Record<string, unknown>;
let core: MockCore;
let halted: boolean;
let raised: Json[];

const EN = makeT("en")("ai-estimate-halted");
const LIMITS = { crawl: 5_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 };
const ESTIMATE = {
  sections: [{ id: "ai", rows: [], totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 } }],
  totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 },
  budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false },
  thresholdMicroUsd: 1_000_000_000,
  confirmationRequired: false,
};

const snapshot = (h: boolean): AiCostSnapshot => ({
  spentMicroUsd: 13_600, budgetMicroUsd: 1_000_000, aiMicroUsd: 13_600, dataForSeoMicroUsd: 0, reservedMicroUsd: 0, warning: false, halted: h,
});

function crawl(id = "c1"): CrawlStatus {
  return { crawlId: id, phase: "completed", owner: { kind: "app", pid: 1, live: true, controllable: true } } as CrawlStatus;
}

beforeEach(async () => {
  core = new MockCore();
  halted = false;
  raised = [];
  const config = { ai: { enabled: true, active_questions: ["t-q"], suggestions: { title: true },
    questions: [{ id: "t-q", version: "1.0.0", name: "Product", type: "predicate", subject: "page" }] } };
  core.handlers.set("config.get", () => ({ schemaVersion: 1, generator: "test", config: structuredClone(config) }));
  core.handlers.set("ai.costBudget", () => snapshot(halted));
  core.handlers.set("ai.runStatus", () => ({ running: false, awaitingConfirmation: false, pauses: [] }));
  core.handlers.set("ai.consentStatus", () => ({ columns: [], rows: [], requests: [], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" }));
  core.handlers.set("ai.costEstimate", () => ESTIMATE);
  core.handlers.set("ai.decisionsRun", () => ({ opId: "op-1", labelKey: "op-ai-decisions", cancellable: true }));
  core.handlers.set("ai.settingsGet", () => ({ budget: LIMITS, crawlBudget: LIMITS, tasks: [] }));
  core.handlers.set("ai.settingsSet", (args) => {
    raised.push(args as Json);
    // Der Kern hebt die Sperre beim Anheben einer Grenze auf (AI-013).
    halted = false;
    return { lifted: true };
  });
  core.handlers.set("view.open", () => { throw new Error("keine Ansicht"); });
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => { await setAiPreview(true); await setLanguage("en"); });
  useCostState.setState({ crawl: null, halted: false, refresh: 0, fieldCrawl: null });
  useSession.setState({ ops: {}, crawl: crawl() });
  useDetailSelection.setState({ selection: { urlIds: [] } });
});

afterEach(async () => {
  cleanup();
  closeSuggestStart();
  setClient(null);
  useSession.setState({ ops: {}, crawl: null });
  useAiRunMessage.setState({ message: null, error: null });
  useRunDialogs.setState({ budget: false, model: false });
  useCostState.setState({ crawl: null, halted: false, refresh: 0, fieldCrawl: null });
});

const AREAS = [
  { name: "KI-Entscheidungen", tab: DECISIONS_TAB, region: "AI decisions", Area: DecisionsHost },
  { name: "KI-Vorschläge", tab: SUGGESTIONS_TAB, region: "Review AI suggestions", Area: SuggestionsReviewHost },
] as const;

/** Kostenstand gelesen (Statusleistenfeld zeigt den Betrag statt des Platzhalters). */
async function costRead() {
  await waitFor(() => expect(screen.getByTestId("ai-cost")).toHaveTextContent("0.0136"));
}

describe("Hinweis bei Sperre", () => {
  for (const { name, tab, region, Area } of AREAS) {
    // spec: AI-013 [M4]
    // Nachtrag 08.12.2026: Bereich mit einem Kostenstand `halted = true` → der Hinweistext ist sichtbar.
    it(`${name}: sichtbar mit halted = true`, async () => {
      halted = true;
      useTabs.setState({ active: tab });
      render(<><Area /><AiCostField /></>);
      const area = await screen.findByRole("complementary", { name: region });
      const note = await within(area).findByText(EN);
      expect(note).toHaveAttribute("role", "note");
      expect(note).toHaveClass("os-hint");
      expect(screen.getByTestId("ai-cost")).toHaveAttribute("data-halted", "true");
    });

    // spec: AI-013 [M4]
    // Nachtrag 08.12.2026: mit `halted = false` erscheint der Hinweis nicht.
    it(`${name}: nicht sichtbar mit halted = false`, async () => {
      halted = false;
      useTabs.setState({ active: tab });
      render(<><Area /><AiCostField /></>);
      const area = await screen.findByRole("complementary", { name: region });
      await costRead();
      expect(within(area).queryByText(EN)).toBeNull();
      expect(area.querySelector("[data-ai-cost-halted]")).toBeNull();
    });
  }

  // spec: AI-013 [M4]
  // Deutscher Text wie im Kostenvoranschlag.
  it("zeigt den deutschen Text in der UI-Sprache Deutsch", async () => {
    halted = true;
    await act(async () => { await setLanguage("de"); });
    useTabs.setState({ active: SUGGESTIONS_TAB });
    render(<><SuggestionsReviewHost /><AiCostField /></>);
    expect(await screen.findByText("Eine Antwort hat ihre Reservierung überschritten. Bezahlte Anfragen starten erst wieder, wenn ein Budget erhöht wird."))
      .toHaveAttribute("role", "note");
  });

  // spec: AI-013 [M4]
  // Nachtrag 08.12.2026: auch nach dem Öffnen einer gesperrten Crawl-Datei – vorher kein Crawl, dann die gesperrte Datei.
  it("erscheint nach dem Öffnen einer gesperrten Crawl-Datei", async () => {
    useSession.setState({ crawl: null });
    useTabs.setState({ active: DECISIONS_TAB });
    halted = true;
    render(<><DecisionsHost /><AiCostField /></>);
    expect(screen.queryByText(EN)).toBeNull();
    act(() => useSession.setState({ crawl: crawl("gesperrt") }));
    expect(await screen.findByText(EN)).toBeInTheDocument();
  });

  // spec: AI-013 [M4]
  // Nachtrag 08.12.2026: verschwindet nach „Budget erhöhen und fortsetzen“ (der Kern hebt die Sperre auf, der Stand wird sofort
  // neu gelesen).
  it("verschwindet nach „Budget erhöhen und fortsetzen“", async () => {
    halted = true;
    useTabs.setState({ active: DECISIONS_TAB });
    render(<><DecisionsHost /><AiCostField /></>);
    await screen.findByText(EN);
    fireEvent.click(await screen.findByRole("button", { name: "Raise budget and continue …" }));
    const dialog = await screen.findByRole("dialog", { name: "Raise budget and continue" });
    const field = within(dialog).getByRole("textbox", { name: "Paid API budget per crawl (USD)" });
    await waitFor(() => expect(field).toHaveValue("5.0000"));
    fireEvent.change(field, { target: { value: "2" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Raise and continue" }));
    await waitFor(() => expect(raised).toHaveLength(1));
    await waitFor(() => expect(screen.queryByText(EN)).toBeNull());
    expect(screen.getByTestId("ai-cost")).not.toHaveAttribute("data-halted");
  });

  // spec: AI-013 [M4]
  // Der Hinweis gilt nur für den Crawl, zu dem der Stand gehört, und nur mit Schalter „KI (Vorschau)“. Liest das Feld für den Crawl,
  // fragt der Hinweis nicht selbst (hier simuliert).
  it("gilt nur für den Crawl des Stands und nur mit Schalter", () => {
    setFieldCrawl("c1");
    publishCostSnapshot("anderer", snapshot(true));
    const { rerender } = render(<CostHaltedHint on />);
    expect(screen.queryByText(EN)).toBeNull();
    act(() => publishCostSnapshot("c1", snapshot(true)));
    expect(screen.getByText(EN)).toBeInTheDocument();
    rerender(<CostHaltedHint on={false} />);
    expect(screen.queryByText(EN)).toBeNull();
    rerender(<CostHaltedHint on />);
    act(() => publishCostSnapshot("c1", null));
    expect(screen.queryByText(EN)).toBeNull();
    expect(core.calls.filter((c) => c.cmd === "ai.costBudget")).toHaveLength(0);
  });
});

describe("Hinweis bei Sperre ohne Statusleistenfeld", () => {
  const budgetReads = () => core.calls.filter((c) => c.cmd === "ai.costBudget").length;

  for (const { name, tab, region, Area } of AREAS) {
    // spec: AI-013 [M4]
    // Nachtrag 08.12.2026: Bereich allein (ohne Feld `Kosten`), Kostenstand `halted = true` → der Hinweis ist sichtbar.
    it(`${name} allein: sichtbar mit halted = true`, async () => {
      halted = true;
      useTabs.setState({ active: tab });
      render(<Area />);
      const area = await screen.findByRole("complementary", { name: region });
      const note = await within(area).findByText(EN);
      expect(note).toHaveAttribute("role", "note");
    });

    // spec: AI-013 [M4]
    // Nachtrag 08.12.2026: Bereich allein, `halted = false` → kein Hinweis (nach gelesenem Stand).
    it(`${name} allein: nicht sichtbar mit halted = false`, async () => {
      halted = false;
      useTabs.setState({ active: tab });
      render(<Area />);
      const area = await screen.findByRole("complementary", { name: region });
      await waitFor(() => expect(budgetReads()).toBeGreaterThan(0));
      await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
      expect(within(area).queryByText(EN)).toBeNull();
    });
  }

  // spec: AI-013 [M4]
  // Nachtrag 08.12.2026: ohne Feld verschwindet der Hinweis nach „Budget erhöhen und fortsetzen“ ebenfalls.
  it("verschwindet ohne Feld nach „Budget erhöhen und fortsetzen“", async () => {
    halted = true;
    useTabs.setState({ active: DECISIONS_TAB });
    render(<DecisionsHost />);
    await screen.findByText(EN);
    fireEvent.click(await screen.findByRole("button", { name: "Raise budget and continue …" }));
    const dialog = await screen.findByRole("dialog", { name: "Raise budget and continue" });
    const field = within(dialog).getByRole("textbox", { name: "Paid API budget per crawl (USD)" });
    await waitFor(() => expect(field).toHaveValue("5.0000"));
    fireEvent.change(field, { target: { value: "2" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Raise and continue" }));
    await waitFor(() => expect(raised).toHaveLength(1));
    await waitFor(() => expect(screen.queryByText(EN)).toBeNull());
  });

  // spec: AI-013 [M4]
  // Beide Bereiche gleichzeitig eingehängt: eine gemeinsame Abfrage beim Einhängen, keine doppelte.
  it("teilt gleichzeitige Abfragen", async () => {
    halted = true;
    useTabs.setState({ active: DECISIONS_TAB });
    render(<><CostHaltedHint on /><CostHaltedHint on /></>);
    expect(await screen.findAllByText(EN)).toHaveLength(2);
    expect(budgetReads()).toBe(1);
  });
});
