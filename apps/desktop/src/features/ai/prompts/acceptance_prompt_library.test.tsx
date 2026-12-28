// Unabhängige Abnahme „Prompt-Bibliothek und Prompt-Tester“: Bedienwege der Spec in Deutsch und Englisch (04 INTEG-069, -165, -168,
// -169, -170, -175, -190; 08 AI-018). Der Kern ist simuliert; geprüft wird, was die Oberfläche zeigt und an ihn sendet.
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { SnippetLibrary } from "../../config/pages/custom-js/SnippetLibrary";
import { setAiPreview } from "../preview";
import { PromptsPage } from "./PromptsPage";

type Json = Record<string, unknown>;
const CRAWL = { crawlId: "c1", phase: "completed", owner: { kind: "app", pid: 1, live: true, controllable: true } } as unknown as CrawlStatus;
const URL_1 = "https://shop.example/zelt";
const EIGENER = { id: "eigen", name: "Eigener", provider: "openai", category: "chat", model: "m-1", input: { type: "pageText" }, prompt: "Worum geht es?" };
const VORLAGE = { ...EIGENER, id: "page-language", name: "Sprache", prompt: "Welche Sprache?", version: "1.0.0" };
const PRIVAT = { ...EIGENER, id: "privat", name: "Privat", provider: "anthropic", model: "m-2" };
const BUDGET = { limitMicroUsd: 500_000, spentMicroUsd: 0, exhausted: false };

const TEXTS = {
  de: {
    open: /^Aus Bibliothek hinzufügen/, library: "Prompt-Bibliothek", user: "Benutzer", add: "Sprache (OpenAI) hinzufügen", addUser: "Privat (Anthropic) hinzufügen",
    missing: "Vorlagenmodell nicht verfügbar", use: "Mit diesem Modell hinzufügen", save: "In Bibliothek speichern", test: "Eigener testen", run: "Testen",
    noConsent: /fehlt die Einwilligung.*nichts gesendet/, emptySent: /Eingabe ist leer.*geht trotzdem hinaus.*an ihm/, emptySkipped: /Eingabe ist leer.*nicht gesendet.*Anbieter/,
    whenEmpty: /Bei leerer Eingabe/, skip: "Nicht senden", inherit: "Wie Anbieter", providers: "Prompts auch bei leerer Eingabe senden",
    segment: /Segment/, all: "Alle Seiten", addParameter: "Parameter hinzufügen", name: "Name des Parameters", type: /Typ/, value: "Wert", types: ["Text", "Zahl", "Boolean", "JSON"],
    importText: "Oder Inhalt einer Exportdatei einfügen", import: "Importieren", apply: "Einstellungen übernehmen",
  },
  en: {
    open: /^Add from library/, library: "Prompt library", user: "User", add: "Add Sprache (OpenAI)", addUser: "Add Privat (Anthropic)",
    missing: "Template model not available", use: "Add with this model", save: "Save to library", test: "Test Eigener", run: "Test",
    noConsent: /Consent is missing.*Nothing was sent/, emptySent: /input is empty.*is sent anyway.*the prompt is set/, emptySkipped: /input is empty.*not sent.*provider/,
    whenEmpty: /When the input is empty/, skip: "Do not send", inherit: "Same as provider", providers: "Send prompts even when the input is empty",
    segment: /Segment/, all: "All pages", addParameter: "Add parameter", name: "Parameter name", type: /Type/, value: "Value", types: ["Text", "Number", "Boolean", "JSON"],
    importText: "Or paste the content of an export file", import: "Import", apply: "Apply settings",
  },
} as const;

let core: MockCore;
let taken: Json;
let outcome: Json;
const sent = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => (c.args ?? {}) as Json);
const result = (over: Json) => ({
  url: URL_1, status: "Success", input: ["Worum geht es?", "Ein Zelt."], empty: null, system: "", truncated: false, answer: "Zelte", exchanges: [], sent: true, cacheHit: false,
  inputTokens: 41, outputTokens: 7, durationMs: 321, costMicroUsd: 5, priceUnknown: false, ...over,
});

beforeEach(async () => {
  core = new MockCore();
  taken = { prompt: VORLAGE, available: null, models: [] };
  outcome = { result: result({}), budget: BUDGET };
  const on = (name: string, value: (args: Json) => unknown) => core.handlers.set(name, ((args: unknown) => value((args ?? {}) as Json)) as never);
  on("ai.promptsList", () => ({
    prompts: [], maxPrompts: 100, defaultContentChars: 5000, categories: { openai: ["chat"], anthropic: ["chat"] }, providerNames: { openai: "OpenAI", anthropic: "Anthropic" },
    urlDetails: [], placeholders: [], extractors: [],
  }));
  on("ai.promptsCheck", (a) => ({
    prompts: ((a.prompts ?? []) as Json[]).map((p) => ({ id: p.id, displayName: p.name, enabled: true, runnable: true, column: p.name, version: null, contentLimit: 5000, issues: [], statuses: {} })),
    placeholders: [], extractors: [],
  }));
  on("ai.settingsGet", () => ({ tasks: [] }));
  on("ai.costBudget", () => ({ spentMicroUsd: 0, budgetMicroUsd: 1, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  on("ai.runStatus", () => ({ running: false, awaitingConfirmation: false, pauses: [] }));
  on("ai.consentStatus", () => ({ columns: [], rows: [], requests: [], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" }));
  on("ai.promptsLibrary", (a) => {
    if (a.op === "take") return a.source === "user" ? { prompt: PRIVAT, available: null, models: [] } : taken;
    if (a.op === "save") return { id: "eigen", added: true };
    if (a.op === "import") return { added: 1, known: 0, providers: { openai: { providerSendEmptyInput: true } } };
    return { system: [VORLAGE], user: [PRIVAT] };
  });
  on("ai.promptsTest", () => ({ opId: "op-test", labelKey: "op-ai-prompts-test", cancellable: true }));
  setClient(createClient(core.transport("acceptance-prompt-library")));
  usePrefs.setState({ loaded: false, dto: null, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await setAiPreview(true);
  useSession.setState({ crawl: CRAWL, ops: {} });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null, ops: {} });
  await act(async () => { await setLanguage("en"); });
});

async function page(lang: "de" | "en", prompts: Json[], extra: Json = {}) {
  await act(async () => { await setLanguage(lang); });
  let values: Json = { "ai.prompts": prompts, "ai.enabled": true, ...extra };
  const context = () => ({
    draft: { cfg: values, saved: {}, defaultRows: [], issues: [], get: (k: string) => values[k], set: (k: string, v: unknown) => { values = { ...values, [k]: v }; view.rerender(ui()); } },
    runMode: "free",
    goto: vi.fn(),
  }) as unknown as ConfigContextValue;
  const ui = () => <ConfigProvider value={context()}><PromptsPage /></ConfigProvider>;
  const view = render(ui());
  await waitFor(() => expect(screen.getByRole("button", { name: TEXTS[lang].open })).toBeEnabled());
  return { prompts: () => (values["ai.prompts"] ?? []) as Json[], value: (k: string) => values[k] };
}

async function openLibrary(lang: "de" | "en") {
  fireEvent.click(screen.getByRole("button", { name: TEXTS[lang].open }));
  return screen.findByRole("dialog", { name: TEXTS[lang].library });
}

async function choose(field: RegExp, option: string) {
  fireEvent.click(screen.getByRole("button", { name: field }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

/** Öffnet den Editor des ersten Prompts samt aller zugeklappten Bereiche. */
function openEditor() {
  fireEvent.click(screen.getByRole("button", { name: /^Eigener/, expanded: false }));
  document.querySelectorAll("details").forEach((d) => { d.open = true; });
}

/** Startet den Tester und beendet die Operation mit `outcome`. */
async function runTest(lang: "de" | "en") {
  const t = TEXTS[lang];
  fireEvent.click(screen.getByRole("button", { name: t.test }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByRole("textbox", { name: "URL" }), { target: { value: URL_1 } });
  const run = within(dialog).getByRole("button", { name: t.run });
  // Beim Öffnen liest der Tester den Stand des Budgets über dieselbe Operation.
  const done = (value: unknown) => act(async () => {
    useSession.setState({ ops: { "op-test": { opId: "op-test", state: "done", result: value } } } as never);
  });
  await done({ result: null, budget: BUDGET });
  await waitFor(() => expect(run).toBeEnabled());
  await act(async () => { useSession.setState({ ops: {} }); });
  fireEvent.click(run);
  await waitFor(() => expect(sent("ai.promptsTest").some((a) => a.prompt && a.prepare !== true)).toBe(true));
  await done(outcome);
  return dialog;
}

describe.each(["de", "en"] as const)("Prompt-Bibliothek und Prompt-Tester (%s)", (lang) => {
  const t = TEXTS[lang];

  // spec: INTEG-168
  // spec: INTEG-169
  // acceptance: independent
  it("fügt aus „System“ und „Benutzer“ je eine Kopie in den Entwurf ein; ohne Verbindung ohne Rückfrage", async () => {
    const p = await page(lang, [EIGENER]);
    const dialog = await openLibrary(lang);
    expect(within(dialog).getAllByRole("tab").map((x) => x.textContent)).toEqual(["System", t.user]);
    fireEvent.click(await within(dialog).findByRole("button", { name: t.add }));
    await waitFor(() => expect(p.prompts()).toEqual([EIGENER, VORLAGE]));
    expect(screen.queryByText(t.missing)).toBeNull();
    fireEvent.click(within(dialog).getByRole("tab", { name: t.user }));
    fireEvent.click(await within(dialog).findByRole("button", { name: t.addUser }));
    await waitFor(() => expect(p.prompts()).toEqual([EIGENER, VORLAGE, PRIVAT]));
    expect(sent("ai.promptsTest")).toEqual([]);
  });

  // spec: INTEG-168
  // acceptance: independent
  it("meldet „Vorlagenmodell nicht verfügbar“ mit Auswahl und übernimmt erst nach der Wahl", async () => {
    taken = { prompt: VORLAGE, available: false, models: ["m-neu", "m-neu-2"] };
    const p = await page(lang, []);
    const dialog = await openLibrary(lang);
    fireEvent.click(await within(dialog).findByRole("button", { name: t.add }));
    expect(await within(dialog).findByText(t.missing)).toBeVisible();
    expect(p.prompts()).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: t.use }));
    await waitFor(() => expect(p.prompts()).toEqual([{ ...VORLAGE, model: "m-neu" }]));
  });

  // spec: INTEG-169
  // spec: INTEG-190
  // acceptance: independent
  it("speichert den Prompt des Entwurfs in die Bibliothek und übernimmt Anbietereinstellungen eines Imports erst auf Wunsch", async () => {
    const p = await page(lang, [{ ...EIGENER, sendEmptyInput: "skip" }]);
    openEditor();
    fireEvent.click(screen.getByRole("button", { name: t.save }));
    await waitFor(() => expect(sent("ai.promptsLibrary").filter((a) => a.op === "save")).toEqual([{ op: "save", prompt: { ...EIGENER, sendEmptyInput: "skip" } }]));
    const dialog = await openLibrary(lang);
    fireEvent.click(within(dialog).getByRole("tab", { name: t.user }));
    await within(dialog).findByRole("button", { name: t.addUser });
    dialog.querySelectorAll("details").forEach((d) => { d.open = true; });
    fireEvent.change(within(dialog).getByRole("textbox", { name: t.importText }), { target: { value: "{}" } });
    fireEvent.click(within(dialog).getByRole("button", { name: t.import }));
    const apply = await within(dialog).findByRole("button", { name: t.apply });
    expect(p.value("ai.prompt_providers")).toBeUndefined();
    fireEvent.click(apply);
    await waitFor(() => expect(p.value("ai.prompt_providers")).toMatchObject({ openai: { send_empty_input: true } }));
  });

  // spec: INTEG-170
  // acceptance: independent
  it("zeigt nach dem Test gesendete Eingabe, Antwort, Tokens und Laufzeit und testet den Entwurf", async () => {
    outcome = { result: result({ system: "Antworte kurz." }), budget: BUDGET };
    await page(lang, [EIGENER]);
    const dialog = await runTest(lang);
    expect(await within(dialog).findByText("Success")).toBeVisible();
    for (const text of ["Worum geht es?", "Ein Zelt.", "Zelte", "Antworte kurz."]) expect(within(dialog).getByText(text)).toBeVisible();
    expect(dialog).toHaveTextContent(/41 (Eingabe|input)/);
    expect(dialog).toHaveTextContent(/7 (Ausgabe|output)/);
    expect(dialog).toHaveTextContent("321 ms");
    expect(sent("ai.promptsTest").at(-1)).toMatchObject({ prompt: EIGENER, url: URL_1 });
  });

  // spec: INTEG-170
  // spec: AI-018
  // acceptance: independent
  it("sagt bei fehlender Einwilligung, dass nichts gesendet wurde", async () => {
    outcome = { result: result({ status: "Pending (consent)", input: [], answer: null, sent: false, inputTokens: null, outputTokens: null, durationMs: null }), budget: BUDGET };
    await page(lang, [EIGENER]);
    const dialog = await runTest(lang);
    expect(await within(dialog).findByText(t.noConsent)).toBeVisible();
  });

  // spec: INTEG-190
  // spec: INTEG-170
  // acceptance: independent
  it("sagt bei leerer Test-Eingabe, ob gesendet wird und warum", async () => {
    outcome = { result: result({ empty: { sends: true, byPrompt: true }, input: ["Worum geht es?"] }), budget: BUDGET };
    await page(lang, [EIGENER]);
    expect(await within(await runTest(lang)).findByText(t.emptySent)).toBeVisible();
    cleanup();
    useSession.setState({ ops: {} });
    core.calls.length = 0;
    outcome = { result: result({ status: "Skipped (empty input)", empty: { sends: false, byPrompt: false }, input: [], answer: null, sent: false }), budget: BUDGET };
    await page(lang, [EIGENER]);
    expect(await within(await runTest(lang)).findByText(t.emptySkipped)).toBeVisible();
  });

  // spec: INTEG-190
  // spec: INTEG-165
  // acceptance: independent
  it("stellt leere Eingabe je Anbieter und je Prompt und das Segment je Prompt ein", async () => {
    const p = await page(lang, [EIGENER], { "segments.list": [{ name: "Ratgeber" }] });
    fireEvent.click(within(screen.getByRole("group", { name: t.providers })).getByRole("checkbox", { name: "OpenAI" }));
    expect(p.value("ai.prompt_providers")).toMatchObject({ openai: { send_empty_input: true } });
    openEditor();
    expect(screen.getByRole("button", { name: t.whenEmpty })).toHaveTextContent(t.inherit);
    await choose(t.whenEmpty, t.skip);
    await waitFor(() => expect(p.prompts()[0]).toMatchObject({ sendEmptyInput: "skip" }));
    await choose(t.segment, "Ratgeber");
    await waitFor(() => expect(p.prompts()[0]).toMatchObject({ segment: "Ratgeber" }));
    await choose(t.segment, t.all);
    await waitFor(() => expect(p.prompts()[0]!.segment ?? "").toBe(""));
  });

  // spec: INTEG-175
  // acceptance: independent
  it("legt Modellparameter mit dem gewählten JSON-Typ an", async () => {
    const p = await page(lang, [EIGENER]);
    openEditor();
    fireEvent.click(screen.getByRole("button", { name: t.addParameter }));
    const row = () => screen.getByRole("textbox", { name: t.name }).closest("li")!;
    fireEvent.change(within(row()).getByRole("textbox", { name: t.name }), { target: { value: "temperature" } });
    const value = () => (p.prompts()[0]!.parameters as Json[])[0]!.value;
    fireEvent.click(within(row()).getByRole("button", { name: t.type }));
    expect(within(await screen.findByRole("listbox")).getAllByRole("option").map((o) => o.textContent)).toEqual([...t.types]);
    fireEvent.click(screen.getByRole("option", { name: t.types[1] }));
    fireEvent.change(await within(row()).findByRole("textbox", { name: t.value }), { target: { value: "0.2" } });
    expect(value()).toBe(0.2);
    fireEvent.click(within(row()).getByRole("button", { name: t.type }));
    fireEvent.click(await screen.findByRole("option", { name: "JSON" }));
    fireEvent.change(await within(row()).findByRole("textbox", { name: t.value }), { target: { value: '{"a":[1]}' } });
    expect(value()).toEqual({ a: [1] });
    expect((p.prompts()[0]!.parameters as Json[])[0]!.name).toBe("temperature");
  });

  // spec: INTEG-069
  // acceptance: independent
  it("fügt eine KI-Vorlage für Snippets mit Kommentarblock und Platzhalter als Extraktion ein", async () => {
    await act(async () => { await setLanguage(lang); });
    const onAdd = vi.fn();
    render(<SnippetLibrary taken={[]} disabled={false} onAdd={onAdd} />);
    fireEvent.click(screen.getByRole("button", { name: t.open }));
    const dialog = await screen.findByRole("dialog");
    const ids = [...dialog.querySelectorAll("[data-template]")].map((x) => x.getAttribute("data-template"));
    expect(ids).toEqual(expect.arrayContaining([
      "llm-alt-text-openai", "llm-alt-text-gemini", "llm-sentiment-intent-language-openai", "llm-sentiment-intent-language-gemini", "page-embedding-openai", "page-embedding-gemini", "passage-embeddings",
    ]));
    fireEvent.click(within(dialog.querySelector<HTMLElement>('[data-template="passage-embeddings"]')!).getByRole("button"));
    expect(onAdd).toHaveBeenCalledTimes(1);
    const added = onAdd.mock.calls[0]![0] as { name: string; kind: string; code: string };
    expect(added.kind).toBe("extraction");
    expect(added.name).not.toBe("");
    for (const field of ["Zweck", "Typ", "Anzupassen", "Benötigt", "YOUR_API_KEY"]) expect(added.code).toContain(field);
  });
});
