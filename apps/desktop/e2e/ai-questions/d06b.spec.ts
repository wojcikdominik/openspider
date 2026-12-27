// M4-D06b gegen die echte Bridge: Formular des Fragen-Editors (08 AI-030, AI-032) und Dropdown „Ausführung“ (AI-035). Ohne
// Crawl arbeiten die Fragen-Commands auf dem Entwurf des Fensters; es wird nichts an einen Anbieter gesendet.
// Fixtures: `tests/fixtures/ai/questions-ui/`.
import AxeBuilder from "@axe-core/playwright";
import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";
import { expect, test, type Alpha } from "../alpha/fixture";

const fixture = (name: string): string => readFileSync(new URL(`../../../../tests/fixtures/ai/questions-ui/${name}`, import.meta.url), "utf8");

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact, nodes: v.nodes.map((n) => n.target.join(" ")) })), scope).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (lang) => {
    const prefsPath = "/src/state/prefs.ts";
    await (await import(/* @vite-ignore */ prefsPath)).usePrefs.getState().patch({ general: { language: lang } });
  }, lang);
}

interface ProfileAi {
  questions: Record<string, unknown>[];
  routing?: Record<string, { mode: string }>;
}
async function profileAi(alpha: Alpha): Promise<ProfileAi> {
  return (await alpha.invoke<{ config: { ai: ProfileAi } }>("config.get")).config.ai;
}

// spec: AI-030 [M4]
// spec: AI-032 [M4]
// spec: AI-035 [M4]
test("Fragen-Editor: Formular und JSON-Ansicht zeigen dieselbe Frage; Ausführung landet im Profil; axe de/en", async ({ alpha }) => {
  // Obergrenze für die vielen Schritte (kein Zeitbudget; gewartet wird auf Zustände).
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await language(page, "en");
  await alpha.invoke("ai.questionsImport", { text: fixture("product-page.question.json") });
  await page.evaluate(async () => {
    const path = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ path)).openConfig({ anchor: "ai.questions" });
  });
  await page.getByRole("button", { name: "Open question library …" }).click();
  const library = page.getByRole("dialog", { name: "Question library" });
  await library.getByRole("tab", { name: "User" }).click();
  const row = library.locator('tr[data-question-id="product-page"]');
  await row.getByRole("button", { name: "Edit" }).click();
  const editor = page.getByRole("dialog", { name: "Edit question: Product Page" });
  await expect(editor.getByRole("tab", { name: "Form" })).toHaveAttribute("aria-selected", "true");
  await expect(editor.getByRole("textbox", { name: "Name", exact: true })).toHaveValue("Product Page");

  // Feld wählen, Höchstlänge und Pflichtfeld setzen; die JSON-Ansicht zeigt genau das.
  const pageText = editor.locator('tr[data-ai-input="page_text"]');
  await pageText.locator(".os-checkbox").first().click();
  await editor.getByRole("textbox", { name: "Maximum length of page_text (characters)" }).fill("3000");
  await pageText.locator(".os-checkbox").nth(1).click();
  await axe(page, "[data-ai-question-editor]");
  await editor.getByRole("tab", { name: "JSON" }).click();
  const text = await editor.getByRole("textbox", { name: "Question file (JSON)" }).inputValue();
  const inputs = ["url", { field: "title", required: true }, "h1", { field: "page_text", max_chars: 3000, required: true }];
  expect(JSON.parse(text)).toEqual({ ...(JSON.parse(fixture("product-page.question.json")) as object), inputs });

  await editor.locator("[data-ai-question-routing]").getByRole("button").click();
  await page.getByRole("option", { name: "Always Decisions API" }).click();
  await expect(editor.getByText(/^Valid\. Version after saving: /)).toBeVisible();
  await editor.getByRole("button", { name: "Save" }).click();
  await expect(library.getByText(/^Question saved: product-page/)).toBeVisible();
  const ai = await profileAi(alpha);
  expect(ai.routing?.["product-page"]?.mode).toBe("decisions-api");
  expect(ai.questions[0]).not.toHaveProperty("routing");
  expect(ai.questions[0]!.inputs).toEqual(inputs);

  // Wieder geöffnet (deutsch): die gespeicherte Ausführung steht im Dropdown.
  await language(page, "de");
  const bibliothek = page.getByRole("dialog", { name: "Fragenbibliothek" });
  await bibliothek.getByRole("tab", { name: "Benutzer" }).click();
  await bibliothek.locator('tr[data-question-id="product-page"]').getByRole("button", { name: "Bearbeiten" }).click();
  const editorDe = page.getByRole("dialog", { name: "Frage bearbeiten: Product Page" });
  await expect(editorDe.locator("[data-ai-question-routing]").getByRole("button")).toContainText("Immer Decisions API");
  await expect(editorDe.locator("[data-ai-question-form]")).toBeVisible();
  await axe(page, "[data-ai-question-editor]");
});

// spec: AI-035 [M4]
// spec: AI-031 [M4]
test("Fragenbibliothek: Ausführung einer Systemfrage landet im Profil, ohne Kopie", async ({ alpha }) => {
  // Obergrenze für die Schritte (kein Zeitbudget; gewartet wird auf Zustände).
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await language(page, "en");
  await page.evaluate(async () => {
    const path = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ path)).openConfig({ anchor: "ai.questions" });
  });
  await page.getByRole("button", { name: "Open question library …" }).click();
  const library = page.getByRole("dialog", { name: "Question library" });
  const execution = library.locator('tr[data-question-id="soft-404"] [data-ai-question-routing]').getByRole("button");
  await expect(execution).toContainText("Automatic");
  await execution.click();
  await page.getByRole("option", { name: "Always Decisions API" }).click();
  await expect(execution).toContainText("Always Decisions API");
  await axe(page, "[data-ai-question-library]");
  const ai = await profileAi(alpha);
  expect(ai.routing).toEqual({ "soft-404": { mode: "decisions-api" } });
  expect(ai.questions).toEqual([]);
  await execution.click();
  await page.getByRole("option", { name: "Automatic" }).click();
  await expect(execution).toContainText("Automatic");
  expect((await profileAi(alpha)).routing ?? {}).toEqual({});
});
