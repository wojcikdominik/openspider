// M4-V01c (08 AI-070, Nachtrag 01.12.2026, K4-105): Start eines Vorschlagslaufs in der Oberfläche – Schaltfläche
// „Vorschläge erzeugen…“ im Bereich des Tabs „AI Suggestions“ (auch ohne Zeilen), Eintrag „KI → Vorschläge für markierte URLs
// erzeugen…“ im Kontextmenü der Tabs „Page Titles“, „Meta Description“ und „AI Suggestions“, Dialog (Elemente, Geltungsbereich,
// Zahl der Einträge, Fokus-Datei), Start über Einwilligung und Kostenvoranschlag, Sperren und Schalter aus. Fixture: MockCore in
// der Form des Kerns (`crates/os-app/src/commands/{ai_suggest,ai_cost,ai_consent}.rs`).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { tabContextEntries } from "../../../app/mainRegions";
import { makeT, setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useDetailSelection } from "../../detail/frame/selection";
import { AiDialogHost } from "../cost/DialogHost";
import { setAiPreview } from "../preview";
import { SuggestionsReviewHost } from "./host";
import { registerSuggestStart, START_TABS, suggestContextEntries } from "./menu";
import { SUGGESTIONS_TAB } from "./model";
import { closeSuggestStart, profileElements, runArgsOf, scopeOf } from "./start";

type Json = Record<string, unknown>;
const ESTIMATE = (required: boolean) => ({
  sections: [{ id: "ai", rows: [], totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 } }],
  totals: { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 },
  budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false },
  thresholdMicroUsd: 100,
  confirmationRequired: required,
});
const COLUMNS = ["Task", "Provider", "Model", "Host", "Region", "Fields Sent", "Max Chars", "Images", "Redaction", "Training Use (per provider policy)", "Stored by Provider", "Consent Given At"];
const ROW = {
  key: { provider: "openai", task: "suggest-title", fields: ["url", "title"] },
  cells: ["suggest-title", "openai", "gpt-6-luna", "api.openai.com", "", "URL, Title", "", "no", "off", "no", "no (store: false)", ""],
  piiNotice: false,
  consentGiven: false,
};
const CONSENT = (open: boolean) => ({
  columns: COLUMNS, rows: [ROW],
  requests: open ? [{ row: ROW, previousFields: null, addedFields: ["url", "title"], piiNotice: false }] : [],
  redaction: true, policy: "unrestricted", consentedProviders: [], csv: "",
});

let core: MockCore;
let calls: string[];
let plans: Json[];
let runs: Json[];
let required: boolean;
let consentOpen: boolean;
let focusFails: boolean;

function crawl(phase: CrawlStatus["phase"]): CrawlStatus {
  return { crawlId: "c1", phase, owner: { kind: "app", pid: 1, live: true, controllable: true } } as CrawlStatus;
}

beforeEach(async () => {
  core = new MockCore();
  calls = [];
  plans = [];
  runs = [];
  required = false;
  consentOpen = false;
  focusFails = false;
  const track = (name: string, f: (args: unknown) => unknown) => core.handlers.set(name, (args) => { calls.push(name); return f(args); });
  track("config.get", () => ({ schemaVersion: 1, generator: "test", config: { ai: { suggestions: { title: true, meta: false } }, segments: { list: [{ name: "Shop" }] } } }));
  track("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 5_000_000, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  track("ai.suggestPlan", (args) => {
    const a = args as { elements: string[]; scope: { kind: string; urlIds?: number[] } };
    plans.push(args as Json);
    const ids = a.scope.kind === "selected" ? a.scope.urlIds! : a.scope.kind === "all" ? [...Array(12).keys()].map((i) => i + 1) : [1, 2, 3, 4];
    const elements = (a.elements.length ? a.elements : ["title"]).map((element) => ({ element, entries: ids.length, urlIds: ids }));
    return { elements, expectedMicroUsd: 2, confirmationRequired: false, candidates: 3, repairRounds: 2 };
  });
  track("ai.consentStatus", () => CONSENT(consentOpen));
  track("ai.consentGrant", () => CONSENT(false));
  track("ai.costEstimate", () => ESTIMATE(required));
  track("ai.suggestRun", (args) => { runs.push(args as Json); return { opId: "op-1", labelKey: "op-ai-suggest", cancellable: true }; });
  track("ai.suggestFocusImport", () => {
    if (focusFails) throw new IpcError({ ...localError("InvalidInput", "err-suggest-focus"), detail: "line 2: missing Keyword" });
    return { imported: 5, unknown: ["http://x.test/"] };
  });
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => { await setAiPreview(true); await setLanguage("en"); });
  useSession.setState({ ops: {}, crawl: crawl("completed") });
  useTabs.setState({ active: SUGGESTIONS_TAB });
  useDetailSelection.setState({ selection: { urlIds: [] } });
});

afterEach(() => {
  cleanup();
  closeSuggestStart();
  setClient(null);
  useSession.setState({ ops: {}, crawl: null });
});

function mount() {
  return render(<><SuggestionsReviewHost /><AiDialogHost /></>);
}

describe("Argumente", () => {
  // spec: AI-070 [M4]
  it("bildet Geltungsbereich und Aufgaben je Wahl", () => {
    expect(scopeOf("default", [1], null)).toEqual({ kind: "default" });
    expect(scopeOf("selected", [1, 2], null)).toEqual({ kind: "selected", urlIds: [1, 2] });
    expect(scopeOf("segment", [], 0)).toEqual({ kind: "segment", segmentId: 0 });
    expect(scopeOf("all", [1], null)).toEqual({ kind: "all" });
    expect(runArgsOf(["title", "meta_description"], { kind: "all" })).toEqual({ tasks: ["suggest-title", "suggest-meta"], elements: ["title", "meta_description"], scope: { kind: "all" } });
    expect(profileElements({ ai: { suggestions: { title: false, meta: true } } })).toEqual(["meta_description"]);
    expect(profileElements({})).toEqual(["title"]);
  });
});

describe("Schaltfläche und Dialog", () => {
  // spec: AI-070 [M4]
  // spec: AI-012 [M4]
  // spec: AI-018 [M4]
  it("Schaltfläche auch ohne Zeilen; „alle indexierbaren“ → Voranschlag und Lauf mit diesem Bereich", async () => {
    mount();
    const start = screen.getByRole("button", { name: "Generate suggestions…" });
    expect(start).toBeEnabled();
    fireEvent.click(start);
    const dialog = await screen.findByRole("dialog", { name: "Generate suggestions" });
    await waitFor(() => expect(within(dialog).getByRole("checkbox", { name: "Title" })).toBeChecked());
    expect(within(dialog).getByRole("checkbox", { name: "Meta Description" })).not.toBeChecked();
    await within(dialog).findByText("4 URLs · 4 entries");
    fireEvent.click(within(dialog).getByRole("radio", { name: "All indexable" }));
    await within(dialog).findByText("12 URLs · 12 entries");
    fireEvent.click(within(dialog).getByRole("button", { name: "Next" }));
    await waitFor(() => expect(runs).toHaveLength(1));
    expect(runs[0]).toMatchObject({ tasks: ["suggest-title"], elements: ["title"], scope: { kind: "all" }, confirmed: true });
    // Die Planung unmittelbar vor dem Voranschlag nennt denselben Bereich (der Kern rechnet den Voranschlag damit).
    const order = calls.filter((c) => c === "ai.suggestPlan" || c === "ai.costEstimate" || c === "ai.suggestRun");
    expect(order.slice(-3)).toEqual(["ai.suggestPlan", "ai.costEstimate", "ai.suggestRun"]);
    expect(plans.at(-1)).toMatchObject({ scope: { kind: "all" }, tasks: ["suggest-title"] });
  });

  // spec: AI-070 [M4]
  // spec: AI-012 [M4]
  it("Kontextmenü: „markierte URLs“ vorbelegt, „7 URLs · 7 entries“ (14 mit zwei Elementen), Lauf nur für diese URLs", async () => {
    useDetailSelection.setState({ selection: { urlIds: [1, 2, 3, 4, 5, 6, 7], focus: 1 } });
    mount();
    const entry = suggestContextEntries(makeT("en"))[0]!;
    expect(entry.label).toBe("AI → Generate suggestions for selected URLs…");
    act(() => entry.onAction!());
    const dialog = await screen.findByRole("dialog", { name: "Generate suggestions" });
    expect(within(dialog).getByRole("radio", { name: "Selected URLs (7)" })).toBeChecked();
    await within(dialog).findByText("7 URLs · 7 entries");
    // Mit Title und Meta Description: Einträge = URLs × Elemente (Entscheidung V01c-N1).
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Meta Description" }));
    await within(dialog).findByText("7 URLs · 14 entries");
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Meta Description" }));
    await within(dialog).findByText("7 URLs · 7 entries");
    fireEvent.click(within(dialog).getByRole("button", { name: "Next" }));
    await waitFor(() => expect(runs).toHaveLength(1));
    expect(runs[0]).toMatchObject({ scope: { kind: "selected", urlIds: [1, 2, 3, 4, 5, 6, 7] } });
  });

  // spec: AI-018 [M4]
  // spec: AI-012 [M4]
  it("abgelehnte Einwilligung bzw. abgelehnter Voranschlag → kein ai.suggestRun", async () => {
    consentOpen = true;
    mount();
    fireEvent.click(screen.getByRole("button", { name: "Generate suggestions…" }));
    let dialog = await screen.findByRole("dialog", { name: "Generate suggestions" });
    await within(dialog).findByText("4 URLs · 4 entries");
    fireEvent.click(within(dialog).getByRole("button", { name: "Next" }));
    const consent = await screen.findByRole("dialog", { name: "Confirm data flow" });
    fireEvent.click(within(consent).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Confirm data flow" })).toBeNull());
    expect(calls).not.toContain("ai.costEstimate");

    consentOpen = false;
    required = true;
    fireEvent.click(screen.getByRole("button", { name: "Generate suggestions…" }));
    dialog = await screen.findByRole("dialog", { name: "Generate suggestions" });
    await within(dialog).findByText("4 URLs · 4 entries");
    fireEvent.click(within(dialog).getByRole("button", { name: "Next" }));
    const estimate = await screen.findByRole("dialog", { name: "Cost estimate" });
    fireEvent.click(within(estimate).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Cost estimate" })).toBeNull());
    expect(runs).toEqual([]);
    expect(calls).not.toContain("ai.suggestRun");
  });

  // spec: AI-070 [M4]
  it("Fokus-Datei: Übernahme mit unbekannten Adressen und Fehlerfall", async () => {
    mount();
    fireEvent.click(screen.getByRole("button", { name: "Generate suggestions…" }));
    const dialog = await screen.findByRole("dialog", { name: "Generate suggestions" });
    const input = within(dialog).getByLabelText("Focus terms (CSV file, optional)") as HTMLInputElement;
    const file = new File(["Address,Keyword\nhttp://ai.test:8080/a/,Wanderschuhe\n"], "focus.csv", { type: "text/csv" });
    fireEvent.change(input, { target: { files: [file] } });
    expect(await within(dialog).findByText("5 focus terms imported · 1 addresses not in the crawl")).toBeVisible();
    focusFails = true;
    fireEvent.change(input, { target: { files: [file] } });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("Focus file not imported: The file has no valid \"Address,Keyword\" line with an address of this crawl; the existing focus terms are kept.");
  });
});

describe("Sperren und Schalter", () => {
  // spec: AI-020 [M4]
  // spec: AI-071 [M4]
  it("ausgegraut mit Grund bei laufendem Crawl und laufender KI-Operation", async () => {
    useSession.setState({ crawl: crawl("running") });
    mount();
    expect(screen.getByRole("button", { name: "Generate suggestions…" })).toBeDisabled();
    expect(screen.getByText("Suggestions can be generated after the crawl or while it is paused.")).toBeVisible();
    const entry = suggestContextEntries(makeT("en"))[0]!;
    expect(entry).toMatchObject({ isDisabled: true, disabledReason: "Suggestions can be generated after the crawl or while it is paused." });
    cleanup();
    useSession.setState({ crawl: crawl("completed"), ops: { o: { opId: "o", labelKey: "op-ai-decisions", done: 0, total: null, state: "running" } } });
    mount();
    expect(screen.getByRole("button", { name: "Generate suggestions…" })).toBeDisabled();
    expect(suggestContextEntries(makeT("en"))[0]).toMatchObject({ isDisabled: true, disabledReason: "An AI run is in progress." });
  });

  // spec: AI-070 [M4]
  // V01c-N2: ohne markierte URLs ist der Kontextmenüeintrag ausgegraut (Grund de/en), statt einen leeren Dialog zu öffnen.
  it("Kontextmenü ohne markierte URLs ausgegraut", () => {
    useDetailSelection.setState({ selection: { urlIds: [] } });
    expect(suggestContextEntries(makeT("en"))[0]).toMatchObject({ isDisabled: true, disabledReason: "No URLs selected." });
    expect(suggestContextEntries(makeT("de"))[0]).toMatchObject({ isDisabled: true, disabledReason: "Keine URLs markiert." });
    useDetailSelection.setState({ selection: { urlIds: [3] } });
    expect(suggestContextEntries(makeT("en"))[0]!.isDisabled).toBe(false);
  });

  // spec: UI-004 [M4]
  it("Schalter aus: weder Schaltfläche noch Kontextmenüeintrag, in keinem der Tabs", async () => {
    await act(async () => { await setAiPreview(false); });
    const { container } = mount();
    expect(container.querySelector("[data-ai-suggest='start']")).toBeNull();
    const off = registerSuggestStart();
    for (const tab of START_TABS) expect(tabContextEntries(tab)).toEqual([]);
    off();
  });

  // spec: AI-070 [M4]
  it("Texte de", async () => {
    await act(async () => { await setLanguage("de"); });
    mount();
    expect(screen.getByRole("button", { name: "Vorschläge erzeugen…" })).toBeVisible();
    expect(suggestContextEntries(makeT("de"))[0]!.label).toBe("KI → Vorschläge für markierte URLs erzeugen…");
    fireEvent.click(screen.getByRole("button", { name: "Vorschläge erzeugen…" }));
    const dialog = await screen.findByRole("dialog", { name: "Vorschläge erzeugen" });
    expect(await within(dialog).findByText("4 URLs · 4 Einträge")).toBeVisible();
    expect(within(dialog).getByRole("radio", { name: "Alle indexierbaren" })).toBeVisible();
  });
});
