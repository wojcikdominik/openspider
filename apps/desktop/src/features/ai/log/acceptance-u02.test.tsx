// Unabhängige Abnahme M4-U02 (Oberfläche), nur aus der Spec abgeleitet: 08 AI-014 („Eingaben/Konfiguration“ mit Nachtrag
// 28.11.2026, K4-57: Ansicht „KI-Protokoll“ im Menü „Ansicht“, Filter nach Aufgabe, Modell, Status, Zeitraum, Summenzeile je
// Aufgabe und Modell nur in der Ansicht, Export über `AI:Request Log` mit Anzeigename „Anfrageprotokoll“ / „Request Log“),
// AI-015 (Nachtrag 28.11.2026: Cache-Statistik Treffer/Einträge/Größe, „KI-Cache aus anderer Crawl-Datei übernehmen…“,
// „Cache für Aufgabe/Frage leeren“), AI-020 (Sperre mit Hinweis bei fremdem Writer und unterbrochenem Crawl), 05 UI-004
// (Nachträge 29.11.2026: Schalter „KI (Vorschau)“ aus → nichts von der KI sichtbar, Wechsel ohne Neustart).
// Fixture: MockCore mit Antworten in der Form des Kerns (`ai.costLog`, `ai.cacheImport`, `ai.cacheClear`, `ai.costBudget`);
// Summen und Filter rechnet der Kern (geprüft in `crates/os-app/tests/acceptance_u02*.rs`), die Oberfläche zeigt sie an.
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { runAction } from "../../../ui/actions";
import { allMenuContributions } from "../../../ui/menu/registry";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useExportDialog } from "../../export/model";
import { AiCostField } from "../cost/CostField";
import { setAiPreview } from "../preview";
import { AiLogHost, LogBody, useAiLog } from "./index";
import { dayBound } from "./api";

/** Spalten aus 08 AI-014 (Ausgabe mit den Nachträgen 24.11. und 26.11.2026). */
const COLUMNS = [
  "Timestamp", "Run", "Task", "Provider", "Model", "Endpoint", "Reasoning Level", "Address", "Question/Prompt Version",
  "Input Tokens", "Cached Input Tokens", "Cache Write Tokens", "Output Tokens", "Reasoning Tokens", "Images",
  "Token Cost (USD)", "Fixed Fees (USD)", "Regional Uplift (USD)", "Cost (USD)", "Computed Cost (USD)", "Price Source",
  "Batch", "Cache Hit", "Status", "HTTP Status", "Error Code", "Refusal Reason", "Duration ms", "Provider Request ID",
  "Retries", "Flags",
];
const ODD_MODEL = "openrouter/anthropic/claude-3.5:beta ü%_";
const SRC_PATH = "/Users/test/Crawls mit Leerzeichen/Älterer Crawl – Übernahme ö.ospider";

type Json = Record<string, unknown>;

function row(cells: Record<string, string>): string[] {
  return COLUMNS.map((c) => cells[c] ?? "");
}

function totals(task: string, model: string, t: Partial<Record<string, number>>): Json {
  return {
    task, model, requests: 0, inputTokens: 0, cachedInputTokens: 0, cacheWriteTokens: 0, outputTokens: 0, reasoningTokens: 0,
    images: 0, tokenCostMicroUsd: 0, fixedFeesMicroUsd: 0, regionalUpliftMicroUsd: 0, costMicroUsd: 0, computedCostMicroUsd: 0, ...t,
  };
}

interface ViewOpts {
  rows: string[][];
  groups: Json[];
  total: Json;
  cache?: Json;
  writable?: boolean;
}

function view(o: ViewOpts): Json {
  return {
    columns: COLUMNS,
    rows: o.rows,
    rowCount: o.rows.length,
    rowLimit: 5000,
    totals: o.groups,
    total: o.total,
    options: { tasks: ["decision", "suggest-title"], models: ["mock-claude", "mock-gpt", ODD_MODEL], statuses: ["Error: 500 Internal Server Error", "Success", "Success (cached)"], first: "2026-11-24T10:00:00.000Z", last: "2026-11-26T08:00:00.000Z" },
    cache: o.cache ?? { hits: 1, entries: 5, refusals: 1, sizeBytes: 2048, definitions: [{ id: "t-page-type", entries: 3 }, { id: "title", entries: 2 }] },
    writable: o.writable ?? true,
  };
}

/** Kriterium (1): 3 Antworten auf `mock-claude` mit je 1.000/200 Tokens (Werte des Kerns). */
function threeView(reasoning = 0): Json {
  const rows = [0, 1, 2].map((i) =>
    row({ Timestamp: `2026-11-24T10:00:0${i}.000Z`, Task: "decision", Model: "mock-claude", "Input Tokens": "1000", "Output Tokens": "200", "Reasoning Tokens": reasoning ? String(reasoning) : "", "Cost (USD)": "0.002000", "Cache Hit": "false", Status: "Success" }),
  );
  const t = { requests: 3, inputTokens: 3000, outputTokens: 600, reasoningTokens: 3 * reasoning, tokenCostMicroUsd: 6000, costMicroUsd: 6000, computedCostMicroUsd: 6000 };
  return view({ rows, groups: [totals("decision", "mock-claude", t)], total: totals("", "", t) });
}

/** Antwort des Kerns je Filter (gemischtes Protokoll, zwei Gruppen). */
function mixedView(args: Json | undefined): Json {
  const all: Record<string, string>[] = [
    { Timestamp: "2026-11-24T10:00:00.000Z", Task: "decision", Model: "mock-claude", "Input Tokens": "1000", "Output Tokens": "200", "Cost (USD)": "0.002000", Status: "Success", "Cache Hit": "false" },
    { Timestamp: "2026-11-25T09:05:00.000Z", Task: "suggest-title", Model: "mock-gpt", "Input Tokens": "2000", "Output Tokens": "300", "Cost (USD)": "0.006400", Status: "Success", "Cache Hit": "false" },
    { Timestamp: "2026-11-25T09:06:00.000Z", Task: "suggest-title", Model: "mock-gpt", "Cost (USD)": "0.000000", Status: "Error: 500 Internal Server Error", Retries: "5", "Cache Hit": "false" },
    { Timestamp: "2026-11-26T08:00:00.000Z", Task: "decision", Model: ODD_MODEL, "Cost (USD)": "0.000000", Status: "Success (cached)", "Cache Hit": "true" },
  ];
  const a = args ?? {};
  const keep = all.filter((r) =>
    (!a.task || r.Task === a.task) && (!a.model || r.Model === a.model) && (!a.status || r.Status === a.status) &&
    // U02-N2 (Umstellung auf N1): Grenzen sind Zeitpunkte mit Offset (Tag in Ortszeit), Vergleich als Zeitpunkt.
    (!a.from || Date.parse(r.Timestamp) >= Date.parse(String(a.from))) && (!a.to || Date.parse(r.Timestamp) <= Date.parse(String(a.to))));
  const groups = new Map<string, Json>();
  for (const r of keep) {
    const k = `${r.Task}|${r.Model}`;
    const g = groups.get(k) ?? totals(r.Task, r.Model, {});
    g.requests = (g.requests as number) + 1;
    g.inputTokens = (g.inputTokens as number) + Number(r["Input Tokens"] ?? 0);
    g.outputTokens = (g.outputTokens as number) + Number(r["Output Tokens"] ?? 0);
    const micro = Number((r["Cost (USD)"] ?? "0").replace(".", ""));
    g.costMicroUsd = (g.costMicroUsd as number) + micro;
    groups.set(k, g);
  }
  const list = [...groups.values()];
  const total = totals("", "", {});
  for (const g of list) for (const k of ["requests", "inputTokens", "outputTokens", "costMicroUsd"]) total[k] = (total[k] as number) + (g[k] as number);
  return view({ rows: keep.map((r) => row(r)), groups: list, total });
}

function crawl(phase: CrawlStatus["phase"], owner: CrawlStatus["owner"]): CrawlStatus {
  return { crawlId: "u02", phase, mode: "spider", crawled: 25, queued: 0, discovered: 25, percent: 100, rate: 0, avgRate: 0, elapsedS: 1, pausedS: 0, activeThreads: 0, owner } as CrawlStatus;
}
const OWN = crawl("completed", { kind: "app", pid: null, live: false, controllable: true });
const FOREIGN = crawl("running", { kind: "cli", pid: 4242, live: true, controllable: false });
const INTERRUPTED = crawl("incomplete", { kind: "app", pid: 77, live: false, controllable: true });

let core: MockCore;
let current: (args: Json | undefined) => Json;
const noDialog = { chooseCrawlFile: () => null };

beforeEach(async () => {
  core = new MockCore();
  current = () => threeView();
  core.handlers.set("ai.costLog", (args) => current(args as Json | undefined));
  core.handlers.set("ai.costBudget", () => ({ spentMicroUsd: 6000, budgetMicroUsd: 5_000_000, aiMicroUsd: 6000, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "u02-acceptance", config: { ai: { enabled: true, active_questions: ["t-page-type"], questions: [], prompts: [], suggestions: {}, budget: { warning_percent: 80 } } } }));
  core.handlers.set("ai.cacheClear", () => ({ removed: 2 }));
  core.handlers.set("ai.cacheImport", () => ({ read: 5, imported: 5, keptExisting: 0 }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  useSession.setState({ crawl: OWN });
  await act(async () => {
    await setLanguage("en");
  });
});

afterEach(async () => {
  cleanup();
  useAiLog.setState({ open: false });
  useExportDialog.setState({ request: null });
  useSession.setState({ crawl: null });
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

async function preview(on: boolean) {
  await act(async () => {
    await setAiPreview(on);
  });
}

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);
const lastArgs = (cmd: string) => calls(cmd).at(-1)?.args as Json | undefined;
const aiCalls = () => core.calls.filter((c) => c.cmd.startsWith("ai."));

async function table(): Promise<HTMLElement> {
  return waitFor(() => {
    const t = document.querySelector("[data-ai-log-table]") as HTMLElement | null;
    expect(t).not.toBeNull();
    return t as HTMLElement;
  });
}

function sumRow(kind: "group" | "total", task?: string, model?: string): HTMLElement {
  const sel = kind === "group" ? `tr[data-ai-log-sum="group"][data-task="${task}"][data-model="${model}"]` : 'tr[data-ai-log-sum="total"]';
  const el = document.querySelector(sel) as HTMLElement | null;
  expect(el, sel).not.toBeNull();
  return el as HTMLElement;
}

function sumCell(tr: HTMLElement, column: string): string {
  return (tr.querySelector(`[data-col="${column}"]`)?.textContent ?? "").trim();
}

function rowCount(): number {
  return document.querySelectorAll("[data-ai-log-row]").length;
}

async function pick(anchor: string, option: string) {
  const field = document.querySelector(`[data-setting-anchor="${anchor}"]`) as HTMLElement | null;
  expect(field, anchor).not.toBeNull();
  fireEvent.click(within(field as HTMLElement).getByRole("button"));
  const opt = await screen.findByRole("option", { name: option });
  fireEvent.click(opt);
}

describe("Kriterien (1)–(3): Summenzeile", () => {
  // spec: AI-014 [M4]
  // acceptance: independent
  it("(1) zeigt die Summenzeile `Input Tokens 3000`, `Output Tokens 600`, `Cost 0.006000` unter den Zeilen", async () => {
    render(<LogBody desktop={noDialog} />);
    const t = await table();
    expect(within(t).getAllByRole("columnheader").map((h) => h.textContent)).toEqual(COLUMNS);
    expect(rowCount()).toBe(3);
    const g = sumRow("group", "decision", "mock-claude");
    expect(t.contains(g)).toBe(true);
    expect(sumCell(g, "Input Tokens")).toBe("3000");
    expect(sumCell(g, "Output Tokens")).toBe("600");
    expect(sumCell(g, "Cost (USD)")).toBe("0.006000");
    expect(sumCell(g, "Task")).toBe("decision");
    expect(sumCell(g, "Model")).toBe("mock-claude");
  });

  // spec: AI-014 [M4]
  // acceptance: independent
  it("(2) mit `reasoning=120` zusätzlich `Reasoning Tokens 360`, `Cost 0.006000`", async () => {
    current = () => threeView(120);
    render(<LogBody desktop={noDialog} />);
    await table();
    const g = sumRow("group", "decision", "mock-claude");
    expect(sumCell(g, "Reasoning Tokens")).toBe("360");
    expect(sumCell(g, "Output Tokens")).toBe("600");
    expect(sumCell(g, "Cost (USD)")).toBe("0.006000");
  });

  // spec: AI-014 [M4]
  // spec: UI-013 [M4]
  // acceptance: independent
  it("(3) Summe der Ansicht und KI-Anteil im Tooltip von `Kosten` stammen aus demselben µUSD-Betrag; große und krumme Beträge ohne Rundungsdrift", async () => {
    const micro = 9_007_199_254_740; // großer, krummer Betrag; Anzeige aus ganzzahligen µUSD
    const t = { requests: 1, costMicroUsd: micro, tokenCostMicroUsd: micro, computedCostMicroUsd: micro };
    current = () => view({ rows: [row({ Timestamp: "2026-11-24T10:00:00.000Z", Task: "decision", Model: "mock-claude", "Cost (USD)": "9007199.254740" })], groups: [totals("decision", "mock-claude", t)], total: totals("", "", t) });
    core.handlers.set("ai.costBudget", () => ({ spentMicroUsd: micro, budgetMicroUsd: null, aiMicroUsd: micro, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 }));
    await preview(true);
    render(<><AiCostField /><LogBody desktop={noDialog} /></>);
    await table();
    expect(sumCell(sumRow("total"), "Cost (USD)")).toBe("9007199.254740");
    expect(sumCell(sumRow("group", "decision", "mock-claude"), "Cost (USD)")).toBe("9007199.254740");
    const field = await waitFor(() => {
      const el = screen.getByTestId("ai-cost");
      expect(el.getAttribute("title") ?? "").toMatch(/AI:/);
      return el;
    });
    // Tooltip: KI-Anteil mit 4 Nachkommastellen (UI-013); auf 4 Stellen derselbe Betrag wie die Summe der Ansicht.
    expect((field.getAttribute("title") ?? "").replace(/[,\u202f\u00a0']/g, "")).toContain("AI: 9007199.2547 USD");
  });

  // spec: AI-014 [M4]
  // acceptance: independent
  it("leeres Protokoll: Hinweis statt Tabelle, kein Fehler; Cache-Statistik 0", async () => {
    current = () => view({ rows: [], groups: [], total: totals("", "", {}), cache: { hits: 0, entries: 0, refusals: 0, sizeBytes: 0, definitions: [] } });
    render(<LogBody desktop={noDialog} />);
    await waitFor(() => expect(document.querySelector("[data-ai-log-empty]")).not.toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();
    expect(document.querySelector('[data-stat="hits"]')?.textContent).toBe("0");
  });
});

describe("Kriterium (4): Filter", () => {
  // spec: AI-014 [M4]
  // acceptance: independent
  it("jeder Filter geht an den Kern; Zeilen und Summenzeile zeigen die eingeschränkte Antwort; Zurücksetzen hebt alle auf", async () => {
    current = mixedView;
    render(<LogBody desktop={noDialog} />);
    await table();
    expect(rowCount()).toBe(4);
    expect(lastArgs("ai.costLog") ?? {}).toEqual({});

    await pick("ai-log-model", "mock-gpt");
    await waitFor(() => expect(lastArgs("ai.costLog")).toEqual({ model: "mock-gpt" }));
    await waitFor(() => expect(rowCount()).toBe(2));
    expect(document.querySelectorAll('tr[data-ai-log-sum="group"]').length).toBe(1);
    expect(sumCell(sumRow("group", "suggest-title", "mock-gpt"), "Cost (USD)")).toBe("0.006400");
    expect(sumCell(sumRow("total"), "Input Tokens")).toBe("2000");

    await pick("ai-log-status", "Error: 500 Internal Server Error");
    await waitFor(() => expect(lastArgs("ai.costLog")).toEqual({ model: "mock-gpt", status: "Error: 500 Internal Server Error" }));
    await waitFor(() => expect(rowCount()).toBe(1));
    expect(sumCell(sumRow("total"), "Cost (USD)")).toBe("0.000000");

    await pick("ai-log-task", "decision");
    await waitFor(() => expect(lastArgs("ai.costLog")).toEqual({ task: "decision", model: "mock-gpt", status: "Error: 500 Internal Server Error" }));
    await waitFor(() => expect(document.querySelector("[data-ai-log-empty]")).not.toBeNull());

    fireEvent.click(screen.getByRole("button", { name: /reset/i }));
    await waitFor(() => expect(lastArgs("ai.costLog") ?? {}).toEqual({}));
    await waitFor(() => expect(rowCount()).toBe(4));
  });

  // spec: AI-014 [M4]
  // acceptance: independent
  it("Modell-ID mit Sonderzeichen geht unverändert an den Kern; Zeitraum von/bis als Tag", async () => {
    current = mixedView;
    render(<LogBody desktop={noDialog} />);
    await table();
    await pick("ai-log-model", ODD_MODEL);
    await waitFor(() => expect(lastArgs("ai.costLog")).toEqual({ model: ODD_MODEL }));
    await waitFor(() => expect(rowCount()).toBe(1));
    expect(sumCell(sumRow("group", "decision", ODD_MODEL), "Model")).toBe(ODD_MODEL);

    fireEvent.click(screen.getByRole("button", { name: /reset/i }));
    await waitFor(() => expect(rowCount()).toBe(4));
    const from = document.querySelector('[data-setting-anchor="ai-log-from"] input') as HTMLInputElement;
    const to = document.querySelector('[data-setting-anchor="ai-log-to"] input') as HTMLInputElement;
    fireEvent.change(from, { target: { value: "2026-11-25" } });
    fireEvent.blur(from);
    // U02-N2 (Umstellung auf N1): ein Tag geht als Zeitpunkt in Ortszeit mit Offset an den Kern.
    await waitFor(() => expect(lastArgs("ai.costLog")).toEqual({ from: dayBound("2026-11-25", "from") }));
    fireEvent.change(to, { target: { value: "2026-11-25" } });
    fireEvent.blur(to);
    await waitFor(() => expect(lastArgs("ai.costLog")).toEqual({ from: dayBound("2026-11-25", "from"), to: dayBound("2026-11-25", "to") }));
    await waitFor(() => expect(rowCount()).toBe(2));
    expect(sumCell(sumRow("total"), "Cost (USD)")).toBe("0.006400");
  });

  // spec: AI-014 [M4]
  // acceptance: independent
  it("ungültiges Datum: Meldung am Feld in der UI-Sprache, kein Schlüsseltext", async () => {
    current = (args) => {
      if (args && typeof args.from === "string" && !/^\d{4}-\d{2}-\d{2}/.test(args.from)) {
        throw new IpcError({ ...localError("InvalidInput", "err-ai-log-date", { value: args.from }), field: "from" });
      }
      return mixedView(args);
    };
    render(<LogBody desktop={noDialog} />);
    await table();
    const from = document.querySelector('[data-setting-anchor="ai-log-from"] input') as HTMLInputElement;
    fireEvent.change(from, { target: { value: "25.11.2026" } });
    fireEvent.blur(from);
    await waitFor(() => expect(document.querySelector('[data-setting-anchor="ai-log-from"]')?.textContent ?? "").toContain("25.11.2026"));
    expect(document.body.textContent).not.toContain("err-ai-log-date");
  });
});

describe("Kriterium (5): Export", () => {
  // spec: AI-014 [M4]
  // acceptance: independent
  it("Export öffnet den Exportdialog mit `AI:Request Log`; der Hinweis sagt (de/en), dass Filter und Summenzeilen nicht in die Datei gehen", async () => {
    current = mixedView;
    render(<LogBody desktop={noDialog} />);
    await table();
    await pick("ai-log-task", "decision");
    await waitFor(() => expect(lastArgs("ai.costLog")).toEqual({ task: "decision" }));
    const hint = () => (document.querySelector("[data-ai-log-export-hint]")?.textContent ?? "");
    expect(hint()).toContain("Request Log");
    expect(hint()).toMatch(/filter/i);
    expect(hint()).toMatch(/total|sum/i);
    fireEvent.click(document.querySelector("[data-ai-log-export]") as HTMLElement);
    expect(useExportDialog.getState().request).toEqual({ kind: "bulk", name: "AI:Request Log" });
    await act(async () => {
      await setLanguage("de");
    });
    expect(hint()).toContain("Anfrageprotokoll");
    expect(hint()).toMatch(/Filter/);
    expect(hint()).toMatch(/Summe/i);
  });
});

describe("Kriterium (6) und UI-004: Schalter „KI (Vorschau)“", () => {
  const menuItem = () =>
    allMenuContributions()
      .filter((c) => c.menu === "view")
      .flatMap((c) => c.items)
      .find((i) => i.action === "ai.log.open");

  // spec: AI-014 [M4]
  // spec: UI-004 [M4]
  // acceptance: independent
  it("aus: kein Menüeintrag, keine Ansicht, kein KI-Command; an (ohne Neustart): Eintrag im Menü „Ansicht“, Ansicht „KI-Protokoll“; wieder aus: offene Ansicht verschwindet", async () => {
    await preview(false);
    render(<AiLogHost desktop={noDialog} />);
    expect(menuItem()).toBeUndefined();
    act(() => {
      runAction("ai.log.open", { source: "menu" });
    });
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(aiCalls()).toEqual([]);

    await preview(true);
    await waitFor(() => expect(menuItem()).toBeDefined());
    await act(async () => {
      await setLanguage("de");
    });
    act(() => {
      runAction("ai.log.open", { source: "menu" });
    });
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getAllByText("KI-Protokoll").length).toBeGreaterThan(0);
    await waitFor(() => expect(calls("ai.costLog").length).toBeGreaterThan(0));

    const before = aiCalls().length;
    await preview(false);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(menuItem()).toBeUndefined();
    await new Promise((r) => setTimeout(r, 50));
    expect(aiCalls().length).toBe(before);
  });
});

describe("AI-015: Cache-Statistik, übernehmen, leeren", () => {
  // spec: AI-015 [M4]
  // acceptance: independent
  it("Statistik zeigt Treffer, Einträge und Größe (de/en)", async () => {
    current = () => view({ ...{ rows: [], groups: [], total: totals("", "", {}) }, cache: { hits: 22, entries: 25, refusals: 1, sizeBytes: 4096, definitions: [{ id: "t-page-type", entries: 25 }] } });
    render(<LogBody desktop={noDialog} />);
    await waitFor(() => expect(document.querySelector("[data-ai-log-cache-stats]")).not.toBeNull());
    const stats = document.querySelector("[data-ai-log-cache-stats]") as HTMLElement;
    expect(stats.querySelector('[data-stat="hits"]')?.textContent).toBe("22");
    expect(stats.querySelector('[data-stat="entries"]')?.textContent).toContain("25");
    expect(stats.querySelector('[data-stat="size"]')?.textContent ?? "").toMatch(/4/);
    expect(stats.textContent).toMatch(/Hits/i);
    await act(async () => {
      await setLanguage("de");
    });
    expect(stats.textContent).toContain("Treffer");
    expect(stats.textContent).toContain("Einträge");
    expect(stats.textContent).toContain("Größe");
  });

  // spec: AI-015 [M4]
  // acceptance: independent
  it("Leeren: nur nach Bestätigung, nur die gewählte Aufgabe/Frage; Abbrechen sendet nichts; danach neu geladen", async () => {
    current = mixedView;
    render(<LogBody desktop={noDialog} />);
    await table();
    await pick("ai-log-cache-definition", "title (2 entries)");
    const clear = () => document.querySelector("[data-ai-log-clear]") as HTMLElement;
    fireEvent.click(clear());
    const confirm = await waitFor(() => {
      const el = document.querySelector("[data-ai-log-clear-confirm]") as HTMLElement | null;
      expect(el).not.toBeNull();
      return el as HTMLElement;
    });
    fireEvent.click(within(confirm).getByRole("button", { name: /cancel/i }));
    expect(calls("ai.cacheClear")).toEqual([]);
    fireEvent.click(clear());
    const confirm2 = await waitFor(() => document.querySelector("[data-ai-log-clear-confirm]") as HTMLElement);
    const loads = calls("ai.costLog").length;
    const ok = within(confirm2).getAllByRole("button").find((b) => !/cancel/i.test(b.textContent ?? "")) as HTMLElement;
    fireEvent.click(ok);
    await waitFor(() => expect(calls("ai.cacheClear").map((c) => c.args)).toEqual([{ definitionId: "title" }]));
    await waitFor(() => expect(calls("ai.costLog").length).toBeGreaterThan(loads));
    expect(document.querySelector('[data-ai-log-message="ok"]')?.textContent ?? "").toContain("2");
  });

  // spec: AI-015 [M4]
  // acceptance: independent
  it("Übernehmen: Pfad mit Leerzeichen und Umlauten geht unverändert an den Kern; Ergebnis wird gemeldet", async () => {
    core.handlers.set("ai.cacheImport", () => ({ read: 22, imported: 20, keptExisting: 2 }));
    render(<LogBody desktop={noDialog} />);
    await table();
    fireEvent.click(document.querySelector("[data-ai-log-import]") as HTMLElement);
    const box = await waitFor(() => document.querySelector("[data-ai-log-import-path]") as HTMLElement);
    fireEvent.change(within(box).getByRole("textbox"), { target: { value: SRC_PATH } });
    fireEvent.click(within(box).getAllByRole("button")[0]);
    await waitFor(() => expect(calls("ai.cacheImport").map((c) => c.args)).toEqual([{ path: SRC_PATH }]));
    await waitFor(() => expect(document.querySelector('[data-ai-log-message="ok"]')?.textContent ?? "").toMatch(/20/));
  });

  // spec: AI-015 [M4]
  // acceptance: independent
  it("Übernehmen abgewiesen: keine Crawl-Datei, neuere Version, fehlende Datei, geöffnete Datei → verständliche Meldung (de/en), kein Schlüsseltext", async () => {
    const errors: [string, Json][] = [
      ["err-not-a-crawl-file", { path: SRC_PATH }],
      ["err-crawl-newer-version", { path: SRC_PATH, found: 99, supported: 12 }],
      ["err-file-not-found", { path: SRC_PATH }],
      ["err-ai-cache-same-file", {}],
    ];
    for (const lang of ["en", "de"] as const) {
      for (const [key, args] of errors) {
        cleanup();
        core.handlers.set("ai.cacheImport", () => {
          throw new IpcError(localError("InvalidInput", key, args));
        });
        await act(async () => {
          await setLanguage(lang);
        });
        render(<LogBody desktop={noDialog} />);
        await table();
        fireEvent.click(document.querySelector("[data-ai-log-import]") as HTMLElement);
        const box = await waitFor(() => document.querySelector("[data-ai-log-import-path]") as HTMLElement);
        fireEvent.change(within(box).getByRole("textbox"), { target: { value: SRC_PATH } });
        fireEvent.click(within(box).getAllByRole("button")[0]);
        const alert = await screen.findByRole("alert");
        expect(alert.textContent ?? "", `${lang} ${key}`).not.toMatch(/err-|\{|\$/);
        expect((alert.textContent ?? "").length, `${lang} ${key}`).toBeGreaterThan(10);
      }
    }
  });
});

describe("AI-020: Sperre bei fremdem Writer und unterbrochenem Crawl", () => {
  // spec: AI-015 [M4]
  // spec: AI-020 [M4]
  // acceptance: independent
  it("fremder Writer: Leeren und Übernehmen deaktiviert mit „gestartet von cli (PID 4242) – Steuerung nur dort“; kein Aufruf", async () => {
    useSession.setState({ crawl: FOREIGN });
    await act(async () => {
      await setLanguage("de");
    });
    render(<LogBody desktop={noDialog} />);
    await table();
    const note = await waitFor(() => document.querySelector("[data-ai-log-lock]") as HTMLElement);
    expect(note.textContent).toBe("gestartet von cli (PID 4242) – Steuerung nur dort");
    expect((document.querySelector("[data-ai-log-clear]") as HTMLButtonElement).disabled).toBe(true);
    expect((document.querySelector("[data-ai-log-import]") as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(document.querySelector("[data-ai-log-clear]") as HTMLElement);
    fireEvent.click(document.querySelector("[data-ai-log-import]") as HTMLElement);
    expect(calls("ai.cacheClear")).toEqual([]);
    expect(calls("ai.cacheImport")).toEqual([]);
    // Kosten und Statistik bleiben lesbar.
    expect(rowCount()).toBe(3);
  });

  // spec: AI-015 [M4]
  // spec: AI-020 [M4]
  // acceptance: independent
  it("unterbrochener Crawl: deaktiviert mit „Crawl ist unterbrochen – zuerst fortsetzen oder stoppen“ bzw. „Crawl was interrupted – resume or stop it first“", async () => {
    useSession.setState({ crawl: INTERRUPTED });
    render(<LogBody desktop={noDialog} />);
    await table();
    const note = await waitFor(() => document.querySelector("[data-ai-log-lock]") as HTMLElement);
    expect(note.textContent).toBe("Crawl was interrupted – resume or stop it first");
    expect((document.querySelector("[data-ai-log-clear]") as HTMLButtonElement).disabled).toBe(true);
    expect((document.querySelector("[data-ai-log-import]") as HTMLButtonElement).disabled).toBe(true);
    await act(async () => {
      await setLanguage("de");
    });
    expect(note.textContent).toBe("Crawl ist unterbrochen – zuerst fortsetzen oder stoppen");
    expect(calls("ai.cacheClear")).toEqual([]);
  });
});
