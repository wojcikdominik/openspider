// Unabhängige Abnahme „Suche in der Overview“ (Testagent; Grundlage allein die Spec UI-149 mit UI-018, UI-060, UI-061, UI-102
// und UI-126). Bericht, Tests und Fixtures des Bauers nicht gelesen.
// acceptance: independent
//
// Hauptfenster gegen die protokollgleiche Node-Bridge mit Mock-Kern: Übersicht aus der Fixture `fx-overview-search-acceptance`,
// obere Tabelle aus `u10-contract.json`; für die Zeitmessung alle 30 Tabs aus `fx-ui-basic-catalog.json`.
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import fixture from "../../../../tests/fixtures/ui/fx-overview-search-acceptance/overview.json" with { type: "json" };
import catalogAll from "../../src/harness/fixtures/fx-ui-basic-catalog.json" with { type: "json" };
import contract from "../../src/features/table/fixtures/u10-contract.json" with { type: "json" };
import tickFixture from "../../src/ipc/__fixtures__/Tick.json" with { type: "json" };
import type { OverviewDto } from "../../src/ipc/gen/OverviewDto";
import type { RowsArgs } from "../../src/ipc/gen/RowsArgs";
import type { Tick } from "../../src/ipc/gen/Tick";
import type { ViewOpenArgs } from "../../src/ipc/gen/ViewOpenArgs";
import type { ViewSpec } from "../../src/ipc/gen/ViewSpec";
import { startFakeBridge, type FakeBridge } from "../support/fake-bridge";

// UI-149, 50 ms: Mit OS_UI149_ADVISORY=1 warnt die Grenze nur (Ja des Nutzers vom 24.12.2026). Gesetzt ist das allein in den
// WebKit-Zeitbudget-Jobs auf den geteilten GitHub-Rechnern (dort 52 bis 111 ms, auf dem Mac mini höchstens 34 ms). Verbindlich
// bleibt der strenge Lauf je Kandidat auf dem Mini (OS_VIZ_STRICT_BUDGETS=1, docs/release/checkliste-release.md).
const SEARCH_ADVISORY = process.env.OS_UI149_ADVISORY === "1" && process.env.OS_VIZ_STRICT_BUDGETS !== "1";

let bridge: FakeBridge;
let answer: OverviewDto;
let seq: number;

test.beforeEach(async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  seq = tickFixture.seq;
  answer = structuredClone(fixture) as unknown as OverviewDto;
  bridge = await startFakeBridge();
  const { core } = bridge;
  core.settings.general.language = "en";
  const views = new Map<string, ViewSpec>();
  const matching = (spec?: ViewSpec) =>
    contract.rows.filter(r => spec?.kind !== "tab" || spec.search?.kind !== "simple" || r.Address.toLowerCase().includes(spec.search.text.toLowerCase()));
  core.handlers.set("sidebar.overview", () => answer);
  core.handlers.set("sidebar.issues", () => []);
  core.handlers.set("analysis.status", () => ({ running: false, steps: [] }));
  core.handlers.set("catalog.tabs", () => answer.tabs.map((t, i) => ({ id: t.tab, defaultOrder: i, detailCapable: false, filters: t.filters })));
  core.handlers.set("catalog.columns", () => contract.columns);
  core.handlers.set("catalog.filterCounts", () => ({ version: 1, filters: answer.tabs.flatMap(t => t.filters.map(filter => ({ tab: t.tab, filter }))) }));
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "fixture", config: { ui: { columns: {} } } }));
  core.handlers.set("config.set", () => ({ invalidatedSteps: [], deferred: [] }));
  core.handlers.set("view.open", args => {
    const { spec } = args as ViewOpenArgs;
    const viewId = `v-${views.size + 1}`;
    views.set(viewId, spec);
    return { viewId, version: 1, total: matching(spec).length, state: "ready", columns: contract.columns };
  });
  core.handlers.set("view.close", () => undefined);
  core.handlers.set("view.rows", args => {
    const a = args as RowsArgs;
    const rows = matching(views.get(a.viewId)).slice(a.offset, a.offset + a.limit);
    return {
      viewId: a.viewId, version: a.version, offset: a.offset, columns: a.columns, rowKeys: rows.map(r => r.id),
      cells: rows.map(r => a.columns.map(c => (c === "Row" ? r.id : ((r as Record<string, unknown>)[c] ?? null)))),
    };
  });
  core.handlers.set("view.locate", () => null);
});
test.afterEach(async () => { await bridge.stop(); });

function emit(phase: "running" | "completed" = "completed") {
  seq += 1;
  const crawl = phase === "running" ? tickFixture.crawl : { ...tickFixture.crawl, phase, queued: 0, percent: 100 };
  bridge.core.emit("main", { kind: "tick", tick: { ...tickFixture, seq, countsVersion: seq, issuesVersion: seq, sidebarVersion: seq, crawl, views: [], ops: [], notices: [] } as unknown as Tick });
}
async function open(page: Page, phase: "running" | "completed" = "completed") {
  await page.goto(`/?bridge=${encodeURIComponent(bridge.url)}`);
  await expect(page.locator('[data-sidebar-ready="true"]')).toBeVisible({ timeout: 30_000 });
  // Den offenen Crawl erfährt die Seite aus dem nächsten Tick.
  await expect(async () => {
    emit(phase);
    await expect(sidebar(page).getByRole("table", { name: /^(Summary|Zusammenfassung)$/ })).toBeVisible({ timeout: 5_000 });
  }).toPass({ timeout: 30_000 });
}

const sidebar = (page: Page) => page.locator(".os-sidebar");
const box = (page: Page) => sidebar(page).getByRole("searchbox", { name: /^(Search filters|Filter suchen)$/ });
const tableBox = (page: Page) => page.getByRole("searchbox", { name: "Search Address", exact: true });
const block = (page: Page, tab: string) => sidebar(page).getByRole("table", { name: tab, exact: true });
const filter = (page: Page, tab: string, id: string) => block(page, tab).getByRole("button", { name: id, exact: true });
const activeTab = (page: Page) => page.getByRole("tablist", { name: "Data tabs" }).locator('[role="tab"][aria-selected="true"]');
const inTree = (page: Page) => page.evaluate(() => !!document.activeElement?.closest(".os-sidebar-overview"));
async function expectDup(page: Page) {
  await expect(filter(page, "Page Titles", "Duplicate")).toBeVisible();
  await expect(filter(page, "Page Titles", "Missing")).toHaveCount(0);
  await expect(block(page, "Hreflang")).toHaveCount(0);
  await expect(block(page, "Summary")).toHaveCount(0);
}

for (const platform of ["mac", "win"] as const) {
  // spec: UI-149
  // acceptance: independent
  test(`${platform === "mac" ? "Cmd" : "Ctrl"}+F goes to the search of the area that has the focus: sidebar or table (${platform})`, async ({ page }) => {
    // Plattform festlegen: Welche Taste gilt, richtet sich nach ihr und nicht nach dem Rechner, auf dem der Test läuft.
    await page.addInitScript(mac => {
      Object.defineProperty(navigator, "platform", { value: mac ? "MacIntel" : "Win32" });
      Object.defineProperty(navigator, "userAgentData", { value: { platform: mac ? "macOS" : "Windows" } });
    }, platform === "mac");
    const find = platform === "mac" ? "Meta+f" : "Control+f";
    await open(page);
    // Fokus in der Seitenleiste: im Baum und auf ihrer Tab-Leiste.
    for (const target of [filter(page, "Page Titles", "Duplicate"), sidebar(page).getByRole("tab", { name: "Overview", exact: true })]) {
      await target.focus();
      await page.keyboard.press(find);
      await expect(box(page)).toBeFocused();
      await expect(tableBox(page)).not.toBeFocused();
    }
    // Fokus in der Tabelle.
    await page.getByRole("grid").first().focus();
    await page.keyboard.press(find);
    await expect(tableBox(page)).toBeFocused();
    await expect(box(page)).not.toBeFocused();
    // … und wieder zurück.
    await filter(page, "Page Titles", "Duplicate").focus();
    await page.keyboard.press(find);
    await expect(box(page)).toBeFocused();
  });
}

// spec: UI-149
// acceptance: independent
test("Esc empties only this search, keeps the search of the table and moves the focus into the tree", async ({ page }) => {
  await open(page);
  await tableBox(page).fill("a");
  await box(page).click();
  await page.keyboard.type("dup");
  await expectDup(page);
  await page.keyboard.press("Escape");
  await expect(box(page)).toHaveValue("");
  await expect(block(page, "Hreflang")).toBeVisible();
  await expect.poll(() => inTree(page)).toBe(true);
  await expect(tableBox(page)).toHaveValue("a");
  // Der Fokus steht auf einem Eintrag: Pfeil runter arbeitet sofort im Baum.
  await page.keyboard.press("ArrowDown");
  await expect.poll(() => inTree(page)).toBe(true);
  await expect(sidebar(page).locator('.os-sidebar-overview [aria-current="true"]')).toHaveCount(1);
});

// spec: UI-149
// spec: UI-102
// acceptance: independent
test("Esc returns to the selection that the search had hidden", async ({ page }) => {
  await open(page);
  await filter(page, "Page Titles", "Missing").click();
  await box(page).fill("hreflang");
  await expect(block(page, "Page Titles")).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Chart of the selected entry" })).toContainText("Page Titles");
  await box(page).press("Escape");
  await expect(filter(page, "Page Titles", "Missing")).toHaveAttribute("aria-current", "true");
  await expect.poll(() => inTree(page)).toBe(true);
});

// spec: UI-149
// spec: UI-060
// acceptance: independent
test("keyboard: arrows skip hidden rows, Enter on a filter row navigates like a click", async ({ page }) => {
  await open(page);
  await box(page).fill("dup");
  await expectDup(page);
  await sidebar(page).getByRole("button", { name: "Page Titles", exact: true }).focus();
  for (const name of ["Duplicate", "Content", "Exact Duplicates"]) {
    await page.keyboard.press("ArrowDown");
    await expect(sidebar(page).getByRole("button", { name, exact: true })).toBeFocused();
  }
  await page.keyboard.press("Enter");
  await expect(activeTab(page)).toHaveAttribute("data-tab-id", "Content");
  await expect(page.getByRole("combobox", { name: "Filter", exact: true })).toHaveValue(/^Exact Duplicates/);
  await expect(box(page)).toHaveValue("dup");
  await expectDup(page);
});

for (const colorScheme of ["light", "dark"] as const) {
  // spec: UI-149
  // spec: UI-126
  // acceptance: independent
  test(`matches are bold on their own background; axe is clean with and without matches (${colorScheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await open(page);
    await box(page).fill("dup");
    const look = await filter(page, "Page Titles", "Duplicate").evaluate(button => {
      const mark = [...button.querySelectorAll("*")].find(el => el.textContent === "Dup");
      const plain = getComputedStyle(button);
      const style = mark && getComputedStyle(mark);
      return { found: !!mark, weight: Number(style?.fontWeight), plainWeight: Number(plain.fontWeight), background: style?.backgroundColor, plainBackground: plain.backgroundColor };
    });
    expect(look.found).toBe(true);
    expect(look.weight).toBeGreaterThanOrEqual(600);
    expect(look.weight).toBeGreaterThan(look.plainWeight);
    expect(look.background).not.toBe("rgba(0, 0, 0, 0)");
    expect(look.background).not.toBe(look.plainBackground);
    for (const text of ["dup", "xyz"]) {
      await box(page).fill(text);
      if (text === "xyz") await expect(sidebar(page).getByText("No filters found")).toBeVisible();
      const axe = await new AxeBuilder({ page }).include(".os-sidebar").analyze();
      expect(axe.violations.filter(v => v.impact === "critical" || v.impact === "serious"), text).toEqual([]);
    }
    await sidebar(page).getByRole("button", { name: "Clear search", exact: true }).click();
    await expect(box(page)).toHaveValue("");
    await expect(block(page, "Hreflang")).toBeVisible();
  });
}

// spec: UI-149
// acceptance: independent
test("the search text survives a sidebar tab change but not a restart; collapsed blocks do", async ({ page }) => {
  await open(page);
  await sidebar(page).getByRole("button", { name: "Collapse Page Titles", exact: true }).click();
  await expect(block(page, "Page Titles")).toHaveCount(0);
  await box(page).fill("dup");
  await expectDup(page);
  await sidebar(page).getByRole("tab", { name: "Issues", exact: true }).click();
  await sidebar(page).getByRole("tab", { name: "Overview", exact: true }).click();
  await expect(box(page)).toHaveValue("dup");
  await expectDup(page);
  // Zustand der Oberfläche schreiben lassen, dann neu starten.
  await expect.poll(() => (bridge.core.uiState.state as { sidebar?: { collapsed?: string[] } }).sidebar?.collapsed).toEqual(["Page Titles"]);
  await open(page);
  await expect(box(page)).toHaveValue("");
  await expect(block(page, "Hreflang")).toBeVisible();
  await expect(sidebar(page).getByRole("button", { name: "Expand Page Titles", exact: true })).toBeVisible();
  expect(JSON.stringify(bridge.core.uiState)).not.toContain('"dup"');
});

// spec: UI-149
// spec: UI-018
// acceptance: independent
test("during a running crawl typing continues, numbers refresh and the matches stay", async ({ page }) => {
  await open(page, "running");
  await box(page).click();
  const typed = "duplicate";
  for (const [i, key] of [...typed].entries()) {
    await page.keyboard.type(key);
    answer = structuredClone(answer);
    answer.tabs.find(t => t.tab === "Page Titles")!.filters.find(f => f.id === "Duplicate")!.count = 100 + i;
    emit("running");
  }
  await expect(box(page)).toHaveValue(typed);
  await expect(box(page)).toBeFocused();
  await expect(async () => {
    emit("running");
    await expect(block(page, "Page Titles").getByRole("row").filter({ has: page.getByRole("button", { name: "Duplicate", exact: true }) }).getByRole("cell").first()).toHaveText("108", { timeout: 5_000 });
  }).toPass({ timeout: 30_000 });
  await expectDup(page);
  await expect(box(page)).toBeFocused();
});

// spec: UI-149
// acceptance: independent
test("all tabs: the result is on screen within 50 ms of the last input, without an IPC call", { tag: "@zeitbudget" }, async ({ page }) => {
  answer = {
    summary: fixture.summary,
    // Nur die nötigen Felder: Die Node-Bridge sendet höchstens 64 KiB je Nachricht.
    tabs: catalogAll.map(t => ({ tab: t.id, filters: t.filters.map((f, i) => ({ id: f.id, labelTemplate: f.labelTemplate, params: {}, count: 1000 - i, pct: 50, state: { kind: "ready" }, issue: null })) })),
  } as unknown as OverviewDto;
  bridge.core.handlers.set("catalog.filterCounts", () => ({ version: 1, filters: [] }));
  await open(page);
  await expect(sidebar(page).locator('[data-ovc-entry^="filter:"]')).toHaveCount(catalogAll.reduce((n, t) => n + t.filters.length, 0));
  await box(page).focus();
  const before = bridge.core.calls.length;
  const samples = await box(page).evaluate(async (input: HTMLInputElement) => {
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    const settle = () => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    const out: { text: string; ms: number; rows: number }[] = [];
    for (const text of ["d", "du", "dup", "", "hreflang", "xyz", "content", "", "i", "missing", "e"]) {
      const start = performance.now();
      setValue.call(input, text);
      input.dispatchEvent(new Event("input", { bubbles: true }));
      // Nächstes Bild nach der Eingabe, mit erzwungenem Layout: Dann ist das Ergebnis dargestellt.
      await new Promise<void>(resolve => requestAnimationFrame(() => { void document.body.offsetHeight; resolve(); }));
      const ms = performance.now() - start;
      const rows = document.querySelectorAll('.os-sidebar-overview [data-ovc-entry^="filter:"]').length;
      await settle();
      // Das Ergebnis war im gemessenen Bild vollständig.
      if (rows !== document.querySelectorAll('.os-sidebar-overview [data-ovc-entry^="filter:"]').length) out.push({ text, ms: Number.POSITIVE_INFINITY, rows });
      else out.push({ text, ms, rows });
    }
    return out;
  });
  await test.info().attach("ui-149-search", { body: JSON.stringify(samples), contentType: "application/json" });
  expect(samples.find(s => s.text === "dup")!.rows).toBeGreaterThan(0);
  expect(samples.find(s => s.text === "xyz")!.rows).toBe(0);
  // Das Leeren („“) steht nur im Anhang: Die Grenze gilt dem Suchergebnis.
  for (const { text, ms } of samples.filter(s => s.text !== "")) {
    // Ein im gemessenen Bild unvollständiges Ergebnis (ms = unendlich) ist nie nur eine Warnung.
    if (SEARCH_ADVISORY && Number.isFinite(ms) && ms > 50) {
      const warning = `UI-149: Suche „${text}“ ${ms.toFixed(0)} ms über 50 ms (nur Warnung, OS_UI149_ADVISORY=1)`;
      test.info().annotations.push({ type: "warning", description: warning });
      console.log(`::warning title=UI-149 Suche::${warning}`);
    } else {
      expect(ms, `Suche „${text}“`).toBeLessThanOrEqual(50);
    }
  }
  expect(bridge.core.calls.slice(before).filter(c => /^(sidebar|catalog|view)\./.test(c.cmd))).toEqual([]);
});
