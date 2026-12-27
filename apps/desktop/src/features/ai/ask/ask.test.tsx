// „Frag den Crawl“: Editor, Ablauf, Korrektur und Filteransicht (08 AI-101, AI-103, AI-104, AI-105). Fixture: MockCore mit Antworten in der
// Form der Commands `ai.ask*`; Kern und Sandkasten prüfen `crates/os-app/tests/ai_ask.rs` und `os-store`.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import type { RuleNode } from "../../../ipc/gen/RuleNode";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { nameTarget } from "../../export/model";
import { AskPanel } from "./AskPanel";
import type { Answer, Attempt } from "./api";
import { useAskFilter } from "./filterView";
import { INITIAL, useAsk } from "./model";
import { completeSql, tokenizeSql } from "./sql";

const VIEWS = { q_urls: ["address", "title_1", "status_code"], q_links: ["anchor", "target_address"], q_columns: ["view", "column"] };
const attempt = (sql: string, more: Partial<Attempt> = {}): Attempt => ({ sql, explanation: "Alle Produktseiten.", assumptions: ["Produkt steht im Pfad."], model: "m", costMicroUsd: 1200, cached: false, error: null, ...more });
const answer = (attempts: Attempt[], more: Partial<Answer> = {}): Answer => ({ attempts, result: null, waits: true, stopped: null, canCorrect: false, ...more });
const info = (resultId: number, total: number, columns = ["address", "n"]) => ({ resultId, columns, total, notice: total > 200 ? `Result truncated to ${total} rows` : null, hasAddress: columns.includes("address") });
const TREE: RuleNode = { kind: "group", op: "or", children: [{ kind: "cond", column: "Address", op: "regex", value: "^(?:a)\\z" }] };

let core: MockCore;
let answers: Partial<OpStatus>[];
const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);

beforeEach(async () => {
  core = new MockCore();
  answers = [];
  let op = 0;
  core.handlers.set("ai.askSchema", () => ({ text: "## q_urls", views: VIEWS }));
  core.handlers.set("ai.askQueries", () => ({ saved: [{ id: 7, name: "Fehler", question: "", sql: "SELECT 7", createdAt: "" }], history: [] }));
  core.handlers.set("ai.askPlan", () => null);
  core.handlers.set("ai.consentStatus", () => ({ requests: [], columns: [], rows: [] }));
  core.handlers.set("ai.askRun", () => {
    const opId = `ask-${++op}`;
    useSession.setState((s) => ({ ops: { ...s.ops, [opId]: { opId, labelKey: "op-ai-ask", state: "done", ...answers.shift() } as OpStatus } }));
    return { opId };
  });
  core.handlers.set("ai.askExecute", () => ({ result: info(1, 250), error: null, canCorrect: false }));
  core.handlers.set("ai.askRows", (args) => {
    const { offset, limit } = args as { offset: number; limit: number };
    return { rows: Array.from({ length: Math.min(limit, 250 - offset) }, (_, i) => [offset + i === 0 ? "<img src=x>" : `https://a.example/${offset + i}`, offset + i]) };
  });
  core.handlers.set("ai.askFilter", () => ({ tab: "Internal", tree: TREE, addresses: 37 }));
  setClient(createClient(core.transport("main")));
  useAsk.setState({ ...INITIAL });
  useAskFilter.setState({ open: null });
  await act(async () => { await setLanguage("de"); });
  useSession.setState({ ops: {}, crawl: { crawlId: "b01", phase: "completed", mode: "spider", crawled: 3, queued: 0, discovered: 3, percent: 100, owner: { kind: "app", pid: null, live: false, controllable: true } } as unknown as CrawlStatus });
});
afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null, ops: {} });
  setClient(null);
  await act(async () => { await setLanguage("en"); });
});

async function ask(question = "Welche Produktseiten gibt es?") {
  fireEvent.change(await screen.findByRole("textbox", { name: "Frage an den Crawl" }), { target: { value: question } });
  fireEvent.click(screen.getByRole("button", { name: "Fragen" }));
}
const done = (result: Answer) => ({ result: result as unknown as OpStatus["result"] });

describe("SQL im Editor", () => {
  // spec: AI-103
  it("erkennt Schlüsselwörter, Texte, Kommentare und Sichten", () => {
    const text = "SELECT address FROM q_urls WHERE n > 3 -- from\nAND a = 'it''s from'";
    expect(tokenizeSql(text).map((tok) => [tok.cls, text.slice(tok.from, tok.to)])).toEqual([
      ["keyword", "SELECT"], ["keyword", "FROM"], ["view", "q_urls"], ["keyword", "WHERE"], ["number", "3"], ["comment", "-- from"], ["keyword", "AND"], ["string", "'it''s from'"],
    ]);
  });

  // spec: AI-103
  it.each([
    ["SELECT ad| FROM q_urls", ["address"]],
    ["SELECT * FROM q_|", ["q_urls", "q_links", "q_columns"]],
    ["SELECT l.| FROM q_links l", ["anchor", "target_address"]],
    ["SELECT an| FROM q_urls", null],
    ["SELECT vi| FROM q_columns", ['"view"']],
    ["SELECT 'ad|' FROM q_urls", null],
    ["SELECT x.| FROM q_urls", null],
  ])("Vorschläge für %s", (marked, options) => {
    const pos = marked.indexOf("|");
    expect(completeSql(marked.replace("|", ""), pos, VIEWS)?.options ?? null).toEqual(options);
  });
});

describe("Ablauf", () => {
  // spec: AI-101
  // spec: AI-103
  it("führt erst nach „Ausführen“ aus und zeigt Erklärung und Annahmen über dem Ergebnis", async () => {
    answers.push(done(answer([attempt("SELECT address FROM q_urls")])));
    render(<AskPanel />);
    expect(screen.getByRole("checkbox", { name: "Vor Ausführung bestätigen" })).toBeChecked();
    await ask();
    const explanation = await screen.findByRole("region", { name: "Erklärung" });
    expect(explanation).toHaveTextContent("Alle Produktseiten.");
    expect(explanation).toHaveTextContent("Produkt steht im Pfad.");
    expect(calls("ai.askRun")[0]!.args).toMatchObject({ confirm: true, samples: false, rounds: 1, timeoutSecs: 10, rowLimit: 10_000, confirmed: false });
    expect(calls("ai.askExecute")).toHaveLength(0);
    expect(screen.queryByRole("table")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Ausführen" }));
    const table = await screen.findByRole("table");
    await waitFor(() => expect(table).toHaveTextContent("<img src=x>"));
    expect(table.querySelector("img")).toBeNull();
    expect(table).toHaveAttribute("aria-rowcount", "251");
    expect(within(table).getAllByRole("row").length).toBeLessThan(60);
    expect(explanation.compareDocumentPosition(table) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.getByText(/Result truncated to 250 rows/)).toBeVisible();
    expect(calls("ai.askExecute")[0]!.args).toMatchObject({ sql: "SELECT address FROM q_urls" });
    expect(calls("ai.askRun")).toHaveLength(1);
  });

  // spec: AI-103
  it("führt eine bearbeitete Abfrage genau so aus, ohne neue Frage", async () => {
    answers.push(done(answer([attempt("SELECT address FROM q_urls")])));
    render(<AskPanel />);
    await ask();
    await screen.findByRole("region", { name: "Erklärung" });
    act(() => useAsk.setState({ sql: "SELECT 1 AS n" }));
    core.handlers.set("ai.askExecute", () => ({ result: info(2, 1, ["n"]), error: null, canCorrect: false }));
    fireEvent.click(screen.getByRole("button", { name: "Ausführen" }));
    await screen.findByRole("table");
    expect(calls("ai.askExecute")[0]!.args).toMatchObject({ sql: "SELECT 1 AS n" });
    expect(calls("ai.askRun")).toHaveLength(1);
    expect(screen.queryByRole("region", { name: "Erklärung" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Als Filteransicht öffnen" })).toBeNull();
  });

  // spec: AI-104
  it("holt nach einem SQL-Fehler eine Korrektur und zeigt beide Versionen", async () => {
    answers.push(done(answer([attempt("SELECT titel FROM q_urls")])), done(answer([attempt("SELECT title_1 FROM q_urls")])));
    render(<AskPanel />);
    await ask();
    await screen.findByRole("region", { name: "Erklärung" });
    core.handlers.set("ai.askExecute", () => ({ result: null, error: { kind: "sql", message: "SQL error: no such column: titel" }, canCorrect: true }));
    fireEvent.click(screen.getByRole("button", { name: "Ausführen" }));
    const steps = (await screen.findByText("Verlauf der Korrektur")).closest("details")!;
    expect(within(steps).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      "SELECT titel FROM q_urlsSQL error: no such column: titel", "SELECT title_1 FROM q_urls"]);
    expect(calls("ai.askRun").map((c) => (c.args as { correct: boolean }).correct)).toEqual([false, true]);
    // Die korrigierte Abfrage wartet wieder.
    expect(calls("ai.askExecute")).toHaveLength(1);
  });

  // spec: AI-101
  it("fragt über der Kostenschwelle nach, bevor etwas gesendet wird", async () => {
    answers.push({ state: "failed", error: { code: "InvalidInput", messageKey: "err-ask-confirm", args: { costMicroUsd: 20_000 }, retryable: false } } as Partial<OpStatus>,
      done(answer([attempt("SELECT 1")])));
    render(<AskPanel />);
    await ask();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("0,0200 USD");
    fireEvent.click(within(alert).getByRole("button", { name: "Trotzdem senden" }));
    await screen.findByRole("region", { name: "Erklärung" });
    expect(calls("ai.askRun").map((c) => (c.args as { confirmed: boolean }).confirmed)).toEqual([false, true]);
  });

  // spec: AI-105
  it("lädt eine gespeicherte Abfrage ohne KI und speichert unter einem Namen", async () => {
    core.handlers.set("ai.askSave", () => null);
    render(<AskPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Fehler", hidden: true }));
    fireEvent.click(screen.getByRole("button", { name: "Ausführen" }));
    await screen.findByRole("table");
    expect(calls("ai.askExecute")[0]!.args).toMatchObject({ sql: "SELECT 7", name: "Fehler" });
    expect(calls("ai.askRun")).toHaveLength(0);
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Neu" } });
    fireEvent.click(screen.getByRole("button", { name: "Speichern" }));
    expect(await screen.findByText("Abfrage „Neu“ gespeichert.")).toBeVisible();
    expect(calls("ai.askSave")[0]!.args).toEqual({ name: "Neu", question: "", sql: "SELECT 7" });
  });

  // spec: AI-105
  it("zeigt die Zielauswahl auch ohne benanntes Profil, mit deaktiviertem Eintrag und Hinweis", async () => {
    render(<AskPanel />);
    const target = await screen.findByRole("combobox", { name: "Speichern in" });
    expect(target).toHaveValue("");
    expect(screen.getByRole("option", { name: "Profil" })).toBeDisabled();
    expect(target).toHaveAccessibleDescription("Es gibt noch kein gespeichertes Profil.");
  });

  // spec: AI-105
  it("speichert, führt aus und löscht eine Abfrage im Profil", async () => {
    core.handlers.set("ai.askQueries", () => ({ saved: [], history: [], profiles: ["Shop"], inProfiles: [{ profile: "Shop", name: "Aus dem Profil", question: "", sql: "SELECT 8" }] }));
    core.handlers.set("ai.askSave", () => null);
    core.handlers.set("ai.askDelete", () => null);
    render(<AskPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Aus dem Profil", hidden: true }));
    fireEvent.click(screen.getByRole("button", { name: "Ausführen" }));
    await screen.findByRole("table");
    expect(calls("ai.askExecute")[0]!.args).toMatchObject({ sql: "SELECT 8", name: "Aus dem Profil" });
    expect(calls("ai.askRun")).toHaveLength(0);
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Neu" } });
    fireEvent.change(screen.getByRole("combobox", { name: "Speichern in" }), { target: { value: "Shop" } });
    fireEvent.click(screen.getByRole("button", { name: "Speichern" }));
    await waitFor(() => expect(calls("ai.askSave")[0]?.args).toEqual({ name: "Neu", question: "", sql: "SELECT 8", profile: "Shop" }));
    fireEvent.click(screen.getByRole("button", { name: "„Aus dem Profil“ löschen", hidden: true }));
    await waitFor(() => expect(calls("ai.askDelete")[0]?.args).toEqual({ profile: "Shop", name: "Aus dem Profil" }));
  });
});

describe("Filteransicht und Export", () => {
  // spec: AI-103
  it("setzt die Adressen als Suche am Tab und stellt die vorherige Ansicht her", async () => {
    const tab = (id: string) => ({ id, defaultOrder: 0, filters: [], detailCapable: true });
    const before = { filter: "HTML", search: "blog", sort: [] };
    useTabs.setState({ catalog: [tab("Internal"), tab("H1")], order: ["Internal", "H1"], hidden: [], active: "H1", view: "tabs", queries: { Internal: before }, loaded: false });
    useAsk.setState({ crawl: "b01", sql: "SELECT address FROM q_urls", result: info(1, 37) });
    render(<AskPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Als Filteransicht öffnen" }));
    const clear = await screen.findByRole("button", { name: "Filter aufheben" });
    expect(useTabs.getState().active).toBe("Internal");
    expect(useTabs.getState().queries.Internal).toMatchObject({ filter: "All", search: "", rules: { tree: TREE, caseSensitive: true } });
    fireEvent.click(clear);
    expect(useTabs.getState().active).toBe("H1");
    expect(useTabs.getState().queries.Internal).toEqual(before);
    expect(screen.queryByRole("button", { name: "Filter aufheben" })).toBeNull();
  });

  // spec: AI-103
  it("ergänzt die Segmente um „Adresse ist in Abfrageergebnis“", async () => {
    core.handlers.set("segment.list", () => [{ id: "s", name: "Liste", color: "#000000", order: 0, rules: TREE }]);
    core.handlers.set("segment.save", () => ({ invalidatedSteps: [] }));
    useAsk.setState({ crawl: "b01", sql: "SELECT address FROM q_urls", result: info(1, 37), name: "Liste" });
    render(<AskPanel />);
    fireEvent.click(await screen.findByRole("button", { name: "Als Segment speichern" }));
    expect(await screen.findByText("Segment „Liste (2)“ gespeichert.")).toBeVisible();
    const saved = (calls("segment.save")[0]!.args as { segments: { name: string; rules: RuleNode }[] }).segments;
    expect(saved.map((s) => s.name)).toEqual(["Liste", "Liste (2)"]);
    expect(saved[1]!.rules).toEqual(TREE);
  });

  // spec: AI-103
  it("der Export heißt „Ask the Crawl – <Name>“", () => {
    expect(nameTarget({ kind: "sidebar", which: "askCrawl", name: "Fehler" }, "csv")).toEqual({ kind: "report", name: "Ask the Crawl – Fehler", format: "csv" });
    expect(nameTarget({ kind: "sidebar", which: "askCrawl" }, "xlsx")).toMatchObject({ name: "Ask the Crawl" });
  });
});
