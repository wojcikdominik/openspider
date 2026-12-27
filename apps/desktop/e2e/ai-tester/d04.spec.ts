// M4-D04 gegen die echte Bridge (fx-ui-basic, Loopback): Fragentester (08 AI-042) und „Segmente aus Frage erzeugen…“
// (AI-040) am Tab „AI Decisions“; axe ohne critical/serious, de und en. Es gibt keinen KI-Anbieter: der erfundene Schlüssel
// zeigt auf einen geschlossenen lokalen Port. Ergebnisse gegen den ai-mock prüft `crates/os-app/tests/ai_tester_issues.rs`.
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";

const QUESTION = {
  id: "t-d04", version: "1.0.0", name: "Product Page", type: "predicate",
  instructions: "Is this a product page?", subject: "page", inputs: ["url", "title"],
};

test.beforeAll(() => {
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-D04-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = "http://127.0.0.1:9/v1";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
});

async function axe(page: Page) {
  const result = await new AxeBuilder({ page }).include("[role='dialog']").options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact }))).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

// spec: AI-040 [M4]
// spec: AI-042 [M4]
test("Fragentester und Segmente aus einer Frage am Tab AI Decisions; axe de/en", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await alpha.useProfile("d04", { ai: { enabled: true, questions: [QUESTION], active_questions: ["t-d04"], auto_run: false } });
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Decisions")).toBe(true);
  await alpha.selectTab("AI Decisions");

  await page.getByRole("button", { name: "Create segments from question…" }).click();
  const segments = page.getByRole("dialog", { name: "Create segments from question" });
  await expect(segments.getByText("There are no answers to this question yet.")).toBeVisible();
  await expect(segments.getByRole("button", { name: "Create segments" })).toBeDisabled();
  await axe(page);
  await segments.getByRole("button", { name: "Cancel" }).click();
  await expect(segments).toHaveCount(0);

  await page.getByRole("button", { name: "Test question…" }).click();
  const tester = page.getByRole("dialog", { name: "Question tester" });
  const run = tester.getByRole("button", { name: "Test", exact: true });
  await expect(run).toBeDisabled();
  await expect(tester.getByText("Used: 0.0000 of 0.5000 USD")).toBeVisible();
  await axe(page);

  // Budget 0: „Testen“ bleibt gesperrt und der Hinweis erscheint; nach dem Erhöhen ist der Test möglich.
  const budget = tester.getByRole("textbox", { name: "Test budget for this session (USD)" });
  await budget.fill("0");
  await tester.getByRole("button", { name: "Change budget" }).click();
  await expect(tester.getByRole("alert")).toContainText("The test budget has been reached");
  await tester.getByRole("textbox", { name: /Page URLs/ }).fill("https://not-in-this-crawl.example/");
  await expect(run).toBeDisabled();
  await budget.fill("0.5");
  await tester.getByRole("button", { name: "Change budget" }).click();
  await expect(run).toBeEnabled();

  await language(page, "de");
  await expect(page.getByRole("dialog", { name: "Fragentester" })).toBeVisible();
  await axe(page);
  await language(page, "en");
  expect(alpha.consoleErrors).toEqual([]);
});
