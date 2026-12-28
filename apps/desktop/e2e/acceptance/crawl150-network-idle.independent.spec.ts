// Unabhängige Abnahme CRAWL-150 gegen den echten Kern (os-app-bridge): Seite „Spider › Rendering“ mit Warte-Strategie, ausgegrautem
// AJAX-Feld samt Tooltip, Meldung des Kerns bei Werten außerhalb des Bereichs, Speichern und erneutes Öffnen.
// acceptance: independent
import { expect, test, type Page } from "@playwright/test";
import { startBridge, type Bridge } from "../support/bridge";
import type {} from "../config/harness";

let bridge: Bridge | null = null;
test.beforeEach(async ({ page }) => {
  bridge = await startBridge();
  expect(bridge, "build os-app-bridge with e2e-bridge first").not.toBeNull();
  await page.goto(`/e2e/config/index.html?bridge=${encodeURIComponent(bridge!.url)}`);
  await expect.poll(() => page.evaluate(() => !!window.cfgFixture)).toBe(true);
});
test.afterEach(async () => { await bridge?.stop(); bridge = null; });

const IDLE = "Until the page is quiet (network idle)";
async function open(page: Page) {
  await page.evaluate(() => window.cfgFixture.open("rendering.wait_strategy"));
  const dialog = page.getByRole("dialog", { name: "Crawl configuration" });
  await expect(dialog.getByRole("radio", { name: IDLE })).toBeAttached();
  return dialog;
}
const rendering = async (page: Page) => ((await page.evaluate(() => window.cfgFixture.invoke("config.get"))) as { config: { rendering: Record<string, unknown> } }).config.rendering;

// spec: CRAWL-150
// acceptance: independent
test("network idle greys out the AJAX timeout, checks its values in the core and is kept", async ({ page }) => {
  expect(await rendering(page)).toMatchObject({ wait_strategy: "fixed", idle_window_ms: 500, idle_max_s: 10, idle_ignore_open_s: 2 });
  const dialog = await open(page);
  const ajax = dialog.getByRole("textbox", { name: "AJAX timeout" });
  const limit = dialog.getByRole("textbox", { name: "Wait at most" });
  await expect(ajax).toBeEnabled();
  await expect(limit).toBeDisabled();

  await dialog.getByText(IDLE, { exact: true }).click();
  await expect(dialog.getByRole("radio", { name: IDLE })).toBeChecked();
  await expect(ajax).toBeDisabled();
  await expect(dialog.getByTitle(IDLE).filter({ has: page.getByRole("textbox", { name: "AJAX timeout" }) })).toHaveCount(1);

  // Der Kern nennt beide Grenzen; gespeichert wird nichts.
  await limit.fill("61");
  const message = dialog.locator('[data-setting-anchor="rendering.idle_max_s"]').getByText(/61/);
  await expect(message).toContainText(/\b1\b.*\b60\b/);
  expect((await rendering(page)).wait_strategy).toBe("fixed");

  await limit.fill("4");
  await expect(message).toHaveCount(0);
  await dialog.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(await rendering(page)).toMatchObject({ wait_strategy: "network_idle", idle_max_s: 4, ajax_timeout_s: 5 });

  const again = await open(page);
  await expect(again.getByRole("radio", { name: IDLE })).toBeChecked();
  await expect(again.getByRole("textbox", { name: "Wait at most" })).toHaveValue("4");
  await expect(again.getByRole("textbox", { name: "AJAX timeout" })).toBeDisabled();
});
