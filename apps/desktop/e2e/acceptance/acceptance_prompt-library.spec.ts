// Unabhängige Abnahme „Prompt-Bibliothek“ gegen den echten Kern (os-app-bridge, OS_E2E_TRANSPORT=bridge).
// acceptance: independent
//
// Quellen: docs/spec/04-custom-integrations.md INTEG-168 (Reiter „System“, Übernahme ohne Verbindung), INTEG-169 (Benutzerbibliothek),
// INTEG-190 (leere Eingabe je Prompt). Weg des Nutzers: Konfigurationsdialog → Seite der Prompts → „Aus Bibliothek hinzufügen“ → „OK“.
// Kein Anbieter ist verbunden, es geht nichts hinaus. Jeder Test hat ein eigenes, leeres Home (freshState).
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

const TEXTS = {
  de: { open: /^Aus Bibliothek hinzufügen/, library: "Prompt-Bibliothek", user: "Benutzer", close: "Schließen", save: "In Bibliothek speichern", more: "Erweitert", empty: /Bei leerer Eingabe/, send: "Senden" },
  en: { open: /^Add from library/, library: "Prompt library", user: "User", close: "Close", save: "Save to library", more: "Advanced", empty: /When the input is empty/, send: "Send" },
} as const;

async function prepare(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const [i18n, preview] = ["/src/i18n/index.ts", "/src/features/ai/preview.ts"];
    await (await import(/* @vite-ignore */ preview!)).setAiPreview(true);
    await (await import(/* @vite-ignore */ i18n!)).setLanguage(l);
  }, lang);
}

/** `config.ai.prompts` des Fensters (Kern). */
async function savedPrompts(page: Page): Promise<Record<string, unknown>[]> {
  return page.evaluate(async () => {
    const path = "/src/ipc/config.ts";
    const { config } = await import(/* @vite-ignore */ path);
    const dto = await config.get();
    return ((dto.config.ai ?? {}).prompts ?? []) as Record<string, unknown>[];
  });
}

async function openPrompts(page: Page): Promise<Locator> {
  await page.locator('.u34-nav [data-group="config"] .u34-nav-button').click();
  await page.getByRole("menu").getByRole("menuitem").first().click();
  const cfg = page.locator(".os-config-dialog");
  await expect(cfg).toBeVisible({ timeout: 10_000 });
  await cfg.locator(".os-config-nav .os-config-item", { hasText: /prompts/i }).click();
  await expect(cfg.locator('.os-cfg-page[data-page-id="ai-prompts"]')).toBeVisible();
  return cfg;
}

for (const lang of ["de", "en"] as const) {
  const t = TEXTS[lang];

  // spec: INTEG-168
  // spec: INTEG-169
  // spec: INTEG-190
  // acceptance: independent
  test(`Vorlage übernehmen, anpassen, in „Benutzer“ ablegen und mit „OK“ speichern (${lang})`, async ({ page, app }) => {
    test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)");
    await app.open(page, "main");
    await expect(page.locator(".u10-top-tabs [role=tab]").first()).toBeVisible({ timeout: 20_000 });
    await prepare(page, lang);
    const cfg = await openPrompts(page);

    await cfg.getByRole("button", { name: t.open }).click();
    const library = page.getByRole("dialog", { name: t.library });
    await expect(library.getByRole("tab")).toHaveText(["System", t.user]);
    const templates = library.locator("[data-library-prompt]");
    await expect(templates.first()).toBeVisible({ timeout: 10_000 });
    expect(await templates.count()).toBeGreaterThanOrEqual(20);
    await library.locator('[data-library-prompt="openai/page-language"]').getByRole("button").first().click();
    await library.getByRole("button", { name: t.close, exact: true }).last().click();
    await expect(library).toHaveCount(0);

    const card = cfg.locator("li[data-prompt]");
    await expect(card).toHaveCount(1);
    await card.locator(".os-ai-prompt-toggle").click();
    // Bei einer Vorlage mit eigenen Angaben steht „Erweitert“ schon offen; ein Klick würde es schließen.
    const more = card.locator("summary", { hasText: t.more });
    if (!(await more.evaluate((summary) => (summary.parentElement as HTMLDetailsElement).open))) await more.click();
    await card.getByRole("button", { name: t.empty }).click();
    await page.getByRole("option", { name: t.send, exact: true }).click();
    await card.getByRole("button", { name: t.save }).click();

    await cfg.getByRole("button", { name: t.open }).click();
    await library.getByRole("tab", { name: t.user }).click();
    await expect(library.locator("[data-library-prompt]")).toHaveCount(1);
    await library.getByRole("button", { name: t.close, exact: true }).last().click();
    await cfg.getByRole("button", { name: "OK", exact: true }).click();
    await expect(page.locator(".os-config-dialog")).toHaveCount(0, { timeout: 10_000 });

    const prompts = await savedPrompts(page);
    expect(prompts).toHaveLength(1);
    expect(prompts[0]).toMatchObject({ provider: "openai", category: "chat", input: { type: "pageText" }, sendEmptyInput: "send" });
  });
}
