// Unabhängige Abnahme M4-V01c „Vorschläge starten“ gegen die echte Bridge. Erwartungen nur aus 08 AI-070, Nachtrag
// 01.12.2026 (Klärung K4-105): Schaltfläche „Generate suggestions…“ im Kopf des Prüfbereichs (auch ohne Zeilen), Dialog mit
// Elementen, Geltungsbereich, Zahl der URLs und Einträge und Fokus-Begriff-Datei; „Weiter“ über Einwilligung (AI-018) und
// Kostenvoranschlag (AI-012) zum Start; Kontextmenü „AI → Generate suggestions for selected URLs…“ in „Page Titles“ wechselt
// in „AI Suggestions“ und öffnet den Dialog mit „markierte URLs“. Dazu Tastaturbedienung (UI-015/UI-113: Escape schließt,
// Fokus kehrt zurück) und axe ohne critical/serious in de und en.
// Es gibt keinen KI-Anbieter: der erfundene Schlüssel zeigt mit der Basis-URL auf einen geschlossenen lokalen Port; der Weg
// endet beim gestarteten Lauf (der ai-mock läuft nur im Prozess der Rust-Tests). Gewartet wird nur auf Zustände.
// acceptance: independent
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";
import { startBridge, type Bridge } from "../support/bridge";

const FIXTURE = resolve(import.meta.dirname, "../../../../tests/fixtures/ai/suggest/e2e/suggest.ospider");
const TAB = "AI Suggestions";
const START = "Generate suggestions…";
const ENTRY = "AI → Generate suggestions for selected URLs…";

test.beforeAll(() => {
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-V01C-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = "http://127.0.0.1:9/v1";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
});

type Invoke = <T = unknown>(cmd: string, args?: unknown) => Promise<T>;

function invokeIn(page: Page): Invoke {
  return <T,>(cmd: string, args?: unknown) =>
    page.evaluate(async ({ cmd, args }) => {
      const p = "/src/ipc/client.ts";
      const { client } = await import(/* @vite-ignore */ p);
      return client.invoke(cmd, args);
    }, { cmd, args }) as Promise<T>;
}

async function selectTab(page: Page, name: string) {
  const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name, exact: true });
  if (!(await tab.count())) {
    const group = await page.evaluate(async (name) => {
      const path = "/src/state/tabs.ts";
      const { groupOf } = await import(/* @vite-ignore */ path);
      return groupOf(name) as string;
    }, name);
    await page.locator(`.u34-nav [data-group="${group}"] .u34-nav-button`).click();
  }
  await tab.click();
  await expect(tab).toHaveAttribute("aria-selected", "true");
}

const counter = (page: Page) => page.locator("#data-panel").getByText(/^(Showing|Angezeigt): /).innerText();
const region = (page: Page) => page.getByRole("complementary", { name: /^(Review AI suggestions|KI-Vorschläge prüfen)$/ });
const dialogOf = (page: Page) => page.getByRole("dialog", { name: /^(Generate suggestions|Vorschläge erzeugen)$/ });

/** Wählt eine Option bzw. schaltet ein Kästchen über seine sichtbare Beschriftung (das Eingabefeld selbst ist verdeckt). */
async function pick(dialog: Locator, role: "radio" | "checkbox", name: RegExp | string, on = true) {
  const input = dialog.getByRole(role, { name });
  if ((await input.isChecked()) !== on) {
    const label = dialog.locator("label").filter({ has: input });
    await ((await label.count()) ? label.first() : dialog.getByText(name, { exact: typeof name === "string" }).first()).click();
  }
  if (on) await expect(input).toBeChecked();
  else await expect(input).not.toBeChecked();
}

async function countText(dialog: Locator): Promise<string> {
  const status = dialog.locator("[data-ai-suggest-entries]");
  await expect(status).toHaveText(/\d+ URLs · \d+ (entries|Einträge)/);
  return (await status.innerText()).trim();
}

/** Bridge mit der Crawl-Datei der Vorschlags-Fixture (13 Seiten, `/a/` … `/g/` zuerst), Schalter „KI“ an. */
async function withSuggestFixture(page: Page, run: (invoke: Invoke) => Promise<void>) {
  const bridge: Bridge | null = await startBridge();
  expect(bridge, "compiled os-app-bridge required").not.toBeNull();
  const dir = mkdtempSync(join(tmpdir(), "os-v01c-"));
  const path = join(dir, "suggest.ospider");
  copyFileSync(FIXTURE, path);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const invoke = invokeIn(page);
  try {
    await page.goto(`/?bridge=${encodeURIComponent(bridge!.url)}`);
    await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
    await invoke("crawl.open", { kind: "path", path });
    await invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1_000_000_000 } } });
    await run(invoke);
  } finally {
    await page.goto("about:blank");
    await bridge!.stop();
    // Unter Windows gibt die beendete Bridge die Crawl-Datei nicht sofort frei (EBUSY, CI main 20031581): wie in b4-cmpui wiederholen.
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
  expect(errors).toEqual([]);
}

// spec: AI-070 [M4]
// spec: AI-018 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// Zwei Profile: (a) Title-Vorschläge im Profil aktiv (Vorbelegung des Dialogs), (b) Standardprofil ohne aktive
// Vorschlagsaufgabe – der Dialog belegt dann Title vor; die Einwilligung muss trotzdem vor dem Start angefragt werden.
for (const [variant, suggestions] of [
  ["Profil mit Title-Vorschlägen", { title: true }],
  ["Standardprofil", { title: false, meta: false }],
] as const) test(`Klickweg (${variant}): Schaltfläche im leeren Tab → Dialog „alle indexierbaren“ → Einwilligung → Kostenvoranschlag → Lauf gestartet`, async ({ alpha }) => {
  test.setTimeout(300_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1 } } });
  const dto = await alpha.invoke<{ config: { ai?: { suggestions?: Record<string, unknown> } } }>("config.get");
  await alpha.useProfile("v01c-start", { ai: { enabled: true, suggestions: { ...(dto.config.ai?.suggestions ?? {}), ...suggestions } } });
  await alpha.startFromHeader();
  await alpha.waitCompleted(120_000);
  await selectTab(page, TAB);
  await expect.poll(() => counter(page), { timeout: 15_000 }).toMatch(/^(Showing|Angezeigt): 0 /);
  const button = region(page).getByRole("button", { name: START });
  await expect(button).toBeVisible();
  await expect(button).toBeEnabled();

  await button.click();
  const dialog = dialogOf(page);
  await expect(dialog).toBeVisible();
  await pick(dialog, "radio", /^All indexable/);
  const shown = await countText(dialog);
  const urls = Number(/^(\d+) URLs/.exec(shown)![1]);
  expect(urls, `Dialog: ${shown}`).toBeGreaterThan(0);
  await expect(dialog.getByRole("checkbox", { name: "Title" })).toBeChecked();
  await pick(dialog, "checkbox", "Meta Description", false);
  await dialog.getByRole("button", { name: "Next" }).click();

  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  const estimate = page.getByRole("dialog", { name: "Cost estimate" });
  await expect(consent, "Einwilligung vor dem ersten Request (frische Installation)").toBeVisible();
  await consent.getByRole("button", { name: "Confirm" }).click();
  await expect(estimate).toBeVisible();
  // Der Voranschlag rechnet mit dem gewählten Geltungsbereich: Items der Title-Zeile = Zahl der URLs im Dialog.
  const row = estimate.locator('tr[data-task="suggest-title"]');
  await expect(row).toBeVisible();
  await expect(row.locator("td").nth(3)).toHaveText(String(urls));
  await estimate.getByRole("button", { name: "Start" }).click();
  await expect(estimate).toHaveCount(0);
  await expect.poll(async () => (await alpha.invoke<{ running: boolean }>("ai.runStatus")).running, { timeout: 30_000 }).toBe(true);
  // Danach Zeilen im Tab (Einträge des Laufs; ohne Anbieter mit Fehlerstatus).
  await expect.poll(() => counter(page), { timeout: 120_000 }).not.toMatch(/^(Showing|Angezeigt): 0 /);
  // Aufräumen (nicht Gegenstand dieser Abnahme): Lauf über „Stop“ anhalten, ohne auf sein Ende zu warten.
  const stop = page.getByRole("region", { name: "AI run" }).getByRole("button", { name: "Stop" });
  if (await stop.isVisible()) await stop.click();
});

// spec: AI-070 [M4]
// acceptance: independent
test("Kontextmenü in Page Titles mit 7 markierten URLs wechselt in AI Suggestions und öffnet den Dialog mit „markierte URLs“", async ({ page }) => {
  await withSuggestFixture(page, async () => {
    await selectTab(page, "Page Titles");
    const grid = page.locator("#data-panel .os-data-grid");
    await expect.poll(() => counter(page), { timeout: 15_000 }).toMatch(/of 1[23]|von 1[23]/);
    await grid.click({ position: { x: 160, y: 32 + 14 } });
    for (let i = 1; i < 7; i++) await page.keyboard.press("Shift+ArrowDown");
    const selected = () => page.evaluate(async () => {
      const path = "/src/features/detail/frame/selection.ts";
      const { useDetailSelection } = await import(/* @vite-ignore */ path);
      return [...(useDetailSelection.getState().selection.urlIds as number[])].sort((a, b) => a - b);
    });
    await expect.poll(selected).toHaveLength(7);
    await grid.click({ position: { x: 160, y: 32 + 14 }, button: "right" });
    const menu = page.getByRole("menu");
    await expect(menu).toBeVisible();
    await menu.getByRole("menuitem", { name: ENTRY }).click();
    const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name: TAB, exact: true });
    await expect(tab).toHaveAttribute("aria-selected", "true");
    const dialog = dialogOf(page);
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("radio", { name: /^Selected URLs/ })).toBeChecked();
    await pick(dialog, "checkbox", "Meta Description", false);
    await expect(dialog.getByRole("checkbox", { name: "Title" })).toBeChecked();
    await expect.poll(() => countText(dialog)).toBe("7 URLs · 7 entries");
    await pick(dialog, "checkbox", "Meta Description");
    await expect.poll(() => countText(dialog)).toBe("7 URLs · 14 entries");
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
  });
});

// spec: AI-070 [M4]
// spec: UI-015
// acceptance: independent
test("Tastatur: Tab-Reihenfolge im Dialog, Escape schließt, Fokus zurück auf der Schaltfläche, Enter öffnet erneut", async ({ page }) => {
  await withSuggestFixture(page, async () => {
    await selectTab(page, TAB);
    const button = region(page).getByRole("button", { name: START });
    await button.click();
    const dialog = dialogOf(page);
    await expect(dialog).toBeVisible();
    await countText(dialog);
    const where = () => page.evaluate(() => {
      const a = document.activeElement as HTMLElement | null;
      const d = document.querySelector("[role='dialog']");
      const label = a?.getAttribute("aria-label") ?? (a?.closest("label")?.textContent ?? a?.textContent ?? "").trim();
      return { inside: !!(a && d?.contains(a)), key: `${a?.tagName}:${(a as HTMLInputElement | null)?.type ?? ""}:${label}` };
    });
    await expect.poll(async () => (await where()).inside, { message: "Fokus im Dialog nach dem Öffnen" }).toBe(true);
    const seen: string[] = [];
    for (let i = 0; i < 14; i++) {
      const w = await where();
      expect(w.inside, `Fokus bleibt im Dialog (Schritt ${i}: ${w.key})`).toBe(true);
      seen.push(w.key);
      await page.keyboard.press("Tab");
    }
    // Reihenfolge ab dem ersten Element (Title), unabhängig davon, wo der Fokus beim Öffnen steht.
    const start = seen.findIndex((k) => /checkbox:.*Title/.test(k));
    expect(start, `Title erreichbar: ${seen.join(" → ")}`).toBeGreaterThanOrEqual(0);
    const cycle = seen.slice(start);
    const pos = (re: RegExp) => cycle.findIndex((k) => re.test(k));
    const order = [pos(/checkbox:.*Title/), pos(/checkbox:.*Meta Description/), pos(/radio:/), pos(/file:/)];
    expect(order.every((p) => p >= 0), `erreichbar: ${seen.join(" → ")}`).toBe(true);
    expect([...order].sort((a, b) => a - b), `Reihenfolge Elemente → Geltungsbereich → Datei: ${seen.join(" → ")}`).toEqual(order);
    expect(seen.some((k) => /BUTTON:.*Cancel/.test(k)) && seen.some((k) => /BUTTON:.*Next/.test(k)), `Abbrechen und Weiter erreichbar: ${seen.join(" → ")}`).toBe(true);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(button).toBeFocused();
    // Mit dem Fokus auf der Schaltfläche öffnet Enter den Dialog erneut; Escape schließt ihn wieder.
    await page.keyboard.press("Enter");
    await expect(dialog).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(button).toBeFocused();
  });
});

// spec: AI-070 [M4]
// spec: UI-126
// acceptance: independent
test("axe: Dialog „Vorschläge erzeugen“ ohne critical/serious in en und de", async ({ page }) => {
  await withSuggestFixture(page, async (invoke) => {
    await selectTab(page, TAB);
    for (const [lang, name] of [["en", START], ["de", "Vorschläge erzeugen…"]] as const) {
      await invoke("settings.set", { patch: { general: { language: lang } } });
      const button = region(page).getByRole("button", { name });
      await expect(button).toBeVisible();
      await button.click();
      const dialog = dialogOf(page);
      await expect(dialog).toBeVisible();
      await countText(dialog);
      const result = await new AxeBuilder({ page }).include("[role='dialog']").options({ resultTypes: ["violations"] }).analyze();
      const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
      expect(findings.map((v) => ({ rule: v.id, nodes: v.nodes.map((n) => n.target) })), lang).toEqual([]);
      const area = await new AxeBuilder({ page }).include(".os-ai-sugg-head").options({ resultTypes: ["violations"] }).analyze();
      expect(area.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => v.id), `${lang} Kopf`).toEqual([]);
      await page.keyboard.press("Escape");
      await expect(dialog).toHaveCount(0);
    }
  });
});
