// Unabhängige Abnahme M4-D06 (Fragen-Oberfläche, Etappe a) gegen den echten Kern (os-app-bridge, OS_E2E_TRANSPORT=bridge).
// acceptance: independent
//
// Quellen: docs/spec/08-ai.md AI-031, Nachtrag 30.11.2026 (K4-98: Aktivieren im Bibliotheksdialog setzt `ai.enabled = true`,
// Deaktivieren lässt es an), 05-ui.md UI-125 (eine bestätigte Änderung geht beim Schließen nicht verloren). Der Weg ist der des
// Nutzers: Konfigurationsdialog → Seite „AI“ → Bibliotheksdialog → Kästchen „aktiv“ → Schließen → „OK“ im Konfigurationsdialog.
// Jeder Test hat ein eigenes, leeres Home (freshState).
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function preview(page: Page, on: boolean) {
  await page.evaluate(async (v) => {
    const path = "/src/features/ai/preview.ts";
    await (await import(/* @vite-ignore */ path)).setAiPreview(v);
  }, on);
}

/** `config.ai` des Fensters (Kern). */
async function aiConfig(page: Page): Promise<{ enabled?: boolean; active_questions?: string[]; questions?: unknown[] }> {
  return page.evaluate(async () => {
    const path = "/src/ipc/config.ts";
    const { config } = await import(/* @vite-ignore */ path);
    const dto = await config.get();
    return (dto.config.ai ?? {}) as { enabled?: boolean; active_questions?: string[]; questions?: unknown[] };
  });
}

async function openConfigAiPage(page: Page): Promise<Locator> {
  await page.locator('.u34-nav [data-group="config"] .u34-nav-button').click();
  await page.getByRole("menu").getByRole("menuitem").first().click();
  const cfg = page.locator(".os-config-dialog");
  await expect(cfg).toBeVisible({ timeout: 10_000 });
  await cfg.locator(".os-config-nav .os-config-item", { hasText: /^AI$/ }).click();
  await expect(cfg.locator("[data-ai-questions-section]")).toBeVisible();
  return cfg;
}

function library(page: Page): Locator {
  return page.locator("[role=dialog]").filter({ has: page.locator("[data-ai-question-library]") });
}

async function toggle(page: Page, id: string) {
  const row = library(page).locator(`tr[data-question-id="${id}"]`);
  await row.locator("label.os-checkbox").click();
}

async function closeLibrary(page: Page) {
  await library(page).getByRole("button", { name: "Close", exact: true }).last().click();
  await expect(page.locator("[data-ai-question-library]")).toHaveCount(0, { timeout: 5_000 });
}

// spec: AI-031 [M4]
// spec: UI-125
// acceptance: independent
test("K4-98: Aktivieren im Bibliotheksdialog setzt ai.enabled; nach Schließen und „OK“ im Konfigurationsdialog bleibt es im Profil", async ({ page, app }) => {
  test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
  await app.open(page, "main");
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await language(page, "en");
  await preview(page, true);
  const start = await aiConfig(page);
  expect(start.enabled ?? false).toBe(false);
  expect(start.active_questions ?? []).toEqual([]);

  const cfg = await openConfigAiPage(page);
  await cfg.getByRole("button", { name: "Open question library …" }).click();
  await expect(library(page).locator('tr[data-question-id="page-type"]')).toBeVisible({ timeout: 10_000 });
  await toggle(page, "page-type");
  await expect(library(page).locator('tr[data-question-id="page-type"] input[type=checkbox]')).toBeChecked();
  await closeLibrary(page);

  const afterDialog = await aiConfig(page);
  expect(afterDialog.active_questions).toEqual(["page-type"]);
  expect(afterDialog.enabled).toBe(true);
  expect(afterDialog.questions ?? []).toEqual([]);

  await cfg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(page.locator(".os-config-dialog")).toHaveCount(0, { timeout: 10_000 });
  const afterOk = await aiConfig(page);
  expect(afterOk.active_questions, "„OK“ des Konfigurationsdialogs verliert die Aktivierung nicht").toEqual(["page-type"]);
  expect(afterOk.enabled, "„OK“ des Konfigurationsdialogs setzt ai.enabled nicht zurück (K4-98)").toBe(true);
});

// spec: AI-031 [M4]
// acceptance: independent
test("K4-98: Deaktivieren der letzten Frage im Bibliotheksdialog lässt ai.enabled an, auch nach „OK“", async ({ page, app }) => {
  test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
  await app.open(page, "main");
  await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
  await language(page, "en");
  await preview(page, true);

  const cfg = await openConfigAiPage(page);
  await cfg.getByRole("button", { name: "Open question library …" }).click();
  await expect(library(page).locator('tr[data-question-id="page-type"]')).toBeVisible({ timeout: 10_000 });
  await toggle(page, "page-type");
  await expect(library(page).locator('tr[data-question-id="page-type"] input[type=checkbox]')).toBeChecked();
  await toggle(page, "page-type");
  await expect(library(page).locator('tr[data-question-id="page-type"] input[type=checkbox]')).not.toBeChecked();
  await closeLibrary(page);
  await cfg.getByRole("button", { name: "OK", exact: true }).click();
  await expect(page.locator(".os-config-dialog")).toHaveCount(0, { timeout: 10_000 });
  const ai = await aiConfig(page);
  expect(ai.active_questions ?? []).toEqual([]);
  expect(ai.enabled).toBe(true);
});
