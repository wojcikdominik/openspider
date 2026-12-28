// M4-D03c gegen die echte Bridge (fx-ui-basic, Loopback): „Frage testen…“ im Fragen-Editor mit ungespeicherter Änderung
// (08 AI-042) und die Einstellung „Lokale Vorprüfung“ (AI-057); axe ohne critical/serious, de und en. Es gibt keinen
// KI-Anbieter: der erfundene Schlüssel zeigt auf einen geschlossenen lokalen Port. Den Lauf gegen den ai-mock prüft
// `crates/os-app/tests/ai_tester_issues.rs`.
import AxeBuilder from "@axe-core/playwright";
import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";

const QUESTION = JSON.parse(readFileSync(new URL("../../../../tests/fixtures/ai/questions-ui/product-page.question.json", import.meta.url), "utf8")) as Record<string, unknown>;

test.beforeAll(() => {
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-D03C-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = "http://127.0.0.1:9/v1";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
});

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact, nodes: v.nodes.map((n) => n.target.join(" ")) })), scope).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function openConfig(page: Page, anchor: string) {
  await page.evaluate(async (a) => {
    const path = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ path)).openConfig({ anchor: a });
  }, anchor);
}

// spec: AI-042 [M4]
test("Fragen-Editor: „Frage testen…“ nimmt die ungespeicherte Fassung; axe de/en", async ({ alpha }) => {
  // Obergrenze für die Schritte (kein Zeitbudget; gewartet wird auf Zustände).
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await language(page, "en");
  // Die Frage ist gespeichert, aber nicht aktiv: Der Einwilligungsdialog erscheint nur wegen des Entwurfs.
  await alpha.useProfile("d03c", { ai: { enabled: true, questions: [QUESTION], active_questions: [], auto_run: false } });
  await alpha.startFromHeader();
  await alpha.waitCompleted();

  await openConfig(page, "ai.questions");
  await page.getByRole("button", { name: "Open question library …" }).click();
  const library = page.getByRole("dialog", { name: "Question library" });
  await library.getByRole("tab", { name: "User" }).click();
  await library.locator('tr[data-question-id="product-page"]').getByRole("button", { name: "Edit" }).click();
  const editor = page.getByRole("dialog", { name: "Edit question: Product Page" });
  const open = editor.getByRole("button", { name: "Test question…" });
  await editor.getByRole("textbox", { name: "Name", exact: true }).fill("");
  await expect(editor.locator("[data-ai-question-check] [data-field]").first()).toBeVisible();
  await expect(open).toBeDisabled();
  await editor.getByRole("textbox", { name: "Name", exact: true }).fill("Edited Page");
  await expect(open).toBeEnabled();
  await open.click();

  const tester = page.getByRole("dialog", { name: "Question tester" });
  await expect(tester.getByText(/even before you save it/)).toBeVisible();
  await axe(page, ".os-ai-tester");
  await tester.getByText("Pasted sample", { exact: true }).click();
  await tester.getByRole("textbox", { name: "Title", exact: true }).fill("Hiking boots, 89 EUR");
  await tester.getByRole("button", { name: "Test", exact: true }).click();
  const consent = page.locator("[data-ai-consent-dialog]");
  await expect(consent).toBeVisible();
  await page.getByRole("dialog").filter({ has: consent }).getByRole("button", { name: "Cancel" }).click();
  await expect(consent).toHaveCount(0);
  await expect(tester.getByRole("region", { name: "Test results" })).toHaveCount(0);

  await language(page, "de");
  await expect(page.getByRole("dialog", { name: "Fragentester" })).toBeVisible();
  await axe(page, ".os-ai-tester");
  await language(page, "en");
  await tester.getByRole("button", { name: "Close", exact: true }).last().click();
  await expect(tester).toHaveCount(0);
  await expect(editor.getByRole("textbox", { name: "Name", exact: true })).toHaveValue("Edited Page");
  const { config } = await alpha.invoke<{ config: { ai: { questions: { name: string }[] } } }>("config.get");
  expect(config.ai.questions.map((q) => q.name)).toEqual([QUESTION.name]);
});

// spec: AI-057
test("Einstellung „Lokale Vorprüfung“ mit Mindestkonfidenz landet im Profil; axe de/en", async ({ alpha }) => {
  // Obergrenze für die Schritte (kein Zeitbudget; gewartet wird auf Zustände).
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await language(page, "en");
  await openConfig(page, "ai.language_check");
  const setting = page.locator("[data-ai-language-check-setting]");
  const box = setting.getByRole("checkbox", { name: "Check the page language locally first" });
  const min = setting.getByRole("textbox", { name: "Minimum confidence (0 to 1)" });
  await expect(box).toBeChecked();
  await expect(min).toHaveValue("0.95");
  await min.fill("2");
  await expect(setting.getByText("Enter a number from 0 to 1.")).toBeVisible();
  await axe(page, "[data-ai-language-check-setting]");
  await min.fill("0.9");
  await setting.locator(".os-checkbox").click();
  await expect(min).toBeDisabled();
  await language(page, "de");
  await expect(setting.getByRole("textbox", { name: "Mindestkonfidenz (0 bis 1)" })).toHaveValue("0,9");
  await axe(page, "[data-ai-language-check-setting]");
  await language(page, "en");
  await page.getByRole("button", { name: "OK", exact: true }).click();
  await expect
    .poll(async () => (await alpha.invoke<{ config: { ai: { language_check?: unknown } } }>("config.get")).config.ai.language_check)
    .toEqual({ enabled: false, min_confidence: 0.9 });
});
