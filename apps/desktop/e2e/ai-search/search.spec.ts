// M4-S02: Bereich „KI-Suche“ am Tab „AI Search“ gegen die echte Bridge (Alpha-Fixture, Loopback-Testsite, kein KI-Anbieter).
// Mit Schalter „KI (Vorschau)“: Bereich neben der Tabelle, Leerzustände, „Zugriff auswerten“ (AI-121; „ohne Request“ prüft crates/os-app/tests/ai_search_s02.rs) füllt den
// Report „AI Crawler Access“, „llms.txt prüfen“ (AI-123) den Bereich „llms.txt“; axe ohne critical/serious im Bereich.
// M4-S02b: Crawl-Analyse mit Schalter an füllt den Report ohne Schaltfläche (K4-80).
// spec: AI-121 [M4]
// spec: AI-123
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";

const REGION = "aside.os-ai-search-host";

async function axeSerious(page: Page) {
  const result = await new AxeBuilder({ page }).include(REGION).analyze();
  return result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
}

test("KI-Suche: Zugriff der KI-Crawler und llms.txt im Bereich am Tab „AI Search“", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await expect.poll(async () => {
    const tabs = await alpha.invoke<{ id: string }[]>("catalog.tabs");
    return tabs.some((t) => t.id === "AI Search");
  }).toBe(true);
  await alpha.selectTab("AI Search");
  const region = page.getByRole("complementary", { name: "AI search checks" });
  await expect(region).toBeVisible();
  await expect(region.locator("[data-empty-state='NO_DATA_YET']")).toHaveCount(2);
  expect(await axeSerious(page)).toEqual([]);

  await region.getByRole("button", { name: "Evaluate access" }).click();
  const access = region.getByRole("table", { name: "AI crawler access" });
  await expect(access).toBeVisible({ timeout: 20_000 });
  await expect(access.getByRole("row").filter({ hasText: "GPTBot" })).toHaveCount(1);

  await region.getByRole("button", { name: "Check llms.txt" }).click();
  const llms = region.getByRole("table", { name: "llms.txt" });
  await expect(llms).toBeVisible({ timeout: 20_000 });
  await expect(llms.getByRole("row").filter({ hasText: "llms.txt" }).first()).toBeVisible();
  expect(await axeSerious(page)).toEqual([]);
  expect(alpha.consoleErrors).toEqual([]);
});

// M4-S02b (08 AI-121, Nachtrag 29.11.2026, K4-80): Mit Schalter an wertet die Crawl-Analyse den Zugriff im Teilschritt
// „AI Search“ aus – der Bereich zeigt den Report ohne „Zugriff auswerten“; die llms.txt bleibt bis zur Schaltfläche leer.
test("KI-Suche: Crawl-Analyse füllt den Zugriff der KI-Crawler ohne Schaltfläche", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Search")).toBe(true);
  await alpha.selectTab("AI Search");
  const region = page.getByRole("complementary", { name: "AI search checks" });
  await expect(region).toBeVisible();
  const access = region.getByRole("table", { name: "AI crawler access" });
  await expect(access).toBeVisible({ timeout: 30_000 });
  await expect(access.getByRole("row").filter({ hasText: "GPTBot" })).toHaveCount(1);
  await expect(region.locator("[data-empty-state='NO_DATA_YET']")).toHaveCount(1);
  expect(await axeSerious(page)).toEqual([]);
  expect(alpha.consoleErrors).toEqual([]);
});

test.describe("Deutsch", () => {
  test.use({ locale: "de-DE" });

  test("KI-Suche: Bereich auf Deutsch, axe ohne critical/serious", async ({ alpha }) => {
    test.setTimeout(90_000);
    const { page } = alpha;
    await alpha.open();
    const field = page.getByLabel("Start-URL");
    await field.fill(alpha.startUrl);
    await field.press("Enter");
    await expect(page.getByTestId("crawl-phase")).toHaveText(/Completed|Abgeschlossen|Fertig/, { timeout: 30_000 });
    await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
    await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Search")).toBe(true);
    const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name: "KI-Suche", exact: true });
    if (!(await tab.count())) {
      const group = await page.evaluate(async () => {
        const path = "/src/state/tabs.ts";
        const { groupOf } = await import(/* @vite-ignore */ path);
        return groupOf("AI Search") as string;
      });
      await page.locator(`.u34-nav [data-group="${group}"] .u34-nav-button`).click();
    }
    await tab.click();
    const region = page.getByRole("complementary", { name: "Prüfungen der KI-Suche" });
    await expect(region).toBeVisible();
    await region.getByRole("button", { name: "Zugriff auswerten" }).click();
    await expect(region.getByRole("table", { name: "Zugriff der KI-Crawler" })).toBeVisible({ timeout: 20_000 });
    expect(await axeSerious(page)).toEqual([]);
  });
});
