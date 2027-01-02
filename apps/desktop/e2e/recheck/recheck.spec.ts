// „Fehler erneut prüfen…“ (CRAWL-131, UI-114, Nachtrag 27.12.2026) gegen die echte Bridge und einen Server auf Loopback, dessen
// Antworten sich zwischen Crawl und Prüfung ändern.
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import { expect as baseExpect, test as base, type Page } from "@playwright/test";
import { startBridge } from "../support/bridge";

const expect = baseExpect.configure({ timeout: 20_000 });

interface Site {
  base: string;
  /** Pfad → Status und Links. */
  pages: Map<string, { status: number; links: string[] }>;
  /** Angefragte Pfade ohne robots.txt. */
  requests: string[];
  /** Solange gesetzt, bleiben Antworten offen. */
  hold: Promise<void> | null;
}

const test = base.extend<{ site: Site; start: (lang?: "de") => Promise<void> }>({
  site: async ({}, use) => {
    const site: Site = { base: "", pages: new Map(), requests: [], hold: null };
    const server: Server = createServer((request, response) => {
      const path = request.url ?? "/";
      if (path === "/robots.txt") { response.statusCode = 404; response.end(); return; }
      site.requests.push(path);
      void Promise.resolve(site.hold).then(() => {
        const page = site.pages.get(path);
        response.statusCode = page?.status ?? 404;
        response.setHeader("Content-Type", "text/html");
        response.end(`<!doctype html><html><head><title>${path}</title></head><body>${(page?.links ?? []).map((l) => `<a href="${l}">Link</a>`).join("")}</body></html>`);
      });
    });
    await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
    site.base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
    await use(site);
    server.closeAllConnections();
    await new Promise<void>((closed) => server.close(() => closed()));
  },
  start: async ({ page, site }, use) => {
    const bridge = await startBridge();
    expect(bridge).not.toBeNull();
    await use(async (lang) => {
      await page.goto(`/?bridge=${encodeURIComponent(bridge!.url)}`);
      // Vorher kennt die Tab-Leiste ihre Tabs noch nicht; eine Auswahl per `select` verpufft dann.
      await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
      await page.evaluate(async (url) => {
        const path = "/src/ipc/crawl.ts";
        const { crawl } = await import(/* @vite-ignore */ path);
        await crawl.start({ source: { kind: "spider", url }, scope: "domain" });
      }, `${site.base}/`);
      await expect(page.getByTestId("analysis-feedback")).toHaveText("Analysis completed");
      if (lang) await page.evaluate(async (next) => {
        const path = "/src/i18n/index.ts";
        await (await import(/* @vite-ignore */ path)).setLanguage(next);
      }, lang);
      site.requests.length = 0;
    });
    await bridge!.stop();
  },
});

const open = (page: Page) => page.evaluate(async () => {
  const path = "/src/ui/actions.ts";
  (await import(/* @vite-ignore */ path)).runAction("crawl.errorRecheck", { source: "menu" });
});
/** Zeilen der Tabelle „Response Codes“ mit diesem Filter, aus dem Kern gelesen. */
const rows = (page: Page, filter: string) => page.evaluate(async (filter) => {
  const path = "/src/ipc/view.ts";
  const { view } = await import(/* @vite-ignore */ path);
  const handle = await view.open({ spec: { kind: "tab", tab: "Response Codes", filter, sort: [] }, columns: ["Address"] });
  await view.close({ viewId: handle.viewId });
  return handle.total as number;
}, filter);
async function axe(page: Page) {
  const found = await new AxeBuilder({ page }).include("[role='dialog']").analyze();
  expect(found.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

// spec: UI-114
// spec: CRAWL-131
test("prüft alle Fehlerseiten; Zusammenfassung, Tabelle und Seitenleiste zeigen die neuen Werte ohne Neuladen", async ({ page, site, start }) => {
  site.pages.set("/", { status: 200, links: ["/weg", "/wechsel", "/kaputt", "/seite"] });
  site.pages.set("/seite", { status: 200, links: ["/"] });
  site.pages.set("/kaputt", { status: 500, links: [] });
  await start();
  // Die Tabelle steht auf 4xx und zeigt vorher beide Fehlerseiten.
  await page.evaluate(async () => {
    const path = "/src/state/tabs.ts";
    (await import(/* @vite-ignore */ path)).useTabs.getState().select("Response Codes", "Client Error (4XX)");
  });
  await expect(page.getByText("Showing: 2 of 5", { exact: true })).toBeVisible();
  // Der Link auf /weg ist inzwischen entfernt, /wechsel antwortet wieder.
  site.pages.set("/", { status: 200, links: ["/wechsel", "/kaputt", "/seite"] });
  site.pages.set("/wechsel", { status: 200, links: [] });

  await open(page);
  const dialog = page.getByRole("dialog", { name: "Recheck errors" });
  for (const name of ["4xx errors (2)", "5xx errors (1)", "No response (0)"]) await expect(dialog.getByRole("checkbox", { name })).toBeChecked();
  await expect(dialog.getByTestId("recheck-urls")).toHaveText("4 URLs will be requested.");
  await axe(page);
  await dialog.getByRole("button", { name: "Start check" }).click();

  const summary = page.getByRole("dialog", { name: "Errors rechecked" });
  await expect(summary.getByText("3 error pages checked.")).toBeVisible();
  await expect(summary.getByTestId("recheck-fixed")).toHaveText("1");
  await expect(summary.getByTestId("recheck-unlinked")).toHaveText("1");
  await expect(summary.getByTestId("recheck-failing")).toHaveText("1");
  await axe(page);
  expect([...site.requests].sort()).toEqual(["/", "/kaputt", "/wechsel", "/weg"]);
  await summary.getByRole("button", { name: "Close" }).last().click();
  await expect(summary).toHaveCount(0);

  await expect(page.getByText("Showing: 1 of 5", { exact: true })).toBeVisible();
  await expect(page.getByText("Crawl analysis outdated")).toBeVisible();
  expect(await rows(page, "Client Error (4XX)")).toBe(1);
  expect(await rows(page, "Server Error (5XX)")).toBe(1);
  expect(await rows(page, "Success (2XX)")).toBe(3);
  // Seitenleiste (Übersicht) mit derselben Zahl.
  const codes = page.getByRole("tabpanel", { name: "Overview" }).getByRole("table", { name: "Response Codes", exact: true });
  await expect(codes.getByRole("row", { name: /^Client Error \(4XX\)\s*1\b/ })).toBeVisible();
});

// spec: UI-114
test("ohne 4xx sinkt die Zahl, und nur 5xx-Seiten mit ihren verlinkenden Seiten werden angefragt; mit der Tastatur bedient", async ({ page, site, start }) => {
  site.pages.set("/", { status: 200, links: ["/a", "/b"] });
  site.pages.set("/a", { status: 200, links: ["/weg"] });
  site.pages.set("/b", { status: 200, links: ["/kaputt"] });
  site.pages.set("/kaputt", { status: 503, links: [] });
  await start();
  await open(page);
  const dialog = page.getByRole("dialog", { name: "Recheck errors" });
  const count = dialog.getByTestId("recheck-urls");
  await expect(count).toHaveText("4 URLs will be requested.");
  const box = dialog.getByRole("checkbox", { name: "4xx errors (1)" });
  await box.focus();
  await page.keyboard.press("Space");
  await expect(box).not.toBeChecked();
  await expect(count).toHaveText("2 URLs will be requested.");
  // „keine“ und zurück auf 10, nur mit der Tastatur.
  const linking = dialog.getByRole("button", { name: /Linking pages per error/ });
  await linking.focus();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("option", { name: "10", exact: true })).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(count).toHaveText("1 URL will be requested.");
  await linking.focus();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("option", { name: "None", exact: true })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(count).toHaveText("2 URLs will be requested.");
  await dialog.getByRole("button", { name: "Start check" }).focus();
  await page.keyboard.press("Enter");
  const summary = page.getByRole("dialog", { name: "Errors rechecked" });
  await expect(summary.getByTestId("recheck-failing")).toHaveText("1");
  expect([...site.requests].sort()).toEqual(["/b", "/kaputt"]);
  await page.keyboard.press("Escape");
  await expect(summary).toHaveCount(0);
});

// spec: UI-114
test("ein Crawl ohne Fehlerseiten sagt das auf Deutsch und lässt sich nicht starten", async ({ page, site, start }) => {
  site.pages.set("/", { status: 200, links: [] });
  await start("de");
  await open(page);
  const dialog = page.getByRole("dialog", { name: "Fehler erneut prüfen" });
  await expect(dialog.getByText("Dieser Crawl hat keine Fehlerseiten. Es gibt nichts zu prüfen.")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Prüfung starten" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(site.requests).toEqual([]);
});

// spec: UI-114
// spec: CRAWL-131
test("Fortschritt und Abbruch: die Zusammenfassung nennt auf Deutsch die nicht geprüften Fehlerseiten", async ({ page, site, start }) => {
  site.pages.set("/", { status: 200, links: Array.from({ length: 60 }, (_, i) => `/weg-${i}`) });
  await start("de");
  let release = () => {};
  site.hold = new Promise<void>((done) => { release = done; });
  await open(page);
  const dialog = page.getByRole("dialog", { name: "Fehler erneut prüfen" });
  await expect(dialog.getByTestId("recheck-urls")).toHaveText("61 URLs werden abgerufen.");
  await axe(page);
  await dialog.getByRole("button", { name: "Prüfung starten" }).click();
  const progress = page.getByRole("progressbar", { name: "Fehler werden erneut geprüft" });
  await expect(progress).toBeVisible();
  await expect.poll(() => site.requests.length).toBeGreaterThan(0);
  // Die Seitenleiste bietet beim Zählen zeitweise ebenfalls „Abbrechen“ an.
  await page.locator("div").filter({ has: progress }).last().getByRole("button", { name: "Abbrechen", exact: true }).click();
  await expect(page.getByText("Wird abgebrochen…")).toBeVisible();
  release();
  const summary = page.getByRole("dialog", { name: "Fehler erneut geprüft" });
  // Nur die beim Abbruch laufenden Abrufe enden noch: Zusammenfassung und Anfragen am Server nennen dieselbe Zahl.
  const checked = summary.getByText(/^\d+ Fehlerseiten? geprüft\.$/);
  await expect(checked).toBeVisible();
  const asked = new Set(site.requests).size;
  expect(asked).toBeLessThan(60);
  expect(Number.parseInt(await checked.innerText(), 10)).toBe(asked);
  await expect(summary.getByText(`Abgebrochen. ${60 - asked} Fehlerseiten sind nicht geprüft und behalten ihre alten Daten.`)).toBeVisible();
  expect(await rows(page, "Client Error (4XX)")).toBe(60);
  await axe(page);
});
