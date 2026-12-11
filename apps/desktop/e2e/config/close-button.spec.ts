// OUT-220, Nachtrag 11.12.2026 (Fix-Paket 1.1.1): Schließen-Schaltfläche in der Kopfzeile des Konfigurationsdialogs, Mock-Kern,
// beide Engines. Wirkt wie „Abbrechen“; Anfangsfokus unverändert; per Tastatur erreichbar, übersetzter Name.
import { expect, test, type Page } from "@playwright/test";
import type {} from "./harness";

const load = async (page: Page, lang = "en") => {
  await page.goto(`/e2e/config/index.html?transport=mock&lang=${lang}`);
  await page.waitForFunction(() => !!window.cfgFixture);
};

// spec: OUT-220 (Nachtrag 11.12.2026: Schließen-Schaltfläche)
test("the close button at the far right of the head discards like Cancel; the initial focus stays on the dialog", async ({ page }) => {
  await load(page);
  const trigger = page.getByRole("button", { name: "Open configuration" });
  await trigger.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Crawl configuration" });
  await expect(dialog).toBeVisible();
  // Initial focus as before the addendum: the dialog itself, not the new button.
  await expect(dialog).toBeFocused();
  const head = dialog.locator("header.os-config-head");
  const close = head.getByRole("button", { name: "Close", exact: true });
  await expect(close).toBeVisible();
  // Far right of the head: nothing of the head ends to the right of the button.
  const boxes = await head.evaluate((el) => {
    const box = (e: Element) => e.getBoundingClientRect();
    const button = el.querySelector('[data-testid="config-close"]')!;
    return { button: box(button).right, others: [...el.querySelectorAll("button, select, input, h2, [role='heading']")].filter((e) => e !== button).map((e) => box(e).right) };
  });
  for (const right of boxes.others) expect(right).toBeLessThanOrEqual(boxes.button);
  // Reachable by keyboard.
  let reached = false;
  for (let i = 0; i < 6 && !reached; i++) {
    await page.keyboard.press("Tab");
    reached = await close.evaluate((el) => el === document.activeElement);
  }
  expect(reached).toBe(true);
  // A change, then „Close“: the dialog closes, nothing is written, the change is gone.
  await dialog.getByRole("navigation", { name: "Configuration pages" }).getByRole("button", { name: "Limits", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Max. URLs", exact: true }).fill("777");
  await close.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await page.evaluate(() => window.cfgFixture.calls().some((c) => c.cmd === "config.set"))).toBe(false);
  await page.evaluate(() => window.cfgFixture.open("limits.max_urls"));
  await expect(page.getByRole("dialog", { name: "Crawl configuration" }).getByRole("textbox", { name: "Max. URLs", exact: true })).not.toHaveValue("777");
});

// spec: OUT-220 (Nachtrag 11.12.2026: übersetzter zugänglicher Name)
test("the close button is named „Schließen“ in German and closes by keyboard", async ({ page }) => {
  await load(page, "de");
  await page.evaluate(() => window.cfgFixture.open());
  const dialog = page.getByRole("dialog", { name: "Crawl-Konfiguration" });
  await expect(dialog).toBeVisible();
  const close = dialog.locator("header.os-config-head").getByRole("button", { name: "Schließen", exact: true });
  await close.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});
