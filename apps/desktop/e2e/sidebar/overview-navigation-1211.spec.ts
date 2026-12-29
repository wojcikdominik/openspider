// Fix-Paket 1.1.1, Nachträge 11.12.2026 (Tester-Rückmeldung) im Browser: ganze Overview-Zeile als Klickziel und Summary-Zeilen
// (UI-060), ein Navigationsziel wirkt genau einmal (Folge Seitenleiste → „Übersicht“ → Gruppe, UI-060), ruhige Filterleiste
// (UI-006). Ganze App gegen die Vertrags-Fixture der Tabelle (Mock-Kern), Overview-Antwort mit den Summary-Werten von fx-ui-basic.
import { expect, test, type Page } from "@playwright/test";
import fixture from "./sidebar-dto.json" with { type: "json" };
import tickFixture from "../../src/ipc/__fixtures__/Tick.json" with { type: "json" };

const page0 = "/src/features/table/fixtures/u10-contract.html";

test.beforeEach(async ({ page }) => {
  await page.clock.install({ time: new Date("2026-10-18T10:00:00Z") });
  await page.goto(page0);
  await expect(page.getByRole("navigation", { name: "Data views", exact: true }).getByRole("tab", { name: "Internal", exact: true })).toBeVisible();
  await page.evaluate(async ({ summary, analysis, issues, tick }) => {
    const core = window.__osMock!;
    type Tab = { id: string; filters: { id: string; count?: number | null; issue?: unknown }[] };
    const tabs = await core.transport().invoke<Tab[]>("catalog.tabs", {});
    // The shared count of the sidebar: summary of fx-ui-basic, filters and counts of the table fixture. AMP's 4xx filter is
    // an issue (Technik group).
    const overview = { summary, ageMs: 0, tabs: tabs.map(tab => ({ tab: tab.id, filters: tab.filters.map(f => ({ ...f,
      ...(tab.id === "AMP" && f.id === "Client Error (4xx)" ? { issue: { issueType: "issue", priority: "high" } } : {}) })) })) };
    core.handlers.set("sidebar.overview", () => structuredClone(overview));
    core.handlers.set("sidebar.issues", () => issues);
    core.handlers.set("analysis.status", () => analysis);
    // Like the core, the tab catalog carries no counts: they arrive with the table's count answer.
    core.handlers.set("catalog.tabs", () => tabs.map(tab => ({ ...tab, filters: tab.filters.map(f => ({ ...f, count: null })) })));
    const counts = core.handlers.get("catalog.filterCounts")!;
    const gate = window as unknown as { countsHeld?: Promise<void>; releaseCounts?: () => void };
    core.handlers.set("catalog.filterCounts", async (args, ctx) => { await gate.countsHeld; return counts(args, ctx); });
    const path = "/src/state/tabs.ts";
    const { useTabs } = await import(/* @vite-ignore */ path);
    await useTabs.getState().load();
    core.emit("main", { kind: "tick", tick: { ...tick, notices: [], crawl: { ...tick.crawl, phase: "completed" } } } as never);
  }, { summary: fixture.overview.summary, analysis: fixture.analysis, issues: fixture.issues, tick: tickFixture });
  await expect(sidebar(page).getByRole("table", { name: "AMP", exact: true })).toBeVisible();
});

const sidebar = (page: Page) => page.getByRole("complementary", { name: "Sidebar" });
const topTab = (page: Page, name: string) => page.getByRole("navigation", { name: "Data views", exact: true }).getByRole("tab", { name, exact: true });
const group = (page: Page, id: string) => page.locator(`.u34-nav [data-group="${id}"] .u34-nav-button`);
const activeChip = (page: Page) => page.locator('.u34-chips button[aria-pressed="true"]');
const overviewRow = (page: Page, table: string, name: RegExp) => sidebar(page).getByRole("table", { name: table, exact: true }).getByRole("row", { name });

// spec: UI-060 (Nachtrag 11.12.2026: ganze Zeile als Klickziel)
// spec: UI-061 (Nachtrag 11.12.2026: Kennzeichnung nur bei Treffern)
test("a click on the count of an Overview filter row navigates like the name; Summary rows Internal/External navigate", async ({ page }) => {
  const row = overviewRow(page, "AMP", /Client Error/);
  await expect(row.locator(".os-sidebar-badge")).toBeVisible();
  await expect(overviewRow(page, "AMP", /Unlinked/).locator(".os-sidebar-badge")).toHaveCount(0);
  await row.getByRole("cell").first().click();
  await expect(topTab(page, "AMP")).toHaveAttribute("aria-selected", "true");
  await expect(activeChip(page)).toHaveText(/^Client Error \(4xx\)/i);
  await expect(row.getByRole("button", { name: /^Client Error \(4xx\)$/i })).toHaveAttribute("aria-current", "true");
  // The share column of another row.
  await overviewRow(page, "External", /^All/).getByRole("cell").last().click();
  await expect(topTab(page, "External")).toHaveAttribute("aria-selected", "true");
  await expect(activeChip(page)).toHaveText(/^All/);
  const summary = sidebar(page).getByRole("table", { name: "Summary", exact: true });
  await summary.getByRole("row", { name: /^Total Internal URLs/ }).getByRole("cell").first().click();
  await expect(topTab(page, "Internal")).toHaveAttribute("aria-selected", "true");
  await expect(activeChip(page)).toHaveText(/^All/);
  await summary.getByRole("row", { name: /^Total External URLs/ }).getByRole("cell").last().click();
  await expect(topTab(page, "External")).toHaveAttribute("aria-selected", "true");
  await summary.getByRole("row", { name: /^Total URLs Crawled/ }).getByRole("cell").first().click();
  await expect(topTab(page, "External")).toHaveAttribute("aria-selected", "true");
  await expect(activeChip(page)).toHaveText(/^All/);
});

// spec: UI-060 (Nachtrag 11.12.2026: ein Navigationsziel wirkt genau einmal)
// spec: UI-004
test("sidebar click on a Technik tab → „Overview“ → group URLs shows a URLs tab; the search of the target tab stays", async ({ page }) => {
  await overviewRow(page, "AMP", /Client Error/).getByRole("cell").first().click();
  await expect(topTab(page, "AMP")).toHaveAttribute("aria-selected", "true");
  const search = page.getByLabel("Search Address", { exact: true });
  await search.fill("missing");
  await search.press("Enter");
  await expect(page.getByText(/Search active/)).toBeVisible();
  await group(page, "overview").click();
  await expect(page.locator("[data-dashboard]")).toBeVisible();
  await group(page, "urls").click();
  await expect(topTab(page, "Internal")).toHaveAttribute("aria-selected", "true");
  await expect(topTab(page, "AMP")).toHaveCount(0);
  await expect(page.getByLabel("Search Address", { exact: true })).toHaveValue("");
  // Back to the Technik group: AMP with its filter and the search unchanged.
  await group(page, "technical").click();
  await expect(topTab(page, "AMP")).toHaveAttribute("aria-selected", "true");
  await expect(activeChip(page)).toHaveText(/^Client Error \(4xx\)/i);
  await expect(page.getByLabel("Search Address", { exact: true })).toHaveValue("missing");
});

// spec: UI-006 (Nachtrag 11.12.2026: ruhige Filterleiste)
test("with the shared count at hand the active chip carries its count from the first frame and the next element does not move when the late table answer arrives", async ({ page }) => {
  await group(page, "overview").click();
  await expect(page.locator("[data-dashboard]")).toBeVisible();
  // Hold the table's count answer and record every text the active chip shows from the tab change on.
  await page.evaluate(() => {
    const w = window as unknown as { countsHeld?: Promise<void>; releaseCounts?: () => void; chipTexts: string[] };
    w.countsHeld = new Promise(resolve => { w.releaseCounts = resolve; });
    w.chipTexts = [];
    const note = () => { const chip = document.querySelector('.u34-chips button[aria-pressed="true"]'); if (chip) w.chipTexts.push(chip.textContent ?? ""); };
    new MutationObserver(note).observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true });
  });
  await group(page, "urls").click();
  await expect(activeChip(page)).toHaveText("All (3)");
  // The other chips still wait for the table answer (no count yet).
  await expect(page.locator(".u34-chips button").nth(1)).toHaveText(/^Client Error \(4xx\)$/i);
  const edge = () => page.evaluate(() => document.querySelector('.u34-chips button[aria-pressed="true"]')!.nextElementSibling!.getBoundingClientRect().left);
  const before = await edge();
  await page.evaluate(() => (window as unknown as { releaseCounts: () => void }).releaseCounts());
  await expect(page.locator(".u34-chips button").nth(1)).toHaveText(/^Client Error \(4xx\) \(1\)$/i);
  await expect(activeChip(page)).toHaveText("All (3)");
  expect(Math.abs((await edge()) - before)).toBeLessThanOrEqual(1);
  const texts = await page.evaluate(() => (window as unknown as { chipTexts: string[] }).chipTexts);
  expect(texts.length).toBeGreaterThan(0);
  expect(texts.filter(text => text !== "All (3)")).toEqual([]);
});

// spec: UI-060 (Ergänzung 11.12.2026: Klick bei offener Ansicht „Übersicht“ wirkt sofort)
test("with „Overview“ open a click on an Overview filter row shows the tabs at once; then Overview → another group shows that group's tab", async ({ page }) => {
  await group(page, "overview").click();
  await expect(page.locator("[data-dashboard]")).toBeVisible();
  await overviewRow(page, "AMP", /Client Error/).getByRole("cell").first().click();
  await expect(page.locator("[data-dashboard]")).toHaveCount(0);
  await expect(topTab(page, "AMP")).toHaveAttribute("aria-selected", "true");
  await expect(activeChip(page)).toHaveText(/^Client Error \(4xx\)/i);
  await group(page, "overview").click();
  await expect(page.locator("[data-dashboard]")).toBeVisible();
  await group(page, "urls").click();
  await expect(topTab(page, "Internal")).toHaveAttribute("aria-selected", "true");
  await expect(topTab(page, "AMP")).toHaveCount(0);
  await expect(activeChip(page)).toHaveText(/^All/);
});
