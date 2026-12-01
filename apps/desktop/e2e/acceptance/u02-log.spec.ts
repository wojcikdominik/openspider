// Unabhängige Abnahme M4-U02 gegen den echten Kern (os-app-bridge): Ansicht „KI-Protokoll“ (08 AI-014, Nachtrag 28.11.2026,
// K4-57), Cache-Oberfläche (08 AI-015, Nachtrag 28.11.2026), Schalter „KI (Vorschau)“ (05 UI-004, Nachträge 29.11.2026).
// Fixture: tests/fixtures/ai/log/e2e/log.ospider (Testhilfe des Pakets), je Test als Kopie geöffnet. Sie enthält 6
// Protokollzeilen: 3 × `decision`/`mock-claude` mit je 1.000/200 Tokens (je 0,002 USD), 1 Cache-Treffer
// `decision`/`mock-claude`, 1 × `suggest-title`/`mock-gpt` (2.000/300, 100 Reasoning, 0,0064 USD), 1 Fehler 500; im Cache
// 3 × `t-page-type` und 2 × `title`. Kein KI-Anbieter, kein Request.
// acceptance: independent
import AxeBuilder from "@axe-core/playwright";
import { copyFileSync, mkdirSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

const FIXTURE = resolve(import.meta.dirname, "..", "..", "..", "..", "tests", "fixtures", "ai", "log", "e2e", "log.ospider");

type Json = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any

async function invoke<T = Json>(page: Page, cmd: string, args?: unknown): Promise<T> {
  return page.evaluate(async ({ cmd, args }) => {
    const path = "/src/ipc/client.ts";
    const { client } = await import(/* @vite-ignore */ path);
    return client.invoke(cmd, args);
  }, { cmd, args }) as Promise<T>;
}

async function invokeError(page: Page, cmd: string, args?: unknown): Promise<{ code?: string; messageKey?: string } | null> {
  return page.evaluate(async ({ cmd, args }) => {
    const path = "/src/ipc/client.ts";
    const errorsPath = "/src/ipc/errors.ts";
    const { client } = await import(/* @vite-ignore */ path);
    const { toCmdError } = await import(/* @vite-ignore */ errorsPath);
    try {
      await client.invoke(cmd, args);
      return null;
    } catch (e) {
      const err = toCmdError(e) as { code: string; messageKey: string };
      return { code: err.code, messageKey: err.messageKey };
    }
  }, { cmd, args });
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function preview(page: Page, on: boolean) {
  await invoke(page, "settings.set", { patch: { aiApp: { previewEnabled: on } } });
  await expect
    .poll(() => page.evaluate(async () => {
      const path = "/src/state/prefs.ts";
      const prefs = await import(/* @vite-ignore */ path);
      return prefs.usePrefs.getState().dto?.aiApp?.previewEnabled === true;
    }), { timeout: 10_000 })
    .toBe(on);
}

/** Öffnet eine Kopie der Fixture in einem Ordner mit Leerzeichen und Umlauten; liefert deren Pfad. */
async function openFixture(page: Page, app: { open(page: Page, target: "main"): Promise<void>; mode: string }): Promise<string> {
  expect(app.mode, "Abnahme läuft gegen die Bridge").toBe("bridge");
  await app.open(page, "main");
  await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true", { timeout: 20_000 });
  const dir = join(mkdtempSync(join(tmpdir(), "u02-acc-")), "Crawls mit Leerzeichen ÄÖ");
  mkdirSync(dir, { recursive: true });
  const copy = join(dir, "KI-Protokoll ü.ospider");
  copyFileSync(FIXTURE, copy);
  await invoke(page, "crawl.open", { kind: "path", path: copy });
  await expect(page.getByTestId("crawl-phase")).toHaveText(/Completed|Abgeschlossen|Fertig/, { timeout: 20_000 });
  await language(page, "en");
  return copy;
}

/** Menüeinträge des Menüs „Ansicht“ (auch in Untermenüs) aus dem Menümodell der App. */
async function viewMenu(page: Page): Promise<{ label: string; action?: string }[]> {
  return page.evaluate(() => {
    type Item = { label: string; action?: string; items?: Item[] };
    const w = window as unknown as { __osMenu?: { model: { menus: { id: string; items: Item[] }[] } } };
    const flat = (items: Item[]): Item[] => items.flatMap((i) => [i, ...flat(i.items ?? [])]);
    const view = w.__osMenu?.model.menus.find((m) => m.id === "view");
    return view ? flat(view.items).map((i) => ({ label: i.label, action: i.action })) : [];
  });
}

async function openLogFromMenu(page: Page): Promise<Locator> {
  await expect.poll(async () => (await viewMenu(page)).some((i) => i.action === "ai.log.open"), { timeout: 10_000 }).toBe(true);
  await page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    const { runAction } = await import(/* @vite-ignore */ path);
    runAction("ai.log.open", { source: "menu" });
  });
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible({ timeout: 10_000 });
  await expect(dialog.locator("[data-ai-log-table]")).toBeVisible({ timeout: 10_000 });
  return dialog;
}

function sumCell(dialog: Locator, task: string, model: string, column: string): Locator {
  return dialog.locator(`tr[data-ai-log-sum="group"][data-task="${task}"][data-model="${model}"] [data-col="${column}"]`);
}

async function seriousViolations(page: Page): Promise<string[]> {
  const results = await new AxeBuilder({ page }).include("[role='dialog']").analyze();
  return results.violations
    .filter((v) => v.impact === "critical" || v.impact === "serious")
    .map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
}

// spec: AI-014 [M4]
// acceptance: independent
test("Menü „Ansicht“ → KI-Protokoll: Spalten, Summenzeilen (1), Summe = KI-Anteil der Budgetanzeige (3), Filter (4), Exporthinweis (5), axe de/en", async ({ page, app }) => {
  test.setTimeout(180_000);
  await openFixture(page, app);
  await preview(page, true);
  const items = await viewMenu(page);
  expect(items.filter((i) => i.action === "ai.log.open")).toHaveLength(1);
  const dialog = await openLogFromMenu(page);

  const headers = await dialog.locator("[data-ai-log-table] thead th").allInnerTexts();
  expect(headers).toContain("Reasoning Tokens");
  expect(headers).toContain("Flags");
  expect(headers.at(-1)).toBe("Flags");
  await expect(dialog.locator("[data-ai-log-row]")).toHaveCount(6);
  // (1) decision/mock-claude: 3 Antworten mit je 1.000/200 (+ 1 Cache-Treffer ohne Tokens und Kosten).
  await expect(sumCell(dialog, "decision", "mock-claude", "Input Tokens")).toHaveText("3000");
  await expect(sumCell(dialog, "decision", "mock-claude", "Output Tokens")).toHaveText("600");
  await expect(sumCell(dialog, "decision", "mock-claude", "Cost (USD)")).toHaveText("0.006000");
  await expect(sumCell(dialog, "suggest-title", "mock-gpt", "Reasoning Tokens")).toHaveText("100");
  await expect(sumCell(dialog, "suggest-title", "mock-gpt", "Cost (USD)")).toHaveText("0.006400");
  const total = dialog.locator('tr[data-ai-log-sum="total"] [data-col="Cost (USD)"]');
  await expect(total).toHaveText("0.012400");
  // (3) Quelle des Tooltips von `Kosten`: KI-Anteil des Kerns auf 1 µUSD = Summe der Ansicht.
  const budget = await invoke(page, "ai.costBudget");
  expect(budget.aiMicroUsd).toBe(12_400);

  // (4) Filter Modell → Zeilen und Summenzeilen gleich eingeschränkt.
  await dialog.locator('[data-setting-anchor="ai-log-model"]').getByRole("button").click();
  await page.getByRole("option", { name: "mock-gpt", exact: true }).click();
  await expect(dialog.locator("[data-ai-log-row]")).toHaveCount(2, { timeout: 10_000 });
  await expect(dialog.locator('tr[data-ai-log-sum="group"]')).toHaveCount(1);
  await expect(total).toHaveText("0.006400");
  // Status zusätzlich → nur die Fehlerzeile, Summe 0.
  await dialog.locator('[data-setting-anchor="ai-log-status"]').getByRole("button").click();
  await page.getByRole("option", { name: "Error: 500 Internal Server Error" }).click();
  await expect(dialog.locator("[data-ai-log-row]")).toHaveCount(1, { timeout: 10_000 });
  await expect(total).toHaveText("0.000000");
  await dialog.getByRole("button", { name: /reset/i }).click();
  await expect(dialog.locator("[data-ai-log-row]")).toHaveCount(6, { timeout: 10_000 });
  // Zeitraum als Tag (einschließlich).
  await dialog.locator('[data-setting-anchor="ai-log-from"] input').fill("2026-11-25");
  await dialog.locator('[data-setting-anchor="ai-log-to"] input').fill("2026-11-25");
  await dialog.locator('[data-setting-anchor="ai-log-to"] input').blur();
  await expect(dialog.locator("[data-ai-log-row]")).toHaveCount(3, { timeout: 10_000 });

  // (5) Hinweis zum Export: ganzes Protokoll, ohne Filter und ohne Summenzeilen (Entscheidung 1.1), de/en.
  const hint = dialog.locator("[data-ai-log-export-hint]");
  await expect(hint).toContainText("Request Log");
  await expect(hint).toContainText(/filter/i);
  expect(await seriousViolations(page), "axe en").toEqual([]);
  await language(page, "de");
  await expect(hint).toContainText("Anfrageprotokoll");
  await expect(dialog.locator('[data-ai-log-cache-stats]')).toContainText("Treffer");
  expect(await seriousViolations(page), "axe de").toEqual([]);
  expect((await viewMenu(page)).filter((i) => i.action === "ai.log.open").map((i) => i.label)).toEqual(["KI-Protokoll"]);
});

// spec: AI-014 [M4]
// spec: AI-015 [M4]
// spec: UI-004 [M4]
// acceptance: independent
test("Schalter aus (6): kein Menüeintrag, offene Ansicht verschwindet ohne Neustart, alle drei Commands mit Fehler", async ({ page, app }) => {
  test.setTimeout(120_000);
  const path = await openFixture(page, app);
  // Standard: Schalter aus.
  expect((await viewMenu(page)).some((i) => i.action === "ai.log.open")).toBe(false);
  await preview(page, true);
  const dialog = await openLogFromMenu(page);
  await expect(dialog).toBeVisible();
  await preview(page, false);
  await expect(page.locator("[data-ai-log]")).toHaveCount(0, { timeout: 10_000 });
  await expect.poll(async () => (await viewMenu(page)).some((i) => i.action === "ai.log.open"), { timeout: 10_000 }).toBe(false);
  for (const [cmd, args] of [
    ["ai.costLog", {}],
    ["ai.cacheImport", { path }],
    ["ai.cacheClear", { definitionId: "title" }],
  ] as const) {
    const err = await invokeError(page, cmd, args);
    expect(err?.messageKey, cmd).toBe("err-ai-preview-off");
  }
});

// spec: AI-015 [M4]
// acceptance: independent
test("Cache übernehmen und leeren über die Oberfläche: Pfadfeld, keine Dubletten, geöffnete Datei abgewiesen, Leeren nur nach Bestätigung", async ({ page, app }) => {
  test.setTimeout(150_000);
  const path = await openFixture(page, app);
  await preview(page, true);
  const dialog = await openLogFromMenu(page);
  const stats = dialog.locator("[data-ai-log-cache-stats]");
  await expect(stats.locator('[data-stat="entries"]')).toContainText("5");
  await expect(stats.locator('[data-stat="hits"]')).toHaveText("1");

  // Zweite Kopie derselben Fixture (andere Datei, gleiche Schlüssel) → 0 übernommen, 5 schon vorhanden.
  const dir = join(mkdtempSync(join(tmpdir(), "u02-acc-src-")), "Quelle mit Leerzeichen Ü");
  mkdirSync(dir, { recursive: true });
  const other = join(dir, "älterer Crawl.ospider");
  copyFileSync(FIXTURE, other);
  await dialog.locator("[data-ai-log-import]").click();
  const box = dialog.locator("[data-ai-log-import-path]");
  await box.getByRole("textbox").fill(other);
  await box.getByRole("button").first().click();
  await expect(dialog.locator('[data-ai-log-message="ok"]')).toContainText(/\b0\b\D+\b5\b/, { timeout: 10_000 });
  await expect(stats.locator('[data-stat="entries"]')).toContainText("5");

  // Die geöffnete Datei selbst → Meldung, nichts übernommen.
  await dialog.locator("[data-ai-log-import]").click();
  await dialog.locator("[data-ai-log-import-path]").getByRole("textbox").fill(path);
  await dialog.locator("[data-ai-log-import-path]").getByRole("button").first().click();
  await expect(dialog.locator('[data-ai-log-message="error"]')).toBeVisible({ timeout: 10_000 });
  await expect(dialog.locator('[data-ai-log-message="error"]')).not.toContainText("err-");

  // Leeren „title“ (2 Einträge) nach Bestätigung → 3 Einträge, Treffer unverändert.
  await dialog.locator('[data-setting-anchor="ai-log-cache-definition"]').getByRole("button").click();
  await page.getByRole("option", { name: /^title/ }).click();
  await dialog.locator("[data-ai-log-clear]").click();
  const confirm = dialog.locator("[data-ai-log-clear-confirm]");
  await expect(confirm).toBeVisible();
  await confirm.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(stats.locator('[data-stat="entries"]')).toContainText("3", { timeout: 10_000 });
  await expect(stats.locator('[data-stat="hits"]')).toHaveText("1");
  await expect(dialog.locator("[data-ai-log-row]")).toHaveCount(6);
});
