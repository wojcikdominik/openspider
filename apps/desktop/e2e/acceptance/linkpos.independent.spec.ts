// Unabhängige Abnahme INTEG-085 gegen den echten Kern (os-app-bridge): Regel im Konfigurationsdialog anlegen, crawlen, Tabelle,
// Übersicht und Linkansicht prüfen, Trefferzahl der Vorschau ablesen. Quellen: 04 INTEG-085, 05 UI-031, UI-060.
// acceptance: independent
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";
import { clickUpperRow, detailGridLocator } from "./livedetail-support";

test.use({ freshState: true });

const PAGES = ["/", "/inhalt", "/beides", "/nur-footer"];
const html = `<!doctype html><html lang="de"><head><title>Seite</title></head><body>
<main><a href="/inhalt">Inhalt</a><a href="/beides">Beides</a></main>
<footer><a href="/nur-footer">Nur Footer</a><a href="/beides">Beides</a></footer></body></html>`;
let server: Server;
let base = "";
let asked: string[] = [];
test.beforeAll(async () => {
  server = createServer((req, res) => {
    asked.push(req.url ?? "");
    const known = PAGES.includes(req.url ?? "");
    res.writeHead(known ? 200 : 404, { "content-type": "text/html; charset=utf-8" });
    res.end(known ? html : "");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.beforeEach(() => { asked = []; });
test.afterAll(async () => { await new Promise((resolve) => server.close(resolve)); });

async function openPage(page: Page) {
  await page.evaluate(async () => {
    const load = (path: string) => import(/* @vite-ignore */ path);
    await (await load("/src/i18n/index.ts")).setLanguage("en");
    (await load("/src/features/config/frame/store.ts")).openConfig({ anchor: "link_positions" });
  });
  const dialog = page.getByRole("dialog", { name: "Crawl configuration" });
  await expect(dialog.getByRole("button", { name: "Add “do not follow” rule" })).toBeVisible();
  return dialog;
}

// spec: INTEG-085
// spec: UI-031
// spec: UI-060
// acceptance: independent
test("Footer-Links nicht verfolgen: vom Dialog bis zur Linkansicht", async ({ page, app }) => {
  test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
  // Hoch genug, dass alle vier Outlinks im Ausschnitt der Linkansicht stehen; der Baum enthält nur sichtbare Zeilen und Spalten.
  await page.setViewportSize({ width: 1280, height: 1100 });
  await app.open(page, "main");
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  let dialog = await openPage(page);
  await dialog.getByRole("button", { name: "Add “do not follow” rule" }).click();
  await dialog.getByRole("group", { name: "Rule 1" }).getByRole("textbox", { name: /^Name/ }).fill("Kein Footer");
  const rule = () => dialog.getByRole("group", { name: "Kein Footer", exact: true });
  await rule().getByRole("checkbox", { name: "Footer", exact: true }).check();
  await dialog.getByRole("button", { name: "OK" }).click();
  await expect(dialog).toBeHidden();

  await page.evaluate(async (url) => {
    const path = "/src/ipc/crawl.ts";
    await (await import(/* @vite-ignore */ path)).crawl.start({ source: { kind: "spider", url }, scope: "domain" });
  }, `${base}/`);
  await expect.poll(() => page.evaluate(async () => {
    const path = "/src/state/session.ts";
    return (await import(/* @vite-ignore */ path)).useSession.getState().crawl?.phase;
  }), { timeout: 60_000 }).toBe("completed");
  expect(asked.filter((u) => u !== "/robots.txt").sort()).toEqual(["/", "/beides", "/inhalt"]);

  // Die Tabelle zeichnet auf ein Canvas; ihre Zellen stehen nur im Baum für Hilfsmittel, nie sichtbar im DOM.
  const table = page.locator("section.u10-table");
  await expect(table.getByRole("gridcell", { name: `${base}/beides`, exact: true })).toBeAttached();
  await expect(table.getByRole("gridcell", { name: `${base}/nur-footer`, exact: true })).toHaveCount(0);
  // Drei Seiten mit je zwei Footer-Links.
  await expect(page.getByRole("row", { name: /Not Followed By Position Rule \(Links\).*\b6\b/ })).toBeVisible();

  await clickUpperRow(page, `${base}/`);
  await page.getByRole("tab", { name: "Outlinks" }).click();
  const detail = page.getByRole("tabpanel", { name: "Outlinks" });
  // `Position Rule` ist die letzte Spalte.
  await detailGridLocator(page).hover();
  await page.mouse.wheel(5000, 0);
  await expect(detail.getByRole("gridcell", { name: "Kein Footer", exact: true })).toHaveCount(2);

  // Vorschau mit dem geöffneten Crawl; die Ausnahme gilt sofort im Entwurf.
  dialog = await openPage(page);
  await expect(rule().getByRole("status")).toContainText("6");
  await rule().getByRole("textbox", { name: /Follow anyway/ }).fill(".*/beides");
  await expect(rule().getByRole("status")).toContainText("3");
});
