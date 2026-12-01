// D02-INT1 gegen die echte Bridge (fx-ui-basic, Loopback, kein KI-Anbieter): Der Bereich „KI-Entscheidungen“ des Tabs
// „AI Decisions“ (Leiste „KI-Lauf“ und Schwellwerte) liegt neben dem Raster und nicht darüber – bei geöffnetem Bereich mit
// aktiver Frage ist die erste Datenzeile der Tabelle anklickbar, in einem breiten und einem schmalen Fenster.
import { expect, test } from "../alpha/fixture";

const QUESTION = {
  id: "t-d02b", version: "1.0.0", name: "Product Page", type: "predicate",
  instructions: "Is this a product page?", subject: "page", inputs: ["url", "title"],
};

// spec: AI-039 [M4]
// spec: UI-004 [M4]
test("Bereich KI-Entscheidungen neben dem Raster: erste Datenzeile anklickbar", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1_000_000_000 } } });
  await alpha.useProfile("d02b-layout", { ai: { enabled: true, questions: [QUESTION], active_questions: ["t-d02b"], auto_run: false } });
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Decisions")).toBe(true);
  await alpha.selectTab("AI Decisions");
  const region = page.locator("aside.os-ai-decisions-host");
  await expect(region).toBeVisible();
  await expect(region.getByRole("button", { name: "Start AI analysis" })).toBeVisible();

  for (const size of [{ width: 1280, height: 800 }, { width: 1024, height: 700 }]) {
    await page.setViewportSize(size);
    const grid = page.locator(".os-data-grid");
    await expect.poll(async () => {
      const g = await grid.boundingBox();
      const r = await region.boundingBox();
      // Raster und Bereich überlappen nicht; das Raster behält mindestens die Hälfte der Breite.
      return !!g && !!r && g.x + g.width <= r.x + 1 && g.width >= (g.width + r.width) / 2 - 1;
    }, { message: `Raster neben dem Bereich bei ${size.width}×${size.height}` }).toBe(true);
    const g = (await grid.boundingBox())!;
    // Erste Datenzeile: unter der Kopfzeile, links im Raster.
    const x = Math.min(225, g.width / 2);
    await grid.click({ position: { x, y: 43 } });
    await expect.poll(async () => (await alpha.gridWindow()).rows.find((r) => r.index === 2)?.selected, {
      message: `erste Datenzeile ausgewählt bei ${size.width}×${size.height}`,
    }).toBe(true);
    await page.keyboard.press("Escape");
  }
  expect(alpha.consoleErrors).toEqual([]);
});
