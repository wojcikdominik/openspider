// Paket filter-anzeige: Werkzeugleiste, Statusleiste und „Top-Probleme“ auf Deutsch ohne abgeschnittene oder zerhackte Texte.
import { expect, test } from "../alpha/fixture";
import { crawledWithSelection, navBar, showPanes } from "./support";

test.use({ locale: "de-DE" });

// spec: UI-006
// spec: UI-009
// spec: UI-011
test("toolbar at 1360 px: full-size column icon, readable search placeholder and filter name", async ({ alpha }) => {
  const { page } = alpha;
  await page.setViewportSize({ width: 1360, height: 850 });
  await crawledWithSelection(alpha);
  await page.evaluate(async () => {
    const [layout, tabs] = ["/src/state/layout.ts", "/src/state/tabs.ts"];
    const { useLayout } = await import(/* @vite-ignore */ layout);
    const { useTabs } = await import(/* @vite-ignore */ tabs);
    const s = useLayout.getState();
    s.setLayout({ ...s.layout, sidebar: { ...s.layout.sidebar, visible: false } });
    useTabs.getState().select("Meta Description", "Over {meta_description.max_chars} Characters");
  });
  const box = page.locator(".u10-toolbar .os-combobox input");
  await expect(box).toHaveValue(/^Über \d+ Zeichen \(\d+\)$/);
  const measured = await page.locator(".u10-toolbar").evaluate((bar) => {
    const textWidth = (input: HTMLInputElement, text: string) => {
      const css = getComputedStyle(input); const context = document.createElement("canvas").getContext("2d")!;
      context.font = `${css.fontWeight} ${css.fontSize} ${css.fontFamily}`;
      return { text: context.measureText(text).width, room: input.clientWidth - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight) };
    };
    const filter = bar.querySelector<HTMLInputElement>(".os-combobox input")!;
    const search = bar.querySelector<HTMLInputElement>(".os-search input")!;
    return {
      icons: [...bar.querySelectorAll(".os-icon-btn svg")].map((svg) => ({ width: svg.getBoundingClientRect().width, wanted: Number(svg.getAttribute("width")) })),
      filter: textWidth(filter, filter.value), search: textWidth(search, search.placeholder),
    };
  });
  expect(measured.icons.length).toBeGreaterThanOrEqual(2);
  for (const icon of measured.icons) expect(icon.width).toBeCloseTo(icon.wanted, 0);
  expect(measured.filter.text, JSON.stringify(measured)).toBeLessThanOrEqual(measured.filter.room + 1);
  expect(measured.search.text, JSON.stringify(measured)).toBeLessThanOrEqual(measured.search.room + 1);
});

// spec: UI-013
test("status bar at 1360 px shows the memory field completely", async ({ alpha }) => {
  const { page } = alpha;
  await page.setViewportSize({ width: 1360, height: 850 });
  await crawledWithSelection(alpha);
  const memory = page.locator(".os-status-scroll > span").filter({ hasText: /^Speicher: / });
  await expect(memory).toHaveText(/^Speicher: \S+ \S+ \/ \S+ \S+$/);
  const cut = await memory.evaluate((el) => el.getBoundingClientRect().right - el.parentElement!.getBoundingClientRect().right);
  expect(cut).toBeLessThanOrEqual(1);
});

// spec: UI-004 [P1]
test("„Top-Probleme“ in a narrow main area never breaks inside short words", async ({ alpha }) => {
  const { page } = alpha;
  await page.setViewportSize({ width: 1024, height: 850 });
  await crawledWithSelection(alpha);
  await showPanes(page, 480);
  await navBar(page).getByRole("button", { name: "Übersicht", exact: true }).click();
  const card = page.locator(".os-dashboard-card").filter({ has: page.getByRole("heading", { name: "Top-Probleme" }) });
  const names = card.locator(".os-dashboard-row > span:first-child");
  await expect(names.first()).toBeVisible();
  const broken = await names.evaluateAll((elements) => elements.flatMap((el) => {
    const node = el.firstChild as Text;
    return [...node.data.matchAll(/[^\s-]+/g)].filter((word) => {
      const range = document.createRange();
      range.setStart(node, word.index); range.setEnd(node, word.index + word[0].length);
      return word[0].length <= 12 && new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size > 1;
    }).map((word) => word[0]);
  }));
  expect(broken).toEqual([]);
});
