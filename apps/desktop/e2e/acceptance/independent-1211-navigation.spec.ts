// acceptance: independent
// Unabhängige Abnahme Fix-Paket 1.1.1, Spec-Nachträge vom 11.12.2026 (nur aus docs/spec abgeleitet):
// - 05 UI-060 Nachtrag: ganze Zeile als Klickziel, Summary-Zeilen, „Ein Navigationsziel wirkt genau einmal“, „Klick bei offener
//   Ansicht Übersicht“, „Summary-Zeilen und Auswahl“, „Segmentwahl bei offener Ansicht Übersicht“.
// - 05 UI-061 Nachtrag „Kennzeichnung nur bei Treffern“ (Gegenprobe: das Filter-Dropdown UI-006 bleibt unverändert).
// - 05 UI-006 Nachtrag „ruhige Filterleiste“.
// Hauptfenster gegen die protokollgleiche Node-Bridge mit Mock-Kern (`support/fake-bridge.ts`, ohne os-app-bridge). Alle Antworten des
// Kerns stammen aus der Fixture unten (Tabs der Gruppen „URLs“ und „Technik“, Seitenleisten-Zählung, Tabellenzählung, Tabellenzeilen
// aus `u10-contract.json`). Oberflächensprache Englisch.
import { expect, test, type Page } from "@playwright/test";
import { startFakeBridge, type FakeBridge } from "../support/fake-bridge";
import tickFixture from "../../src/ipc/__fixtures__/Tick.json" with { type: "json" };
import contract from "../../src/features/table/fixtures/u10-contract.json" with { type: "json" };
import type { Tick } from "../../src/ipc/gen/Tick";
import type { FilterInfo } from "../../src/ipc/gen/FilterInfo";
import type { OverviewDto } from "../../src/ipc/gen/OverviewDto";
import type { TabInfo } from "../../src/ipc/gen/TabInfo";
import type { ViewOpenArgs } from "../../src/ipc/gen/ViewOpenArgs";
import type { RowsArgs } from "../../src/ipc/gen/RowsArgs";
import type { ViewSpec } from "../../src/ipc/gen/ViewSpec";

// ---------------------------------------------------------------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------------------------------------------------------------

type Issue = { issueType: "issue" | "warning" | "opportunity"; priority: "high" | "medium" | "low" };
type Row = { id: string; count: number | null; issue?: Issue };

/**
 * Seitenleisten-Zählung (UI-061) je Tab. Die Tabellenzählung (`catalog.filterCounts`) liefert für jeden Filter mit Zahl genau 1 mehr,
 * mit gleich vielen Stellen; so ist das Eintreffen der Tabellenantwort sichtbar, ohne dass sich die Breite der Zahl ändert.
 * `External: HTML` hat in der Seitenleiste keinen Wert („–“), in der Tabellenzählung 2.
 */
const SIDEBAR: Record<string, Row[]> = {
  Internal: [{ id: "All", count: 25 }, { id: "HTML", count: 20 }, { id: "Images", count: 5 }],
  External: [{ id: "All", count: 2 }, { id: "HTML", count: null }],
  "Page Titles": [
    { id: "All", count: 25 },
    { id: "Missing", count: 0, issue: { issueType: "issue", priority: "high" } },
    { id: "Duplicate", count: 2, issue: { issueType: "opportunity", priority: "medium" } },
  ],
  Canonicals: [{ id: "All", count: 25 }, { id: "Contains Canonical", count: 20 }, { id: "Missing", count: 5 }, { id: "Self Referencing", count: 15 }],
};
const TABLE_COUNT: Record<string, Record<string, number>> = {
  Internal: { All: 26, HTML: 21, Images: 6 },
  External: { All: 3, HTML: 2 },
  "Page Titles": { All: 26, Missing: 0, Duplicate: 3 },
  Canonicals: { All: 26, "Contains Canonical": 21, Missing: 6, "Self Referencing": 16 },
};
const TAB_IDS = Object.keys(SIDEBAR);

function filterInfo(row: Row, count: number | null): FilterInfo {
  return { id: row.id, labelTemplate: row.id, params: {}, count, pct: count == null ? null : (count / 25) * 100, state: { kind: "ready" }, issue: row.issue ?? null };
}

const CATALOG: TabInfo[] = TAB_IDS.map((id, i) => ({ id, defaultOrder: i, detailCapable: false, filters: SIDEBAR[id]!.map((row) => filterInfo(row, null)) }));

function overview(): OverviewDto {
  return {
    summary: [
      { key: "Total URLs Encountered", count: 29, pct: 100 },
      { key: "Total URLs Crawled", count: 25, pct: 86.2 },
      { key: "Total Internal Blocked by robots.txt", count: 2, pct: 6.9 },
      { key: "Total External Blocked by robots.txt", count: 0, pct: 0 },
      { key: "Total URLs Displayed", count: 27, pct: 93.1 },
      { key: "Total Internal URLs", count: 25, pct: 86.2 },
      { key: "Total External URLs", count: 2, pct: 6.9 },
      { key: "Total Internal Indexable URLs", count: 23, pct: 79.3 },
      { key: "Total Internal Non-Indexable URLs", count: 1, pct: 3.4 },
    ],
    tabs: TAB_IDS.map((tab) => ({ tab, filters: SIDEBAR[tab]!.map((row) => filterInfo(row, row.count)) })),
  } as unknown as OverviewDto;
}

const ISSUES = [
  { id: "Page Titles/Duplicate", tab: "Page Titles", filter: "Duplicate", type: "opportunity", priority: "medium", count: 2, pct: 8, segmentShares: [{ segment: "Shop", count: 2 }] },
];

const tick = {
  ...tickFixture,
  crawl: { ...tickFixture.crawl, phase: "completed", queued: 0, percent: 100 },
  views: [],
  ops: [],
  notices: [],
} as unknown as Tick;

interface Env {
  bridge: FakeBridge;
  /** Hält die Antworten von `catalog.filterCounts` zurück, bis `release()` gerufen wird. */
  holdCounts(): void;
  release(): void;
}

async function startEnv(): Promise<Env> {
  const bridge = await startFakeBridge();
  const core = bridge.core;
  core.settings.general.language = "en";
  let gate: Promise<void> | null = null;
  let open: (() => void) | null = null;
  const views = new Map<string, ViewSpec>();
  let nextView = 0;
  const matching = (spec?: ViewSpec) =>
    contract.rows.filter((r) => spec?.kind !== "tab" || spec.search?.kind !== "simple" || r.Address.toLowerCase().includes(spec.search.text.toLowerCase()));
  core.handlers.set("sidebar.overview", () => overview());
  core.handlers.set("sidebar.issues", () => ISSUES);
  core.handlers.set("analysis.status", () => ({ running: false, steps: [{ step: "link_score", state: "done", stale: false }] }));
  core.handlers.set("catalog.tabs", () => CATALOG);
  core.handlers.set("catalog.columns", () => contract.columns);
  core.handlers.set("catalog.filterCounts", async () => {
    if (gate) await gate;
    return {
      version: 1,
      filters: TAB_IDS.flatMap((tab) => SIDEBAR[tab]!.map((row) => ({ tab, filter: filterInfo(row, TABLE_COUNT[tab]![row.id]!) }))),
    };
  });
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "fixture", config: { ui: { columns: {} } } }));
  core.handlers.set("config.set", () => ({ invalidatedSteps: [], deferred: [] }));
  core.handlers.set("view.open", (args) => {
    const { spec } = args as ViewOpenArgs;
    const viewId = `v-${++nextView}`;
    views.set(viewId, spec);
    return { viewId, version: 1, total: matching(spec).length, state: "ready", columns: contract.columns };
  });
  core.handlers.set("view.close", () => undefined);
  core.handlers.set("view.rows", (args) => {
    const a = args as RowsArgs;
    const page = matching(views.get(a.viewId)).slice(a.offset, a.offset + a.limit);
    return {
      viewId: a.viewId, version: a.version, offset: a.offset, columns: a.columns, rowKeys: page.map((r) => r.id),
      cells: page.map((r) => a.columns.map((c) => (c === "Row" ? r.id : ((r as Record<string, unknown>)[c] ?? null)))),
    };
  });
  core.handlers.set("view.locate", () => null);
  return {
    bridge,
    holdCounts() {
      gate = new Promise<void>((resolve) => { open = resolve; });
    },
    release() {
      gate = null;
      open?.();
    },
  };
}

let env: Env;

async function openMain(page: Page, before?: () => void) {
  before?.();
  await page.goto(`/?bridge=${encodeURIComponent(env.bridge.url)}`);
  await expect(page.locator('[data-sidebar-ready="true"]')).toBeVisible({ timeout: 30_000 });
  // Die Seite erfährt den offenen Crawl aus dem nächsten Tick; wiederholen, bis die Zusammenfassung steht.
  let seq = tick.seq;
  await expect(async () => {
    env.bridge.core.emit("main", { kind: "tick", tick: { ...tick, seq: ++seq } });
    await expect(sidebar(page).getByRole("table", { name: "Summary" })).toBeVisible({ timeout: 5_000 });
  }).toPass({ timeout: 30_000 });
  await expect(dataTabs(page)).toBeVisible();
}

test.beforeEach(async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  env = await startEnv();
});
test.afterEach(async () => {
  await env.bridge.stop();
});

// ---------------------------------------------------------------------------------------------------------------------------------
// Locators
// ---------------------------------------------------------------------------------------------------------------------------------

const sidebar = (page: Page) => page.getByRole("complementary", { name: "Sidebar" });
const dataTabs = (page: Page) => page.getByRole("tablist", { name: "Data tabs" });
const activeTab = (page: Page) => dataTabs(page).locator('[role="tab"][aria-selected="true"]');
const filterBox = (page: Page) => page.getByRole("combobox", { name: "Filter", exact: true });
const quickFilters = (page: Page) => page.getByRole("group", { name: "Quick filters" });
const activeChip = (page: Page) => quickFilters(page).locator('button[aria-pressed="true"]');
const nav = (page: Page) => page.getByRole("group", { name: "Areas" });
const navButton = (page: Page, name: string) => nav(page).getByRole("button", { name, exact: true });
const dashboard = (page: Page) => page.locator("[data-dashboard]");
const searchBox = (page: Page) => page.getByRole("searchbox", { name: "Search Address" });

/** Tabelle eines Tabs in Overview (UI-061). */
const overviewTable = (page: Page, tab: string) => sidebar(page).getByRole("table", { name: tab, exact: true });
/** Filterzeile in Overview: die Zeile, deren Schaltfläche den Filternamen trägt. */
const filterRow = (page: Page, tab: string, filter: string) =>
  overviewTable(page, tab).getByRole("row").filter({ has: page.getByRole("button", { name: filter, exact: true }) });
/** Summary-Zeile über ihren Namen (mit oder ohne Schaltfläche). */
const summaryRow = (page: Page, name: string) =>
  sidebar(page).getByRole("table", { name: "Summary" }).getByRole("row").filter({ has: page.getByRole("rowheader", { name, exact: true }) });

/** Erwartet Tab-Ansicht mit `tab` aktiv und `filter` als aktivem Filter. */
async function expectTable(page: Page, tab: string, filter: string) {
  await expect(dashboard(page)).toHaveCount(0);
  await expect(dataTabs(page)).toBeVisible();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", tab);
  await expect(filterBox(page)).toHaveValue(new RegExp(`^${filter.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}( \\(.*\\))?$`));
}

async function showOverview(page: Page) {
  await navButton(page, "Overview").click();
  await expect(dashboard(page)).toBeVisible();
  await expect(dataTabs(page)).toHaveCount(0);
}

// ---------------------------------------------------------------------------------------------------------------------------------
// UI-060 – ganze Zeile als Klickziel, Summary-Zeilen
// ---------------------------------------------------------------------------------------------------------------------------------

// spec: UI-060
test("UI-060: a click on the count of a filter row sets tab and filter like the name and selects the row", async ({ page }) => {
  await openMain(page);
  const row = filterRow(page, "Canonicals", "Missing");
  await row.getByRole("cell").nth(0).click();
  await expectTable(page, "Canonicals", "Missing");
  await expect(row.getByRole("button", { name: "Missing", exact: true })).toHaveAttribute("aria-current", "true");
});

// spec: UI-060
test("UI-060: a click on the share of a filter row sets tab and filter like the name", async ({ page }) => {
  await openMain(page);
  const row = filterRow(page, "Page Titles", "Duplicate");
  await row.getByRole("cell").nth(1).click();
  await expectTable(page, "Page Titles", "Duplicate");
  await expect(row.getByRole("button", { name: "Duplicate", exact: true })).toHaveAttribute("aria-current", "true");
});

// spec: UI-060
test("UI-060: name click and count click of the same row lead to the same tab and filter", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Internal", "Images").getByRole("button", { name: "Images", exact: true }).click();
  await expectTable(page, "Internal", "Images");
  const byName = await filterBox(page).inputValue();
  await filterRow(page, "Internal", "HTML").getByRole("button", { name: "HTML", exact: true }).click();
  await expectTable(page, "Internal", "HTML");
  await filterRow(page, "Internal", "Images").getByRole("cell").nth(0).click();
  await expectTable(page, "Internal", "Images");
  expect(await filterBox(page).inputValue()).toBe(byName);
});

// spec: UI-060
test("UI-060: keyboard – the name is the row's one button; Enter on it navigates", async ({ page }) => {
  await openMain(page);
  const row = filterRow(page, "Canonicals", "Missing");
  await expect(row.getByRole("button")).toHaveCount(1);
  // Zeile und Zellen sind keine zusätzlichen Tab-Stopps.
  const extraStops = await row.evaluate((tr) => [tr, ...tr.querySelectorAll("td, th")].filter((el) => (el as HTMLElement).tabIndex >= 0).length);
  expect(extraStops).toBe(0);
  await row.getByRole("button", { name: "Missing", exact: true }).focus();
  await page.keyboard.press("Enter");
  await expectTable(page, "Canonicals", "Missing");
});

// spec: UI-060
test("UI-060: Total Internal URLs → Internal/All, Total External URLs → External/All, each as whole row", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");

  const internal = summaryRow(page, "Total Internal URLs");
  await expect(internal.getByRole("button", { name: "Total Internal URLs", exact: true })).toBeVisible();
  await internal.getByRole("cell").nth(0).click();
  await expectTable(page, "Internal", "All");

  const external = summaryRow(page, "Total External URLs");
  await expect(external.getByRole("button", { name: "Total External URLs", exact: true })).toBeVisible();
  await external.getByRole("cell").nth(1).click();
  await expectTable(page, "External", "All");

  // Der Name ist die Schaltfläche: auch er navigiert.
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  await internal.getByRole("button", { name: "Total Internal URLs", exact: true }).click();
  await expectTable(page, "Internal", "All");
});

// spec: UI-060
test("UI-060: Total URLs Crawled and the other Summary rows change neither tab nor filter and carry no button", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  const plain = [
    "Total URLs Encountered", "Total URLs Crawled", "Total Internal Blocked by robots.txt", "Total External Blocked by robots.txt",
    "Total URLs Displayed", "Total Internal Indexable URLs", "Total Internal Non-Indexable URLs",
  ];
  for (const name of plain) {
    const row = summaryRow(page, name);
    await expect(row).toHaveCount(1);
    await expect(row.getByRole("button")).toHaveCount(0);
    await row.getByRole("cell").nth(0).click();
    await row.getByRole("rowheader").click();
  }
  await expectTable(page, "Canonicals", "Missing");
});

// spec: UI-060
test("UI-060: a Summary click navigates but does not change the selection in the Overview tree (UI-102)", async ({ page }) => {
  await openMain(page);
  const selected = filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true });
  await selected.click();
  await expect(selected).toHaveAttribute("aria-current", "true");
  await summaryRow(page, "Total External URLs").getByRole("cell").nth(0).click();
  await expectTable(page, "External", "All");
  await expect(selected).toHaveAttribute("aria-current", "true");
  await expect(sidebar(page).locator('[aria-current="true"]')).toHaveCount(1);
  await summaryRow(page, "Total Internal URLs").getByRole("button", { name: "Total Internal URLs", exact: true }).click();
  await expectTable(page, "Internal", "All");
  await expect(selected).toHaveAttribute("aria-current", "true");
  await expect(sidebar(page).locator('[aria-current="true"]')).toHaveCount(1);
});

// ---------------------------------------------------------------------------------------------------------------------------------
// UI-060 – Ein Navigationsziel wirkt genau einmal
// ---------------------------------------------------------------------------------------------------------------------------------

// spec: UI-060
test("UI-060: Technik row → Übersicht → URLs: Internal is active, not the tab of the earlier sidebar click", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  await showOverview(page);
  await navButton(page, "URLs").click();
  await expectTable(page, "Internal", "All");
});

// spec: UI-060
test("UI-060: the same sequence returns to the tab last chosen in URLs (External)", async ({ page }) => {
  await openMain(page);
  await dataTabs(page).getByRole("tab", { name: "External", exact: true }).click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "External");
  await filterRow(page, "Canonicals", "Missing").getByRole("cell").nth(0).click();
  await expectTable(page, "Canonicals", "Missing");
  await showOverview(page);
  await navButton(page, "URLs").click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "External");
  await expect(filterBox(page)).not.toHaveValue(/^Missing/);
});

// spec: UI-060
test("UI-060: a search entered in the target tab before the switch stays in the search field after the return", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  await searchBox(page).fill("fixture");
  await searchBox(page).press("Enter");
  await expect(searchBox(page)).toHaveValue("fixture");
  await showOverview(page);
  await navButton(page, "URLs").click();
  await expectTable(page, "Internal", "All");
  // Rückkehr in die Gruppe „Technik“: der Ziel-Tab mit unveränderter Suche.
  await navButton(page, "Technical").click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Canonicals");
  await expect(searchBox(page)).toHaveValue("fixture");
  await expect(filterBox(page)).toHaveValue(/^Missing/);
});

// spec: UI-060
test("UI-060: a search in the target tab survives Übersicht and a direct return to the Technik group", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  await searchBox(page).fill("fixture");
  await searchBox(page).press("Enter");
  await showOverview(page);
  await navButton(page, "Technical").click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Canonicals");
  await expect(searchBox(page)).toHaveValue("fixture");
});

// spec: UI-060
test("UI-060: twice via Übersicht – the user's later choice counts, the old target is not applied again", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  await showOverview(page);
  await navButton(page, "URLs").click();
  await expectTable(page, "Internal", "All");
  await dataTabs(page).getByRole("tab", { name: "External", exact: true }).click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "External");
  await showOverview(page);
  await navButton(page, "URLs").click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "External");
  await showOverview(page);
  await navButton(page, "Technical").click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Canonicals");
});

// spec: UI-060
test("UI-060: a click in the view Übersicht (top issue) takes effect once as well", async ({ page }) => {
  await openMain(page);
  await showOverview(page);
  await dashboard(page).getByRole("button").filter({ hasText: "Duplicate" }).first().click();
  await expectTable(page, "Page Titles", "Duplicate");
  await showOverview(page);
  await navButton(page, "URLs").click();
  await expectTable(page, "Internal", "All");
});

// ---------------------------------------------------------------------------------------------------------------------------------
// UI-060 – Klick bei offener Ansicht „Übersicht“
// ---------------------------------------------------------------------------------------------------------------------------------

// spec: UI-060
test("UI-060: with Übersicht open, a filter row click shows the tabs at once with tab and filter of the row", async ({ page }) => {
  await openMain(page);
  await showOverview(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  // Danach: Übersicht und eine andere Gruppe → ein Tab dieser Gruppe.
  await showOverview(page);
  await navButton(page, "URLs").click();
  await expectTable(page, "Internal", "All");
});

// spec: UI-060
test("UI-060: with Übersicht open, a click on the count of a filter row acts at once too", async ({ page }) => {
  await openMain(page);
  await showOverview(page);
  await filterRow(page, "Page Titles", "Duplicate").getByRole("cell").nth(0).click();
  await expectTable(page, "Page Titles", "Duplicate");
  await showOverview(page);
  await navButton(page, "Technical").click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Canonicals");
});

// spec: UI-060
test("UI-060: with Übersicht open, Total External URLs shows the tabs at once with External/All", async ({ page }) => {
  await openMain(page);
  await showOverview(page);
  await summaryRow(page, "Total External URLs").getByRole("cell").nth(0).click();
  await expectTable(page, "External", "All");
  await showOverview(page);
  await navButton(page, "Technical").click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Canonicals");
});

// spec: UI-060
test("UI-060: with Übersicht open, Total URLs Crawled keeps the view Übersicht", async ({ page }) => {
  await openMain(page);
  await showOverview(page);
  await summaryRow(page, "Total URLs Crawled").getByRole("cell").nth(0).click();
  await expect(dashboard(page)).toBeVisible();
  await expect(dataTabs(page)).toHaveCount(0);
});

// ---------------------------------------------------------------------------------------------------------------------------------
// UI-060 – Segmentwahl bei offener Ansicht „Übersicht“
// ---------------------------------------------------------------------------------------------------------------------------------

async function chooseSegmentShop(page: Page) {
  const bar = sidebar(page);
  await bar.getByRole("tab", { name: "Issues", exact: true }).click();
  await bar.getByRole("button", { name: "Shop: 2", exact: true }).click();
  await expect.poll(() => env.bridge.core.calls.filter((c) => c.cmd === "sidebar.issues").at(-1)?.args).toMatchObject({ segment: { kind: "segment", name: "Shop" } });
  await bar.getByRole("tab", { name: "Overview", exact: true }).click();
}

// spec: UI-060
test("UI-060: choosing a segment with Übersicht open keeps the view and lays down no navigation target", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  await showOverview(page);
  await chooseSegmentShop(page);
  // Die Ansicht wechselt nicht …
  await expect(dashboard(page)).toBeVisible();
  await expect(dataTabs(page)).toHaveCount(0);
  // … und kein Ziel wartet: die Auswahl in der Navigation gilt.
  await navButton(page, "URLs").click();
  await expectTable(page, "Internal", "All");
});

// spec: UI-060
test("UI-060: choosing a segment in the tab view keeps the tab view", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Canonicals", "Missing").getByRole("button", { name: "Missing", exact: true }).click();
  await expectTable(page, "Canonicals", "Missing");
  await chooseSegmentShop(page);
  await expect(dataTabs(page)).toBeVisible();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Canonicals");
});

// ---------------------------------------------------------------------------------------------------------------------------------
// UI-061 – Gegenprobe Filter-Dropdown (UI-006) unverändert
// ---------------------------------------------------------------------------------------------------------------------------------

// spec: UI-061
test("UI-061: the filter dropdown still marks an issue filter with count 0 (type and priority)", async ({ page }) => {
  await openMain(page);
  await filterRow(page, "Page Titles", "All").getByRole("button", { name: "All", exact: true }).click();
  await expectTable(page, "Page Titles", "All");
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  const option = page.getByRole("option").filter({ hasText: "Missing" });
  await expect(option).toHaveCount(1);
  await expect(option).toContainText("issue");
  await expect(option).toContainText("high");
  // In Overview steht dieselbe Zeile (Anzahl 0) ohne Kennzeichnung.
  const row = filterRow(page, "Page Titles", "Missing");
  await expect(row).not.toContainText("Issue");
  await expect(row).not.toContainText("High");
});

// ---------------------------------------------------------------------------------------------------------------------------------
// UI-006 – ruhige Filterleiste
// ---------------------------------------------------------------------------------------------------------------------------------

/** Linke Kante des Elements der Filterleiste nach dem aktiven Filter (nächster Chip, sonst das Element nach der Chip-Gruppe). */
async function nextLeft(page: Page): Promise<number> {
  return activeChip(page).evaluate((chip) => {
    const next = chip.nextElementSibling ?? chip.parentElement!.nextElementSibling;
    if (!next) throw new Error("kein nächstes Element in der Filterleiste");
    return next.getBoundingClientRect().left;
  });
}

/** Zeichnet je Bild (requestAnimationFrame) aktiven Tab und Text des aktiven Filter-Chips auf. */
async function recordFrames(page: Page) {
  await page.evaluate(() => {
    const w = window as unknown as { __frames: { tab: string | null; chip: string | null }[] };
    w.__frames = [];
    const rec = () => {
      const tab = document.querySelector('[role="tablist"][aria-label="Data tabs"] [role="tab"][aria-selected="true"]');
      const chip = document.querySelector('[role="group"][aria-label="Quick filters"] button[aria-pressed="true"]');
      w.__frames.push({ tab: tab?.getAttribute("data-tab-id") ?? null, chip: chip?.textContent ?? null });
      if (w.__frames.length < 2_000) requestAnimationFrame(rec);
    };
    requestAnimationFrame(rec);
  });
}

async function firstFrameOf(page: Page, tab: string): Promise<{ tab: string | null; chip: string | null } | undefined> {
  return page.evaluate((tab) => (window as unknown as { __frames: { tab: string | null; chip: string | null }[] }).__frames.find((f) => f.tab === tab), tab);
}

// spec: UI-006
test("UI-006: tab switch with delayed table answer – the active filter carries the shared count in the first frame, the bar does not move", async ({ page }) => {
  await openMain(page, () => env.holdCounts());
  // Vorher: der aktive Filter zeigt bereits die gemeinsame Zählung (Internal: All 25), die Tabellenantwort steht aus.
  await expect(activeChip(page)).toHaveText("All (25)");
  await recordFrames(page);
  await dataTabs(page).getByRole("tab", { name: "External", exact: true }).click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "External");
  await expect(activeChip(page)).toHaveText("All (2)");
  expect(await firstFrameOf(page, "External")).toEqual({ tab: "External", chip: "All (2)" });
  const before = await nextLeft(page);
  env.release();
  // Die Tabellenantwort ist da (Zahl der Tabelle, gleich viele Stellen).
  await expect(activeChip(page)).toHaveText("All (3)");
  const after = await nextLeft(page);
  expect(Math.abs(after - before)).toBeLessThanOrEqual(1);
});

// spec: UI-006
test("UI-006: filter change from the sidebar with delayed table answer – shared count first, then the table's, the bar does not move", async ({ page }) => {
  await openMain(page, () => env.holdCounts());
  await expect(activeChip(page)).toHaveText("All (25)");
  await recordFrames(page);
  await filterRow(page, "Canonicals", "All").getByRole("button", { name: "All", exact: true }).click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Canonicals");
  await expect(activeChip(page)).toHaveText("All (25)");
  expect(await firstFrameOf(page, "Canonicals")).toEqual({ tab: "Canonicals", chip: "All (25)" });
  const before = await nextLeft(page);
  env.release();
  await expect(activeChip(page)).toHaveText("All (26)");
  const after = await nextLeft(page);
  expect(Math.abs(after - before)).toBeLessThanOrEqual(1);
});

// spec: UI-006
test("UI-006: with Übersicht open, a sidebar click shows the shared count at the active filter before the table answer", async ({ page }) => {
  await openMain(page, () => env.holdCounts());
  await showOverview(page);
  await filterRow(page, "Internal", "All").getByRole("button", { name: "All", exact: true }).click();
  await expectTable(page, "Internal", "All");
  await expect(activeChip(page)).toHaveText("All (25)");
  const before = await nextLeft(page);
  env.release();
  await expect(activeChip(page)).toHaveText("All (26)");
  const after = await nextLeft(page);
  expect(Math.abs(after - before)).toBeLessThanOrEqual(1);
});

// spec: UI-006
test("UI-006: without a value in the shared count („–“) the active filter shows no number until the table answer", async ({ page }) => {
  await openMain(page, () => env.holdCounts());
  await expect(filterRow(page, "External", "HTML").getByRole("cell").nth(0)).toHaveText("–");
  await filterRow(page, "External", "HTML").getByRole("button", { name: "HTML", exact: true }).click();
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "External");
  await expect(activeChip(page)).toHaveText("HTML");
  await expect(filterBox(page)).toHaveValue(/^HTML( \(–\))?$/);
  env.release();
  await expect(activeChip(page)).toHaveText("HTML (2)");
});
