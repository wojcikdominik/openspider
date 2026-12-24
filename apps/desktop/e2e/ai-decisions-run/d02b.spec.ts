// M4-D02b gegen die echte Bridge (fx-ui-basic, Loopback): Laufsteuerung im Tab „AI Decisions“ – „KI-Analyse starten“ über
// `startAiRun` mit „Datenfluss bestätigen“ (AI-018) und Kostenvoranschlag über der Schwelle (AI-012; ohne „Starten“ kein Lauf),
// Option der automatischen Ausführung (AI-039), Kontextmenü „KI → …“ (AI-020, AI-015, AI-038), alles nur mit Schalter
// „KI (Vorschau)“ (UI-004 [M4]); axe ohne critical/serious, de und en. Es gibt keinen KI-Anbieter: der erfundene Schlüssel zeigt
// mit der Basis-URL auf einen geschlossenen lokalen Port, es verlässt kein Request den Rechner. Gewartet wird nur auf Zustände.
// Läufe mit Mock-Zähler (Auswahl der Einträge, Stoppen) prüft os-app `tests/ai_decisions_run*.rs` gegen den ai-mock.
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test, type Alpha } from "../alpha/fixture";

const QUESTION = {
  id: "t-d02b", version: "1.0.0", name: "Product Page", type: "predicate",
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

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact })), scope).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function crawled(alpha: Alpha, threshold: number) {
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: threshold } } });
  await alpha.useProfile("d02b", { ai: { enabled: true, questions: [QUESTION], active_questions: ["t-d02b"], auto_run: false } });
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Decisions")).toBe(true);
  await alpha.selectTab("AI Decisions");
}

/** Wählt die erste Zeile, sobald sie geladen ist. Vorher geht der Klick ins Leere, und ohne ausgewählte Zeile öffnet Shift+F10 kein
 *  Menü (Windows-CI 24.12.2026; mit 600 ms verzögerten Antworten auf `view.open`/`view.rows` nachgestellt). */
async function selectFirstRow(page: Page) {
  await expect(page.getByTestId("analysis-feedback")).toHaveText("Analysis completed", { timeout: 20_000 });
  const grid = page.locator(".os-data-grid");
  const row = grid.locator('[role=row][aria-rowindex="2"]');
  await expect(row).toHaveAttribute("aria-busy", "false");
  await grid.click({ position: { x: 225, y: 43 } });
  await expect(row).toHaveAttribute("aria-selected", "true");
}

// spec: AI-039 [M4]
// spec: AI-012 [M4]
// spec: AI-018 [M4]
// Schaltfläche „KI-Analyse starten“ nach dem Crawl: Einwilligung (falls offen), Voranschlag über der Schwelle → „Abbrechen“:
// kein Lauf, kein Verbrauch; erneut → „Starten“: Lauf gestartet. Ersetzt die beiden leeren `test.fixme` aus
// `e2e/ai-cost/u01.spec.ts` (Zuordnung im Bericht `docs/plan/M4-reports/d02b.md`).
test("KI-Analyse starten aus dem Tab: Einwilligung, Kostenvoranschlag, ohne „Starten“ kein Lauf; axe de/en", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await crawled(alpha, 1);
  const bar = page.getByRole("region", { name: "AI run" });
  await expect(bar).toBeVisible();
  const start = bar.getByRole("button", { name: "Start AI analysis" });
  await expect(start).toBeEnabled();
  await axe(page, "[data-ai-run-bar]");

  const pending = await alpha.invoke<{ requests: unknown[] }>("ai.consentStatus");
  await start.click();
  if (pending.requests.length > 0) {
    const consent = page.getByRole("dialog", { name: "Confirm data flow" });
    await expect(consent).toBeVisible();
    await consent.getByRole("button", { name: "Cancel" }).click();
    await expect(consent).toHaveCount(0);
    await expect(page.getByRole("dialog", { name: "Cost estimate" })).toHaveCount(0);
    await start.click();
    await page.getByRole("dialog", { name: "Confirm data flow" }).getByRole("button", { name: "Confirm" }).click();
  }
  const estimate = page.getByRole("dialog", { name: "Cost estimate" });
  await expect(estimate).toBeVisible();
  await estimate.getByRole("button", { name: "Cancel" }).click();
  const cost = await alpha.invoke<{ spentMicroUsd: number; reservedMicroUsd: number }>("ai.costBudget");
  expect([cost.spentMicroUsd, cost.reservedMicroUsd]).toEqual([0, 0]);

  await start.click();
  await page.getByRole("dialog", { name: "Cost estimate" }).getByRole("button", { name: "Start" }).click();
  await expect(page.getByRole("dialog", { name: "Cost estimate" })).toHaveCount(0);

  await language(page, "de");
  const barDe = page.getByRole("region", { name: "KI-Lauf" });
  await expect(barDe.getByRole("button", { name: "KI-Analyse starten" })).toBeVisible();
  await axe(page, "[data-ai-run-bar]");
  await language(page, "en");
});

// spec: AI-039 [M4]
// spec: AI-020 [M4]
// spec: UI-004 [M4]
// Option der automatischen Ausführung (Profil `ai.auto_run`), Kontextmenü der Tabelle mit „KI → …“; mit Schalter aus weder
// Leiste noch Einträge.
test("automatische Ausführung, Kontextmenü KI und Schalter aus", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await crawled(alpha, 1_000_000_000);
  const bar = page.getByRole("region", { name: "AI run" });
  const auto = bar.getByRole("checkbox", { name: "Run AI questions automatically during the crawl" });
  await expect(auto).not.toBeChecked();
  await bar.getByText("Run AI questions automatically during the crawl").click();
  await expect(auto).toBeChecked();
  await expect.poll(async () => {
    const dto = await alpha.invoke<{ config: { ai?: { auto_run?: boolean } } }>("config.get");
    return dto.config.ai?.auto_run;
  }).toBe(true);

  await selectFirstRow(page);
  await page.keyboard.press("Shift+F10");
  await expect(page.getByRole("menuitem", { name: "AI → Retry failed requests", exact: true })).toBeEnabled();
  await expect(page.getByRole("menuitem", { name: "AI → Retry refusals", exact: true })).toBeEnabled();
  // Per Tastatur auslösen (das lange Menü verschiebt sich beim Scrollen unter dem Zeiger).
  const withModel = page.getByRole("menuitem", { name: "AI → Retry refusals with another model …", exact: true });
  await withModel.focus();
  await expect(withModel).toBeFocused();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Retry refusals with another model" });
  await expect(dialog).toBeVisible();
  await axe(page, "[role='dialog']");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);

  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: false } } });
  await expect(bar).toHaveCount(0);
  await expect(page.getByRole("tab", { name: "AI Decisions" })).toHaveCount(0);
  await selectFirstRow(page);
  await page.keyboard.press("Shift+F10");
  await expect(page.getByRole("menuitem", { name: "Copy rows", exact: true })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: /^AI →/ })).toHaveCount(0);
  await page.keyboard.press("Escape");
  expect(alpha.consoleErrors).toEqual([]);
});
