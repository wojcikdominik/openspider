// Unabhängige Abnahme M4-B01 „Frag den Crawl“ (Oberfläche): Erwartungen nur aus 08 AI-018, AI-012 und AI-100 bis AI-105. Kern als
// MockCore mit Antworten in der Form der Commands `ai.ask*`. Antworten des Modells und Zellen sind nicht vertrauenswürdig.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import type { TabInfo } from "../../../ipc/gen/TabInfo";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useConsentDialog } from "../consent/ConsentDialog";
import { setAiPreview } from "../preview";
import { AskPanel } from "./AskPanel";
import { clearFilterView } from "./filterView";
import { INITIAL, useAsk } from "./model";
import { completeSql } from "./sql";

type Json = Record<string, unknown>;
const SQL = "SELECT address, title_1 FROM q_urls";
const HTML = "<img src=x onerror=\"window.__b01=1\"><a href=\"https://boese.example/\">Klick</a><script>window.__b01=1</script>";
const VIEWS = { q_urls: ["address", "title_1", "status_code"], q_links: ["source_address", "target_address"] };

let core: MockCore;
let op = 0;
let ops: Record<string, Json>;
let answer: Json;
let execution: Json;
let rows: unknown[][];

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args as Json);
const attempt = (sql: string, more: Json = {}): Json => ({ sql, explanation: "Sucht Seiten.", assumptions: ["Nur interne Seiten"], model: "openai/m", costMicroUsd: 1200, cached: false, error: null, ...more });
const waiting = (...attempts: Json[]): Json => ({ attempts, result: null, waits: true, stopped: null, canCorrect: false });
const info = (columns: string[], total: number, more: Json = {}): Json => ({ resultId: 7, columns, total, notice: null, hasAddress: columns.includes("address"), ...more });

/** Nächste Operation endet mit `end`. */
function finish(end: Json): Json {
  const opId = `op${++op}`;
  ops[opId] = { opId, label: "op-ai-ask", ...end };
  setTimeout(() => act(() => { useSession.setState({ ops: ops as unknown as Record<string, OpStatus> }); }), 0);
  return { opId };
}

beforeEach(async () => {
  op = 0;
  ops = {};
  answer = waiting(attempt(SQL));
  execution = { result: info(["address", "title_1"], 1), error: null, canCorrect: false };
  rows = [["https://e.example/a", "Titel A"]];
  core = new MockCore();
  core.handlers.set("ai.askSchema", () => ({ text: "q_urls: Seiten", views: VIEWS }));
  core.handlers.set("ai.askQueries", () => ({ saved: [{ id: 1, name: "Gemerkt", question: "", sql: "SELECT 1 AS gemerkt", createdAt: "" }], history: [] }));
  core.handlers.set("ai.askPlan", () => null);
  core.handlers.set("ai.consentStatus", () => ({ requests: [], columns: [], rows: [] }));
  core.handlers.set("ai.askRun", () => finish({ state: "done", result: answer }));
  core.handlers.set("ai.askExecute", () => execution);
  core.handlers.set("ai.askRows", () => ({ rows }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => { await setAiPreview(true); await setLanguage("de"); });
  useAsk.setState({ ...INITIAL });
  useSession.setState({ ops: {}, crawl: { crawlId: "b01", phase: "completed", mode: "spider", crawled: 3, queued: 0, discovered: 3, percent: 100, owner: { kind: "app", pid: null, live: false, controllable: true } } as unknown as CrawlStatus });
  delete (window as unknown as Json).__b01;
});
afterEach(async () => {
  act(() => clearFilterView());
  cleanup();
  useConsentDialog.setState({ view: null, resolve: null, error: null });
  useSession.setState({ crawl: null, ops: {} });
  setClient(null);
  await act(async () => { await setLanguage("en"); });
});

const settle = () => act(async () => { await new Promise((r) => setTimeout(r, 20)); });
const editor = () => EditorView.findFromDOM(screen.getByTestId("ask-sql").querySelector<HTMLElement>(".cm-editor")!)!;
const shownSql = () => editor().state.doc.toString();
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

async function ask(question = "Welche Seiten gibt es?") {
  render(<AskPanel />);
  await waitFor(() => expect(calls("ai.askSchema")).toHaveLength(1));
  fireEvent.change(screen.getByRole("textbox", { name: "Frage an den Crawl" }), { target: { value: question } });
  press("Fragen");
  await settle();
}

describe("Frag den Crawl", () => {
  // spec: AI-100
  // spec: AI-101
  // spec: AI-102
  // spec: AI-104
  it("sendet mit den Standardwerten der Spec: Bestätigung an, Beispielwerte aus, eine Korrekturrunde, 10 s, 10.000 Zeilen", async () => {
    await ask();
    expect(calls("ai.askRun")).toEqual([expect.objectContaining({ question: "Welche Seiten gibt es?", confirm: true, samples: false, rounds: 1, timeoutSecs: 10, rowLimit: 10_000 })]);
    expect(calls("ai.askPlan")[0]).toMatchObject({ samples: false });
    expect(screen.getByRole("checkbox", { name: "Vor Ausführung bestätigen" })).toBeChecked();
  });

  // spec: AI-103
  // spec: AI-101
  it("zeigt Abfrage, Erklärung und Annahmen vor der Ausführung und führt erst nach „Ausführen“ genau den bearbeiteten Text aus", async () => {
    await ask();
    expect(shownSql()).toBe(SQL);
    expect(screen.getByText("Sucht Seiten.")).toBeVisible();
    expect(calls("ai.askExecute")).toHaveLength(0);
    const edited = `${SQL}\nWHERE title_1 = 'ä;''' -- Kommentar`;
    act(() => editor().dispatch({ changes: { from: 0, to: editor().state.doc.length, insert: edited } }));
    press("Ausführen");
    await settle();
    expect(calls("ai.askExecute")).toEqual([expect.objectContaining({ sql: edited })]);
    expect(calls("ai.askRun")).toHaveLength(1);
    expect(await screen.findByText("Titel A")).toBeInTheDocument();
  });

  // spec: AI-101
  it("zeigt Erklärung und Annahmen über dem Ergebnis", async () => {
    await ask();
    press("Ausführen");
    const cell = await screen.findByText("Titel A");
    for (const text of ["Sucht Seiten.", "Nur interne Seiten"]) {
      expect(screen.getByText(text).compareDocumentPosition(cell) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    }
  });

  // spec: AI-018
  it("sendet nichts, wenn der Datenfluss nicht bestätigt wird", async () => {
    core.handlers.set("ai.consentStatus", () => ({ columns: [], rows: [], requests: [{ row: { key: { task: "ask-sql", provider: "openai", fields: [] }, cells: [] } }] }));
    await ask();
    expect(useConsentDialog.getState().view).not.toBeNull();
    expect(calls("ai.askRun")).toHaveLength(0);
    act(() => useConsentDialog.getState().resolve?.(false));
    await settle();
    expect(calls("ai.askRun")).toHaveLength(0);
    expect(calls("ai.askExecute")).toHaveLength(0);
  });

  // spec: AI-012
  it("nennt die Kosten über der Schwelle und sendet erst nach der Bestätigung", async () => {
    core.handlers.set("ai.askRun", (args) => (args as Json).confirmed
      ? finish({ state: "done", result: answer })
      : finish({ state: "failed", error: { code: "invalidInput", messageKey: "err-ask-confirm", args: { costMicroUsd: 1_500_000 } } }));
    await ask();
    expect(calls("ai.askRun")).toHaveLength(1);
    expect(screen.getByRole("alert")).toHaveTextContent("1,50");
    press("Trotzdem senden");
    await settle();
    expect(calls("ai.askRun").map((a) => a.confirmed)).toEqual([false, true]);
    expect(shownSql()).toBe(SQL);
  });

  // spec: AI-101
  // spec: AI-103
  it("zeigt HTML aus Antwort, Spaltennamen und Zellen nur als Text", async () => {
    answer = waiting(attempt(`SELECT '${HTML}'`, { explanation: HTML, assumptions: [HTML, "[Link](https://boese.example/)"] }));
    execution = { result: info(["address", HTML], 1), error: { kind: "sql", message: HTML }, canCorrect: false };
    rows = [[HTML, "javascript:alert(1)"]];
    await ask(HTML);
    press("Ausführen");
    await waitFor(() => expect(screen.getAllByText(HTML).length).toBeGreaterThanOrEqual(4));
    expect(document.querySelectorAll("img, script, iframe, a[href]")).toHaveLength(0);
    expect((window as unknown as Json).__b01).toBeUndefined();
  });

  // spec: AI-103
  it("bietet die Filteransicht nur mit einer Spalte address an", async () => {
    execution = { result: info(["title_1"], 1), error: null, canCorrect: false };
    await ask();
    press("Ausführen");
    await settle();
    expect(screen.getByRole("table", { name: "Ergebnis der Abfrage" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Als Filteransicht öffnen" })).toBeNull();
    execution = { result: info(["address"], 1), error: null, canCorrect: false };
    press("Ausführen");
    expect(await screen.findByRole("button", { name: "Als Filteransicht öffnen" })).toBeEnabled();
  });

  // spec: AI-103
  it("stellt mit „Filter aufheben“ Tab, Filter und Suche von vorher her", async () => {
    const tree = { kind: "cond", column: "Address", op: "equals", value: "https://e.example/a" };
    core.handlers.set("ai.askFilter", () => ({ tab: "Internal", tree, addresses: 1 }));
    const catalog = ["Internal", "Page Titles"].map((id) => ({ id, title: id, group: "", filters: [{ id: "All", title: "All", available: true }], columns: [], defaultSort: [] })) as unknown as TabInfo[];
    act(() => {
      useTabs.setState({ catalog, order: catalog.map((t) => t.id), hidden: [], active: "Internal", queries: {}, loaded: true, view: "tabs", groupActive: {} });
      useTabs.getState().select("Internal", "All");
      useTabs.getState().query({ search: "vorher" });
      useTabs.getState().select("Page Titles", "All");
    });
    expect(useTabs.getState().active).toBe("Page Titles");
    await ask();
    press("Ausführen");
    fireEvent.click(await screen.findByRole("button", { name: "Als Filteransicht öffnen" }));
    await waitFor(() => expect(useTabs.getState().active).toBe("Internal"));
    expect(useTabs.getState().queries.Internal?.rules?.tree).toEqual(tree);
    fireEvent.click(await screen.findByRole("button", { name: "Filter aufheben" }));
    expect(useTabs.getState().active).toBe("Page Titles");
    expect(useTabs.getState().queries.Internal?.search).toBe("vorher");
    expect(useTabs.getState().queries.Internal?.rules ?? null).toBeNull();
  });

  // spec: AI-104
  // spec: AI-103
  it("führt die Korrektur nicht von selbst aus und zeigt ursprüngliche Abfrage, Fehler und Korrektur", async () => {
    answer = waiting(attempt("SELECT titel FROM q_urls"));
    const error = { kind: "sql", message: "SQL error: no such column: titel" };
    execution = { result: null, error, canCorrect: true };
    await ask();
    answer = waiting(attempt(SQL));
    press("Ausführen");
    await settle();
    await settle();
    expect(calls("ai.askRun").map((a) => a.correct)).toEqual([false, true]);
    expect(calls("ai.askExecute")).toHaveLength(1);
    expect(shownSql()).toBe(SQL);
    const steps = screen.getByText("Verlauf der Korrektur").closest("details")!;
    for (const text of ["SELECT titel FROM q_urls", error.message, SQL]) expect(within(steps).getByText(text)).toBeInTheDocument();
  });

  // spec: AI-105
  it("lädt eine gespeicherte Abfrage in den Editor, ohne sie auszuführen oder das Modell zu fragen", async () => {
    render(<AskPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Gemerkt", hidden: true }));
    await settle();
    expect(shownSql()).toBe("SELECT 1 AS gemerkt");
    expect(calls("ai.askExecute")).toHaveLength(0);
    press("Ausführen");
    await settle();
    expect(calls("ai.askExecute")).toHaveLength(1);
    expect(calls("ai.askRun")).toHaveLength(0);
  });

  // spec: AI-105
  // „Speichern“ (Name, Ziel: Crawl/Profil).
  it("fragt beim Speichern nach dem Ziel Crawl oder Profil", async () => {
    await ask();
    expect(screen.queryAllByText(/\bProfil\b/).length + screen.queryAllByRole("option", { name: /Profil/ }).length).toBeGreaterThan(0);
  });

  // spec: AI-103
  it("schlägt Sichten und Spalten vor", () => {
    const options = (sql: string) => completeSql(sql, sql.length, VIEWS)?.options ?? [];
    expect(options("SELECT * FROM q_u")).toContain("q_urls");
    expect(options("SELECT stat")).toContain("status_code");
  });
});
