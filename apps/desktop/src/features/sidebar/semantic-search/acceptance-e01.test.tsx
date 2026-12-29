// Unabhängige Abnahme E01, Oberfläche der semantischen Suche: nur aus der Spec abgeleitet (04 INTEG-180, INTEG-185, INTEG-188;
// 05 UI-072; 06 OUT-016, OUT-025; 08 AI-012, AI-018). Fixture: MockCore mit Antworten in der Form der Commands `ai.semantic*`.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError } from "../../../ipc/errors";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { setAiPreview } from "../../ai/preview";
import { SemanticSearch, searchCsv } from "./SemanticSearch";

type Json = Record<string, unknown>;
const HTML_TITLE = "<img src=x onerror=\"window.__e01=1\"><b>Fett</b>";
const HTML_ADDRESS = "https://e.test/<script>window.__e01=1</script>";
const hit = (urlId: number, address: string, score: number, title: string | null = null) => ({ urlId, address, score, title });
const HITS = [hit(3, "https://e.test/c", 0.98765432, HTML_TITLE), hit(1, HTML_ADDRESS, 0.7, "A"), hit(2, "https://e.test/b", 0.5)];
const set = (provider: string, selected: boolean) => ({ promptId: "system:page-embedding", promptVersion: "1", provider, model: "e", dimensions: 12, vectors: 3, selected });

let core: MockCore;
let status: Json;
const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);

beforeEach(async () => {
  core = new MockCore();
  status = { enabled: true, missing: null, sets: [set("openai", true), set("custom:test", false)], statuses: { Success: 3 }, similarState: "ready", relevanceState: "ready", addressChanged: false, approximateAbove: null, minScore: 0.5 };
  core.handlers.set("ai.semanticStatus", () => status);
  core.handlers.set("ai.consentStatus", () => ({ requests: [], columns: [], rows: [] }));
  core.handlers.set("ai.semanticSearch", () => ({ hits: HITS, total: 7, searched: 9, model: "openai/e", costMicroUsd: 1 }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => { await setAiPreview(true); await setLanguage("de"); });
  useSession.setState({ crawl: { crawlId: "e01", phase: "completed", mode: "spider", crawled: 3, queued: 0, discovered: 3, percent: 100, owner: { kind: "app", pid: null, live: false, controllable: true } } as unknown as CrawlStatus });
});
afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null });
  setClient(null);
  await act(async () => { await setLanguage("en"); });
});

async function ask(query: string, label = "Suchanfrage", button = "Suchen") {
  const field = await screen.findByRole("textbox", { name: label });
  fireEvent.change(field, { target: { value: query } });
  fireEvent.click(screen.getByRole("button", { name: button }));
}

describe("Semantische Suche", () => {
  // spec: UI-072
  // spec: INTEG-185
  // acceptance: independent
  it.each([["de", "Suchanfrage", "Mindestscore", "Suchen", "0,5", "0,988"], ["en", null, null, null, "0.5", "0.988"]] as const)(
    "%s: Mindestscore 0,5 vorbelegt, Reihenfolge des Kerns, drei Nachkommastellen, Spalten Address, Score, Title 1", async (lang, query, min, button, preset, score) => {
      await act(async () => { await setLanguage(lang); });
      render(<SemanticSearch />);
      const [q, m] = await waitFor(() => {
        const boxes = screen.getAllByRole<HTMLInputElement>("textbox");
        expect(boxes).toHaveLength(2);
        return boxes as [HTMLInputElement, HTMLInputElement];
      });
      if (query) { expect(q).toHaveAccessibleName(query); expect(m).toHaveAccessibleName(min!); }
      expect(m.value).toBe(preset);
      fireEvent.change(q, { target: { value: "Laufschuhe" } });
      const go = button ? screen.getByRole("button", { name: button }) : q.form!.querySelector("button")!;
      fireEvent.click(go);
      const table = await screen.findByRole("table");
      expect(within(table).getAllByRole("columnheader").map((h) => h.textContent)).toEqual(["Address", "Score", "Title 1"]);
      const rows = within(table).getAllByRole("row").slice(1).map((r) => within(r).getAllByRole("cell").map((c) => c.textContent));
      expect(rows.map((r) => r[0])).toEqual(HITS.map((h) => h.address));
      expect(rows[0]![1]).toBe(score);
      expect(calls("ai.semanticSearch")).toHaveLength(1);
      expect(calls("ai.semanticSearch")[0]!.args).toMatchObject({ view: "query", query: "Laufschuhe", minScore: 0.5 });
    });

  // spec: UI-072
  // acceptance: independent
  it("zeigt Adressen und Titel der Website als Text, nie als HTML", async () => {
    render(<SemanticSearch />);
    await ask("x");
    const table = await screen.findByRole("table");
    expect(table.textContent).toContain(HTML_TITLE);
    expect(table.textContent).toContain(HTML_ADDRESS);
    expect(table.querySelector("img, b, script")).toBeNull();
    expect((window as unknown as { __e01?: number }).__e01).toBeUndefined();
  });

  // spec: INTEG-185
  // acceptance: independent
  it("lehnt einen Mindestscore außerhalb von 0 bis 1 ab und sendet nichts", async () => {
    render(<SemanticSearch />);
    fireEvent.change(await screen.findByRole("textbox", { name: "Mindestscore" }), { target: { value: "1,5" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Suchanfrage" }), { target: { value: "x" } });
    expect(screen.getByRole("alert")).toBeVisible();
    expect(screen.getByRole("button", { name: "Suchen" })).toBeDisabled();
    fireEvent.submit(screen.getByRole<HTMLInputElement>("textbox", { name: "Suchanfrage" }).form!);
    await act(async () => { await Promise.resolve(); });
    expect(calls("ai.semanticSearch")).toHaveLength(0);
  });

  // spec: INTEG-185
  // spec: AI-018
  // acceptance: independent
  it("Ansicht „Zentroid“ braucht keine Einwilligung und nennt den Wert `Semantic Relevance Score`", async () => {
    render(<SemanticSearch />);
    fireEvent.change(await screen.findByRole("combobox", { name: "Ansicht" }), { target: { value: "farthest" } });
    const table = await screen.findByRole("table");
    expect(within(table).getAllByRole("columnheader")[1]).toHaveTextContent("Semantic Relevance Score");
    expect(calls("ai.semanticSearch")[0]!.args).toMatchObject({ view: "farthest" });
    expect(calls("ai.consentStatus")).toHaveLength(0);
  });

  // spec: AI-012
  // acceptance: independent
  it("fragt über der Bestätigungsschwelle nach und sendet erst danach mit Bestätigung", async () => {
    core.handlers.set("ai.semanticSearch", (args) => {
      if ((args as Json).confirmed !== true) throw new IpcError({ code: "InvalidInput", messageKey: "err-embeddings-confirm", args: { costMicroUsd: 1234 }, field: null, retryable: false } as never);
      return { hits: HITS, total: 3, searched: 3, model: "openai/e", costMicroUsd: 1234 };
    });
    render(<SemanticSearch />);
    await ask("teuer");
    expect(await screen.findByText(/0,001234/)).toBeVisible();
    expect(screen.queryByRole("table")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Trotzdem suchen" }));
    await screen.findByRole("table");
    expect(calls("ai.semanticSearch").map((c) => (c.args as Json).confirmed)).toEqual([false, true]);
  });

  // spec: OUT-025
  // acceptance: independent
  it("exportiert erst nach einer Abfrage", async () => {
    render(<SemanticSearch />);
    await screen.findByRole("textbox", { name: "Suchanfrage" });
    const xlsx = () => screen.getByRole("button", { name: /XLSX/ });
    expect(xlsx()).toBeDisabled();
    await ask("x");
    await screen.findByRole("table");
    expect(xlsx()).toBeEnabled();
  });

  // spec: UI-072
  // spec: INTEG-180
  // acceptance: independent
  it.each(["embeddings.vectors", "extraction.store_html | ai.store_inputs", "embeddings.enabled"])("ohne Voraussetzung %s: Hinweis statt Suchfeld", async (missing) => {
    status = { ...status, missing, sets: [] };
    render(<SemanticSearch />);
    await waitFor(() => expect(document.body.textContent!.length).toBeGreaterThan(20));
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(calls("ai.semanticSearch")).toHaveLength(0);
  });

  // spec: INTEG-188
  // acceptance: independent
  it("wechselt den Embedding-Satz über den Kern und verwirft die Treffer des früheren Satzes", async () => {
    core.handlers.set("ai.semanticSelect", () => ({ opId: "op-1", labelKey: "op-analysis", cancellable: true }));
    render(<SemanticSearch />);
    await ask("x");
    await screen.findByRole("table");
    const select = screen.getByRole<HTMLSelectElement>("combobox", { name: "Embedding-Satz" });
    const other = [...select.options].find((o) => o.textContent!.includes("test"))!;
    fireEvent.change(select, { target: { value: other.value } });
    await waitFor(() => expect(calls("ai.semanticSelect")).toHaveLength(1));
    expect(calls("ai.semanticSelect")[0]!.args).toMatchObject({ provider: "custom:test", model: "e", dimensions: 12 });
    await waitFor(() => expect(screen.queryByRole("table")).toBeNull());
  });
});

describe("CSV der Trefferliste", () => {
  const result = { hits: HITS, total: 3, searched: 3, model: "openai/e", costMicroUsd: 0 };
  // spec: OUT-025
  // spec: OUT-016
  // acceptance: independent
  it.each(["=1+1", "+1", "-1", "@SUM(A1)"])("schützt die Suchanfrage %s und lässt Zahlen ungerundet", (query) => {
    const lines = searchCsv({ view: "query", query, result }).trimEnd().split("\r\n");
    expect(lines[0]).toBe("Query,Rank,Address,Score,Embedding Model");
    expect(lines[1]).toBe(`'${query},1,https://e.test/c,0.98765432,openai/e`);
    expect(lines).toHaveLength(4);
  });

  // spec: OUT-016
  // acceptance: independent
  it("maskiert negative Zahlen nicht und setzt Anführungszeichen", () => {
    const negative = { ...result, hits: [hit(1, "https://e.test/a,\"b\"", -0.25)] };
    expect(searchCsv({ view: "farthest", query: "", result: negative })).toBe("Address,Semantic Relevance Score\r\n\"https://e.test/a,\"\"b\"\"\",-0.25\r\n");
  });
});
