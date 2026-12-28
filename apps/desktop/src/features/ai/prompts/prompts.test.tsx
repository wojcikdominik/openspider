// Eigene KI-Prompts in der Oberfläche (04 INTEG-162 bis -166, -172, -174): Konfigurationsseite im Entwurf und Bereich am Tab „AI“.
// Fixture: `fixtures/prompts.json` in der Form von `crates/os-app/src/commands/ai_prompts.rs`.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { TabInfo } from "../../../ipc/gen/TabInfo";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { resolvePages } from "../../config/frame/registry";
import { setDetailSelection } from "../../detail/frame/selection";
import { CostEstimateDialog } from "../cost/EstimateDialog";
import { setAiPreview } from "../preview";
import { useAiRunMessage } from "../run";
import LIST from "./fixtures/prompts.json";
import { newPrompt, summary } from "./model";
import { PromptsPage } from "./PromptsPage";
import { PromptsPanel } from "./PromptsPanel";
import { confirmCrawlCosts, hasPrompts, promptsContextEntries } from "./run";

type Json = Record<string, unknown>;
const LUNA = { provider: "openai", model: "gpt-6-luna", endpoint: "responses" };
const CRAWL = { crawlId: "c1", phase: "completed", owner: { kind: "app", pid: 1, live: true, controllable: true } } as unknown as CrawlStatus;
const TAB = { id: "AI", defaultOrder: 1, filters: ["All", "Errors", "Sprache", "Prüfung"].map((id) => ({ id })) } as unknown as TabInfo;
const ANSWER = "Zeile 1\n<b>fett</b><img src=x onerror=alert(1)>";
const TOTALS = { lowMicroUsd: 1, expectedMicroUsd: 2, highMicroUsd: 3 };

let core: MockCore;
const sent = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args as Json);

function estimate(required: boolean) {
  const row = { task: "prompt:sprache", model: "gpt-6-luna", items: 5, cached: 0, estInputTokens: 1, estOutputTokens: 1, ...TOTALS, batchSavingsMicroUsd: null, executable: true, reason: "", requests: 5 };
  return {
    sections: [{ id: "ai", rows: [row], totals: TOTALS }],
    totals: TOTALS,
    budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false },
    thresholdMicroUsd: 1,
    confirmationRequired: required,
  };
}

beforeEach(async () => {
  core = new MockCore();
  const on = (name: string, value: unknown) => core.handlers.set(name, () => value);
  on("ai.promptsList", LIST);
  on("ai.promptsCheck", { prompts: LIST.prompts, placeholders: LIST.placeholders, extractors: LIST.extractors });
  on("ai.settingsGet", { tasks: [{ task: "suggest-title", effectiveModel: LUNA, models: [LUNA, { ...LUNA, model: "text-embedding-4", endpoint: "embeddings" }] }] });
  on("ai.costBudget", { spentMicroUsd: 0, budgetMicroUsd: 1, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 });
  on("ai.runStatus", { running: false, awaitingConfirmation: false, pauses: [] });
  on("ai.consentStatus", { columns: [], rows: [], requests: [], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" });
  on("ai.costEstimate", estimate(false));
  on("ai.promptsRun", { opId: "op-1", labelKey: "op-ai-prompts", cancellable: true });
  setClient(createClient(core.transport("ai-prompts")));
  usePrefs.setState({ loaded: false, dto: null, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await setAiPreview(true);
  useSession.setState({ crawl: CRAWL, ops: {} });
  useTabs.setState({ loaded: true, catalog: [TAB], active: "AI", order: ["AI"], queries: {} });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  useAiRunMessage.setState({ message: null, error: null });
  useSession.setState({ crawl: null, ops: {} });
  setDetailSelection({ urlIds: [] });
  await act(async () => { await setLanguage("en"); });
});

/** Seite mit einem Entwurf, der Änderungen übernimmt. */
function page(prompts: unknown[], extra: Json = {}) {
  let values: Json = { "ai.prompts": prompts, "ai.enabled": true, ...extra };
  const goto = vi.fn();
  const context = (): ConfigContextValue => ({
    draft: { cfg: values, saved: {}, defaultRows: [], issues: [], get: (k: string) => values[k], set: (k: string, v: unknown) => { values = { ...values, [k]: v }; view.rerender(ui()); } },
    runMode: "free",
    goto,
  }) as unknown as ConfigContextValue;
  const ui = () => <ConfigProvider value={context()}><PromptsPage /></ConfigProvider>;
  const view = render(ui());
  return { goto, prompts: () => values["ai.prompts"] as Json[], value: (k: string) => values[k] };
}
const SPRACHE = { id: "sprache", name: "Sprache", provider: "openai", category: "chat", model: "gpt-6-luna", input: { type: "pageText" }, prompt: "Welche Sprache?", version: "1.0.0" };

describe("Konfigurationsseite", () => {
  // spec: INTEG-162
  // spec: AI-011
  // spec: AI-006
  it("belegt nie ein Modell in Ollamas Cloud vor und nennt ein eingestelltes", async () => {
    const local = { provider: "ollama", model: "lokal", endpoint: "chat-completions" };
    const cloud = { ...local, model: "a-cloud", cloud: true };
    core.handlers.set("ai.settingsGet", () => ({ tasks: [{ task: "suggest-title", effectiveModel: cloud, models: [cloud, local] }] }));
    const p = page([{ ...SPRACHE, provider: "ollama", model: "a-cloud" }]);
    const add = screen.getByRole("button", { name: "Add prompt" });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: /^Sprache/ }));
    expect(await screen.findByText(/runs in Ollama’s cloud/)).toBeVisible();
    fireEvent.click(add);
    await waitFor(() => expect(p.prompts()).toHaveLength(2));
    expect(p.prompts()[1].model).toBe("");
  });

  // spec: INTEG-162
  it("steht nur mit Schalter KI im Konfigurationsdialog", () => {
    expect(resolvePages(undefined, true).map((p) => p.id)).toContain("ai-prompts");
    expect(resolvePages(undefined, false).map((p) => p.id)).not.toContain("ai-prompts");
  });

  // spec: INTEG-162
  it("legt einen Prompt mit eigener Kennung an, schaltet die KI-Aufgaben ein und erhält unbekannte Felder", async () => {
    const p = page([SPRACHE], { "ai.enabled": false });
    const add = screen.getByRole("button", { name: "Add prompt" });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    expect(p.prompts()[1]).toMatchObject({ id: "prompt-1", provider: "openai", model: "gpt-6-luna", category: "chat", input: { type: "pageText" } });
    expect(p.value("ai.enabled")).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: /^Sprache/ }));
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Language" } });
    expect(p.prompts()[0]).toEqual({ ...SPRACHE, name: "Language" });
  });

  // spec: INTEG-162
  it("nimmt den 101. Prompt nicht an", async () => {
    const all = Array.from({ length: 100 }, (_, i) => ({ ...SPRACHE, id: `p${i}` }));
    page(all);
    expect(await screen.findByText("You cannot have more than 100 prompts.")).toBeVisible();
    await waitFor(() => expect(sent("ai.promptsList")).toHaveLength(1));
    expect(screen.getByRole("button", { name: "Add prompt" })).toBeDisabled();
  });

  // spec: INTEG-162
  it("warnt bei Eingaben aus nicht gespeichertem HTML mit Direktlink zur Einstellung", async () => {
    const p = page([SPRACHE]);
    expect(await screen.findByText("Note")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: /^Sprache/ }));
    fireEvent.click(screen.getByRole("button", { name: "Go to setting" }));
    expect(p.goto).toHaveBeenCalledWith("extraction.store_html");
    // Geprüft wird der Entwurf, nicht das gespeicherte Profil.
    expect(sent("ai.promptsCheck")[0]).toMatchObject({ prompts: [SPRACHE], config: { "ai.enabled": true } });
  });

  // spec: INTEG-166
  it("bietet je Anbieter genau dessen Kategorien an", async () => {
    page([SPRACHE]);
    await waitFor(() => expect(screen.getByRole("button", { name: "Add prompt" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: /^Sprache/ }));
    const options = async (label: RegExp) => {
      fireEvent.click(screen.getByRole("button", { name: label }));
      const names = within(await screen.findByRole("listbox")).getAllByRole("option").map((o) => o.textContent);
      return names;
    };
    expect(await options(/Task/)).toEqual(["Write text", "Calculate a vector (embeddings)", "Check content (moderation)"]);
    fireEvent.click(screen.getByRole("option", { name: "Write text" }));
    expect(await options(/Provider/)).toEqual(["Anthropic", "Eigener Server", "OpenAI"]);
    fireEvent.click(screen.getByRole("option", { name: "Anthropic" }));
    expect(await options(/Task/)).toEqual(["Write text"]);
  });

  // spec: INTEG-163
  // spec: INTEG-166
  it("zeigt Bild-Eingabe und entfallene Kategorie als noch nicht verfügbar", async () => {
    page([{ ...SPRACHE, input: { type: "image" }, category: "imageGeneration" }]);
    fireEvent.click(await screen.findByRole("button", { name: /^Sprache/ }));
    expect(screen.getByRole("button", { name: /What the AI gets/ })).toHaveTextContent("Image (not available yet)");
    expect(screen.getByRole("button", { name: /Task/ })).toHaveTextContent("imageGeneration (not available yet)");
  });

  // spec: INTEG-187
  it("stellt die Dimension von Embeddings ein, nennt den Parameter wie der Anbieter und entfernt ihn wieder", async () => {
    const keep = { name: "x", value: 1 };
    const p = page([{ ...SPRACHE, category: "embeddings", parameters: [keep] }]);
    fireEvent.click(await screen.findByRole("button", { name: /^Sprache/ }));
    const field = () => screen.getByRole("textbox", { name: "Dimensions" });
    fireEvent.change(field(), { target: { value: "256" } });
    expect(p.prompts()[0]!.parameters).toEqual([keep, { name: "dimensions", value: 256 }]);
    expect(field()).toHaveValue("256");
    fireEvent.change(field(), { target: { value: "abc" } });
    expect(field()).toHaveValue("256");
    fireEvent.change(field(), { target: { value: "" } });
    expect(p.prompts()[0]!.parameters).toEqual([keep]);
    cleanup();
    const gemini = page([{ ...SPRACHE, provider: "gemini", category: "embeddings" }]);
    fireEvent.click(await screen.findByRole("button", { name: /^Sprache/ }));
    fireEvent.change(field(), { target: { value: "768" } });
    expect(gemini.prompts()[0]!.parameters).toEqual([{ name: "outputDimensionality", value: 768 }]);
    cleanup();
    page([SPRACHE]);
    fireEvent.click(await screen.findByRole("button", { name: /^Sprache/ }));
    expect(screen.queryByRole("textbox", { name: "Dimensions" })).toBeNull();
  });

  // spec: INTEG-163
  // spec: AI-026
  it("bietet Bilder nur für Prompts an, die Text schreiben, und sagt, wann sie laufen", async () => {
    const p = page([SPRACHE]);
    fireEvent.click(await screen.findByRole("button", { name: /^Sprache/ }));
    fireEvent.click(screen.getByRole("button", { name: /What the AI gets/ }));
    fireEvent.click(await screen.findByRole("option", { name: "Image" }));
    await waitFor(() => expect(p.prompts()[0]).toMatchObject({ input: { type: "image" } }));
    expect(screen.getByRole("button", { name: /What the AI gets/ })).not.toHaveTextContent("not available");
    expect(screen.getByText(/once per image instead of once per page/)).toBeVisible();
    cleanup();
    page([{ ...SPRACHE, category: "embeddings" }]);
    fireEvent.click(await screen.findByRole("button", { name: /^Sprache/ }));
    fireEvent.click(screen.getByRole("button", { name: /What the AI gets/ }));
    await screen.findByRole("option", { name: "Page text" });
    expect(screen.queryByRole("option", { name: "Image" })).toBeNull();
  });

  // spec: INTEG-164
  it("fügt einen Platzhalter an der Schreibmarke ein und markiert unbekannte", async () => {
    const issue = { code: "unknownPlaceholder", field: "prompt", value: "foo", blocking: true, de: "Unbekannter Platzhalter: {{foo}}", en: "Unknown placeholder: {{foo}}" };
    core.handlers.set("ai.promptsCheck", () => ({ prompts: [{ ...LIST.prompts[0], issues: [issue] }], placeholders: LIST.placeholders, extractors: [] }));
    const p = page([{ ...SPRACHE, prompt: "Titel:  {{foo}}" }]);
    expect(await screen.findByText("Does not run")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: /^Sprache/ }));
    const area = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Prompt" });
    expect(area).toHaveAttribute("aria-invalid", "true");
    expect(area).toHaveAccessibleDescription(/Unknown placeholder: \{\{foo\}\}/);
    area.setSelectionRange(7, 7);
    fireEvent.click(screen.getByRole("button", { name: /Insert placeholder/ }));
    fireEvent.click(await screen.findByRole("option", { name: "{{title}}" }));
    expect(p.prompts()[0]!.prompt).toBe("Titel: {{title}} {{foo}}");
  });

  // spec: INTEG-172
  it("begrenzt den Seiteninhalt ab Werk auf 5.000 Zeichen", async () => {
    const p = page([SPRACHE]);
    await waitFor(() => expect(screen.getByRole("button", { name: "Add prompt" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: /^Sprache/ }));
    fireEvent.click(screen.getByText("Advanced"));
    const chars = screen.getByRole("textbox", { name: "Maximum characters" });
    expect(chars).toHaveValue("5000");
    fireEvent.change(chars, { target: { value: "200" } });
    expect(p.prompts()[0]).toMatchObject({ limitContent: true, maxContentChars: 200 });
    fireEvent.click(screen.getByRole("checkbox", { name: "Limit page content" }));
    expect(p.prompts()[0]).toMatchObject({ limitContent: false });
  });

  // spec: INTEG-162
  it("ordnet um und entfernt", async () => {
    const p = page([SPRACHE, { ...SPRACHE, id: "b", name: "B" }]);
    fireEvent.click(await screen.findByRole("button", { name: "Move Sprache down" }));
    expect(p.prompts().map((x) => x.id)).toEqual(["b", "sprache"]);
    fireEvent.click(screen.getAllByRole("button", { name: /^Remove/ })[0]!);
    expect(p.prompts().map((x) => x.id)).toEqual(["sprache"]);
  });
});

describe("Erweiterte Angaben", () => {
  const openMore = async () => {
    fireEvent.click(await screen.findByRole("button", { name: /^Sprache/ }));
    if (!screen.queryByRole("button", { name: "Add parameter" })) fireEvent.click(screen.getByText("Advanced"));
  };
  const choose = async (label: string | RegExp, option: string) => {
    fireEvent.click(screen.getByRole("button", { name: label }));
    fireEvent.click(await screen.findByRole("option", { name: option }));
  };

  // spec: INTEG-190
  // spec: INTEG-164
  it("stellt leere Eingaben je Prompt und je Anbieter ein", async () => {
    const p = page([SPRACHE, { ...SPRACHE, id: "g", provider: "gemini" }]);
    await openMore();
    expect(screen.getByRole("button", { name: /When the input is empty/ })).toHaveTextContent("Same as provider");
    await choose(/When the input is empty/, "Do not send");
    expect(p.prompts()[0]).toEqual({ ...SPRACHE, sendEmptyInput: "skip" });
    const group = screen.getByRole("group", { name: "Send prompts even when the input is empty" });
    const boxes = within(group).getAllByRole("checkbox");
    expect(boxes).toHaveLength(2);
    for (const box of boxes) expect(box).not.toBeChecked();
    fireEvent.click(boxes[1]!);
    expect(p.value("ai.prompt_providers")).toEqual({ openai: { send_empty_input: true } });
  });

  // spec: INTEG-165
  it("beschränkt einen Prompt auf ein Segment des Profils", async () => {
    const p = page([SPRACHE], { "segments.list": [{ name: "Bilder ohne Alt-Text" }] });
    await openMore();
    expect(screen.getByRole("button", { name: /Segment/ })).toHaveTextContent("All pages");
    await choose(/Segment/, "Bilder ohne Alt-Text");
    expect(p.prompts()[0]).toEqual({ ...SPRACHE, segment: "Bilder ohne Alt-Text" });
    expect(screen.getByText(/runs only after the crawl/)).toBeInTheDocument();
    await choose(/Segment/, "All pages");
    expect(p.prompts()[0]).toEqual(SPRACHE);
  });

  // spec: INTEG-175
  it("speichert Parameter mit Name, Typ und Wert", async () => {
    const p = page([SPRACHE]);
    await openMore();
    fireEvent.click(screen.getByRole("button", { name: "Add parameter" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Parameter name" }), { target: { value: "temperature" } });
    await choose(/^Type|Type$/, "Number");
    const value = () => screen.getByRole("textbox", { name: "Value" });
    const saved = () => (p.prompts()[0]!.parameters as Json[])[0];
    fireEvent.change(value(), { target: { value: "0." } });
    expect(value()).toHaveValue("0.");
    expect(saved()).toEqual({ name: "temperature", value: null });
    fireEvent.change(value(), { target: { value: "0.2" } });
    expect(saved()).toEqual({ name: "temperature", value: 0.2 });
    await choose(/^Type|Type$/, "JSON");
    fireEvent.change(value(), { target: { value: '{"effort": "low"}' } });
    expect(saved()).toEqual({ name: "temperature", value: { effort: "low" } });
    await choose(/^Type|Type$/, "Boolean");
    expect(saved()).toEqual({ name: "temperature", value: true });
    fireEvent.click(screen.getByRole("button", { name: "Remove temperature" }));
    expect(p.prompts()[0]!.parameters).toEqual([]);
  });

  // spec: INTEG-169
  // spec: INTEG-190
  it("übernimmt Anbieter-Einstellungen aus einer Bibliotheksdatei und gibt sie beim Export mit", async () => {
    core.handlers.set("ai.promptsLibrary", (args) => {
      const { op } = args as Json;
      if (op === "import") return { added: 1, known: 0, providers: { openai: { providerSendEmptyInput: true } } };
      if (op === "export") return { text: "{}", path: null, prompts: 1 };
      return { system: [], user: [SPRACHE] };
    });
    const p = page([SPRACHE]);
    await waitFor(() => expect(screen.getByRole("button", { name: "Add prompt" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Add from library…" }));
    fireEvent.click(await screen.findByRole("tab", { name: "User" }));
    fireEvent.click(screen.getByText("Import and export"));
    fireEvent.change(screen.getByRole("textbox", { name: /Or paste/ }), { target: { value: "{}" } });
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    fireEvent.click(await screen.findByRole("button", { name: "Apply settings" }));
    expect(p.value("ai.prompt_providers")).toEqual({ openai: { send_empty_input: true } });
    fireEvent.click(screen.getByRole("button", { name: "Export…" }));
    await waitFor(() => expect(sent("ai.promptsLibrary").at(-1)).toMatchObject({ op: "export", providers: { openai: { providerSendEmptyInput: true } } }));
  });
});

describe("Bereich am Tab AI", () => {
  // spec: INTEG-174
  it("zeigt den Stand je Prompt und springt in dessen Filter", async () => {
    render(<PromptsPanel />);
    const list = await screen.findByRole("list", { name: "AI prompts" });
    const [first, second, third] = within(list).getAllByRole("listitem");
    expect(first).toHaveTextContent("3 done · 1 failed · 1 skipped");
    expect(second).toHaveTextContent("Not run yet");
    expect(third).toHaveTextContent("Images as input are not supported yet");
    fireEvent.click(within(first!).getByRole("button", { name: "Sprache" }));
    expect(useTabs.getState().queries.AI?.filter).toBe("Sprache");
  });

  // spec: INTEG-174
  it("zeigt Antworten nur als Text", async () => {
    core.handlers.set("view.open", () => ({ viewId: "v", version: 1, total: 1, columns: [] }));
    core.handlers.set("view.close", () => null);
    core.handlers.set("view.locate", () => 0);
    core.handlers.set("view.rows", () => ({ version: 1, columns: ["Sprache", "Sprache Status", "Prüfung", "Prüfung Status"], cells: [[ANSWER, "Success", true, "Success"]], ids: [1] }));
    setDetailSelection({ urlIds: [1], focus: 1, topTab: "AI" });
    const { container } = render(<PromptsPanel />);
    await waitFor(() => expect(container.querySelector(".os-ai-prompts-answer")?.textContent).toBe(ANSWER));
    expect(container.querySelector("article img, article b")).toBeNull();
    expect(container.querySelector('[data-answer="pruefung"]')).toHaveTextContent("Flagged");
  });

  // spec: INTEG-162
  // spec: AI-012
  it("startet über Einwilligung und Voranschlag; der Voranschlag nennt den Namen des Prompts", async () => {
    core.handlers.set("ai.costEstimate", () => estimate(true));
    render(<><PromptsPanel /><CostEstimateDialog /></>);
    fireEvent.click(await screen.findByRole("button", { name: "Run prompts" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("cell", { name: "Sprache" })).toBeVisible();
    expect(sent("ai.promptsRun")).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "Start" }));
    await waitFor(() => expect(sent("ai.promptsRun")).toHaveLength(1));
    expect(sent("ai.promptsRun")[0]).toMatchObject({ tasks: ["prompt"], selection: "open", confirmed: true });
    expect(sent("ai.costEstimate")[0]).toMatchObject({ tasks: ["prompt"] });
  });

  // spec: INTEG-172
  it("fordert Fehlgeschlagene aus Bereich und Kontextmenü neu an", async () => {
    render(<PromptsPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Request failed ones again" }));
    await waitFor(() => expect(sent("ai.promptsRun")).toHaveLength(1));
    const [entry] = promptsContextEntries();
    expect(entry).toMatchObject({ label: "AI → Request failed ones again", isDisabled: false });
    entry!.onAction!();
    await waitFor(() => expect(sent("ai.promptsRun")).toHaveLength(2));
    for (const args of sent("ai.promptsRun")) expect(args).toMatchObject({ tasks: ["prompt"], selection: "failed" });
  });

  // spec: INTEG-162
  it("meldet auf Deutsch, wenn kein Prompt bereit ist", async () => {
    await act(async () => { await setLanguage("de"); });
    core.handlers.set("ai.promptsRun", () => { throw new IpcError(localError("InvalidInput", "err-ai-prompts-none")); });
    render(<PromptsPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Prompts ausführen" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Kein Prompt ist bereit.");
  });

  // spec: AI-012
  it("Bestätigung während des Crawls zeigt die Kosten von Prompts und Fragen, auch unter der Schwelle", async () => {
    core.handlers.set("config.get", () => ({ config: { ai: { active_questions: ["page-type"] } } }));
    render(<CostEstimateDialog />);
    const confirmed = confirmCrawlCosts();
    const dialog = await screen.findByRole("dialog");
    expect(sent("ai.costEstimate")[0]).toMatchObject({ tasks: ["prompt", "page-type"] });
    expect(sent("ai.promptsRun")).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "Start" }));
    await act(async () => confirmed);
    expect(sent("ai.promptsRun")[0]).toMatchObject({ tasks: [], confirmed: true });
  });
});

describe("Modell", () => {
  // spec: INTEG-162
  it("vergibt freie Kennungen und zählt Stände", () => {
    expect(newPrompt([{ id: "prompt-1" }, { id: "x" }], "openai", "").id).toBe("prompt-2");
    const statuses = { Success: 1, "Success (cached)": 2, Refusal: 1, "Error: 400 x": 1, "Quota exceeded": 1, "Budget exceeded": 1, "Pending (consent)": 4, "Skipped (scope)": 5 };
    expect(summary(statuses)).toEqual({ done: 3, refused: 1, failed: 3, open: 4, skipped: 5 });
    expect([hasPrompts({ ai: { prompts: [{ enabled: false }] } }), hasPrompts({ ai: { prompts: [{}] } }), hasPrompts(null)]).toEqual([false, true, false]);
  });
});
