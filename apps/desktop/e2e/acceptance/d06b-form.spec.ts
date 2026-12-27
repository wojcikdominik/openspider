// Unabhängige Abnahme M4-D06b (Formular des Fragen-Editors) gegen den echten Kern (os-app-bridge, OS_E2E_TRANSPORT=bridge).
// acceptance: independent
//
// Quellen: docs/spec/08-ai.md AI-030, AI-031, AI-032, AI-035. Festlegungen vom 27.12.2026, die nicht in der Spec stehen: Ablage der
// Ausführung unter `ai.routing.<id>`, der Editor öffnet mit dem Reiter „Formular“. Weg des Nutzers: Konfigurationsdialog → Seite
// „AI“ → Bibliotheksdialog → „New question …“ → Formular → Speichern → „Edit“. Eigenes, leeres Home (freshState).
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

type Ai = { questions?: Record<string, unknown>[]; routing?: Record<string, { mode?: string }> };

/** `config.ai` des Fensters (Kern). */
async function aiConfig(page: Page): Promise<Ai> {
  return page.evaluate(async () => {
    const path = "/src/ipc/config.ts";
    const { config } = await import(/* @vite-ignore */ path);
    return ((await config.get()).config.ai ?? {}) as Ai;
  });
}

async function openLibrary(page: Page): Promise<Locator> {
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await page.evaluate(async () => {
    const i18n = "/src/i18n/index.ts";
    const preview = "/src/features/ai/preview.ts";
    await (await import(/* @vite-ignore */ i18n)).setLanguage("en");
    await (await import(/* @vite-ignore */ preview)).setAiPreview(true);
  });
  await page.locator('.u34-nav [data-group="config"] .u34-nav-button').click();
  await page.getByRole("menu").getByRole("menuitem").first().click();
  const cfg = page.locator(".os-config-dialog");
  await cfg.locator(".os-config-nav .os-config-item", { hasText: /^AI$/ }).click();
  await cfg.getByRole("button", { name: "Open question library …" }).click();
  const library = page.locator("[role=dialog]").filter({ has: page.locator("[data-ai-question-library]") });
  await expect(library.locator('tr[data-question-id="page-type"]')).toBeVisible({ timeout: 10_000 });
  return library;
}

// spec: AI-030
// spec: AI-032
// spec: AI-035
// acceptance: independent
test("Frage im Formular anlegen, Ausführung wählen, wieder öffnen: alles da, Definition ohne Ausführung", async ({ page, app }) => {
  test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
  await app.open(page, "main");
  const library = await openLibrary(page);
  await library.getByRole("button", { name: "New question …" }).click();

  const editor = page.locator("[role=dialog]").filter({ has: page.locator("[data-ai-question-editor]") });
  await expect(editor.getByRole("tab", { name: "Form", exact: true })).toHaveAttribute("aria-selected", "true");
  await editor.getByRole("textbox", { name: "Name", exact: true }).fill("Price Check");
  await editor.getByRole("textbox", { name: "ID", exact: true }).fill("Price Check");
  // Live-Validierung mit Feldangabe: Großbuchstaben und Leerzeichen sind in der `id` nicht erlaubt.
  await expect(editor.locator('[data-ai-question-check] [data-field="/id"]')).toBeVisible();
  await editor.getByRole("textbox", { name: "ID", exact: true }).fill("price-check");
  await editor.getByRole("textbox", { name: "Instructions", exact: true }).fill("The page names a price.");
  const pageText = editor.locator('[data-ai-input="page_text"]');
  if (!(await pageText.locator("input[type=checkbox]").first().isChecked())) await pageText.locator("label").first().click();
  await editor.getByRole("textbox", { name: /Maximum length/ }).fill("3000");
  await editor.getByRole("button", { name: /Execution$/ }).click();
  await page.getByRole("option", { name: "Always Decisions API" }).click();
  await expect(editor.locator("[data-ai-question-valid]")).toBeVisible();
  await editor.getByRole("button", { name: "Save", exact: true }).click();
  await expect(editor).toHaveCount(0);

  const ai = await aiConfig(page);
  const saved = ai.questions?.find((q) => q.id === "price-check");
  expect(saved).toMatchObject({ name: "Price Check", instructions: "The page names a price." });
  expect(saved?.inputs).toContainEqual({ field: "page_text", max_chars: 3000 });
  expect(saved).not.toHaveProperty("routing");
  expect(ai.routing?.["price-check"]?.mode).toBe("decisions-api");

  await library.getByRole("tab", { name: "User" }).click();
  await library.locator('tr[data-question-id="price-check"]').getByRole("button", { name: "Edit" }).click();
  await expect(editor.getByRole("textbox", { name: "Instructions", exact: true })).toHaveValue("The page names a price.");
  await expect(editor.getByRole("textbox", { name: /Maximum length/ })).toHaveValue("3000");
  await expect(editor.getByRole("button", { name: /Execution$/ })).toContainText("Always Decisions API");
});
