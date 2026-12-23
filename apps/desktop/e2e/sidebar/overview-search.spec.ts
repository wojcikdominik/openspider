// UI-149: search in the Overview in the browser. Whole app against the contract fixture of the table (mock core); the Overview
// answer carries every tab of that catalog, with the Summary values of fx-ui-basic.
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import fixture from "./sidebar-dto.json" with { type: "json" };
import catalog from "../../src/harness/fixtures/fx-ui-basic-catalog.json" with { type: "json" };
import tickFixture from "../../src/ipc/__fixtures__/Tick.json" with { type: "json" };

/** `all`: the canonical catalog of the core with every tab and filter instead of the few tabs of the table fixture. */
async function open(page: Page, { lang = "en", phase = "running", all = false }: { lang?: string; phase?: string; all?: boolean } = {}) {
  // One platform for the shortcuts on every test machine: the device profile of Chromium reports Windows, also on macOS.
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "platform", { value: "MacIntel" });
    Object.defineProperty(navigator, "userAgentData", { value: { platform: "macOS" } });
  });
  await page.goto("/src/features/table/fixtures/u10-contract.html");
  await expect(page.getByRole("navigation", { name: "Data views", exact: true }).getByRole("tab", { name: "Internal", exact: true })).toBeVisible();
  await page.evaluate(async ({ summary, analysis, tick, lang, phase, catalog }) => {
    const core = window.__osMock!;
    type Tab = { id: string; filters: { id: string; labelTemplate: string; count?: number | null }[] };
    const tabs = catalog as unknown as Tab[] | null ?? await core.transport().invoke<Tab[]>("catalog.tabs", {});
    const state = window as unknown as { overview: { summary: unknown; ageMs: number; tabs: { tab: string; filters: Tab["filters"] }[] }; tick: (seq: number) => void };
    state.overview = { summary, ageMs: 0, tabs: tabs.map(tab => ({ tab: tab.id, filters: tab.filters.map(f => ({ ...f, count: f.count ?? 3, pct: 4, state: { kind: "ready" } })) })) };
    core.handlers.set("sidebar.overview", () => structuredClone(state.overview));
    core.handlers.set("analysis.status", () => analysis);
    const i18n = "/src/i18n/index.ts";
    const { setLanguage } = await import(/* @vite-ignore */ i18n);
    await setLanguage(lang);
    state.tick = seq => core.emit("main", { kind: "tick", tick: { ...tick, seq, countsVersion: seq, sidebarVersion: seq, notices: [], crawl: { ...tick.crawl, phase } } } as never);
    state.tick(tick.seq + 1);
  }, { summary: fixture.overview.summary, analysis: fixture.analysis, tick: tickFixture, lang, phase, catalog: all ? catalog : null });
  await expect(entry(page, all ? "tab:Link Metrics" : "tab:AMP")).toBeAttached();
}
const tree = (page: Page) => page.locator(".os-sidebar-overview");
const entry = (page: Page, key: string) => tree(page).locator(`[data-ovc-entry="${key}"]`);
const field = (page: Page) => page.getByRole("searchbox", { name: /^(Search filters|Filter suchen)$/ });
const tableSearch = (page: Page) => page.getByRole("searchbox", { name: "Search Address", exact: true });

// spec: UI-149
// spec: UI-060
// spec: UI-126
test("finds a filter by keyboard during a crawl, navigates to it and leaves the search of the table alone", async ({ page }) => {
  await open(page);
  await tableSearch(page).fill("missing");
  // With the focus outside the sidebar Strg/Cmd+F stays with the table.
  await entry(page, "summary").focus();
  await page.keyboard.press("Meta+f");
  await expect(field(page)).toBeFocused();
  await page.keyboard.type("client error");
  const count = await tree(page).locator('[data-ovc-entry^="filter:"]').count();
  expect(count).toBeGreaterThan(0);
  await expect(tree(page).locator('[data-ovc-entry^="filter:"] mark')).toHaveCount(count);
  expect((await tree(page).locator('[data-ovc-entry^="filter:"]').allInnerTexts()).every(text => /client error/i.test(text))).toBe(true);
  const mark = tree(page).locator("mark").first();
  expect(await mark.evaluate(el => ({ weight: getComputedStyle(el).fontWeight, background: getComputedStyle(el).backgroundColor }))).toEqual({ weight: "700", background: "rgb(255, 226, 138)" });
  const axe = await new AxeBuilder({ page }).include(".os-ovc-split").analyze();
  expect(axe.violations.filter(v => v.impact === "critical" || v.impact === "serious")).toEqual([]);

  // Live update: new count, same list.
  const names = await tree(page).locator("[data-ovc-entry]").allInnerTexts();
  await page.evaluate(seq => {
    const w = window as unknown as { overview: { tabs: { tab: string; filters: { id: string; count: number }[] }[] }; tick: (seq: number) => void };
    w.overview.tabs.find(t => t.tab === "AMP")!.filters.find(f => f.id === "Client Error (4xx)")!.count = 4242;
    w.tick(seq);
  }, tickFixture.seq + 50);
  await expect(tree(page).getByText("4,242", { exact: true })).toBeVisible();
  expect(await tree(page).locator("[data-ovc-entry]").allInnerTexts()).toEqual(names);
  await expect(field(page)).toBeFocused();

  // Arrow keys move over visible rows only; Enter navigates like a click.
  await entry(page, "tab:AMP").focus();
  await page.keyboard.press("ArrowDown");
  await expect(entry(page, "filter:AMP\u001fClient Error (4xx)")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("navigation", { name: "Data views", exact: true }).getByRole("tab", { name: "AMP", exact: true })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator('.u34-chips button[aria-pressed="true"]')).toHaveText(/^Client Error \(4xx\)/i);

  // Esc clears this field, not the table's, and returns to the selected row.
  await tableSearch(page).fill("missing");
  await entry(page, "tab:AMP").focus();
  await page.keyboard.press("Meta+f");
  await page.keyboard.press("Escape");
  await expect(field(page)).toHaveValue("");
  await expect(entry(page, "filter:AMP\u001fClient Error (4xx)")).toBeFocused();
  await expect(tableSearch(page)).toHaveValue("missing");
  await expect(entry(page, "summary")).toBeAttached();
});

// spec: UI-149
test("de: no match shows the hint; clearing restores the tree with its collapsed blocks", async ({ page }) => {
  await open(page, { lang: "de", phase: "completed" });
  await expect(field(page)).toHaveAttribute("placeholder", "Filter suchen");
  await tree(page).locator('[data-ovc-toggle="AMP"]').click();
  const before = await tree(page).locator("[data-ovc-entry]").count();
  await field(page).fill("4xx");
  await expect(entry(page, "filter:AMP\u001fClient Error (4xx)")).toBeAttached();
  await field(page).fill("xyz");
  await expect(page.getByText("Keine Filter gefunden", { exact: true })).toBeVisible();
  await expect(tree(page).locator("[data-ovc-entry]")).toHaveCount(0);
  await page.getByRole("button", { name: "Suche löschen", exact: true }).click();
  await expect(field(page)).toBeFocused();
  await expect(tree(page).locator("[data-ovc-entry]")).toHaveCount(before);
  await expect(entry(page, "filter:AMP\u001fClient Error (4xx)")).toHaveCount(0);
});

// spec: UI-149
test("all tabs: scrolling through the tree and back moves the rows evenly, with and without a search", async ({ page }) => {
  test.setTimeout(120_000);
  await open(page, { phase: "completed", all: true });
  for (const text of ["", "e", "missing", ""]) {
    await field(page).fill(text);
    const result = await page.evaluate(async () => {
      const host = document.querySelector<HTMLElement>(".os-sidebar-overview")!;
      const frames = async () => { for (let i = 0; i < 3; i++) await new Promise(resolve => requestAnimationFrame(resolve)); };
      await frames();
      const area = host.getBoundingClientRect();
      const middle = () => document.elementFromPoint(area.left + 40, area.top + area.height / 2)?.closest("tr, .os-ovc-group-row");
      const jumps: number[] = [];
      const initial = host.scrollHeight;
      const go = async (delta: number) => {
        for (let guard = 0; guard < 400; guard++) {
          const row = middle();
          const [top, from] = [row?.getBoundingClientRect().top ?? 0, host.scrollTop];
          host.scrollTop += delta;
          const moved = host.scrollTop - from;
          if (moved === 0) return;
          await frames();
          if (row) jumps.push(Math.abs(row.getBoundingClientRect().top - top + moved));
        }
      };
      await go(97);
      const last = [...host.querySelectorAll<HTMLElement>("[data-ovc-entry]")].at(-1)!.getBoundingClientRect();
      const end = { reached: last.bottom <= area.bottom + 1, height: host.scrollHeight };
      await go(-97);
      return { steps: jumps.length, worst: Math.max(0, ...jumps), initial, ...end, top: host.scrollTop };
    });
    await test.info().attach(`scroll-${text || "all"}`, { body: JSON.stringify(result), contentType: "application/json" });
    expect(result.reached, text).toBe(true);
    expect(result.top, text).toBe(0);
    expect(result.worst, text).toBeLessThanOrEqual(2);
    // All blocks have their final height after the first frames, not only when scrolled to.
    expect(result.initial, text).toBe(result.height);
  }
});

for (const height of [800, 1600]) {
  // spec: UI-149
  test(`all tabs: the first frame after an input shows every row in view (window height ${height})`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height });
    await open(page, { phase: "completed", all: true });
    const frames = await page.evaluate(async () => {
      const input = document.querySelector<HTMLInputElement>(".os-ovc-search input")!;
      const host = document.querySelector<HTMLElement>(".os-sidebar-overview")!;
      const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
      const out: { text: string; inView: number; empty: number; rewritten: number; later: boolean }[] = [];
      for (const text of ["e", "missing", "i", "du", "dup", "over", "er", "", "x", "d", "t", "canonical", "a", ""]) {
        setValue.call(input, text);
        input.dispatchEvent(new Event("input", { bubbles: true }));
        // A task after the next frame: its style, layout and paint are done.
        await new Promise<void>(resolve => requestAnimationFrame(() => { const c = new MessageChannel(); c.port1.onmessage = () => resolve(); c.port2.postMessage(0); }));
        const area = host.getBoundingClientRect();
        const view = () => [...host.querySelectorAll<HTMLElement>("[data-ovc-entry]")].filter(row => {
          const block = (row.closest("section") ?? row).getBoundingClientRect();
          return block.bottom > area.top && block.top < area.bottom;
        });
        const rows = view();
        const empty = rows.filter(row => !row.checkVisibility({ contentVisibilityAuto: true } as CheckVisibilityOptions)).length;
        // Names with their highlight, of the rows inside the visible part: later frames must not change them.
        const names = rows.filter(row => { const r = row.getBoundingClientRect(); return r.bottom > area.top && r.top < area.bottom; }).map(row => [row, row.innerHTML] as const);
        for (let i = 0; i < 3; i++) await new Promise(resolve => requestAnimationFrame(resolve));
        const rewritten = names.filter(([row, html]) => row.innerHTML !== html).length;
        out.push({ text, inView: rows.length, empty, rewritten, later: host.dataset.ovcVisibleFirst !== undefined });
      }
      return out;
    });
    expect(frames.filter(f => f.text !== "").every(f => f.inView > 0)).toBe(true);
    expect(frames.filter(f => f.empty > 0 || f.rewritten > 0 || f.later)).toEqual([]);
  });
}

// spec: UI-149
test("all tabs: after the first frames every match is highlighted, also below the visible part", async ({ page }) => {
  await open(page, { phase: "completed", all: true });
  for (const text of ["e", "i", "", "missing", "i"]) {
    await field(page).fill(text);
    const wrong = () => tree(page).evaluate((host, search) => [...host.querySelectorAll<HTMLElement>('[data-ovc-entry^="filter:"]')].filter(row => {
      const marks = [...row.querySelectorAll("mark")].map(mark => mark.textContent!.toLowerCase());
      const hits = search ? row.textContent!.toLowerCase().split(search).length - 1 : 0;
      return marks.length !== hits || marks.some(mark => mark !== search);
    }).length, text);
    await expect.poll(wrong, text).toBe(0);
  }
});

// spec: UI-149
test("shows the result within 50 ms after the last input (all tabs, median of 20 inputs)", { tag: "@zeitbudget" }, async ({ page }) => {
  await open(page, { phase: "completed", all: true });
  const { samples, filters } = await page.evaluate(async () => {
    const input = document.querySelector<HTMLInputElement>(".os-ovc-search input")!;
    const host = document.querySelector(".os-sidebar-overview")!;
    const filters = host.querySelectorAll('[data-ovc-entry^="filter:"]').length;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
    const terms = ["e", "er", "client", "amp", "x", "", "all", "missing", "http", "dup"];
    const samples: number[] = [];
    for (let i = 0; i < 20; i++) {
      const changed = new Promise<void>(resolve => {
        const observer = new MutationObserver(() => { observer.disconnect(); resolve(); });
        observer.observe(document.querySelector(".os-ovc-split")!, { childList: true, subtree: true, characterData: true, attributes: true });
      });
      const start = performance.now();
      setValue.call(input, terms[i % terms.length]!);
      input.dispatchEvent(new Event("input", { bubbles: true }));
      await changed;
      // The commit is synchronous: reading the layout includes style and layout of the new rows.
      void (host as HTMLElement).offsetHeight;
      samples.push(performance.now() - start);
      await new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve)));
    }
    return { samples, filters };
  });
  expect(filters).toBeGreaterThanOrEqual(300);
  const median = [...samples].sort((a, b) => a - b)[Math.ceil((samples.length - 1) / 2)]!;
  await test.info().attach("search-ms", { body: JSON.stringify({ filters, median, samples }), contentType: "application/json" });
  expect(median).toBeLessThanOrEqual(50);
});
