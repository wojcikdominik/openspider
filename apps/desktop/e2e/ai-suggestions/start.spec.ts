// M4-V01c (08 AI-070, Nachtrag 01.12.2026, K4-105) gegen die echte Bridge: Start eines Vorschlagslaufs in der Oberfläche –
// Schaltfläche „Vorschläge erzeugen…“ im Bereich des Tabs „AI Suggestions“, Kontextmenü „KI → Vorschläge für markierte URLs
// erzeugen…“ im Tab „Page Titles“, Dialog mit Geltungsbereich und Zahl der Einträge, Einwilligung und Kostenvoranschlag, Start.
// Fixture `tests/fixtures/ai/suggest/e2e/suggest.ospider` über `crawl.open`. Der ai-mock läuft nur im Testprozess der
// Rust-Tests, nicht neben der Bridge: Ein erfundener Schlüssel zeigt mit der Basis-URL auf einen geschlossenen lokalen Port,
// es verlässt kein Request den Rechner; Requests und Zeilen gegen den ai-mock prüft os-app `ai_suggest_estimate_scope.rs`.
// Gewartet wird nur auf Zustände (keine Fristen ≤ 3 s).
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test as base, expect, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { startBridge, type Bridge } from "../support/bridge";

const FIXTURE = resolve(import.meta.dirname, "../../../../tests/fixtures/ai/suggest/e2e/suggest.ospider");

interface App {
  page: Page;
  invoke<T = unknown>(cmd: string, args?: unknown): Promise<T>;
  openTab(group: string, name: string): Promise<void>;
}

const test = base.extend<{ app: App }>({
  app: async ({ page }, use) => {
    const bridge: Bridge | null = await startBridge();
    expect(bridge, "compiled os-app-bridge required").not.toBeNull();
    const dir = mkdtempSync(join(tmpdir(), "os-v01c-"));
    const path = join(dir, "suggest.ospider");
    copyFileSync(FIXTURE, path);
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const invoke = <T,>(cmd: string, args?: unknown) =>
      page.evaluate(async ({ cmd, args }) => {
        const p = "/src/ipc/client.ts";
        const { client } = await import(/* @vite-ignore */ p);
        return client.invoke(cmd, args);
      }, { cmd, args }) as Promise<T>;
    await page.goto(`/?bridge=${encodeURIComponent(bridge!.url)}`);
    await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
    await invoke("crawl.open", { kind: "path", path });
    await invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1 } } });
    // V01c-N3: Erst wenn die Sitzung den Zustand des geöffneten Crawls kennt, sind Schaltfläche und Kontextmenüeintrag
    // verfügbar (vorher „Kein Crawl geöffnet.“); das Menü soll nicht geöffnet werden, solange der Eintrag noch ausgegraut ist.
    await expect(page.getByTestId("crawl-phase")).toHaveText(/Completed|Abgeschlossen/, { timeout: 20_000 });
    const app: App = {
      page,
      invoke,
      async openTab(group, name) {
        await page.locator(`.u34-nav [data-group="${group}"] .u34-nav-button`).click();
        const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name, exact: true });
        await tab.click();
        await expect(tab).toHaveAttribute("aria-selected", "true");
      },
    };
    try {
      await use(app);
    } finally {
      await page.goto("about:blank");
      await bridge!.stop();
      // Unter Windows gibt die beendete Bridge die Crawl-Datei nicht sofort frei (EBUSY, CI main 20031581): wie in b4-cmpui wiederholen.
      rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
    expect(errors).toEqual([]);
  },
});

test.beforeAll(() => {
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-V01C-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = "http://127.0.0.1:9/v1";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
});

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  expect(result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => v.id), scope).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

// spec: AI-070 [M4]
// spec: AI-012 [M4]
// spec: AI-018 [M4]
// Schaltfläche im Bereich des Tabs „AI Suggestions“ → Dialog mit „alle indexierbaren“ → Einwilligung (falls offen) →
// Kostenvoranschlag über der Schwelle → „Abbrechen“: kein Lauf; erneut → „Starten“: der Vorschlagslauf läuft.
test("Vorschläge erzeugen aus dem Tab: Dialog, Einwilligung, Kostenvoranschlag, Start; axe de/en", async ({ app }) => {
  test.setTimeout(90_000);
  const { page } = app;
  await app.openTab("custom", "AI Suggestions");
  const start = page.getByRole("button", { name: "Generate suggestions…" });
  await expect(start).toBeEnabled();

  const run = async (decline: boolean) => {
    await start.click();
    const dialog = page.getByRole("dialog", { name: "Generate suggestions" });
    await expect(dialog).toBeVisible();
    await dialog.getByText("All indexable", { exact: true }).click();
    await expect(dialog.getByRole("radio", { name: "All indexable" })).toBeChecked();
    await expect(dialog.getByRole("status").filter({ hasText: /^\d+ URLs · \d+ entries$/ })).toBeVisible({ timeout: 15_000 });
    await axe(page, "[role='dialog']");
    await dialog.getByRole("button", { name: "Next" }).click();
    const consent = page.getByRole("dialog", { name: "Confirm data flow" });
    const estimate = page.getByRole("dialog", { name: "Cost estimate" });
    await expect(consent.or(estimate)).toBeVisible({ timeout: 15_000 });
    if (await consent.isVisible()) await consent.getByRole("button", { name: "Confirm" }).click();
    await expect(estimate).toBeVisible({ timeout: 15_000 });
    await expect(estimate.locator('tr[data-task="suggest-title"]')).toBeVisible();
    await estimate.getByRole("button", { name: decline ? "Cancel" : "Start" }).click();
    await expect(estimate).toHaveCount(0);
  };
  const cost = await app.invoke<{ spentMicroUsd: number; reservedMicroUsd: number }>("ai.costBudget");
  await run(true);
  const after = await app.invoke<{ spentMicroUsd: number; reservedMicroUsd: number }>("ai.costBudget");
  expect([after.spentMicroUsd, after.reservedMicroUsd], "ohne „Starten“ kein Lauf").toEqual([cost.spentMicroUsd, 0]);

  await run(false);
  await expect.poll(async () => (await app.invoke<{ running: boolean }>("ai.runStatus")).running, { timeout: 20_000 }).toBe(true);
  await expect(start).toBeDisabled();

  await language(page, "de");
  await expect(page.getByRole("button", { name: "Vorschläge erzeugen…" })).toBeVisible();
  await axe(page, "aside.os-ai-sugg");
  await language(page, "en");
  await app.invoke("crawl.stop");
});

// spec: AI-070 [M4]
// spec: UI-004 [M4]
// Tab „Page Titles“, sieben markierte URLs `/a/` … `/g/` (erste sieben Zeilen nach Address), Kontextmenü → Dialog im Tab
// „AI Suggestions“ mit „markierte URLs (7)“ und „7 URLs · 14 entries“ (Title und Meta Description), nur Title „7 URLs · 7 entries“;
// Abbrechen startet nichts. Mit Schalter aus kein Eintrag.
test("Kontextmenü mit markierten URLs: Dialog mit „Selected URLs (7)“, 7 URLs und 7 bzw. 14 Einträgen; Schalter aus ohne Eintrag", async ({ app }) => {
  test.setTimeout(90_000);
  const { page } = app;
  await app.openTab("content", "Page Titles");
  const grid = page.locator("#data-panel .os-data-grid");
  await grid.click({ position: { x: 160, y: 46 } });
  for (let i = 1; i < 7; i++) await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+F10");
  const entry = page.getByRole("menuitem", { name: "AI → Generate suggestions for selected URLs…", exact: true });
  await expect(entry).toBeEnabled();
  await entry.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Generate suggestions" });
  await expect(dialog).toBeVisible({ timeout: 15_000 });
  await expect(dialog.getByRole("radio", { name: "Selected URLs (7)" })).toBeChecked();
  // Das Profil der Fixture hat Title und Meta Description aktiv: 7 URLs, 14 Einträge (URLs × Elemente); nur Title: 7 Einträge.
  await expect(dialog.getByRole("checkbox", { name: "Title" })).toBeChecked();
  const meta = dialog.getByRole("checkbox", { name: "Meta Description" });
  await expect(meta).toBeChecked();
  await expect(dialog.getByText("7 URLs · 14 entries", { exact: true })).toBeVisible({ timeout: 15_000 });
  await dialog.getByText("Meta Description", { exact: true }).click();
  await expect(meta).not.toBeChecked();
  await expect(dialog.getByText("7 URLs · 7 entries", { exact: true })).toBeVisible({ timeout: 15_000 });
  await axe(page, "[role='dialog']");
  await language(page, "de");
  await expect(page.getByRole("dialog", { name: "Vorschläge erzeugen" }).getByText("7 URLs · 7 Einträge", { exact: true })).toBeVisible();
  await axe(page, "[role='dialog']");
  await language(page, "en");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  expect((await app.invoke<{ running: boolean }>("ai.runStatus")).running).toBe(false);

  await app.invoke("settings.set", { patch: { aiApp: { previewEnabled: false } } });
  await app.openTab("content", "Page Titles");
  await grid.click({ position: { x: 160, y: 46 } });
  await page.keyboard.press("Shift+F10");
  await expect(page.getByRole("menuitem", { name: "Copy rows", exact: true })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: /^AI →/ })).toHaveCount(0);
  await page.keyboard.press("Escape");
});
