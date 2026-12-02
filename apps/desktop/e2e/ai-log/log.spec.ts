// M4-U02: Ansicht „KI-Protokoll“ (08 AI-014, Nachtrag 28.11.2026) und Cache-Oberfläche (08 AI-015, Nachtrag 28.11.2026) gegen
// die echte Bridge. Fixture: Crawl-Datei `tests/fixtures/ai/log/e2e/log.ospider` (Szenario `mixed` aus
// `tests/fixtures/ai/log/requests.json`, erzeugt von `os-app` `tests/ai_log.rs::e2e_fixture_crawl_is_current`), geöffnet über
// `crawl.open`; kein KI-Anbieter, kein Schlüssel, kein Request. Gewartet wird nur auf Zustände (Obergrenze 15 s).
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test as base, expect, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { startBridge, type Bridge } from "../support/bridge";

const FIXTURE = resolve(import.meta.dirname, "../../../../tests/fixtures/ai/log/e2e/log.ospider");
const WAIT = { timeout: 15_000 };

interface App {
  page: Page;
  dir: string;
  /** Kommandos, die das Fenster an die Bridge geschickt hat. */
  sent: string[];
  invoke<T = unknown>(cmd: string, args?: unknown): Promise<T>;
  preview(on: boolean): Promise<void>;
  /** Löst die Aktion des Menüeintrags aus (wie ein Klick im Menü „Ansicht“). */
  menuAction(): Promise<boolean>;
  /** Der Eintrag „KI-Protokoll“ im Menü „Ansicht“, falls registriert. */
  menuItem(): Promise<{ id: string; labelKey?: string } | null>;
}

const test = base.extend<{ app: App }>({
  app: async ({ page }, use) => {
    const bridge: Bridge | null = await startBridge();
    expect(bridge, "compiled os-app-bridge required").not.toBeNull();
    const dir = mkdtempSync(join(tmpdir(), "os-u02-"));
    const path = join(dir, "log.ospider");
    copyFileSync(FIXTURE, path);
    copyFileSync(FIXTURE, join(dir, "previous.ospider"));
    const errors: string[] = [];
    const sent: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("websocket", (ws) => {
      ws.on("framesent", (frame) => {
        try {
          const msg = JSON.parse(String(frame.payload)) as { cmd?: unknown };
          if (typeof msg.cmd === "string") sent.push(msg.cmd);
        } catch {
          /* kein JSON */
        }
      });
    });
    const invoke = <T,>(cmd: string, args?: unknown) =>
      page.evaluate(async ({ cmd, args }) => {
        const p = "/src/ipc/client.ts";
        const { client } = await import(/* @vite-ignore */ p);
        return client.invoke(cmd, args);
      }, { cmd, args }) as Promise<T>;
    const app: App = {
      page,
      dir,
      sent,
      invoke,
      async preview(on) {
        await invoke("settings.set", { patch: { aiApp: { previewEnabled: on } } });
        await expect
          .poll(() => page.evaluate(async () => {
            const p = "/src/state/prefs.ts";
            const prefs = await import(/* @vite-ignore */ p);
            return prefs.usePrefs.getState().dto?.aiApp?.previewEnabled === true;
          }), WAIT)
          .toBe(on);
      },
      menuAction: () => page.evaluate(async () => {
        const p = "/src/ui/actions.ts";
        const { runAction } = await import(/* @vite-ignore */ p);
        return runAction("ai.log.open", { source: "menu" }) as boolean;
      }),
      menuItem: () => page.evaluate(async () => {
        const p = "/src/ui/menu/registry.ts";
        const { allMenuContributions } = await import(/* @vite-ignore */ p);
        const items = (allMenuContributions() as { menu: string; items: { id: string; labelKey?: string; action?: string }[] }[])
          .filter((c) => c.menu === "view")
          .flatMap((c) => c.items);
        const item = items.find((i) => i.action === "ai.log.open");
        return item ? { id: item.id, labelKey: item.labelKey } : null;
      }),
    };
    try {
      // Innerhalb von try: Scheitert der Start, wird die Bridge trotzdem beendet (kein verwaister Prozess).
      await page.goto(`/?bridge=${encodeURIComponent(bridge!.url)}`);
      await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true", WAIT);
      await invoke("crawl.open", { kind: "path", path });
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

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact, nodes: v.nodes.map((n) => n.target.join(" ")) })), scope).toEqual([]);
}

function sum(page: Page, kind: "group" | "total", column: string, task?: string) {
  const row = task ? page.locator(`tr[data-ai-log-sum="${kind}"][data-task="${task}"]`) : page.locator(`tr[data-ai-log-sum="${kind}"]`);
  return row.locator(`[data-col="${column}"]`);
}

async function openLog(app: App) {
  expect(await app.menuAction()).toBe(true);
  const dialog = app.page.getByRole("dialog", { name: /^(AI Log|KI-Protokoll)$/ });
  await expect(dialog).toBeVisible(WAIT);
  await expect(dialog.locator("tr[data-ai-log-row]")).toHaveCount(6, WAIT);
  return dialog;
}

// spec: AI-014 [M4]
// Kriterium (6): Schalter „KI (Vorschau)“ aus → kein Menüeintrag, keine Ansicht, kein `ai.*`-Aufruf; an → Eintrag im Menü
// „Ansicht“ und die Ansicht; wieder aus → beides weg, ohne Neustart.
test("KI-Protokoll erscheint nur mit Schalter KI (Vorschau)", async ({ app }) => {
  const { page } = app;
  expect(await app.menuItem()).toBeNull();
  expect(await app.menuAction()).toBe(false);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(app.sent.filter((c) => c.startsWith("ai."))).toEqual([]);

  await app.preview(true);
  await expect.poll(() => app.menuItem(), WAIT).toEqual({ id: "view.aiLog", labelKey: "ai-log-menu" });
  await openLog(app);

  await app.preview(false);
  await expect(page.getByRole("dialog")).toHaveCount(0, WAIT);
  await expect.poll(() => app.menuItem(), WAIT).toBeNull();
});

// spec: AI-014 [M4]
// Kriterien (1) und (4) in der Oberfläche: Summenzeile decision/mock-claude `Input Tokens 3000`, `Output Tokens 600`,
// `Cost 0.006000`; der Zeitraum 2026-11-25 (Tag in Ortszeit, U02-N1) schränkt Zeilen und Summenzeile gleich ein. axe ohne critical/serious (en, de).
test("Zeilen, Summenzeile je Aufgabe und Modell, Filter und axe", async ({ app }) => {
  const { page } = app;
  await app.preview(true);
  const dialog = await openLog(app);
  await expect(sum(page, "group", "Input Tokens", "decision")).toHaveText("3000");
  await expect(sum(page, "group", "Output Tokens", "decision")).toHaveText("600");
  await expect(sum(page, "group", "Cost (USD)", "decision")).toHaveText("0.006000");
  await expect(sum(page, "group", "Reasoning Tokens", "suggest-title")).toHaveText("100");
  await expect(sum(page, "total", "Cost (USD)")).toHaveText("0.012400");
  // KI-Anteil des Felds `Kosten` (Kern): dieselbe Zahl (Kriterium (3)).
  const budget = await app.invoke<{ aiMicroUsd: number }>("ai.costBudget");
  expect(budget.aiMicroUsd).toBe(12_400);
  await axe(page, "[role='dialog']");

  await dialog.getByRole("textbox", { name: /^From/ }).fill("2026-11-25");
  await dialog.getByRole("textbox", { name: /^To/ }).fill("2026-11-25");
  await expect(dialog.locator("tr[data-ai-log-row]")).toHaveCount(3, WAIT);
  await expect(sum(page, "group", "Input Tokens", "decision")).toHaveText("1000");
  await expect(sum(page, "total", "Cost (USD)")).toHaveText("0.008400");
  await dialog.getByRole("button", { name: "Reset filters" }).click();
  await expect(dialog.locator("tr[data-ai-log-row]")).toHaveCount(6, WAIT);

  await app.invoke("settings.set", { patch: { general: { language: "de" } } });
  await expect(page.getByRole("dialog", { name: "KI-Protokoll" })).toBeVisible(WAIT);
  await expect(sum(page, "group", "Cost (USD)", "decision")).toHaveText("0,006000", WAIT);
  await axe(page, "[role='dialog']");
});

// spec: AI-014 [M4]
// Kriterium (5): „Exportieren …“ öffnet den vorhandenen Exportdialog für `AI:Request Log` (Anzeigename „Request Log“); die
// Ansicht weist darauf hin, dass der Export das ganze Protokoll ohne Filter und ohne Summenzeile enthält.
test("Export der Ansicht über AI:Request Log", async ({ app }) => {
  const { page } = app;
  await app.preview(true);
  const dialog = await openLog(app);
  await expect(dialog.locator("[data-ai-log-export-hint]")).toContainText("without the filters of this view");
  await dialog.getByRole("button", { name: "Export …" }).click();
  // Der Klick setzt den Zustand des Exportdialogs nicht synchron (unter Windows einmal zu früh gelesen): warten, bis er steht.
  await expect
    .poll(() =>
      page.evaluate(async () => {
        const p = "/src/features/export/model.ts";
        const { useExportDialog } = await import(/* @vite-ignore */ p);
        return useExportDialog.getState().request as unknown;
      }),
    )
    .toEqual({ kind: "bulk", name: "AI:Request Log" });
  await expect(page.getByRole("dialog").filter({ hasText: "Request Log" }).last()).toBeVisible(WAIT);
});

// spec: AI-015 [M4]
// Cache-Statistik, „Cache für Aufgabe/Frage leeren“ (nach Bestätigung) und „KI-Cache aus anderer Crawl-Datei übernehmen…“
// (ohne native Dateiauswahl über das Pfadfeld): Einträge 5 → 3 → 5; die übernommene Datei bleibt unverändert.
test("Cache-Statistik, leeren und übernehmen", async ({ app }) => {
  const { page } = app;
  await app.preview(true);
  const dialog = await openLog(app);
  const stat = (name: string) => dialog.locator(`[data-stat="${name}"]`);
  await expect(stat("hits")).toHaveText("1");
  await expect(stat("entries")).toHaveText("5 (of which refusals: 1)");
  await dialog.getByRole("button", { name: /Task\/question/ }).first().click();
  await page.getByRole("option", { name: "title (2 entries)" }).click();
  await dialog.getByRole("button", { name: "Clear cache for task/question …" }).click();
  await dialog.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(dialog.locator("[data-ai-log-message]")).toHaveText("2 entries removed.", WAIT);
  await expect(stat("entries")).toHaveText("3 (of which refusals: 0)", WAIT);

  await dialog.getByRole("button", { name: "Import AI cache from another crawl file …" }).click();
  await dialog.getByRole("textbox", { name: "Path of the crawl file" }).fill(join(app.dir, "previous.ospider"));
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  await expect(dialog.locator("[data-ai-log-message]")).toHaveText("2 entries imported, 3 already present.", WAIT);
  await expect(stat("entries")).toHaveText("5 (of which refusals: 1)", WAIT);
  await axe(page, "[role='dialog']");
});
