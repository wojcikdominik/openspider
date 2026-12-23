// M4-E01 gegen die echte Bridge (fx-ui-basic, Loopback): Embeddings einschalten, Anleitung ohne Vektoren, Leiste am Tab „Content“,
// Suche in der Seitenleiste, Einstellungen (04 INTEG-180, INTEG-185, INTEG-188; UI-016, UI-072); axe ohne critical/serious, de/en.
// Kein KI-Anbieter: der erfundene Schlüssel zeigt auf einen geschlossenen lokalen Port. Läufe mit Vektoren prüft os-app
// `tests/ai_semantic.rs`.
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";

test.beforeAll(() => {
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-E01-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = "http://127.0.0.1:9/v1";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
});

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact, nodes: v.nodes.map((n) => n.target) })), scope).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

// spec: INTEG-180, INTEG-185, UI-016, UI-072
test("Embeddings ohne Vektoren: Anleitung im Filter, Leiste über dem Raster, Suche in der Seitenleiste", async ({ alpha }, info) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1_000_000_000 } } });
  await alpha.useProfile("e01", { embeddings: { enabled: true }, ai: { auto_run: false } });
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await alpha.selectTab("Content");

  const bar = page.getByRole("region", { name: "Semantic analyses" });
  await expect(bar.getByRole("button", { name: "Compute embeddings" })).toBeEnabled();
  const [above, grid] = [(await bar.boundingBox())!, (await page.locator(".os-data-grid").boundingBox())!];
  expect(above.y + above.height, "Leiste über dem Raster").toBeLessThanOrEqual(grid.y + 1);
  await info.attach("content-bar", { body: await page.screenshot(), contentType: "image/png" });

  await page.evaluate(async () => {
    const path = "/src/state/tabs.ts";
    (await import(/* @vite-ignore */ path)).useTabs.getState().query({ filter: "Semantically Similar" });
  });
  const guide = page.locator('[data-region="table"] [data-empty-state="API_NOT_CONNECTED(embeddings)"]');
  await expect(guide).toBeVisible();
  await expect(guide.getByRole("listitem")).toHaveCount(3);
  await expect(bar).toHaveCount(0);

  const sidebar = page.getByRole("tab", { name: "Semantic Search" });
  if (!(await sidebar.isVisible())) await page.locator(".os-sidebar").getByRole("button", { name: /More|Weitere/ }).click();
  await page.getByText("Semantic Search", { exact: true }).last().click();
  await expect(page.locator('#sidebar-panel [data-empty-state="API_NOT_CONNECTED(embeddings)"]')).toBeVisible();
  for (const lang of ["en", "de"] as const) {
    await language(page, lang);
    await axe(page, '[data-region="table"]');
    await axe(page, "#sidebar-panel");
    await info.attach(`guide-${lang}`, { body: await page.screenshot(), contentType: "image/png" });
  }
  expect(alpha.consoleErrors).toEqual([]);
});

// spec: INTEG-180, INTEG-184
test("Einstellungen der Embeddings: Regel anlegen, ungültiges Muster abgelehnt; axe de/en", async ({ alpha }, info) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await page.evaluate(async () => {
    const path = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ path)).openConfig({ anchor: "embeddings.enabled" });
  });
  const section = page.locator("[data-embeddings-settings]");
  await section.scrollIntoViewIfNeeded();
  await section.getByText("Enable embeddings", { exact: true }).click();
  await expect(section.getByRole("checkbox", { name: "Enable embeddings" })).toBeChecked();
  await section.getByRole("button", { name: "Add rule" }).click();
  await section.getByRole("textbox", { name: "Regular expression" }).fill("(");
  await expect(section.getByRole("alert").first()).toBeVisible();
  for (const lang of ["en", "de"] as const) {
    await language(page, lang);
    await axe(page, "[data-embeddings-settings]");
    await section.scrollIntoViewIfNeeded();
    await info.attach(`settings-${lang}`, { body: await page.screenshot(), contentType: "image/png" });
  }
});
