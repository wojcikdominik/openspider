// Unabhängige Abnahme „Tab Social“ gegen den echten Kern (os-app-bridge): Weg des Nutzers vom Tab über den Filter zur Zeile und
// zurück über die Einstellung, in Deutsch und Englisch. Quellen: 03 TECH-320, TECH-321, TECH-322; 05 UI-004, UI-006, UI-121.
// acceptance: independent
//
// Die Testseite läuft auf 127.0.0.1 und nennt keine Bildadresse; der Bildabruf ist Sache der Rust-Abnahme.
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

const head: Record<string, string> = {
  "/": "",
  "/partial": '<meta property="og:title" content="Partial"><meta name="twitter:card" content="banner">',
};
let server: Server;
let base = "";
test.beforeAll(async () => {
  server = createServer((req, res) => {
    const extra = head[req.url ?? ""];
    res.writeHead(extra === undefined ? 404 : 200, { "content-type": "text/html; charset=utf-8" });
    res.end(extra === undefined ? "" : `<!doctype html><html lang="en"><head><title>Page</title>${extra}</head><body><h1>Page</h1><a href="/partial">Partial</a></body></html>`);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(async () => { await new Promise((resolve) => server.close(resolve)); });

async function crawl(page: Page, lang: "de" | "en", social: boolean) {
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await page.evaluate(async ({ lang, social, url }) => {
    const load = (path: string) => import(/* @vite-ignore */ path);
    await (await load("/src/i18n/index.ts")).setLanguage(lang);
    const { config } = await load("/src/ipc/config.ts");
    const dto = await config.get();
    await config.set({ ...dto, config: { ...dto.config, extraction: { ...dto.config.extraction, social } } });
    await (await load("/src/ipc/crawl.ts")).crawl.start({ source: { kind: "spider", url }, scope: "domain" });
  }, { lang, social, url: `${base}/` });
  await expect.poll(() => page.evaluate(async () => {
    const path = "/src/state/session.ts";
    return (await import(/* @vite-ignore */ path)).useSession.getState().crawl?.phase;
  }), { timeout: 60_000 }).toBe("completed");
  await page.evaluate(async () => {
    const path = "/src/state/tabs.ts";
    (await import(/* @vite-ignore */ path)).useTabs.getState().select("Social");
  });
}
const pick = (page: Page, filter: string) => page.evaluate(async (filter) => {
  const path = "/src/state/tabs.ts";
  (await import(/* @vite-ignore */ path)).useTabs.getState().query({ filter });
}, filter);

for (const [lang, structured] of [["de", "Strukturierte Daten"], ["en", "Structured Data"]] as const) {
  // spec: TECH-320
  // spec: TECH-321
  // spec: TECH-322
  // spec: UI-004
  // spec: UI-121
  // acceptance: independent
  test(`Tab Social zeigt die betroffenen Seiten je Filter (${lang})`, async ({ page, app }) => {
    test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
    await app.open(page, "main");
    await crawl(page, lang, true);
    const tabs = page.locator(".u10-top-tabs [role=tab]");
    const names = await tabs.allInnerTexts();
    const social = names.findIndex((n) => n.trim() === "Social");
    expect(names[social - 1]?.trim()).toBe(structured);
    // Die Tabelle zeichnet auf ein Canvas; ihre Zellen stehen nur im Baum für Hilfsmittel, nie sichtbar im DOM.
    const table = page.locator("section.u10-table");
    await pick(page, "Open Graph Missing");
    await expect(table.getByRole("gridcell", { name: `${base}/`, exact: true })).toBeAttached();
    await expect(table.getByRole("gridcell", { name: `${base}/partial`, exact: true })).toHaveCount(0);
    for (const filter of ["Open Graph Incomplete", "Twitter Card Invalid Type"]) {
      await pick(page, filter);
      await expect(table.getByRole("gridcell", { name: `${base}/partial`, exact: true })).toBeAttached();
      await expect(table.getByRole("gridcell", { name: `${base}/`, exact: true })).toHaveCount(0);
    }
  });

  // spec: TECH-320
  // spec: UI-006
  // acceptance: independent
  test(`Bei ausgeschalteter Erfassung nennt der Tab die Einstellung (${lang})`, async ({ page, app }) => {
    test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
    await app.open(page, "main");
    await crawl(page, lang, false);
    const empty = page.locator('[data-empty-state="FEATURE_DISABLED(extraction.social)"]');
    await expect(empty).toBeVisible();
    await expect(empty).toContainText(lang === "de" ? "Social-Metadaten erfassen" : "Collect social metadata");
  });
}
