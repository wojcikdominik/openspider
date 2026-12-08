// M4-D02a gegen die echte Bridge (fx-ui-basic, Loopback, kein KI-Anbieter): Tab „AI Decisions“ mit den Spalten der aktiven
// Frage (AI-036), Bereich „KI-Entscheidungen“ mit Schwellwertfeld (AI-037, Profil `ai.thresholds`), Detail-Tab „AI Decisions“
// (AI-039); alles nur mit Schalter „KI (Vorschau)“ (UI-004 [M4], K4-89). axe ohne critical/serious im Bereich.
// Werte, Filter und Exporte gegen den ai-mock prüft crates/os-app/src/commands/ai_decisions.rs.
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";

const QUESTION = {
  id: "t-d02a", version: "1.0.0", name: "Product Page", type: "predicate",
  instructions: "Is this a product page?", subject: "page", inputs: ["url", "title"],
};
const REGION = "aside.os-ai-decisions-host";

async function axeSerious(page: Page) {
  const result = await new AxeBuilder({ page }).include(REGION).analyze();
  return result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => v.id);
}

// spec: UI-004 [M4]
// spec: AI-036 [M4]
// spec: AI-037 [M4]
// spec: AI-039 [M4]
test("Tab AI Decisions, Schwellwertfeld und Detail-Tab nur mit Schalter KI (Vorschau)", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await alpha.useProfile("d02a", { ai: { enabled: true, questions: [QUESTION], active_questions: ["t-d02a"], auto_run: false } });
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Decisions")).toBe(true);
  const columns = await alpha.invoke<{ key: string; defaultVisible: boolean }[]>("catalog.columns", { tab: "AI Decisions" });
  expect(columns.map((c) => c.key)).toEqual(expect.arrayContaining(["Address", "Product Page", "Product Page Probability", "Product Page Status"]));
  expect(columns.find((c) => c.key === "Product Page Version")?.defaultVisible).toBe(false);

  await alpha.selectTab("AI Decisions");
  const region = page.getByRole("complementary", { name: "AI decisions" });
  await expect(region).toBeVisible();
  // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
  const field = region.getByRole("textbox", { name: "Product Page: true from" });
  await expect(field).toHaveValue("0.50");
  await field.fill("0.30");
  await field.press("Enter");
  await expect.poll(async () => {
    const dto = await alpha.invoke<{ config: { ai?: { thresholds?: Record<string, { true_at?: number }> } } }>("config.get");
    return dto.config.ai?.thresholds?.["t-d02a"]?.true_at;
  }).toBe(0.3);
  expect(await axeSerious(page)).toEqual([]);
  await expect(page.locator("[data-tab-id='aiDecisions']")).toHaveCount(1);

  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: false } } });
  await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Decisions")).toBe(false);
  await expect(region).toHaveCount(0);
  await expect(page.locator("[data-tab-id='aiDecisions']")).toHaveCount(0);
  expect(alpha.consoleErrors).toEqual([]);
});
