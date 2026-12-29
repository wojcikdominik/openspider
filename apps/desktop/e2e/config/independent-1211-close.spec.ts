// acceptance: independent
// Unabhängige Abnahme Fix-Paket 1.1.1, 06 OUT-220 Nachtrag 11.12.2026 „Schließen-Schaltfläche“ (nur aus docs/spec abgeleitet):
// Kopfzeile des Konfigurationsdialogs, ganz rechts eine Schaltfläche mit Schließen-Symbol und zugänglichem Namen „Schließen“/„Close“;
// sie wirkt genau wie „Abbrechen“ (schließt, verwirft ungespeicherte Änderungen); der Anfangsfokus beim Öffnen bleibt unverändert;
// per Tastatur erreichbar. Harness-Seite `e2e/config/index.html` mit Mock-Kern (`?transport=mock`, `?lang=de` für Deutsch).
// Anfangsfokus „wie vor dem Nachtrag“: die Sprungziele landen auf ihrem Feld (bestehendes Kriterium, z. B. `speed.threads` →
// „Max. threads“, `extraction.store_html` → „Store raw HTML“); ohne Sprungziel liegt der Fokus nicht auf der neuen Schaltfläche.
import { expect, test, type Locator, type Page } from "@playwright/test";
import type {} from "./harness";

async function openHarness(page: Page, lang?: "de") {
  await page.goto(`/e2e/config/index.html?transport=mock${lang ? `&lang=${lang}` : ""}`);
  await page.waitForFunction(() => !!window.cfgFixture);
}

const dialogOf = (page: Page, lang: "en" | "de" = "en") => page.getByRole("dialog", { name: lang === "de" ? "Crawl-Konfiguration" : "Crawl configuration" });
const headOf = (dialog: Locator) => dialog.locator("header").first();
const closeOf = (dialog: Locator, name = "Close") => headOf(dialog).getByRole("button", { name, exact: true });

async function open(page: Page, anchor?: string, lang: "en" | "de" = "en") {
  await page.evaluate((a) => window.cfgFixture.open(a), anchor);
  const dialog = dialogOf(page, lang);
  await expect(dialog).toBeVisible();
  return dialog;
}

const setCalls = (page: Page) => page.evaluate(() => window.cfgFixture.calls().filter((c) => c.cmd === "config.set").length);

// spec: OUT-220
test("OUT-220: the head carries a Close button with a close symbol at the far right", async ({ page }) => {
  await openHarness(page);
  const dialog = await open(page, "limits.max_urls");
  const close = closeOf(dialog);
  await expect(close).toHaveCount(1);
  await expect(close).toBeVisible();
  // Schließen-Symbol: eine Grafik, kein Text.
  await expect(close.locator("svg")).toHaveCount(1);
  expect((await close.textContent())?.trim()).toBe("");
  // Ganz rechts: kein anderes sichtbares Element der Kopfzeile endet weiter rechts, die Schaltfläche liegt in der Kopfzeile.
  const layout = await headOf(dialog).evaluate((head) => {
    const button = [...head.querySelectorAll("button")].find((b) => b.getAttribute("aria-label") === "Close" || b.textContent?.trim() === "Close")!;
    const own = button.getBoundingClientRect();
    const box = head.getBoundingClientRect();
    const others = [...head.querySelectorAll<HTMLElement>("*")]
      .filter((el) => el !== button && !button.contains(el) && !el.contains(button))
      .map((el) => el.getBoundingClientRect())
      .filter((r) => r.width > 0 && r.height > 0);
    return { right: own.right, top: own.top, bottom: own.bottom, headTop: box.top, headBottom: box.bottom, othersRight: Math.max(...others.map((r) => r.right)) };
  });
  expect(layout.right).toBeGreaterThanOrEqual(layout.othersRight);
  expect(layout.top).toBeGreaterThanOrEqual(layout.headTop - 1);
  expect(layout.bottom).toBeLessThanOrEqual(layout.headBottom + 1);
});

// spec: OUT-220
test("OUT-220: Close closes the dialog and discards unsaved changes like Cancel", async ({ page }) => {
  await openHarness(page);
  let dialog = await open(page, "limits.max_urls");
  const urls = dialog.getByRole("textbox", { name: "Max. URLs", exact: true });
  const original = await urls.inputValue();
  expect(original).not.toBe("777");
  await urls.fill("777");
  await closeOf(dialog).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await setCalls(page)).toBe(0);
  dialog = await open(page, "limits.max_urls");
  await expect(dialog.getByRole("textbox", { name: "Max. URLs", exact: true })).toHaveValue(original);
});

// spec: OUT-220
test("OUT-220: Close and Cancel end in the same state (no write, same value on reopen)", async ({ page }) => {
  await openHarness(page);
  const outcome = async (button: (d: Locator) => Locator) => {
    const dialog = await open(page, "limits.max_urls");
    const urls = dialog.getByRole("textbox", { name: "Max. URLs", exact: true });
    await urls.fill("4242");
    await button(dialog).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const reopened = await open(page, "limits.max_urls");
    const value = await reopened.getByRole("textbox", { name: "Max. URLs", exact: true }).inputValue();
    await page.evaluate(() => window.cfgFixture.close());
    await expect(page.getByRole("dialog")).toHaveCount(0);
    return { value, sets: await setCalls(page), saved: await page.evaluate(() => JSON.stringify(window.cfgFixture.saved())) };
  };
  const byCancel = await outcome((d) => d.getByRole("button", { name: "Cancel", exact: true }));
  const byClose = await outcome((d) => closeOf(d));
  expect(byClose).toEqual(byCancel);
  expect(byClose.value).not.toBe("4242");
  expect(byClose.sets).toBe(0);
});

// spec: OUT-220
test("OUT-220: initial focus unchanged – jump targets land on their field, not on Close", async ({ page }) => {
  await openHarness(page);
  let dialog = await open(page, "speed.threads");
  await expect(dialog.getByRole("textbox", { name: "Max. threads" })).toBeFocused();
  await expect(closeOf(dialog)).not.toBeFocused();
  await page.evaluate(() => window.cfgFixture.close());
  await expect(page.getByRole("dialog")).toHaveCount(0);
  dialog = await open(page, "extraction.store_html");
  await expect(dialog.getByRole("switch", { name: "Store raw HTML" })).toBeFocused();
  await expect(closeOf(dialog)).not.toBeFocused();
});

// spec: OUT-220
// Vor dem Nachtrag (Stand main, auf dem Mini mit dem Produktcode von main gemessen, 11.12.2026) liegt der Fokus ohne Sprungziel auf dem
// Dialog selbst – über den Auslöser wie über `openConfig()`.
test("OUT-220: initial focus without jump target stays on the dialog itself, not on Close", async ({ page }) => {
  await openHarness(page);
  const trigger = page.getByRole("button", { name: "Open configuration" });
  await trigger.focus();
  await page.keyboard.press("Enter");
  let dialog = dialogOf(page);
  await expect(dialog).toBeFocused();
  await expect(closeOf(dialog)).not.toBeFocused();
  await page.evaluate(() => window.cfgFixture.close());
  await expect(page.getByRole("dialog")).toHaveCount(0);
  dialog = await open(page);
  await expect(dialog).toBeFocused();
  await expect(closeOf(dialog)).not.toBeFocused();
});

// spec: OUT-220
test("OUT-220: Close is reachable by keyboard (Tab) and Enter closes and discards", async ({ page }) => {
  await openHarness(page);
  const dialog = await open(page, "limits.max_urls");
  const urls = dialog.getByRole("textbox", { name: "Max. URLs", exact: true });
  const original = await urls.inputValue();
  await urls.fill("888");
  const close = closeOf(dialog);
  let reached = false;
  for (let i = 0; i < 80 && !reached; i++) {
    await page.keyboard.press("Shift+Tab");
    reached = await close.evaluate((el) => el === document.activeElement);
  }
  expect(reached).toBe(true);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await setCalls(page)).toBe(0);
  const reopened = await open(page, "limits.max_urls");
  await expect(reopened.getByRole("textbox", { name: "Max. URLs", exact: true })).toHaveValue(original);
});

// spec: OUT-220
test("OUT-220: Close is reachable by keyboard and Space activates it", async ({ page }) => {
  await openHarness(page);
  const dialog = await open(page, "speed.threads");
  const close = closeOf(dialog);
  let reached = false;
  for (let i = 0; i < 120 && !reached; i++) {
    await page.keyboard.press("Tab");
    reached = await close.evaluate((el) => el === document.activeElement);
  }
  expect(reached).toBe(true);
  await page.keyboard.press("Space");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

// spec: OUT-220
test("OUT-220: translated accessible name – German „Schließen“", async ({ page }) => {
  await openHarness(page, "de");
  const dialog = await open(page, "limits.max_urls", "de");
  const close = closeOf(dialog, "Schließen");
  await expect(close).toHaveCount(1);
  await expect(headOf(dialog).getByRole("button", { name: "Close", exact: true })).toHaveCount(0);
  await close.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});
