// Embeddings in der Oberfläche (04 INTEG-180 bis INTEG-185, INTEG-188; UI-044, UI-072; OUT-025).
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import { Duplicates } from "../../detail/duplicates/Duplicates";
import { callsOf, lang, selection, settle, setup, teardown } from "../../detail/rendered/testing";
import { searchCsv, SemanticSearch } from "../../sidebar/semantic-search/SemanticSearch";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { EmbeddingsSettings, missingText, parseThreshold } from "./EmbeddingsSettings";
import { SemanticBar } from "./SemanticBar";
import { statusSummary } from "./api";

vi.mock("../../../app/windows", () => ({ openSettingsWindow: vi.fn().mockResolvedValue(undefined) }));
vi.mock("../consent/ConsentDialog", () => ({ requestConsent: vi.fn().mockResolvedValue(true) }));

const SMALL = { promptId: "system:page-embedding", promptVersion: "1", provider: "openai", model: "text-embedding-3-small", dimensions: 1536, vectors: 10, selected: true };
const LOCAL = { ...SMALL, provider: "ollama", model: "nomic", dimensions: 768, selected: false };
const READY = { enabled: true, missing: null as string | null, sets: [SMALL, LOCAL], statuses: { Success: 10 } as Record<string, number>, similarState: "ready", relevanceState: "ready", addressChanged: false, approximateAbove: null as number | null, minScore: 0.5 };

let ctx: ReturnType<typeof setup>;
let status: typeof READY;
beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  ctx = setup();
  status = structuredClone(READY);
  ctx.core.handlers.set("ai.semanticStatus", () => status);
  usePrefs.setState({ dto: { aiApp: { previewEnabled: true } } as never });
  useSession.setState({ crawl: { crawlId: "c1", phase: "completed", owner: { controllable: true } } as never });
  await lang("en");
});
afterEach(async () => { cleanup(); usePrefs.setState({ dto: null }); await teardown(); vi.useRealTimers(); });

describe("semantic search panel", () => {
  // spec: INTEG-185, UI-072, OUT-025
  it("searches with the default minimum, shows scores with three decimals and exports the shown list", async () => {
    const hits = [{ urlId: 1, address: "https://site.test/a", title: "A", score: 0.9712345 }, { urlId: 2, address: "https://site.test/b", title: null, score: 0.5 }];
    ctx.core.handlers.set("ai.semanticSearch", () => ({ hits, total: 2, searched: 10, model: "openai/text-embedding-3-small", costMicroUsd: 1 }));
    render(<SemanticSearch />); await settle(50);
    expect(screen.getByRole("textbox", { name: "Minimum score" })).toHaveValue("0.5");
    expect(screen.getByRole("button", { name: "Export table" })).toBeDisabled();
    fireEvent.change(screen.getByRole("textbox", { name: "Search query" }), { target: { value: "shoes" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" })); await settle(50);
    expect(callsOf(ctx.core, "ai.semanticSearch")).toEqual([{ view: "query", query: "shoes", minScore: 0.5, confirmed: false }]);
    const rows = within(screen.getByRole("table")).getAllByRole("row").slice(1);
    expect(rows.map(r => within(r).getAllByRole("cell").map(c => c.textContent))).toEqual([["https://site.test/a", "0.971", "A"], ["https://site.test/b", "0.500", ""]]);
    expect(screen.getByRole("button", { name: "Export table" })).toBeEnabled();
    expect(searchCsv({ view: "query", query: '=1+"x"', result: { hits, total: 2, searched: 10, model: "m", costMicroUsd: 0 } }).split("\r\n").slice(0, 2))
      .toEqual(["Query,Rank,Address,Score,Embedding Model", `"'=1+""x""",1,https://site.test/a,0.9712345,m`]);
  });
  // spec: AI-012
  it("asks once more when the query costs more than the threshold", async () => {
    let calls = 0;
    ctx.core.handlers.set("ai.semanticSearch", (args) => {
      calls++;
      if (!(args as { confirmed: boolean }).confirmed) throw { code: "InvalidInput", messageKey: "err-embeddings-confirm", args: { costMicroUsd: 2500 }, detail: null };
      return { hits: [], total: 0, searched: 10, model: "m", costMicroUsd: 2500 };
    });
    render(<SemanticSearch />); await settle(50);
    fireEvent.change(screen.getByRole("textbox", { name: "Search query" }), { target: { value: "shoes" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" })); await settle(50);
    expect(screen.getByRole("alert")).toHaveTextContent("0.0025 USD");
    fireEvent.click(screen.getByRole("button", { name: "Search anyway" })); await settle(50);
    expect(calls).toBe(2);
    expect(screen.getByText("No page reaches the minimum score.")).toBeInTheDocument();
  });
  // spec: AI-013
  it("asks without an amount when the price is unknown", async () => {
    ctx.core.handlers.set("ai.semanticSearch", () => { throw { code: "InvalidInput", messageKey: "err-embeddings-confirm", args: { costMicroUsd: null }, detail: null }; });
    render(<SemanticSearch />); await settle(50);
    fireEvent.change(screen.getByRole("textbox", { name: "Search query" }), { target: { value: "shoes" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" })); await settle(50);
    expect(screen.getByRole("alert")).toHaveTextContent("The price of this search is unknown.");
  });
  // spec: INTEG-180, UI-016
  it("explains the steps instead of an empty list while there are no vectors", async () => {
    status = { ...status, missing: "embeddings.vectors", sets: [] };
    render(<SemanticSearch />); await settle(50);
    expect(document.querySelector('[data-empty-state="API_NOT_CONNECTED(embeddings)"]')).not.toBeNull();
    expect(screen.getAllByRole("listitem")).toHaveLength(3);
    expect(screen.getByRole("button", { name: "Compute embeddings" })).toBeEnabled();
  });
});

describe("bar of the Content tab", () => {
  // spec: INTEG-188
  it("switches the embedding set without starting a run", async () => {
    ctx.core.handlers.set("ai.semanticSelect", () => ({ opId: "op-9", labelKey: "op-analysis", cancellable: true }));
    useTabs.setState({ active: "Content" });
    render(<SemanticBar />); await settle(50);
    fireEvent.change(screen.getByRole("combobox", { name: "Embedding set" }), { target: { value: "system:page-embedding|1|ollama|nomic|768" } }); await settle(50);
    expect(callsOf(ctx.core, "ai.semanticSelect")).toEqual([LOCAL]);
    expect(callsOf(ctx.core, "ai.semanticRun")).toEqual([]);
  });
  // spec: INTEG-180, INTEG-181
  it("names an approximation and a changed endpoint address", async () => {
    status = { ...status, approximateAbove: 100_000 };
    useTabs.setState({ active: "Content" });
    const first = render(<SemanticBar />); await settle(50);
    expect(screen.getByText("Approximation above 100,000 pages")).toBeInTheDocument();
    first.unmount();
    status = { ...status, approximateAbove: null, addressChanged: true };
    await lang("de");
    render(<SemanticBar />); await settle(50);
    expect(screen.queryByText(/Näherung/)).toBeNull();
    expect(screen.getByRole("status")).toHaveTextContent("Die Adresse des Endpunkts hat sich geändert");
  });
  // spec: AI-020
  it("names the most common reason for pages without a vector and offers to request them again", async () => {
    status = { ...status, statuses: { Success: 7, "Error: 400 too long": 2, "Budget exceeded": 1, "Skipped (scope)": 4 } };
    useTabs.setState({ active: "Content" });
    render(<SemanticBar />); await settle(50);
    expect(screen.getByRole("status")).toHaveTextContent("3 pages have no vector. Most common reason: Error: 400 too long");
    expect(screen.getByRole("button", { name: "Request failed pages again (3)" })).toBeEnabled();
    expect(statusSummary({ "Pending (consent)": 2, Success: 1 })).toEqual({ failed: 0, open: 2, reason: null });
  });
  // spec: INTEG-180
  it.each([
    ["en", ["No request", "Some pages still have no embeddings: 2 pages not sent; results could not be saved. Start “Compute embeddings” again."]],
    ["de", ["Keine Anfrage", "Einige Seiten haben noch keine Embeddings: 2 Seiten nicht gesendet; Ergebnisse nicht gespeichert. Starte „Embeddings berechnen“ erneut."]],
  ] as const)("shows notices and pages that stayed without a result after a run (%s)", async (language, shown) => {
    await lang(language);
    const op = { opId: "op-5", labelKey: "op-ai-embeddings", done: 0, state: "done" };
    const saved = { de: "Ergebnisse nicht gespeichert", en: "results could not be saved", detail: "SQLite-Fehler: database is locked" };
    const result = { notices: [{ de: "Keine Anfrage", en: "No request" }], commitErrors: [{ de: "2 Seiten nicht gesendet", en: "2 pages not sent", detail: null }, saved, saved] };
    useSession.setState({ ops: { "op-5": { ...op, result } } as never });
    useTabs.setState({ active: "Content" });
    render(<SemanticBar />); await settle(50);
    expect(screen.getAllByRole("alert").map((e) => e.textContent)).toEqual(shown);
    act(() => useSession.setState({ ops: { "op-5": { ...op, state: "running" } } as never }));
    expect(screen.queryByRole("alert")).toBeNull();
    useSession.setState({ ops: {} });
  });
});

describe("duplicate details, semantic", () => {
  // spec: UI-044, INTEG-183
  it("lists partners in the order of the core, names the cap and shows the sent text of both pages without a diff", async () => {
    ctx.options.config = { embeddings: { enabled: true } };
    useSession.setState({ analysis: { running: false, steps: [{ step: "embeddings", state: "done", stale: false }] } as never });
    const partners = [{ urlId: 2, address: "https://site.test/b", similarity: 0.97 }, { urlId: 3, address: "https://site.test/a", similarity: 0.9650001 }];
    ctx.core.handlers.set("detail.duplicates", (args) => (args as { urlId: number }).urlId === 1
      ? { total: 2, partners, text: "Text one", similarTotal: 150, truncatedChars: 5000 }
      : { total: 0, partners: [], text: "Text two" });
    render(<Duplicates selection={{ ...selection, urlIds: [1], focus: 1 }} actions={ctx.actions} {...{ rendering: true, htmlStored: true, storeUncrawlable: false, positions: [], listMode: false }} />); await settle(400);
    fireEvent.click(screen.getByRole("radio", { name: "Semantic" })); await settle(400);
    const rows = within(screen.getByRole("grid")).getAllByRole("row").slice(1);
    expect(rows.map(r => within(r).getAllByRole("gridcell").map(c => c.textContent))).toEqual([["https://site.test/b", "0.970"], ["https://site.test/a", "0.965"]]);
    expect(screen.getByText("2 of 150, most similar first")).toBeInTheDocument();
    fireEvent.click(rows[0]!); await settle(400);
    expect([...document.querySelectorAll("[data-dup-sent-text]")].map(e => e.textContent)).toEqual(["Text one", "Text two"]);
    expect(screen.getByText("Shortened to 5,000 characters for the model")).toBeInTheDocument();
    expect(document.querySelectorAll("del, ins")).toHaveLength(0);
  });
});

describe("settings", () => {
  function draftContext(values: Record<string, unknown>) {
    const set = vi.fn((path: string, v: unknown) => { values[path] = v; });
    const draft = { get: (path: string) => values[path], set, issues: [], saved: {}, defaultRows: [], cfg: {}, validatedConfig: {} };
    return { value: { draft, runMode: null } as unknown as ConfigContextValue, set };
  }
  // spec: INTEG-181, INTEG-182
  it("rejects thresholds outside the range with a message and keeps the old value", () => {
    const c = draftContext({ "embeddings.enabled": true, "embeddings.similarity_threshold": 0.95, "embeddings.low_relevance_threshold": 0.4 });
    render(<ConfigProvider value={c.value}><EmbeddingsSettings /></ConfigProvider>);
    const field = screen.getByRole("textbox", { name: "Semantic similarity threshold" });
    fireEvent.change(field, { target: { value: "0.49" } });
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(c.set).not.toHaveBeenCalled();
    fireEvent.change(field, { target: { value: "0,9" } });
    expect(c.set).toHaveBeenLastCalledWith("embeddings.similarity_threshold", 0.9);
    expect([parseThreshold("1", 0.5, 1), parseThreshold("1.01", 0.5, 1), parseThreshold("abc", 0, 1), parseThreshold("", 0, 1)]).toEqual([1, null, null, null]);
  });
  // spec: INTEG-180
  it("warns about missing page texts and turns the setting on", async () => {
    const c = draftContext({ "embeddings.enabled": true, "ai.store_inputs": false, "rendering.mode": "text" });
    render(<ConfigProvider value={c.value}><EmbeddingsSettings /></ConfigProvider>);
    expect(screen.getByRole("alert")).toHaveTextContent("Embeddings need: Store raw HTML or Store AI inputs");
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Turn on storing raw HTML" })); });
    expect(c.set).toHaveBeenLastCalledWith("extraction.store_html", true);
    const of = (v: Record<string, unknown>) => missingText((p) => v[p]);
    expect(of({})).toBeNull();
    expect(of({ "ai.store_inputs": false, "extraction.store_html": true })).toBeNull();
    expect(of({ "ai.store_inputs": false, "rendering.mode": "javascript", "extraction.store_html": true })).toBe("rendered");
    expect(of({ "ai.store_inputs": false, "rendering.mode": "javascript" })).toBe("both");
  });
});
