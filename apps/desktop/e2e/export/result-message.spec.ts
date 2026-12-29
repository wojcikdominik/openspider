// Fix 1.1.1, Befund A4-18: Abschlussmeldung des Exports (06 OUT-006, Nachtrag 09.12.2026) im echten Layout. Fixture-Seite
// `e2e/export/index.html` (Harness mit Mock-Kern und `fixtures/out-basic-site.json`).
import { test, expect, type Locator } from "@playwright/test";
import type {} from "./harness";

// Zielpfad mit mehr als 120 Zeichen ohne Leerzeichen und ohne Bindestriche (keine natürliche Umbruchstelle).
const LONG_PATH = `/Users/fixture/OpenSpiderExports/${"SehrLangerOrdnerName".repeat(5)}/internal_all.csv`;

test.use({ viewport: { width: 1024, height: 768 } });

test.beforeEach(async ({ page }) => {
  await page.clock.install({ time: new Date("2026-12-09T12:00:00Z") });
  // A refused Vite module request leaves the ES module graph permanently failed.
  // Retry only that bootstrap transport failure; feature assertions run once.
  let refused = false;
  const failed = (request: import("@playwright/test").Request) => {
    if (request.resourceType() === "script" && request.failure()?.errorText.includes("ERR_CONNECTION_REFUSED")) refused = true;
  };
  page.on("requestfailed", failed);
  try {
    await page.goto("/e2e/export/index.html?transport=mock");
    await expect.poll(async () => {
      if (refused) {
        refused = false;
        await page.reload();
      }
      return page.evaluate(() => !!window.exportFixture);
    }).toBe(true);
    await expect(page.getByRole("button", { name: "Sitemap", exact: true })).toBeVisible();
  } finally { page.off("requestfailed", failed); }
});

/** Export der Ansicht nach `path` bis zur Abschlussmeldung. */
async function exportTo(page: import("@playwright/test").Page, path: string) {
  await page.evaluate(p => window.exportFixture.setDestination(p), path);
  await page.getByRole("button", { name: "Export", exact: true }).first().click();
  await page.getByRole("button", { name: "Save…" }).click();
  await expect(page.getByRole("progressbar")).toBeVisible();
  await page.evaluate(() => window.exportFixture.complete());
  const banner = page.locator(".os-export-notifications .os-banner");
  await expect(banner).toContainText("Export complete.");
  return banner;
}

async function box(locator: Locator) {
  const b = await locator.boundingBox();
  expect(b, "sichtbar").not.toBeNull();
  return b!;
}

// spec: OUT-006
// Nachtrag 09.12.2026, Kriterium 1: Zielpfad ≥ 120 Zeichen ohne Leerzeichen, Fensterbreite 1 024 px → „Ordner öffnen“ und
// „Schließen“ liegen vollständig innerhalb der Meldung und des Fensters; der Pfad ist vollständig lesbar (umbrochen).
test("long export path wraps and keeps Open folder and Close inside the message and the window", async ({ page }) => {
  expect(LONG_PATH.length).toBeGreaterThanOrEqual(120);
  expect(LONG_PATH).not.toMatch(/[\s-]/);
  const banner = await exportTo(page, LONG_PATH);
  const outer = await box(banner);
  const viewport = page.viewportSize()!;
  expect(viewport.width).toBe(1024);
  for (const name of ["Open folder", "Close"]) {
    const b = await box(banner.getByRole("button", { name, exact: true }));
    expect(b.x, name).toBeGreaterThanOrEqual(outer.x - 0.5);
    expect(b.x + b.width, name).toBeLessThanOrEqual(outer.x + outer.width + 0.5);
    expect(b.y, name).toBeGreaterThanOrEqual(outer.y - 0.5);
    expect(b.y + b.height, name).toBeLessThanOrEqual(outer.y + outer.height + 0.5);
    expect(b.x, name).toBeGreaterThanOrEqual(0);
    expect(b.x + b.width, name).toBeLessThanOrEqual(viewport.width);
  }
  expect(outer.x).toBeGreaterThanOrEqual(0);
  expect(outer.x + outer.width).toBeLessThanOrEqual(viewport.width);

  // Der Pfad steht vollständig in der Meldung: nicht abgeschnitten, nicht übergelaufen, auf mehrere Zeilen umbrochen.
  const path = banner.getByText(LONG_PATH, { exact: true });
  await expect(path).toHaveText(LONG_PATH);
  const p = await box(path);
  expect(p.x).toBeGreaterThanOrEqual(outer.x - 0.5);
  expect(p.x + p.width).toBeLessThanOrEqual(outer.x + outer.width + 0.5);
  const metrics = await path.evaluate(el => ({
    scroll: el.scrollWidth, client: el.clientWidth, height: el.getBoundingClientRect().height,
    line: Number.parseFloat(getComputedStyle(el).lineHeight) || Number.parseFloat(getComputedStyle(el).fontSize) * 1.2,
    overflow: getComputedStyle(el).overflow, ellipsis: getComputedStyle(el).textOverflow,
  }));
  expect(metrics.scroll).toBeLessThanOrEqual(metrics.client);
  expect(metrics.height).toBeGreaterThan(metrics.line * 1.5);
  expect(metrics.ellipsis).not.toBe("ellipsis");
  const text = await box(banner.locator(".os-banner-text"));
  expect(text.x + text.width).toBeLessThanOrEqual(outer.x + outer.width + 0.5);

  await banner.getByRole("button", { name: "Open folder", exact: true }).click();
  expect(await page.evaluate(() => window.exportFixture.reveals)).toEqual([LONG_PATH]);
});

// spec: OUT-006
// Nachtrag 09.12.2026, Kriterium 2 mit echtem Mauszeiger (simulierte Uhr): Die Erfolgsmeldung bleibt, solange der Zeiger über
// ihr liegt, und verschwindet 10 s nach dem Verlassen.
test("success message stays under the pointer and closes 10 s after the pointer left", async ({ page }) => {
  const banner = await exportTo(page, "/fixture/view.csv");
  // Ab dem Erscheinen steht die Uhr; die Frist läuft nur noch mit runFor weiter (höchstens 1 s ist dann verstrichen).
  const now = await page.evaluate(() => Date.now());
  await page.clock.pauseAt(now + 1_000);
  await expect(banner).toBeVisible();
  await banner.hover();
  await page.clock.runFor(30_000);
  await expect(banner).toBeVisible();
  await page.mouse.move(5, 5);
  await page.clock.runFor(9_000);
  await expect(banner).toBeVisible();
  await page.clock.runFor(1_000);
  await expect(banner).toHaveCount(0);
});
