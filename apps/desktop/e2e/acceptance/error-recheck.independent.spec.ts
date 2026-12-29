// Unabhängige Abnahme „Fehler erneut prüfen“ im Browser (Testagent; Grundlage allein die Spec: 05 UI-114 und 01 CRAWL-131, je
// Nachtrag 27.12.2026). Tests und Bericht des Bauers nicht gelesen.
// Echt sind Frontend, Kern (Bridge) und Crawl; die Website ist ein kleiner Server dieser Datei, dessen Seiten sich zwischen
// Crawl und Prüfung ändern und dessen Antworten sich anhalten lassen. Bedient wird der Dialog mit der Tastatur.
// acceptance: independent
import { createServer, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import { expect as baseExpect, test as base, type Locator, type Page } from "@playwright/test";
import { startBridge } from "../support/bridge";

const expect = baseExpect.configure({ timeout: 20_000 });
base.setTimeout(120_000);

/** Antwort einer Seite; `null` = Verbindung ohne Antwort schließen. */
type Answer = { status: number; links?: string[] } | null;

class Site {
  pages = new Map<string, Answer>();
  requested: string[] = [];
  /** So viele Anfragen werden noch beantwortet, die folgenden warten. */
  left = Infinity;
  held: (() => void)[] = [];
  private server!: Server;
  base = "";
  async start() {
    this.server = createServer((req, res) => {
      const path = req.url ?? "/";
      if (path === "/robots.txt" || path === "/sitemap.xml") { res.writeHead(404); return void res.end(); }
      this.requested.push(path);
      if (this.left-- > 0) this.answer(path, res);
      else this.held.push(() => this.answer(path, res));
    });
    await new Promise<void>((ok) => this.server.listen(0, "127.0.0.1", ok));
    this.base = `http://127.0.0.1:${(this.server.address() as AddressInfo).port}`;
  }
  private answer(path: string, res: ServerResponse) {
    const page = this.pages.has(path) ? this.pages.get(path)! : { status: 404 };
    if (!page) return void res.destroy();
    res.writeHead(page.status, { "content-type": "text/html; charset=utf-8" });
    res.end(`<!doctype html><title>Seite ${path}</title><h1>${path}</h1>${(page.links ?? []).map((l) => `<a href="${l}">${l}</a>`).join(" ")}`);
  }
  release() { this.left = Infinity; for (const go of this.held.splice(0)) go(); }
  async stop() { this.release(); this.server.closeAllConnections(); await new Promise((ok) => this.server.close(ok)); }
}

type Lang = "de" | "en";
const T = {
  de: {
    dialog: "Fehler erneut prüfen", none: "Keine Antwort", linking: /Verlinkende Seiten je Fehler/, start: "Prüfung starten", cancel: "Abbrechen",
    fixed: "Behoben", unlinked: "Nicht mehr verlinkt", failing: "Weiterhin Fehler", stale: "Crawl-Analyse veraltet", tab: "Antwortcodes",
    incomplete: /nicht alle verlinkenden Seiten/i, cancelled: /abgebrochen/i,
  },
  en: {
    dialog: "Recheck errors", none: "No response", linking: /Linking pages per error/, start: "Start check", cancel: "Cancel",
    fixed: "Fixed", unlinked: "No longer linked", failing: "Still failing", stale: "Crawl analysis outdated", tab: "Response Codes",
    incomplete: /not all linking pages/i, cancelled: /cancelled/i,
  },
} as const;

const test = base.extend<{ site: Site; url: string }>({
  site: async ({}, use) => {
    const site = new Site();
    await site.start();
    await use(site);
    await site.stop();
  },
  url: async ({}, use) => {
    const bridge = await startBridge();
    if (!bridge) throw new Error("os-app-bridge fehlt (cargo build -p os-app --features e2e-bridge --bin os-app-bridge)");
    await use(`/?bridge=${encodeURIComponent(bridge.url)}`);
    await bridge.stop();
  },
});

const invoke = <T,>(page: Page, cmd: string, args?: unknown) => page.evaluate(async ({ cmd, args }) => {
  const path = "/src/ipc/client.ts";
  const { client } = await import(/* @vite-ignore */ path);
  return client.invoke(cmd, args);
}, { cmd, args }) as Promise<T>;

/** App in der Sprache geöffnet, Website mit einem Thread gecrawlt, Protokoll der Website leer. */
async function crawled(page: Page, url: string, site: Site, lang: Lang) {
  await page.goto(url);
  await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
  await invoke(page, "settings.set", { patch: { general: { language: lang } } });
  await expect(page.locator("html")).toHaveAttribute("lang", lang);
  const dto = await invoke<{ config: Record<string, Record<string, unknown>> }>(page, "config.get");
  await invoke(page, "config.set", { ...dto, config: {
    ...dto.config, speed: { ...dto.config.speed, threads: 1 }, analysis: { ...dto.config.analysis, auto_at_end: false },
    http: { ...dto.config.http, retries_network: 0 },
  } });
  await invoke(page, "crawl.start", { source: { kind: "spider", url: `${site.base}/` }, scope: "domain" });
  await expect.poll(() => page.evaluate(async () => {
    const path = "/src/state/session.ts";
    const { useSession } = await import(/* @vite-ignore */ path);
    return useSession.getState().crawl?.phase;
  }), { timeout: 40_000 }).toBe("completed");
  site.requested = [];
}

/** Löst den Menüpunkt aus; das native Menü gibt es im Browser nicht, das Modell dahinter schon. */
async function openDialog(page: Page, lang: Lang) {
  const item = () => page.evaluate(() => window.__osMenu?.model.menus.find((m) => m.id === "crawlAnalysis")?.items.find((i) => i.action === "crawl.errorRecheck"));
  await expect.poll(async () => (await item())?.enabled).toBe(true);
  await page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    const { runAction } = await import(/* @vite-ignore */ path);
    runAction("crawl.errorRecheck", { source: "menu" });
  });
  const dialog = page.getByRole("dialog", { name: T[lang].dialog });
  await expect(dialog).toBeVisible();
  return dialog;
}

/** Nur mit der Tabulatortaste zum Ziel. */
async function tabTo(page: Page, target: Locator) {
  for (let i = 0; i < 15; i++) {
    if (await target.evaluate((el) => el === document.activeElement || el.contains(document.activeElement))) return;
    await page.keyboard.press("Tab");
  }
  throw new Error("mit der Tastatur nicht erreichbar");
}

async function showTable(page: Page, lang: Lang) {
  const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name: T[lang].tab, exact: true });
  if (!(await tab.count())) {
    const group = await page.evaluate(async () => {
      const path = "/src/state/tabs.ts";
      const { groupOf } = await import(/* @vite-ignore */ path);
      return groupOf("Response Codes") as string;
    });
    await page.locator(`.u34-nav [data-group="${group}"] .u34-nav-button`).click();
  }
  await tab.click();
  await expect(tab).toHaveAttribute("aria-selected", "true");
}
/** Zeile der oberen Tabelle zu einer Adresse. */
const row = (page: Page, address: string) =>
  page.locator("#data-panel").getByRole("row").filter({ has: page.getByRole("gridcell", { name: address, exact: true }) });
/** Anzahl eines Filters von „Response Codes“ in der Übersicht der Seitenleiste (erste Zelle nach dem Namen). */
const inSidebar = (page: Page, filter: string) =>
  page.locator(".os-sidebar-overview tr").filter({ has: page.locator(`[data-ovc-entry="filter:Response Codes\u001f${filter}"]`) }).getByRole("cell").first();
const result = (dialog: Locator, name: string) => dialog.locator("dl > div").filter({ hasText: name }).locator("dd");

async function accessible(page: Page) {
  const axe = await new AxeBuilder({ page }).include("[role=dialog]").analyze();
  expect(axe.violations.filter((v) => v.impact === "critical" || v.impact === "serious")).toEqual([]);
}

for (const lang of ["de", "en"] as const) {
  const t = T[lang];

  // spec: UI-114
  // spec: CRAWL-131
  // acceptance: independent
  test(`${lang}: Auswahl, Prüfung und Zusammenfassung mit der Tastatur; Tabelle und Seitenleiste zeigen die neuen Werte`, async ({ page, site, url }) => {
    site.pages = new Map<string, Answer>([
      ["/", { status: 200, links: ["/a", "/b", "/c"] }],
      ["/a", { status: 200, links: ["/weg"] }],
      ["/b", { status: 200, links: ["/wechsel"] }],
      ["/c", { status: 200, links: ["/kaputt", "/stumm"] }],
      ["/kaputt", { status: 500 }],
      ["/stumm", null],
    ]);
    await crawled(page, url, site, lang);
    await showTable(page, lang);
    await expect(row(page, `${site.base}/wechsel`)).toContainText("404");
    await expect(inSidebar(page, "Client Error (4XX)")).toHaveText("2");
    await page.evaluate(() => { (window as unknown as { sameDocument: boolean }).sameDocument = true; });

    site.pages.set("/a", { status: 200 });
    site.pages.set("/wechsel", { status: 200 });

    const dialog = await openDialog(page, lang);
    for (const [name, count] of [[/4xx/i, "2"], [/5xx/i, "1"], [new RegExp(t.none, "i"), "1"]] as const) {
      const box = dialog.getByRole("checkbox", { name });
      await expect(box).toBeChecked();
      await expect(box).toHaveAccessibleName(new RegExp(`\\b${count}\\b`));
    }
    await expect(dialog).toContainText(/\b7 URLs/);
    await accessible(page);
    const first = dialog.getByRole("checkbox", { name: /4xx/i });
    await tabTo(page, first);
    await page.keyboard.press("Space");
    await expect(first).not.toBeChecked();
    await expect(dialog, "nur noch /kaputt, /stumm und /c").toContainText(/\b3 URLs/);
    await page.keyboard.press("Space");
    await tabTo(page, dialog.getByRole("button", { name: t.linking }));
    await page.keyboard.press("Enter");
    await expect(page.locator("[role=option]")).toHaveCount(4);
    await page.keyboard.press("End");
    await page.keyboard.press("Enter");
    await expect(page.locator("[role=option]")).toHaveCount(0);
    await expect(dialog).toContainText(/\b7 URLs/);
    const start = dialog.getByRole("button", { name: t.start });
    await expect(start).toBeEnabled();
    await tabTo(page, start);
    await page.keyboard.press("Enter");

    const summary = page.getByRole("dialog").filter({ hasText: t.fixed });
    await expect(result(summary, t.fixed)).toHaveText("1");
    await expect(result(summary, t.unlinked)).toHaveText("1");
    await expect(result(summary, t.failing)).toHaveText("2");
    await expect(summary).not.toContainText(t.incomplete);
    await expect(summary).not.toContainText(t.cancelled);
    await accessible(page);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect([...site.requested].sort(), "jede URL genau einmal").toEqual(["/a", "/b", "/c", "/kaputt", "/stumm", "/wechsel", "/weg"]);

    // Ohne Neuladen: Tabelle, Seitenleiste und der Hinweis.
    await expect(row(page, `${site.base}/wechsel`)).toContainText("200");
    await expect(row(page, `${site.base}/weg`)).toContainText("404");
    await expect(row(page, `${site.base}/kaputt`)).toContainText("500");
    await expect(inSidebar(page, "Client Error (4XX)")).toHaveText("1");
    await expect(inSidebar(page, "Server Error (5XX)")).toHaveText("1");
    await expect(inSidebar(page, "No Response")).toHaveText("1");
    await expect(page.getByText(t.stale, { exact: true })).toBeVisible();
    expect(await page.evaluate(() => (window as unknown as { sameDocument?: boolean }).sameDocument), "nicht neu geladen").toBe(true);
  });
}

// spec: UI-114
// spec: CRAWL-131
// acceptance: independent
test("Abbrechen mitten in der Prüfung: Fortschritt, dann Zusammenfassung mit der Zahl der nicht geprüften", async ({ page, site, url }) => {
  const errors = Array.from({ length: 9 }, (_, i) => `/f${i + 1}`);
  site.pages = new Map<string, Answer>([["/", { status: 200, links: errors }]]);
  await crawled(page, url, site, "de");
  for (const path of errors) site.pages.set(path, { status: 200 });
  const dialog = await openDialog(page, "de");
  await dialog.getByRole("button", { name: T.de.linking }).click();
  await page.getByRole("option", { name: "Keine", exact: true }).click();
  await expect(dialog).toContainText(/\b9 URLs/);
  site.left = 3;
  await dialog.getByRole("button", { name: T.de.start }).click();
  await expect.poll(() => site.held.length).toBe(1);
  const progress = page.getByRole("progressbar", { name: /Fehler/ });
  await expect(progress).toBeVisible();
  // Die Seitenleiste bietet beim Zählen zeitweise ebenfalls „Abbrechen“ an; gemeint ist das neben dem Fortschritt der Prüfung.
  await page.locator("div").filter({ has: progress }).last().getByRole("button", { name: T.de.cancel, exact: true }).click();
  // Erst weiter antworten, wenn der Abbruch im Kern ist: Hin- und Rückweg auf derselben Verbindung, dazu etwas Luft.
  await invoke(page, "settings.get");
  await page.waitForTimeout(1_000);
  site.release();

  const summary = page.getByRole("dialog").filter({ hasText: T.de.fixed });
  await expect(summary).toContainText(T.de.cancelled);
  const fixed = Number(await result(summary, T.de.fixed).innerText());
  // Drei Antworten kamen vor dem Abbruch, die vierte Anfrage war unterwegs.
  expect([3, 4]).toContain(fixed);
  await expect(summary).toContainText(new RegExp(`\\b${9 - fixed}\\b`));
  await expect(result(summary, T.de.failing)).toHaveText("0");
  expect(site.requested.length).toBeLessThanOrEqual(4);
  await expect(summary, "„keine“: ein Satz statt der Zahl").toContainText(/verlinkende Seiten wurden nicht geprüft/i);
  await expect(summary).not.toContainText(T.de.incomplete);
  await page.keyboard.press("Escape");
  // Die Tabelle stimmt mit der Zusammenfassung überein: Die übrigen behalten ihre alten Daten.
  await showTable(page, "de");
  await expect(inSidebar(page, "Client Error (4XX)")).toHaveText(String(9 - fixed));
});

// spec: UI-114
// spec: CRAWL-131
// acceptance: independent
test("eine Fehlerseite mit 25 verlinkenden Seiten: Standard prüft zehn und nennt die unvollständige Prüfung", async ({ page, site, url }) => {
  const linking = Array.from({ length: 25 }, (_, i) => `/s${i + 1}`);
  site.pages = new Map<string, Answer>([["/", { status: 200, links: linking }], ...linking.map((p): [string, Answer] => [p, { status: 200, links: ["/weg"] }])]);
  await crawled(page, url, site, "en");
  const dialog = await openDialog(page, "en");
  await expect(dialog).toContainText(/\b11 URLs/);
  await dialog.getByRole("button", { name: T.en.start }).click();
  const summary = page.getByRole("dialog").filter({ hasText: T.en.fixed });
  await expect(result(summary, T.en.failing)).toHaveText("1");
  await expect(summary.getByText(T.en.incomplete)).toContainText(/\b1\b/);
  expect(site.requested).toHaveLength(11);
});
