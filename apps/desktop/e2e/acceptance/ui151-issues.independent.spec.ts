// Unabhängige Abnahme UI-151 gegen den echten Kern (os-app-bridge): Weg des Nutzers vom Issues-Tab über das Kontextmenü und die
// Seite „Issues“ zurück zur Liste, ohne neuen Crawl. Quellen: 05 UI-151 (mit Klarstellung vom 29.12.2026), UI-061, UI-062.
// acceptance: independent
//
// Die Testseite läuft auf 127.0.0.1: zwei gleiche Titel (/a, /b), ein Bild mit leerem `alt` und ohne `title` (/logo.svg).
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

const html = (title: string, body: string) => `<!doctype html><html lang="en"><head><title>${title}</title><meta name="description" content="About ${body.length} characters."></head><body><h1>${title} heading ${body.length}</h1>${body}</body></html>`;
const pages: Record<string, [string, string]> = {
  "/": ["text/html; charset=utf-8", html("Start page of the acceptance site", '<a href="/a">A</a><a href="/b">B</a><img src="/logo.svg" alt="">')],
  "/a": ["text/html; charset=utf-8", html("Twin title of two pages", '<a href="/">Home</a>')],
  "/b": ["text/html; charset=utf-8", html("Twin title of two pages", '<a href="/">Back to start</a>')],
  "/logo.svg": ["image/svg+xml", '<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>'],
};
let server: Server;
let base = "";
let requests = 0;
test.beforeAll(async () => {
  server = createServer((req, res) => {
    requests += 1;
    const hit = pages[req.url ?? ""];
    res.writeHead(hit ? 200 : 404, { "content-type": hit?.[0] ?? "text/plain" });
    res.end(hit?.[1] ?? "");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(async () => { await new Promise((resolve) => server.close(resolve)); });

async function crawl(page: Page) {
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await page.evaluate(async (url) => {
    const load = (path: string) => import(/* @vite-ignore */ path);
    await (await load("/src/i18n/index.ts")).setLanguage("en");
    await (await load("/src/ipc/crawl.ts")).crawl.start({ source: { kind: "spider", url }, scope: "domain" });
  }, `${base}/`);
  await expect.poll(() => page.evaluate(async () => {
    const path = "/src/state/session.ts";
    return (await import(/* @vite-ignore */ path)).useSession.getState().crawl?.phase;
  }), { timeout: 60_000 }).toBe("completed");
}
const TWINS = "Page Titles: Duplicate";
const ALT = "Images: Missing Alt Text";
const line = (page: Page, name: string) => page.locator("table.os-sidebar-table tbody tr").filter({ has: page.getByRole("button", { name, exact: true }) });
const show = (page: Page, label: string) => page.getByRole("combobox", { name: "Show", exact: true }).selectOption({ label });

// spec: UI-151
// spec: UI-061
// spec: UI-062
// acceptance: independent
test("an issue is turned off, turned on again and rated differently without a new crawl", async ({ page, app }) => {
  test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
  test.setTimeout(120_000);
  await app.open(page, "main");
  await crawl(page);
  const fetched = requests;
  await page.getByRole("tab", { name: "Issues", exact: true }).click();
  await expect(line(page, TWINS).getByRole("cell", { name: "2", exact: true })).toBeVisible();

  // Abschalten über das Kontextmenü: weg aus dem Standard, unter „Abgeschaltet“ mit derselben Anzahl.
  await line(page, TWINS).getByRole("button", { name: TWINS, exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Turn off issue", exact: true }).click();
  await expect(line(page, TWINS)).toHaveCount(0);
  await expect(line(page, ALT)).toBeVisible();
  await show(page, "Turned off");
  await expect(line(page, TWINS).getByRole("cell", { name: "2", exact: true })).toBeVisible();
  await expect(line(page, TWINS).getByText("off", { exact: true })).toBeVisible();

  // Der Filter liefert weiter beide Seiten.
  await line(page, TWINS).getByRole("button", { name: TWINS, exact: true }).click();
  // Die Tabelle zeichnet auf ein Canvas; ihre Zellen stehen nur im Baum für Hilfsmittel, nie sichtbar im DOM.
  const table = page.locator("section.u10-table");
  for (const path of ["/a", "/b"]) await expect(table.getByRole("gridcell", { name: `${base}${path}`, exact: true })).toBeAttached();

  // „Issue anpassen…“ öffnet die Seite auf dem Eintrag; „Zurücksetzen“ schaltet das Issue wieder ein.
  const edit = async (name: string) => {
    await line(page, name).getByRole("button", { name, exact: true }).click({ button: "right" });
    await page.getByRole("menuitem", { name: /^Customise issue/ }).click();
    const dialog = page.getByRole("dialog", { name: "Crawl configuration" });
    const row = dialog.getByRole("row").filter({ has: page.getByRole("rowheader", { name, exact: true }) });
    await expect(row).toBeInViewport();
    return { dialog, row };
  };
  const first = await edit(TWINS);
  await expect(first.row.getByRole("switch")).not.toBeChecked();
  await first.row.getByRole("button", { name: /^Reset/ }).click();
  await first.dialog.getByRole("button", { name: "OK", exact: true }).click();
  await expect(first.dialog).toHaveCount(0);
  await show(page, "Found in crawl");
  await expect(line(page, TWINS)).toBeVisible();

  // Umstufen: neue Einstufung und Kennzeichen mit Standardwert in der Liste, neues Symbol in der Overview.
  const second = await edit(ALT);
  await second.row.getByRole("combobox", { name: /^Priority/ }).selectOption({ label: "High" });
  await second.dialog.getByRole("button", { name: "OK", exact: true }).click();
  await expect(second.dialog).toHaveCount(0);
  await expect(line(page, ALT).getByRole("cell", { name: "High", exact: true })).toBeVisible();
  await expect(line(page, ALT).getByTitle("Default: Issue/Low")).toBeVisible();
  await page.getByRole("tab", { name: "Overview", exact: true }).click();
  const entry = page.locator('[data-ovc-entry="filter:Images\u001fMissing Alt Text"]');
  await expect(page.locator("tr").filter({ has: entry })).toContainText("Issue · High");
  expect(requests, "kein neuer Abruf der Website").toBe(fetched);
});

// spec: UI-151
// acceptance: independent
// Klarstellung: Bei einer abgeschalteten Zeile bietet das Kontextmenü das Einschalten an, auch für ein ab Werk abgeschaltetes Issue.
test("a disabled row is turned on from its context menu", async ({ page, app }) => {
  test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
  test.setTimeout(120_000);
  await app.open(page, "main");
  await crawl(page);
  await page.getByRole("tab", { name: "Issues", exact: true }).click();
  await expect(line(page, TWINS)).toBeVisible();
  const name = "Images: Missing Title Attribute";
  await expect(line(page, name)).toHaveCount(0);
  await show(page, "Turned off");
  await line(page, name).getByRole("button", { name, exact: true }).click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Turn off issue", exact: true })).toHaveCount(0);
  await page.getByRole("menuitem", { name: /^Turn on/ }).click();
  await show(page, "Found in crawl");
  await expect(line(page, name)).toBeVisible();
});
