// M4-U02: Ansicht „KI-Protokoll“ (08 AI-014, Nachtrag 28.11.2026) und Cache-Oberfläche (08 AI-015, Nachtrag 28.11.2026) im
// Frontend. Fixture: MockCore mit `ai.costLog` in der Form des Kerns (`crates/os-app/src/dto/ai_log.rs`), Werte wie
// `tests/fixtures/ai/log/requests.json` (Szenario `three`: 3 × mock-claude mit 1.000/200 Tokens, 2.000 µUSD je Zeile).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { IpcError, localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { runAction } from "../../../ui/actions";
import { allMenuContributions } from "../../../ui/menu/registry";
import { DEFAULT_APPEARANCE } from "../../../ui/tokens/theme";
import { useExportDialog } from "../../export/model";
import { setAiPreview } from "../preview";
import { AiLogHost, AI_LOG_ACTION, openAiLog, useAiLog } from "./AiLogHost";
import { LogBody, type LogDesktop } from "./LogView";
import { dayBound, filterArgs, NO_FILTER, usd6, type LogTotals, type LogView, type OffsetFor } from "./api";

const COLUMNS = [
  "Timestamp", "Run", "Task", "Provider", "Model", "Endpoint", "Reasoning Level", "Address", "Question/Prompt Version",
  "Input Tokens", "Cached Input Tokens", "Cache Write Tokens", "Output Tokens", "Reasoning Tokens", "Images",
  "Token Cost (USD)", "Fixed Fees (USD)", "Regional Uplift (USD)", "Cost (USD)", "Computed Cost (USD)", "Price Source",
  "Batch", "Cache Hit", "Status", "HTTP Status", "Error Code", "Refusal Reason", "Duration ms", "Provider Request ID",
  "Retries", "Flags",
];

function row(i: number, reasoning = ""): string[] {
  const cells: Record<string, string> = {
    Timestamp: `2026-11-24T10:00:0${i}Z`, Run: "1", Task: "decision", Provider: "anthropic", Model: "mock-claude",
    Endpoint: "messages", Address: `http://ai.test:8080/${"abc"[i]}/`, "Question/Prompt Version": "t-page-type@1.0.0",
    "Input Tokens": "1000", "Output Tokens": "200", "Reasoning Tokens": reasoning, Images: "0", "Token Cost (USD)": "0.002000",
    "Fixed Fees (USD)": "0.000000", "Regional Uplift (USD)": "0.000000", "Cost (USD)": "0.002000", "Computed Cost (USD)": "0.002000",
    "Price Source": "table", "Cache Hit": "false", Status: "Success", "HTTP Status": "200", "Duration ms": "40", Retries: "0",
  };
  return COLUMNS.map((c) => cells[c] ?? "");
}

function totals(reasoning = 0, requests = 3): LogTotals {
  return {
    task: "decision", model: "mock-claude", requests, inputTokens: 1000 * requests, cachedInputTokens: 0, cacheWriteTokens: 0,
    outputTokens: 200 * requests, reasoningTokens: reasoning, images: 0, tokenCostMicroUsd: 2000 * requests, fixedFeesMicroUsd: 0,
    regionalUpliftMicroUsd: 0, costMicroUsd: 2000 * requests, computedCostMicroUsd: 2000 * requests,
  };
}

function view(rows: string[][], t: LogTotals): LogView {
  return {
    columns: COLUMNS, rows, rowCount: rows.length, rowLimit: 5000, totals: [t], total: { ...t, task: "", model: "" },
    options: { tasks: ["decision"], models: ["mock-claude"], statuses: ["Success"], first: "2026-11-24T10:00:00Z", last: "2026-11-24T10:00:02Z" },
    cache: { hits: 1, entries: 5, refusals: 1, sizeBytes: 2048, definitions: [{ id: "t-page-type", entries: 3 }, { id: "title", entries: 2 }] },
    writable: true,
  };
}

const THREE = view([row(0), row(1), row(2)], totals());

let core: MockCore;
let response: LogView | ((args: Record<string, string>) => LogView);
let logCalls: Record<string, string>[];

function crawl(phase: CrawlStatus["phase"], owner: CrawlStatus["owner"]): CrawlStatus {
  return { crawlId: "c1", phase, mode: "spider", crawled: 3, queued: 0, discovered: 3, percent: 100, rate: 0, avgRate: 0, elapsedS: 1, pausedS: 0, activeThreads: 0, owner } as CrawlStatus;
}

beforeEach(async () => {
  core = new MockCore();
  logCalls = [];
  response = THREE;
  core.handlers.set("ai.costLog", (args) => {
    const a = (args ?? {}) as Record<string, string>;
    logCalls.push(a);
    return typeof response === "function" ? response(a) : response;
  });
  setClient(createClient(core.transport("ai-log")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  useSession.setState({ crawl: crawl("completed", { kind: "app", pid: 1, live: false, controllable: true }) });
  useAiLog.setState({ open: false });
  useExportDialog.setState({ request: null });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null });
  await act(async () => {
    await setLanguage("en");
  });
});

const aiCalls = () => core.calls.filter((c) => c.cmd.startsWith("ai."));
const menuItem = () => allMenuContributions().flatMap((c) => (c.menu === "view" ? c.items : [])).find((i) => i.action === AI_LOG_ACTION);

function sumCell(container: HTMLElement, kind: "group" | "total", column: string): string {
  const tr = container.querySelector(`tr[data-ai-log-sum="${kind}"]`);
  return tr?.querySelector(`[data-col="${column}"]`)?.textContent ?? "";
}

describe("Ansicht KI-Protokoll (AI-014)", () => {
  // spec: AI-014 [M4]
  // Kriterium (1): Summenzeile `Input Tokens 3000`, `Output Tokens 600`, `Cost 0.006000` bei 3 mock-claude-Antworten.
  it("zeigt die Zeilen mit den Spalten aus AI-014 und die Summenzeile je Aufgabe und Modell", async () => {
    const { container } = render(<LogBody />);
    await waitFor(() => expect(container.querySelectorAll("tr[data-ai-log-row]")).toHaveLength(3));
    const headers = [...container.querySelectorAll("thead th")].map((th) => th.textContent);
    expect(headers).toEqual(COLUMNS);
    expect(sumCell(container, "group", "Input Tokens")).toBe("3000");
    expect(sumCell(container, "group", "Output Tokens")).toBe("600");
    expect(sumCell(container, "group", "Cost (USD)")).toBe("0.006000");
    expect(sumCell(container, "group", "Task")).toBe("decision");
    expect(sumCell(container, "group", "Model")).toBe("mock-claude");
    expect(container.querySelector('tr[data-ai-log-sum="group"] th')?.textContent).toBe("Total (3 requests)");
    expect(sumCell(container, "total", "Cost (USD)")).toBe("0.006000");
    expect(logCalls).toEqual([{}]);
  });

  // spec: AI-014 [M4]
  // Kriterium (2): mit `reasoning=120` zusätzlich `Reasoning Tokens 360`, `Cost 0.006000`.
  it("weist die Reasoning-Tokens in der Summenzeile aus, ohne sie doppelt zu berechnen", async () => {
    response = view([row(0, "120"), row(1, "120"), row(2, "120")], totals(360));
    const { container } = render(<LogBody />);
    await waitFor(() => expect(sumCell(container, "group", "Reasoning Tokens")).toBe("360"));
    expect(sumCell(container, "group", "Output Tokens")).toBe("600");
    expect(sumCell(container, "group", "Cost (USD)")).toBe("0.006000");
  });

  // spec: AI-014 [M4]
  // Kriterium (3), Anzeigeseite: dieselbe Zahl in Mikro-USD ergibt in der Ansicht 6 und im Tooltip 4 Nachkommastellen; die
  // Beträge kommen beide aus dem Kern (Summe der protokollierten Zeilen), die Oberfläche rechnet nichts nach (ganzzahlig).
  it("formatiert Mikro-USD ganzzahlig, ohne Rundung", () => {
    expect(usd6(6_000)).toBe("0.006000");
    expect(usd6(12_400, ",")).toBe("0,012400");
    expect(usd6(3_210_000_001)).toBe("3210.000001");
  });

  // spec: AI-014 [M4]
  // Kriterium (4): Jeder Filter geht an den Kern; die Ansicht zeigt Zeilen und Summenzeile aus derselben Antwort.
  it("schickt den Zeitraum als Filter an den Kern und zeigt Zeilen und Summen der gefilterten Antwort", async () => {
    response = (a) => (a.from ? view([row(2)], totals(0, 1)) : THREE);
    const { container } = render(<LogBody />);
    await waitFor(() => expect(container.querySelectorAll("tr[data-ai-log-row]")).toHaveLength(3));
    fireEvent.change(screen.getByRole("textbox", { name: /^From/ }), { target: { value: "2026-11-25" } });
    await waitFor(() => expect(container.querySelectorAll("tr[data-ai-log-row]")).toHaveLength(1));
    // Ein Tag meint den Tag in Ortszeit (U02-N1): Untergrenze 00:00 mit dem Offset der Ortszeit.
    expect(logCalls.at(-1)).toEqual({ from: dayBound("2026-11-25", "from") });
    expect(logCalls.at(-1)?.from).toMatch(/^2026-11-25T00:00:00\.000[+-]\d{2}:\d{2}$/);
    expect(sumCell(container, "group", "Input Tokens")).toBe("1000");
    expect(sumCell(container, "total", "Cost (USD)")).toBe("0.002000");
    expect(filterArgs({ ...NO_FILTER, task: "decision", model: " ", status: "Success" })).toEqual({ task: "decision", status: "Success" });
  });

  // spec: AI-014 [M4]
  // U02-N1: Tage in Ortszeit, Wechsel über Mitternacht und Sommer-/Winterzeit; Zeitpunkte gehen unverändert an den Kern.
  it("macht aus einem Tag Zeitpunkte in Ortszeit mit Offset (ganzer Tag, einschließlich)", () => {
    const cet: OffsetFor = () => 60;
    const ny: OffsetFor = () => -300;
    expect(dayBound("2026-11-25", "from", cet)).toBe("2026-11-25T00:00:00.000+01:00");
    expect(dayBound("2026-11-25", "to", cet)).toBe("2026-11-25T23:59:59.999+01:00");
    expect(dayBound("2026-11-25", "from", ny)).toBe("2026-11-25T00:00:00.000-05:00");
    expect(dayBound("2026-11-25", "to", () => 330)).toBe("2026-11-25T23:59:59.999+05:30");
    // Zeitumstellung am 29.03.2026 (MEZ → MESZ): der Offset gilt je Wanduhrzeit.
    const berlin: OffsetFor = (_y, m, d, h) => (m > 3 || (m === 3 && (d > 29 || (d === 29 && h >= 3))) ? 120 : 60);
    expect(dayBound("2026-03-29", "from", berlin)).toBe("2026-03-29T00:00:00.000+01:00");
    expect(dayBound("2026-03-29", "to", berlin)).toBe("2026-03-29T23:59:59.999+02:00");
    expect(dayBound(" 2026-11-25T10:30:00+01:00 ", "from", cet)).toBe("2026-11-25T10:30:00+01:00");
    expect(dayBound("gestern", "to", cet)).toBe("gestern");
    expect(filterArgs({ ...NO_FILTER, from: "2026-11-25", to: "2026-11-25" }, cet)).toEqual({
      from: "2026-11-25T00:00:00.000+01:00",
      to: "2026-11-25T23:59:59.999+01:00",
    });
  });

  // spec: AI-014 [M4]
  it("zeigt „Bis vor Von“ als Feldfehler am Feld Bis", async () => {
    response = (a) => {
      if (a.from && a.to) throw new IpcError({ ...localError("InvalidInput", "err-ai-log-range", {}), field: "to" });
      return THREE;
    };
    render(<LogBody />);
    await screen.findAllByRole("row");
    fireEvent.change(screen.getByRole("textbox", { name: /^To/ }), { target: { value: "2026-11-24" } });
    fireEvent.change(screen.getByRole("textbox", { name: /^From/ }), { target: { value: "2026-11-25" } });
    await screen.findByText("“To” is before “From”.");
  });

  // spec: AI-014 [M4]
  it("zeigt einen ungültigen Zeitraum am Feld und die gekürzte Zeilenliste mit Hinweis", async () => {
    response = (a) => {
      if (a.to) throw new IpcError({ ...localError("InvalidInput", "err-ai-log-date", { value: a.to }), field: "to" });
      return { ...THREE, rowCount: 7000 };
    };
    render(<LogBody />);
    await screen.findByText("Showing the first 3 of 7,000 rows; the totals cover all 7,000.");
    const to = screen.getByRole("textbox", { name: /^To/ });
    // Zwischenstände gehen nicht an den Kern, erst ein vollständiger Tag oder das Verlassen des Felds.
    fireEvent.change(to, { target: { value: "24.11" } });
    expect(logCalls.some((a) => "to" in a)).toBe(false);
    fireEvent.blur(to);
    await screen.findByText('Invalid date "24.11" (expected YYYY-MM-DD or an instant with offset).');
    fireEvent.change(to, { target: { value: "24.11.2026" } });
    fireEvent.blur(to);
    await screen.findByText('Invalid date "24.11.2026" (expected YYYY-MM-DD or an instant with offset).');
  });

  // spec: AI-014 [M4]
  // Kriterium (5): Der Export der Ansicht ist der vorhandene Export `AI:Request Log` (Exportdialog), mit Hinweis, dass er die
  // Filter der Ansicht nicht übernimmt und keine Summenzeile enthält.
  it("öffnet den Exportdialog für AI:Request Log und weist auf das ganze Protokoll hin", async () => {
    render(<LogBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Export …" }));
    expect(useExportDialog.getState().request).toEqual({ kind: "bulk", name: "AI:Request Log" });
    expect(screen.getByText(/always contains the whole log – without the filters of this view and without total rows/)).toBeTruthy();
  });

  // spec: AI-014 [M4]
  // spec: UI-121
  it("Deutsch: Beträge mit Komma, Beschriftungen übersetzt", async () => {
    await act(async () => {
      await setLanguage("de");
    });
    const { container } = render(<LogBody />);
    await waitFor(() => expect(sumCell(container, "group", "Cost (USD)")).toBe("0,006000"));
    expect(container.querySelector('tr[data-ai-log-row="0"] [data-col="Cost (USD)"]')?.textContent).toBe("0,002000");
    expect(container.querySelector('tr[data-ai-log-sum="group"] th')?.textContent).toBe("Summe (3 Anfragen)");
    expect(screen.getByRole("button", { name: "Exportieren …" })).toBeTruthy();
  });
});

describe("Schalter KI (Vorschau) und Menü (AI-014, K4-57)", () => {
  // spec: AI-014 [M4]
  // Kriterium (6): Schalter aus → keine Ansicht, kein Menüeintrag, kein Command; an → Eintrag im Menü „Ansicht“, die Aktion
  // öffnet die Ansicht; wieder aus → Eintrag und Ansicht verschwinden ohne Neustart.
  it("ohne Schalter weder Menüeintrag noch Ansicht noch KI-Aufruf", async () => {
    const { container } = render(<AiLogHost />);
    expect(menuItem()).toBeUndefined();
    act(() => openAiLog());
    expect(container.innerHTML).toBe("");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(runAction(AI_LOG_ACTION, { source: "menu" })).toBe(false);
    expect(aiCalls()).toEqual([]);

    act(() => useAiLog.setState({ open: false }));
    await act(async () => {
      await setAiPreview(true);
    });
    const item = menuItem();
    expect(item).toMatchObject({ id: "view.aiLog", labelKey: "ai-log-menu" });
    expect(item?.enabled?.({ hasCrawl: true })).toBe(true);
    expect(item?.enabled?.({ hasCrawl: false })).toBe(false);
    act(() => {
      runAction(AI_LOG_ACTION, { source: "menu" });
    });
    const dialog = await screen.findByRole("dialog", { name: "AI Log" });
    await waitFor(() => expect(within(dialog).getAllByRole("row").length).toBeGreaterThan(3));

    await act(async () => {
      await setAiPreview(false);
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(menuItem()).toBeUndefined();
    expect(useAiLog.getState().open).toBe(false);
  });
});

describe("Cache-Oberfläche (AI-015)", () => {
  // spec: AI-015 [M4]
  it("zeigt die Cache-Statistik (Treffer, Einträge, Größe) im KI-Protokoll", async () => {
    const { container } = render(<LogBody />);
    await waitFor(() => expect(container.querySelector('[data-stat="hits"]')?.textContent).toBe("1"));
    expect(container.querySelector('[data-stat="entries"]')?.textContent).toBe("5 (of which refusals: 1)");
    expect(container.querySelector('[data-stat="size"]')?.textContent).toBe("2.05 KB");
  });

  // spec: AI-015 [M4]
  it("leert den Cache einer Aufgabe/Frage erst nach Bestätigung und lädt die Statistik neu", async () => {
    const cleared: unknown[] = [];
    core.handlers.set("ai.cacheClear", (args) => {
      cleared.push(args);
      return { removed: 3 };
    });
    render(<LogBody />);
    fireEvent.click(await screen.findByRole("button", { name: "Clear cache for task/question …" }));
    expect(cleared).toEqual([]);
    expect(screen.getByText(/3 entries for "t-page-type" will be removed from the cache/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    await screen.findByText("3 entries removed.");
    expect(cleared).toEqual([{ definitionId: "t-page-type" }]);
    await waitFor(() => expect(logCalls.length).toBeGreaterThanOrEqual(2));
  });

  // spec: AI-015 [M4]
  // „KI-Cache aus anderer Crawl-Datei übernehmen…“: native Dateiauswahl; ohne sie (Browser) ein Pfadfeld. Fehler des Kerns
  // (keine Crawl-Datei, neuere Version) erscheinen als Meldung.
  it("übernimmt den Cache aus einer gewählten Crawl-Datei und meldet Fehler des Kerns", async () => {
    const imported: unknown[] = [];
    core.handlers.set("ai.cacheImport", (args) => {
      imported.push(args);
      const path = (args as { path: string }).path;
      if (path.endsWith("notes.txt")) throw new IpcError(localError("Store", "err-not-a-crawl-file", { path }));
      if (path.endsWith("newer.ospider")) throw new IpcError(localError("Store", "err-crawl-newer-version", { path, found: 99, supported: 6 }));
      return { read: 5, imported: 4, keptExisting: 1 };
    });
    let next: string | null = "/data/previous.ospider";
    const desktop: LogDesktop = { chooseCrawlFile: () => Promise.resolve(next) };
    render(<LogBody desktop={desktop} />);
    const button = await screen.findByRole("button", { name: "Import AI cache from another crawl file …" });
    fireEvent.click(button);
    await screen.findByText("4 entries imported, 1 already present.");
    next = "/data/notes.txt";
    fireEvent.click(button);
    await screen.findByText("The file is not an OpenSpider crawl file: /data/notes.txt");
    next = "/data/newer.ospider";
    fireEvent.click(button);
    await screen.findByText("The file comes from a newer OpenSpider version (schema 99, supported up to 6).");
    next = null;
    fireEvent.click(button);
    expect(imported).toHaveLength(3);
  });

  // spec: AI-015 [M4]
  it("ohne native Dateiauswahl: Pfad eingeben und übernehmen", async () => {
    core.handlers.set("ai.cacheImport", () => ({ read: 2, imported: 2, keptExisting: 0 }));
    render(<LogBody desktop={{ chooseCrawlFile: () => null }} />);
    fireEvent.click(await screen.findByRole("button", { name: "Import AI cache from another crawl file …" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Path of the crawl file" }), { target: { value: "/data/a.ospider" } });
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await screen.findByText("2 entries imported, 0 already present.");
  });

  // spec: AI-015 [M4]
  // spec: AI-020 [M4]
  // Fremder Writer bzw. unterbrochener Crawl: „Cache leeren“ und „Übernehmen“ deaktiviert mit dem Hinweis aus 08 AI-020.
  it("sperrt Leeren und Übernehmen bei fremdem Writer und unterbrochenem Crawl mit Hinweis", async () => {
    useSession.setState({ crawl: crawl("running", { kind: "cli", pid: 4242, live: true, controllable: false }) });
    const { unmount } = render(<LogBody />);
    await screen.findByText("started by cli (PID 4242) – control only there");
    expect(screen.getByRole("button", { name: "Clear cache for task/question …" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Import AI cache from another crawl file …" })).toBeDisabled();
    unmount();

    useSession.setState({ crawl: crawl("incomplete", { kind: "app", pid: 77, live: false, controllable: true }) });
    render(<LogBody />);
    await screen.findByText("Crawl was interrupted – resume or stop it first");
    expect(screen.getByRole("button", { name: "Clear cache for task/question …" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Import AI cache from another crawl file …" })).toBeDisabled();
    expect(core.calls.some((c) => c.cmd === "ai.cacheClear" || c.cmd === "ai.cacheImport")).toBe(false);
  });
});

describe("Ollama Cloud", () => {
  // spec: AI-014
  // spec: AI-006
  it("zeigt die Kosten als unbekannt, nie als 0", () => {
    const cells = row(0).map((c, i) => (COLUMNS[i] === "Provider" ? "Ollama Cloud" : COLUMNS[i].includes("(USD)") ? "" : COLUMNS[i] === "Flags" ? "price_unknown" : c));
    const cloud = { ...totals(0, 1), provider: "Ollama Cloud", costMicroUsd: 0, priceUnknown: 1 };
    core.handlers.set("ai.costLog", () => view([cells], cloud));
    const { container } = render(<LogBody />);
    return waitFor(() => {
      expect(container.querySelector('[data-ai-log-row] [data-col="Cost (USD)"]')!.textContent).toBe("unknown");
      expect(container.querySelector('[data-ai-log-sum="group"] [data-col="Cost (USD)"]')!.textContent).toBe("unknown");
      expect(container.querySelector('[data-ai-log-sum="group"] [data-col="Provider"]')!.textContent).toBe("Ollama Cloud");
    });
  });
});
