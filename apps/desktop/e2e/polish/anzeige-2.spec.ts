// Paket anzeige-2: Navigation im Vergleich und Werkzeugtabelle des MCP-Dialogs ohne gequetschte oder abgeschnittene Texte.
import { expect, test } from "../alpha/fixture";
import { crawledWithSelection, navBar, showPanes } from "./support";

test.use({ locale: "de-DE" });

// spec: UI-004
// spec: OUT-140
test("an open comparison leaves the navigation as many rows as without a comparison (1520 px, wide sidebar)", async ({ alpha }) => {
  const { page } = alpha;
  await page.setViewportSize({ width: 1520, height: 900 });
  await crawledWithSelection(alpha);
  await showPanes(page, 620);
  const rows = () => navBar(page).evaluate((nav) => new Set([...nav.children].map((item) => Math.round(item.getBoundingClientRect().top))).size);
  const before = await rows();
  // Only the layout matters here: a comparison session with its extra entry „Änderungserkennung“.
  await page.evaluate(async () => {
    const [compare, tabs, core] = ["/src/features/compare/model.ts", "/src/state/tabs.ts", "/src/features/compare/fixtures/out-compare/core.ts"];
    const { useComparison } = await import(/* @vite-ignore */ compare);
    const { useTabs } = await import(/* @vite-ignore */ tabs);
    const { session, snapshot } = await import(/* @vite-ignore */ core);
    useTabs.setState((s: { order: string[] }) => ({ order: [...s.order, "Change Detection"] }));
    useComparison.setState({ session, snapshot });
  });
  const swap = page.getByRole("button", { name: "Aktuell / Vorher tauschen", exact: true });
  await expect(swap).toBeVisible();
  // One entry more may need one more row, never a column of entries.
  expect(await rows()).toBeLessThanOrEqual(before + 1);
  const strip = (await page.locator(".os-compare-tab-strip").boundingBox())!;
  const nav = (await navBar(page).boundingBox())!;
  expect(nav.width).toBeGreaterThanOrEqual(strip.width - 1);
  const close = (await page.getByRole("button", { name: "Vergleich schließen", exact: true }).boundingBox())!;
  expect(close.x + close.width).toBeLessThanOrEqual(strip.x + strip.width + 1);
});

// spec: UI-129
test("the MCP tool table shows every column heading completely inside the dialog", async ({ alpha }) => {
  const { page } = alpha;
  await page.setViewportSize({ width: 1360, height: 850 });
  await alpha.open();
  await page.evaluate(async () => {
    const path = "/src/features/mcp/model.ts";
    const { openMcp } = await import(/* @vite-ignore */ path);
    openMcp("tools");
  });
  const table = page.getByRole("table", { name: "Werkzeuge", exact: true });
  await expect(table.locator("tbody tr").first()).toBeVisible();
  const measured = await table.evaluate((el) => {
    const view = el.parentElement!.getBoundingClientRect();
    return [...el.querySelectorAll("th")].map((th) => {
      const text = document.createRange(); text.selectNodeContents(th);
      const [cell, drawn] = [th.getBoundingClientRect(), text.getBoundingClientRect()];
      return { name: th.textContent, cut: Math.max(drawn.right - cell.right, drawn.right - view.right) };
    });
  });
  expect(measured.map((m) => m.name)).toEqual(["Freigegeben", "Werkzeug", "Klasse", "Beschreibung", "Parameter"]);
  for (const m of measured) expect(m.cut, JSON.stringify(m)).toBeLessThanOrEqual(1);
});
