// Unabhängige Abnahme M4-D02b gegen die echte Bridge (E16: E2E des KI-Laufs aus unabhängiger Sicht). Erwartungen nur aus
// 08 AI-039 (Nachtrag 26.11.2026 K4-13: „KI-Analyse starten“ bei laufendem Crawl nicht aktiv, nach dem Crawl aktiv),
// AI-012 (ohne „Starten“ im Kostenvoranschlag kein Lauf), AI-020 (Kontextmenü „KI → Fehlgeschlagene erneut anfragen“,
// Stoppen) und 05 UI-004 (Schalter „KI (Vorschau)“ aus: nichts von der KI sichtbar; das Kontextmenü der übrigen Tabs bleibt,
// wie es ohne KI ist). Es gibt keinen KI-Anbieter: der erfundene Schlüssel zeigt mit der Basis-URL auf einen geschlossenen
// lokalen Port; gewartet wird nur auf Zustände.
// acceptance: independent
import type { Page } from "@playwright/test";
import { expect, test, type Alpha } from "../alpha/fixture";

const QUESTION = {
  id: "d02b-e2e", version: "1.0.0", name: "D02b E2E", type: "predicate",
  instructions: "Is this a product page?", subject: "page", inputs: ["url", "title"],
};

test.beforeAll(() => {
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-D02B-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = "http://127.0.0.1:9/v1";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
});

async function aiSwitch(alpha: Alpha, on: boolean, threshold = 1) {
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: on, confirmationThreshold: threshold } } });
}

/** Einträge des Kontextmenüs der ersten Tabellenzeile. */
async function rowMenu(page: Page): Promise<string[]> {
  await page.locator("#data-panel .os-data-grid").click({ position: { x: 225, y: 40 }, button: "right" });
  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  const labels = (await menu.getByRole("menuitem").allTextContents()).map((s) => s.trim());
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  return labels;
}

const runBar = (page: Page) => page.getByRole("region", { name: "AI run" });

// spec: AI-039 [M4]
// spec: AI-012 [M4]
// spec: AI-020 [M4]
test("KI-Analyse starten: während des Crawls gesperrt, danach aktiv; Abbrechen im Kostenvoranschlag startet nichts, Starten startet; Stoppen beendet", async ({ alpha }) => {
  // Crawl mit 2 URL/s, danach ein KI-Lauf gegen einen geschlossenen Port (Wiederholungen nach INTEG-005): großzügige Obergrenze.
  test.setTimeout(300_000);
  const { page } = alpha;
  await alpha.open();
  await aiSwitch(alpha, true, 1);
  await alpha.slowCrawl(2, { ai: { enabled: true, questions: [QUESTION], active_questions: ["d02b-e2e"], auto_run: false } });
  await alpha.startFromHeader();
  await alpha.selectTab("AI Decisions");
  const start = runBar(page).getByRole("button", { name: "Start AI analysis" });
  await expect(start).toBeVisible();
  await expect(page.getByTestId("crawl-phase")).toHaveText("Running");
  await expect(start).toBeDisabled();
  await alpha.waitCompleted(120_000);
  await expect(start).toBeEnabled();

  // 1. Abbrechen im Kostenvoranschlag: kein Lauf, kein Verbrauch, keine Reservierung.
  await start.click();
  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  const estimate = page.getByRole("dialog", { name: "Cost estimate" });
  await expect(consent.or(estimate)).toBeVisible();
  if (await consent.isVisible()) await consent.getByRole("button", { name: "Confirm" }).click();
  await expect(estimate).toBeVisible();
  await estimate.getByRole("button", { name: "Cancel" }).click();
  await expect(estimate).toHaveCount(0);
  const cost = await alpha.invoke<{ spentMicroUsd: number; reservedMicroUsd: number }>("ai.costBudget");
  expect([cost.spentMicroUsd, cost.reservedMicroUsd]).toEqual([0, 0]);
  expect((await alpha.invoke<{ running: boolean }>("ai.runStatus")).running).toBe(false);

  // 2. Starten: der Lauf läuft (Anbieter nicht erreichbar → Wiederholungen); „Stop“ der Leiste beendet ihn.
  await start.click();
  await expect(estimate).toBeVisible();
  await estimate.getByRole("button", { name: "Start" }).click();
  const stop = runBar(page).getByRole("button", { name: "Stop" });
  await expect(stop).toBeVisible({ timeout: 15_000 });
  await stop.click();
  await expect.poll(async () => (await alpha.invoke<{ running: boolean }>("ai.runStatus")).running, { timeout: 120_000 }).toBe(false);
  await expect(stop).toHaveCount(0, { timeout: 15_000 });
  await expect(start).toBeEnabled();
});

// spec: UI-004 [M4]
// spec: AI-020 [M4]
test("Kontextmenü: KI-Einträge nur im Tab AI Decisions bei Schalter an; Internal mit und ohne Schalter gleich; Schalter aus ohne Leiste", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await aiSwitch(alpha, true, 1_000_000);
  await alpha.useProfile("d02b-menu", { ai: { enabled: true, questions: [QUESTION], active_questions: ["d02b-e2e"], auto_run: false } });
  await alpha.startFromHeader();
  await alpha.waitCompleted(120_000);

  await alpha.openTable("Internal");
  const internalOn = await rowMenu(page);
  expect(internalOn.filter((l) => l.startsWith("AI →"))).toEqual([]);

  await alpha.openTable("AI Decisions");
  const decisions = await rowMenu(page);
  expect(decisions.filter((l) => l.startsWith("AI →"))).toEqual([
    "AI → Retry failed requests",
    "AI → Retry refusals",
    "AI → Retry refusals with another model …",
  ]);

  await aiSwitch(alpha, false, 1_000_000);
  await expect(page.getByRole("tab", { name: "AI Decisions", exact: true })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "AI run" })).toHaveCount(0);
  await alpha.openTable("Internal");
  const internalOff = await rowMenu(page);
  expect(internalOff).toEqual(internalOn);
  const refused = await page.evaluate(async () => {
    const path = "/src/ipc/client.ts";
    const { client } = await import(/* @vite-ignore */ path);
    try {
      await client.invoke("ai.decisionsRun", { tasks: [], sample: null, budgetMicroUsd: null, selection: "failed", confirmed: true });
      return false;
    } catch {
      return true;
    }
  });
  expect(refused, "ai.decisionsRun mit Schalter aus").toBe(true);
});
