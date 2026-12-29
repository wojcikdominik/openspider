// M4-BILD gegen die echte Bridge: Option „Externe Bilder einbeziehen“ (08 AI-026, K4-109) auf der Konfigurationsseite „KI“ und
// die Alt-Text-Frage (AI-056) in der Fragenbibliothek. Kein Crawl, kein KI-Request, kein Bildabruf.
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "../alpha/fixture";

// spec: AI-026
// spec: AI-056
test("Externe Bilder sind ab Werk aus; die Alt-Text-Frage lässt sich aktivieren", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await page.evaluate(async () => {
    const prefs = "/src/state/prefs.ts";
    await (await import(/* @vite-ignore */ prefs)).usePrefs.getState().patch({ general: { language: "en" } });
    const store = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ store)).openConfig({ anchor: "ai.images.include_external" });
  });
  const option = page.getByRole("checkbox", { name: "Include external images" });
  await expect(option).toBeVisible();
  await expect(option).not.toBeChecked();
  const result = await new AxeBuilder({ page }).include("[data-ai-external-images-setting]").analyze();
  expect(result.violations.filter((v) => v.impact === "critical" || v.impact === "serious")).toEqual([]);

  await page.getByRole("button", { name: "Open question library …" }).click();
  const library = page.getByRole("dialog", { name: "Question library" });
  const row = library.locator('tr[data-question-id="alt-text-describes-image"]');
  await expect(row).toHaveAttribute("data-state", "ok");
  await row.locator(".os-checkbox").click();
  await expect
    .poll(async () => {
      const dto = await alpha.invoke<{ config: { ai: { active_questions: string[]; images: { include_external: boolean } } } }>("config.get");
      return [dto.config.ai.active_questions, dto.config.ai.images.include_external];
    })
    .toEqual([["alt-text-describes-image"], false]);
});
