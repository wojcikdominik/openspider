// Verlorene Antworten eines KI-Laufs (08 AI-020) in den Bereichen „KI-Prompts“, „KI-Lauf“ und „KI-Vorschläge“, deutsch und englisch.
// Fixture: MockCore und Laufergebnisse in der Form von `crates/os-app/src/commands/{ai_run,ai_prompts,ai_suggest}.rs`.
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { DecisionsRunBar } from "../decisions/run";
import { setAiPreview } from "../preview";
import LIST from "../prompts/fixtures/prompts.json";
import { PromptsPanel } from "../prompts/PromptsPanel";
import { SuggestionsReviewHost } from "../suggestions/host";
import { SUGGESTIONS_TAB } from "../suggestions/model";

const LOST = { de: "Ergebnisse nicht gespeichert (die Crawl-Datei war gesperrt)", en: "results could not be saved (the crawl file was locked)", detail: "SQLite-Fehler: database is locked" };
const REJECTED = { question: "", prompt: "", de: "OpenAI hat den API-Schlüssel abgelehnt", en: "OpenAI rejected the API key" };
const TEXT = {
  de: "Vom letzten Lauf fehlen Antworten: Ergebnisse nicht gespeichert (die Crawl-Datei war gesperrt). Gesendete Anfragen können beim Anbieter trotzdem Kosten verursacht haben. Starte den Lauf erneut: Offene Einträge werden neu angefragt und kosten dann noch einmal.",
  en: "Answers of the last run are missing: results could not be saved (the crawl file was locked). The provider may still have charged for requests that were sent. Start the run again: open entries are requested again and cost money again.",
};
const AREAS = [
  { op: "op-ai-prompts", tab: "AI", Area: PromptsPanel, notices: true },
  { op: "op-ai-suggest", tab: SUGGESTIONS_TAB, Area: SuggestionsReviewHost, notices: true },
  // Die Meldungen dieses Laufs stehen im Bereich darunter (`DecisionsPanel`).
  { op: "op-ai-decisions", tab: "AI Decisions", Area: DecisionsRunBar, notices: false },
];

beforeEach(async () => {
  const core = new MockCore();
  core.handlers.set("ai.promptsList", () => LIST);
  core.handlers.set("ai.runStatus", () => ({ running: false, awaitingConfirmation: false, pauses: [] }));
  core.handlers.set("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 1, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  core.handlers.set("config.get", () => ({ schemaVersion: 1, generator: "test", config: { ai: { enabled: true, active_questions: [], questions: [] } } }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => { await setAiPreview(true); });
  useSession.setState({ crawl: { crawlId: "c1", phase: "completed", owner: { kind: "app", pid: 1, live: true, controllable: true } } as unknown as CrawlStatus, ops: {} });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null, ops: {} });
  await act(async () => { await setLanguage("en"); });
});

describe.each(["de", "en"] as const)("verlorene Antworten (%s)", (lang) => {
  // spec: AI-020
  // spec: AI-076
  // spec: INTEG-174
  it.each(AREAS)("$op nennt sie samt nächstem Schritt, bis ein neuer Lauf beginnt", async ({ op, tab, Area, notices }) => {
    await act(async () => { await setLanguage(lang); });
    useTabs.setState({ active: tab });
    const run = { opId: "op-1", labelKey: op, done: 1, total: 1, state: "done", error: null, result: { notices: [REJECTED], commitErrors: [LOST, LOST] } };
    useSession.setState({ ops: { "op-1": run } as never });
    render(<Area />);
    await waitFor(() => expect(screen.getAllByRole("alert").map((e) => e.textContent)).toEqual([...(notices ? [REJECTED[lang]] : []), TEXT[lang]]));
    act(() => useSession.setState({ ops: { "op-1": run, "op-2": { ...run, opId: "op-2", state: "running", result: null } } as never }));
    expect(screen.queryByRole("alert")).toBeNull();
    act(() => useSession.setState({ ops: { "op-1": run, "op-2": { ...run, opId: "op-2", result: { notices: [], commitErrors: [] } } } as never }));
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
