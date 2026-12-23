// acceptance: independent – Release 1.1 ohne KI-Platzhalter in der Oberfläche (05 UI-004, Nachtrag 01.12.2026, Klärung K4-106).
// Soll laut Spec: Mit Schalter „KI“ an zeigt die Tab-Leiste genau vier KI-Tabs („AI“ seit 1.2, „AI Decisions“, „AI Suggestions“,
// „AI Search“); Modellwahl und Teilbudgets zeigen nur Aufgaben mit Funktion in 1.1, gespeicherte Werte ausgeblendeter
// Aufgaben bleiben im Profil; die Regeln der Vorschläge zeigen „Stil- und Markenregeln“ (AI-077) nicht, ein gespeicherter Wert
// bleibt; Exportmenü und Berichtsmenü nennen „AI:Embeddings“ (seit 1.2), aber nicht die zwei übrigen Bulk-Exporte und drei Berichte.
// Datenquelle: `tests/fixtures/ai/k4-106-acceptance/core-1.1.json` – der KI-Teil der Kernausgaben (catalog.tabs, export.catalog,
// ai.settingsGet) bei Schalter an. Der Rust-Test `crates/os-app/tests/acceptance_k4_106_app.rs` (shared_fixture_matches_the_core)
// prüft, dass der echte Kern genau das liefert; hier zählt, dass die Oberfläche nichts hinzufügt und nichts Ausgeblendetes zeigt.
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import core106 from "../../../../../tests/fixtures/ai/k4-106-acceptance/core-1.1.json";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { DEFAULT_MOCK_SETTINGS, MockCore } from "../../ipc/transport/mock";
import type { AppSettingsDto } from "../../ipc/gen/AppSettingsDto";
import type { TabInfo } from "../../ipc/gen/TabInfo";
import { usePrefs } from "../../state/prefs";
import { useSession } from "../../state/session";
import { useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { allMenuContributions } from "../../ui/menu/registry";
import { DEFAULT_APPEARANCE } from "../../ui/tokens/theme";
import { ConfigProvider, type ConfigContextValue } from "../config/frame/context";
import { ExportHost } from "../export/ExportHost";
import { useExportDialog } from "../export/model";
import type { ExportDesktop } from "../export/native";
import { DataTabs } from "../toptabs/TopTabs";
import type { BudgetLimits, TaskRow } from "./settings/api";
import { BudgetSetting } from "./settings/PolicyBudget";
import { SuggestionOptions } from "./settings/SuggestionOptions";
import { TaskTableView } from "./settings/TaskTable";

const AI_TAB_IDS = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];
const OFFERED_AI_TABS = AI_TAB_IDS;
const PLAIN_TABS = ["Internal", "External", "Response Codes", "Page Titles", "Custom Search"];
const HIDDEN_SEARCH_FILTERS = [
  "Blocked For AI Search Bots", "Blocked For AI User Fetchers", "Blocked For AI Training Only", "AI Search Blocked But Training Allowed",
  "Blocked For AI Crawlers By Server", "Low Content Without JavaScript", "Links Only Via JavaScript", "Headings Only Via JavaScript",
  "Structured Data Only Via JavaScript",
];
const HIDDEN_EXPORTS = ["AI:All Generated Images", "AI:All Generated Audio", "AI:Action Plan", "AI:AI Crawler Accessibility", "AI:AI Search Readiness"];
const HIDDEN_KEYWORDS = ["generated image", "generated audio", "action plan", "crawler accessibility", "search readiness", "maßnahmenplan", "zugänglichkeit"];
const isHiddenExport = (name: string) => HIDDEN_EXPORTS.includes(name) || HIDDEN_KEYWORDS.some((k) => name.toLowerCase().includes(k));

const BUDGET: BudgetLimits = { crawl: 5_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 };

function filterInfo(id: string) {
  return { id, labelTemplate: id, params: {}, count: null, pct: null, state: { kind: "ready" }, issue: null, analysisStep: null };
}

/** catalog.tabs wie der Kern bei Schalter an: übliche Tabs, dazu die KI-Tabs der Fixture mit ihren Filtern. */
function catalogTabs(): TabInfo[] {
  const plain = PLAIN_TABS.map((id) => ({ id, filters: ["All"] }));
  return [...plain, ...core106.aiTabs].map((t, i) => ({ id: t.id, defaultOrder: i, filters: t.filters.map(filterInfo), detailCapable: true }) as unknown as TabInfo);
}

/** Zeilen der Modellwahl in der Form des Kerns (Werte, die für die Darstellung nicht zählen, neutral). */
function taskRows(): TaskRow[] {
  return core106.tasks.map((r) => ({
    task: r.task, model: null, fallback: [], defaultModel: null, defaultFallback: [], isDefault: true, effectiveModel: null, effectiveFallback: [],
    models: [], reasoning: null, maxTokens: null, temperature: null, maxInputChars: null, status: "Error: Missing API key", plannedModel: null,
    assignmentError: null, offered: r.offered,
  }) as unknown as TaskRow);
}

const offeredTasks = () => core106.tasks.filter((r) => r.offered).map((r) => r.task);
const hiddenTasks = () => core106.tasks.filter((r) => !r.offered).map((r) => r.task);

function settingsOn(): AppSettingsDto {
  const base = structuredClone(DEFAULT_MOCK_SETTINGS) as unknown as { aiApp?: Record<string, unknown> };
  return { ...base, aiApp: { ...(base.aiApp ?? {}), previewEnabled: true } } as unknown as AppSettingsDto;
}

let core: MockCore;

async function start(lang: "de" | "en") {
  core = new MockCore(settingsOn());
  core.handlers.set("catalog.tabs", () => catalogTabs());
  core.handlers.set("ai.settingsSet", () => ({ tasks: taskRows() }));
  core.handlers.set("ai.settingsGet", () => ({ tasks: taskRows() }));
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: lang, languageSetting: lang });
  await act(async () => {
    await setLanguage(lang);
    await usePrefs.getState().load();
  });
}

function draftContext(values: Record<string, unknown>) {
  const set = vi.fn((path: string, v: unknown) => {
    values[path] = v;
  });
  const draft = { get: (path: string) => values[path], set };
  return { value: { draft } as unknown as ConfigContextValue, set };
}

const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0)); });

afterEach(async () => {
  await flushUiState().catch(() => undefined);
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null } as never);
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Tab-Leiste in 1.1 (K4-106)", () => {
  // spec: UI-004 [M4]
  it("zeigt mit Schalter an genau vier KI-Tabs mit „AI“; „AI Search“ ohne die neun Filter", async () => {
    useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, error: null, view: "tabs", groupActive: {} });
    await start("en");
    await act(async () => {
      await useTabs.getState().load();
    });
    const s = useTabs.getState();
    expect(s.order.filter((id) => AI_TAB_IDS.includes(id))).toEqual(OFFERED_AI_TABS);
    const search = s.catalog.find((t) => t.id === "AI Search");
    expect(search?.filters.map((f) => f.id).filter((f) => HIDDEN_SEARCH_FILTERS.includes(f))).toEqual([]);

    act(() => useTabs.getState().select("AI Search"));
    render(<DataTabs />);
    await settle();
    await screen.findByRole("tab", { name: "AI Search" });
    const shown = screen.getAllByRole("tab").map((e) => e.textContent?.trim() ?? "");
    expect(shown.filter((name) => AI_TAB_IDS.includes(name)).sort()).toEqual([...OFFERED_AI_TABS].sort());
    expect(screen.getByRole("tab", { name: "AI" })).toBeVisible();
  });
});

describe("Modellwahl und Teilbudgets in 1.1 (K4-106)", () => {
  // spec: UI-004 [M4]
  // spec: AI-011 [M4]
  it("Modellwahl zeigt nur die angebotenen Aufgaben", async () => {
    await start("de");
    const { container } = render(<TaskTableView rows={taskRows()} onSetTask={() => undefined} onReset={() => undefined} />);
    const shown = [...container.querySelectorAll("tr[data-task]")].map((e) => e.getAttribute("data-task"));
    expect(shown).toEqual(offeredTasks());
    for (const task of hiddenTasks()) expect(container.querySelector(`tr[data-task="${task}"]`)).toBeNull();
  });

  // spec: UI-004 [M4]
  // spec: AI-013 [M4]
  it("Teilbudgets zeigen nur angebotene Aufgaben; ein gespeichertes Teilbudget einer ausgeblendeten Aufgabe bleibt beim Ändern erhalten", async () => {
    await start("de");
    const ctx = draftContext({ "ai.budget": { ...BUDGET, tasks: { ai: { "ask-sql": 700_000, embedding: 300_000, decision: 1_000_000 } } } });
    render(<ConfigProvider value={ctx.value}><BudgetSetting /></ConfigProvider>);
    const decision = await screen.findByRole("textbox", { name: "Teilbudget decision (USD, leer = keines)" });
    for (const task of offeredTasks()) expect(screen.getByRole("textbox", { name: `Teilbudget ${task} (USD, leer = keines)` })).toBeInTheDocument();
    for (const task of hiddenTasks()) expect(screen.queryByRole("textbox", { name: `Teilbudget ${task} (USD, leer = keines)` })).toBeNull();
    fireEvent.change(decision, { target: { value: "1,20" } });
    expect(ctx.set).toHaveBeenLastCalledWith("ai.budget", expect.objectContaining({ tasks: { ai: { "ask-sql": 700_000, embedding: 300_000, decision: 1_200_000 } } }));
  });
});

describe("Regeln der Vorschläge in 1.1 (K4-106)", () => {
  // spec: UI-004 [M4]
  // spec: AI-077 [M4]
  it("ohne „Stil- und Markenregeln“; ein gespeichertes „aus“ bleibt beim Ändern einer anderen Regel erhalten", async () => {
    await start("de");
    const ctx = draftContext({ "ai.suggestions": { candidates: 3, repair_rounds: 2, rules: { style: false } } });
    render(<ConfigProvider value={ctx.value}><SuggestionOptions /></ConfigProvider>);
    expect(screen.queryByText(/Stil- und Markenregeln/)).toBeNull();
    const switches = screen.getAllByRole("switch");
    expect(switches.length).toBe(5);
    fireEvent.click(screen.getByRole("switch", { name: /Zeichenlänge/ }));
    expect(ctx.set).toHaveBeenLastCalledWith("ai.suggestions", expect.objectContaining({ rules: expect.objectContaining({ style: false, length: false }) }));
  });
});

describe("Export- und Berichtsmenü in 1.1 (K4-106)", () => {
  // spec: UI-004 [M4]
  it("nennt „AI:Embeddings“, aber nicht die zwei übrigen Bulk-Exporte und drei Berichte; „AI Crawler Access“ bleibt", async () => {
    await start("en");
    const item = (name: string) => ({ name, labelKey: name, enabled: true, disabledReason: null });
    const group = (names: string[]) => {
      const groups = new Map<string, string[]>();
      for (const n of names) groups.set(n.split(":")[0]!, [...(groups.get(n.split(":")[0]!) ?? []), n]);
      return [...groups].map(([key, items]) => ({ key, labelKey: key, items: items.map(item) }));
    };
    core.handlers.set("export.catalog", () => ({
      bulk: group(["Internal:All", ...core106.aiExports.bulk]),
      reports: group(["Crawl Overview", ...core106.aiExports.reports]),
      sitemaps: [],
    }));
    useExportDialog.setState({ request: null });
    useSession.setState({ ops: {}, crawl: { crawlId: "k4106" }, countsVersion: 0 } as never);
    const desktop: ExportDesktop = { choose: vi.fn(async () => null), directory: vi.fn(async () => null), reveal: vi.fn(async () => undefined) } as unknown as ExportDesktop;
    render(<ExportHost desktop={desktop} />);
    const actions = () => {
      const out: string[] = [];
      const walk = (v: unknown) => {
        if (Array.isArray(v)) v.forEach(walk);
        else if (v && typeof v === "object") {
          const o = v as Record<string, unknown>;
          if (typeof o.action === "string") out.push(o.action);
          Object.values(o).forEach(walk);
        }
      };
      walk(allMenuContributions());
      return out;
    };
    await waitFor(() => expect(actions()).toContain("export.report.AI:AI Crawler Access"));
    const names = actions().filter((a) => a.startsWith("export.bulk.") || a.startsWith("export.report.")).map((a) => a.replace(/^export\.(bulk|report)\./, ""));
    expect(names.filter(isHiddenExport)).toEqual([]);
    expect(names).toContain("AI:Embeddings");
    for (const n of [...core106.aiExports.bulk, ...core106.aiExports.reports]) expect(names).toContain(n);
  });
});
