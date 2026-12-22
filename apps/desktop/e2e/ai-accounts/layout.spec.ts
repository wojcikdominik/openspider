// Nutzer-Abnahme 1.1 (A4-01 bis A4-06, A4-10, A4-13): Anordnung der KI-Einstellungen im Einstellungsfenster, der Tabelle
// „Modellwahl je Aufgabe“ auf der Konfigurationsseite KI, der Kopfzeile des Bereichs „KI-Vorschläge prüfen“, der Filter des
// KI-Protokolls und der Tabellen im Bereich „KI-Suche“, geometrisch geprüft (`boundingBox`, Überlauf am Element), in der Sprache
// der Abnahme (de). Crawl-Dateien der KI-Fixtures (`tests/fixtures/ai/suggest|log/e2e`) werden als Kopie geöffnet. Kein echter Anbieter: OpenAI und OpenRouter zeigen auf einen lokalen Stub mit den Fixtures aus `tests/fixtures/ai/accounts`
// (Loopback, wie `accounts.spec.ts`); Schlüssel nur erfunden. Keine Zeitbudgets, keine Bildvergleiche.
import { copyFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import type { Locator, Page } from "@playwright/test";
import { expect, test, type Alpha } from "../alpha/fixture";

const KEY = "sk-TEST-A11-LAYOUT";
const fixture = (name: string) => readFileSync(new URL(`../../../../tests/fixtures/ai/accounts/${name}`, import.meta.url), "utf8");
const ENV = ["ANTHROPIC", "OPENAI", "OPENROUTER"] as const;

let stub: Server;
// Kopien der Crawl-Dateien. Gelöscht wird erst in `afterAll`: Im Test hält die Bridge der Fixture die Datei noch offen,
// unter Windows scheitert das Löschen dann mit EBUSY (CI int/a11-1207, Lauf 47809366619).
const copies: string[] = [];

test.beforeAll(async () => {
  stub = createServer((req, res) => {
    const path = (req.url ?? "").split("?")[0] ?? "";
    const json = (status: number, body: string) => {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(body);
    };
    switch (path) {
      case "/anthropic/v1/models":
        return json(200, fixture("anthropic-models.json"));
      case "/openai/v1/models":
        return json(200, fixture("openai-models.json"));
      case "/openrouter/api/v1/models":
        return json(200, fixture("openrouter-models.json"));
      case "/openrouter/api/v1/key":
        return json(200, fixture("openrouter-key-periodic.json"));
      default:
        return json(404, JSON.stringify({ error: { message: "not found" } }));
    }
  });
  await new Promise<void>((ok) => stub.listen(0, "127.0.0.1", ok));
  const base = `http://127.0.0.1:${(stub.address() as AddressInfo).port}`;
  process.env.OPENSPIDER_API_BASE_ANTHROPIC = `${base}/anthropic`;
  process.env.OPENSPIDER_API_BASE_OPENAI = `${base}/openai/v1`;
  process.env.OPENSPIDER_API_BASE_OPENROUTER = `${base}/openrouter/api/v1`;
  for (const p of ENV) delete process.env[`OPENSPIDER_AI_KEY_${p}`];
});

test.afterAll(async () => {
  for (const p of ENV) delete process.env[`OPENSPIDER_API_BASE_${p}`];
  await new Promise<void>((ok) => stub.close(() => ok()));
  for (const dir of copies.splice(0)) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function setPreview(alpha: Alpha, on: boolean) {
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: on } } });
}

async function box(locator: Locator) {
  await expect(locator).toBeVisible();
  const b = await locator.boundingBox();
  expect(b, String(locator)).not.toBeNull();
  return b!;
}

const middle = (b: { y: number; height: number }) => b.y + b.height / 2;

/** Inhalt passt in das Element (kein Umbruch über die feste Höhe, nichts ragt seitlich heraus). */
async function fits(locator: Locator, what: string) {
  const m = await locator.evaluate((el) => ({ sh: el.scrollHeight, ch: el.clientHeight, sw: el.scrollWidth, cw: el.clientWidth }));
  expect.soft(m.sh, `${what}: scrollHeight <= clientHeight`).toBeLessThanOrEqual(m.ch);
  expect.soft(m.sw, `${what}: scrollWidth <= clientWidth`).toBeLessThanOrEqual(m.cw);
}

/** Schaltfläche steht auf Höhe des Eingabefelds (Mitte ± 2 px) und rechts daneben. */
async function besideInput(input: Locator, button: Locator, what: string) {
  const i = await box(input);
  const b = await box(button);
  expect.soft(Math.abs(middle(b) - middle(i)), `${what}: Mitte Schaltfläche − Mitte Eingabefeld`).toBeLessThanOrEqual(2);
  expect.soft(b.x, `${what}: Schaltfläche rechts vom Eingabefeld`).toBeGreaterThanOrEqual(i.x + i.width);
}

async function openAiSettings(alpha: Alpha) {
  await alpha.open();
  await setPreview(alpha, true);
  const settings = await alpha.openSettings();
  await language(settings, "de");
  await settings.getByRole("tab", { name: "KI", exact: true }).click();
  const area = settings.locator("[data-ai-area='settings']");
  await expect(area).toBeVisible();
  return { settings, area };
}

// spec: UI-004 [M4]
// spec: AI-011 [M4]
// A4-04: waagerechte Reiterzeile; A4-01: „Übernehmen“ auf Höhe des Eingabefelds, Felder unter „Erweitert“ gleich breit.
test("Einstellungen KI: Reiter in einer Zeile, Übernehmen neben dem Eingabefeld, gleich breite Felder unter Erweitert", async ({ alpha }) => {
  const { settings, area } = await openAiSettings(alpha);
  const tabs = area.getByRole("tab");
  await expect(tabs).toHaveText(["Kosten und Datenschutz", "KI-Datenfluss", "Erweitert", "Konten"]);
  const tabBoxes = await Promise.all([0, 1, 2, 3].map((i) => box(tabs.nth(i))));
  for (const b of tabBoxes) expect.soft(Math.abs(b.y - tabBoxes[0].y), "Reiter liegen auf einer Zeile").toBeLessThanOrEqual(1);
  for (let i = 1; i < tabBoxes.length; i++) expect.soft(tabBoxes[i].x, "Reiter stehen nebeneinander").toBeGreaterThan(tabBoxes[i - 1].x);

  const threshold = area.locator('[data-setting-anchor="ai_app.confirmation_threshold"]');
  await besideInput(threshold.getByRole("textbox"), threshold.getByRole("button", { name: "Übernehmen" }), "Schwelle");
  await fits(threshold.getByRole("button", { name: "Übernehmen" }), "Übernehmen (Schwelle)");
  const hint = await box(threshold.locator(".os-hint"));
  const input = await box(threshold.getByRole("textbox"));
  expect.soft(hint.y, "Hinweis unter dem Eingabefeld").toBeGreaterThanOrEqual(input.y + input.height);

  await area.getByRole("tab", { name: "Erweitert" }).click();
  const rows = area.locator("[data-ai-advanced-row]");
  await expect(rows).toHaveCount(5);
  const widths: number[] = [];
  for (let i = 0; i < 5; i++) {
    const row = rows.nth(i);
    const field = row.getByRole("textbox");
    await besideInput(field, row.getByRole("button", { name: "Übernehmen" }), `Erweitert Zeile ${i}`);
    widths.push((await box(field)).width);
  }
  expect.soft(Math.max(...widths) - Math.min(...widths), `Breiten ${widths.join(", ")}`).toBeLessThanOrEqual(1);
  // Klick erreicht die Schaltfläche (das Feld überdeckt ihre Zelle nicht): ungültiger Wert → Fehler unter dem Feld.
  const ollama = rows.and(settings.locator('[data-provider="ollama"]'));
  await ollama.getByRole("textbox").fill("0");
  await ollama.getByRole("button", { name: "Übernehmen" }).click();
  await expect(ollama.locator(".os-error")).toBeVisible();
  await besideInput(ollama.getByRole("textbox"), ollama.getByRole("button", { name: "Übernehmen" }), "Erweitert mit Fehler");
});

// spec: AI-005 [M4]
// spec: UI-004 [M4]
// A4-03: Status unter dem Anbieternamen (ohne vorher den Dialog „API-Zugriff“ zu öffnen); A4-02: „Schlüssel speichern“ einzeilig.
test("Einstellungen KI › Konten: Status unter dem Namen, Schlüssel speichern einzeilig neben dem Schlüsselfeld", async ({ alpha }) => {
  const { area } = await openAiSettings(alpha);
  await area.getByRole("tab", { name: "Konten", exact: true }).click();
  const accounts = area.locator("[data-ai-accounts]");
  const providers = accounts.getByRole("tab");
  await expect(providers).toHaveCount(5);
  for (const p of ["anthropic", "openai", "openrouter", "ollama", "gemini"]) {
    const status = accounts.getByTestId(`ai-account-entry-${p}`);
    const name = status.locator("xpath=preceding-sibling::*[1]");
    await expect(status).toHaveText("Nicht verbunden");
    const n = await box(name);
    const s = await box(status);
    expect.soft(s.y, `${p}: Status unter dem Namen`).toBeGreaterThanOrEqual(n.y + n.height - 1);
  }
  const provBoxes = await Promise.all([0, 1, 2, 3, 4].map((i) => box(providers.nth(i))));
  for (let i = 1; i < 5; i++) expect.soft(provBoxes[i].y, "Anbieterliste bleibt senkrecht").toBeGreaterThan(provBoxes[i - 1].y);

  const save = accounts.getByRole("button", { name: "Schlüssel speichern" });
  const b = await box(save);
  expect.soft(Math.abs(b.height - 28), "Schlüssel speichern: 28 px hoch").toBeLessThanOrEqual(0.5);
  await fits(save, "Schlüssel speichern");
  await besideInput(accounts.getByLabel("API-Schlüssel Anthropic"), save, "Schlüssel");
  // A4-10 (2): mit hinterlegtem Schlüssel heißt die Schaltfläche „Schlüssel ändern“ – ebenso einzeilig.
  await accounts.getByLabel("API-Schlüssel Anthropic").fill(KEY);
  await save.click();
  const change = accounts.getByRole("button", { name: "Schlüssel ändern" });
  await expect(change).toBeVisible();
  expect.soft(Math.abs((await box(change)).height - 28), "Schlüssel ändern: 28 px hoch").toBeLessThanOrEqual(0.5);
  await fits(change, "Schlüssel ändern");
  await besideInput(accounts.getByLabel("API-Schlüssel Anthropic"), change, "Schlüssel ändern");

  await accounts.getByRole("tab", { name: /Ollama/ }).click();
  const server = accounts.locator("[data-ai-server-url]");
  await besideInput(server.getByRole("textbox"), server.getByRole("button", { name: "Übernehmen" }), "Server-URL");
});

// spec: AI-011 [M4]
// spec: AI-010 [M4]
// spec: UI-004 [M4]
// A4-05: Auswahlfelder einzeilig in fester Höhe, „Modelle für … durchsuchen“ einzeilig ohne Überlappung, letzte Spalte über
// waagerechtes Rollen des Bereichs erreichbar – bei 1 030 × 700 wie in der Abnahme, mit zwei verbundenen Anbietern.
test("Konfigurationsseite KI bei 1030 × 700: Modellwahl je Aufgabe ohne Überlauf und Überlagerung, letzte Spalte erreichbar", async ({ alpha }) => {
  const { page } = alpha;
  await page.setViewportSize({ width: 1030, height: 700 });
  await alpha.open();
  await setPreview(alpha, true);
  await language(page, "de");
  for (const provider of ["openai", "openrouter"]) {
    await alpha.invoke("ai.accountsTest", { action: "saveKey", provider, key: KEY, remember: true });
    await alpha.invoke("ai.accountsTest", { action: "connect", provider });
    await expect.poll(async () => {
      const v = await alpha.invoke<{ accounts: { provider: string; state: string }[] }>("ai.accountsList");
      return v.accounts.find((a) => a.provider === provider)?.state;
    }, { timeout: 15_000 }).toBe("connected");
  }
  await page.evaluate(async () => {
    const path = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ path)).openConfig({ anchor: "ai.tasks" });
  });
  const section = page.locator("[data-ai-tasks]");
  await expect(section).toBeVisible();
  const rows = section.locator("tbody > tr");
  await expect(rows.first()).toBeVisible();
  const count = await rows.count();
  expect(count).toBeGreaterThan(0);
  const region = section.getByRole("region", { name: "Modellwahl je Aufgabe" });
  for (let r = 0; r < count; r++) {
    const row = rows.nth(r);
    const task = (await row.getAttribute("data-task")) ?? String(r);
    const selects = row.locator(".os-select-button");
    const n = await selects.count();
    expect(n, `${task}: Auswahlfelder`).toBeGreaterThan(0);
    for (let i = 0; i < n; i++) {
      const sb = await box(selects.nth(i));
      expect.soft(Math.abs(sb.height - 28), `${task}: Auswahlfeld ${i} 28 px hoch`).toBeLessThanOrEqual(0.5);
      await fits(selects.nth(i), `${task}: Auswahlfeld ${i}`);
    }
    const open = row.locator(`[data-ai-picker-open="${task}"]`);
    await fits(open, `${task}: Modelle durchsuchen`);
    const o = await box(open);
    const model = await box(selects.first());
    const apart = o.y >= model.y + model.height || o.y + o.height <= model.y || o.x >= model.x + model.width || o.x + o.width <= model.x;
    expect.soft(apart, `${task}: „Modelle durchsuchen“ überlappt das Auswahlfeld nicht`).toBe(true);
    const label = await box(row.locator(".os-select .os-label").first());
    expect.soft(model.y, `${task}: Auswahlfeld unter seiner Beschriftung`).toBeGreaterThanOrEqual(label.y + label.height - 1);
  }
  // A4-06: Die Fixtures liefern vier nicht zuweisbare Modelle je Aufgabe; eingeklappt bleibt jede Zeile niedrig, aufgeklappt
  // steht die Liste in einem höhenbegrenzten, per Tastatur erreichbaren Bereich.
  for (let r = 0; r < count; r++) {
    const row = rows.nth(r);
    await expect.soft(row.locator("[data-ai-unassignable]")).toBeHidden();
    expect.soft((await box(row)).height, `${(await row.getAttribute("data-task")) ?? r}: Zeilenhöhe eingeklappt`).toBeLessThanOrEqual(300);
  }
  const first = rows.first().locator("details[data-ai-unassignable-count]");
  await first.locator("summary").click();
  const list = first.getByRole("region");
  await expect(list.locator("[data-ai-unassignable]")).toContainText("fx/plain-1");
  expect.soft((await box(list)).height, "aufgeklappte Liste höhenbegrenzt").toBeLessThanOrEqual(160);
  await list.focus();
  await expect(list).toBeFocused();
  await first.locator("summary").click();
  await expect(list).toBeHidden();
  // Letzte Spalte: Bereich ragt nicht aus dem Fenster, „Auf Standard zurücksetzen“ ist nach dem Rollen im Bereich sichtbar.
  const area = await box(region);
  expect.soft(area.x + area.width, "Bereich bleibt im Fenster").toBeLessThanOrEqual(1030);
  await region.evaluate((el) => { el.scrollLeft = el.scrollWidth; });
  const reset = rows.first().getByRole("button", { name: "Auf Standard zurücksetzen" });
  await fits(reset, "Auf Standard zurücksetzen");
  const rb = await box(reset);
  expect.soft(rb.x, "letzte Spalte links im Bereich").toBeGreaterThanOrEqual(area.x - 1);
  expect.soft(rb.x + rb.width, "letzte Spalte rechts im Bereich").toBeLessThanOrEqual(area.x + area.width + 1);
});

/** Öffnet eine Kopie einer Crawl-Datei aus `tests/fixtures/ai/<name>/e2e/` in der Alpha-Bridge. */
async function openCrawlCopy(alpha: Alpha, name: string): Promise<string> {
  const dir = mkdtempSync(join(tmpdir(), "os-a11-layout-"));
  copies.push(dir);
  const path = join(dir, `${name}.ospider`);
  copyFileSync(resolve(import.meta.dirname, `../../../../tests/fixtures/ai/${name}/e2e/${name}.ospider`), path);
  await alpha.invoke("crawl.open", { kind: "path", path });
  return dir;
}

async function previewOn(alpha: Alpha) {
  await setPreview(alpha, true);
  await expect.poll(() => alpha.page.evaluate(async () => {
    const p = "/src/state/prefs.ts";
    const prefs = await import(/* @vite-ignore */ p);
    return prefs.usePrefs.getState().dto?.aiApp?.previewEnabled === true;
  })).toBe(true);
}

// spec: AI-076 [M4]
// spec: UI-004 [M4]
// A4-10 (1): „Vorschläge erzeugen…“ und „Einklappen“ im Kopf des Bereichs „KI-Vorschläge prüfen“ einzeilig, im Bereich.
test("KI-Vorschläge: Schaltflächen im Kopf des Prüfbereichs einzeilig und innerhalb des Bereichs", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await openCrawlCopy(alpha, "suggest");
  try {
    await previewOn(alpha);
    await language(page, "de");
    await page.locator('.u34-nav [data-group="custom"] .u34-nav-button').click();
    const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name: "KI-Vorschläge", exact: true });
    await tab.click();
    await expect(tab).toHaveAttribute("aria-selected", "true");
    const aside = page.getByRole("complementary", { name: "KI-Vorschläge prüfen" });
    const area = await box(aside);
    for (const button of [aside.locator('[data-ai-suggest="start"]'), aside.getByRole("button", { name: "Einklappen" })]) {
      const b = await box(button);
      expect.soft(Math.abs(b.height - 28), `${String(button)}: 28 px hoch`).toBeLessThanOrEqual(0.5);
      await fits(button, String(button));
      expect.soft(b.x + b.width, `${String(button)}: rechts im Bereich`).toBeLessThanOrEqual(area.x + area.width + 1);
    }
  } finally {
    await page.goto("about:blank");
  }
});

// spec: AI-014 [M4]
// spec: UI-004 [M4]
// A4-10 (4): „Filter zurücksetzen“ steht auf Höhe des Felds „Bis“ (nicht neben dessen Hinweis), alle Filter auf einer Höhe.
test("KI-Protokoll: Filter und „Filter zurücksetzen“ auf einer Höhe, Schaltfläche einzeilig", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await openCrawlCopy(alpha, "log");
  try {
    await previewOn(alpha);
    await language(page, "de");
    expect(await page.evaluate(async () => {
      const p = "/src/ui/actions.ts";
      const { runAction } = await import(/* @vite-ignore */ p);
      return runAction("ai.log.open", { source: "menu" }) as boolean;
    })).toBe(true);
    const dialog = page.getByRole("dialog", { name: "KI-Protokoll" });
    await expect(dialog.locator("tr[data-ai-log-row]")).toHaveCount(6, { timeout: 15_000 });
    const filters = dialog.locator("[data-ai-log-filters]");
    const to = filters.getByRole("textbox", { name: /^Bis/ });
    const reset = filters.getByRole("button", { name: "Filter zurücksetzen" });
    await fits(reset, "Filter zurücksetzen");
    await besideInput(to, reset, "Filter zurücksetzen");
    // Beschriftungen oben bündig: „Bis“ und die Auswahlfelder beginnen in ihrer Zeile auf derselben Höhe wie „Von“.
    const from = await box(filters.getByRole("textbox", { name: /^Von/ }));
    const select = await box(filters.locator(".os-select-button").first());
    if (Math.abs(select.y - from.y) < from.height) expect.soft(Math.abs(middle(select) - middle(from)), "Auswahlfeld und „Von“ auf einer Höhe").toBeLessThanOrEqual(2);
  } finally {
    await page.goto("about:blank");
  }
});

// spec: AI-121 [M4]
// spec: UI-004 [M4]
// A4-13: Tabelle „Zugriff der KI-Crawler“ nach der Crawl-Analyse: Köpfe einzeilig, keine Zelle schmaler als ihr längstes Wort,
// letzte Spalte über waagerechtes Rollen des (per Tastatur erreichbaren) Bereichs sichtbar.
test("KI-Suche: Zugriff der KI-Crawler mit einzeiligen Köpfen, letzte Spalte durch Rollen erreichbar", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  await alpha.open();
  await previewOn(alpha);
  await alpha.startFromHeader();
  await alpha.waitCompleted();
  await expect.poll(async () => (await alpha.invoke<{ id: string }[]>("catalog.tabs")).some((t) => t.id === "AI Search")).toBe(true);
  await alpha.selectTab("AI Search");
  await language(page, "de");
  const aside = page.getByRole("complementary", { name: "Prüfungen der KI-Suche" });
  const table = aside.getByRole("table", { name: "Zugriff der KI-Crawler" });
  await expect(table).toBeVisible({ timeout: 30_000 });
  const heads = table.locator("thead th");
  await expect(heads).toHaveCount(11);
  const first = await box(heads.first());
  for (let i = 0; i < 11; i++) {
    const h = heads.nth(i);
    const hb = await box(h);
    expect.soft(hb.height, `Kopf ${i} höchstens so hoch wie der erste`).toBeLessThanOrEqual(first.height + 1);
    const lines = await h.evaluate((el) => {
      const r = document.createRange();
      r.selectNodeContents(el);
      return new Set([...r.getClientRects()].map((c) => Math.round(c.top))).size;
    });
    expect.soft(lines, `Kopf ${i} einzeilig`).toBe(1);
  }
  const scroll = table.locator("xpath=..");
  await scroll.focus();
  await expect(scroll).toBeFocused();
  const area = await box(scroll);
  expect.soft(area.x + area.width, "Bereich bleibt im Bereich KI-Suche").toBeLessThanOrEqual((await box(aside)).x + (await box(aside)).width + 1);
  await scroll.evaluate((el) => { el.scrollLeft = el.scrollWidth; });
  const last = await box(heads.last());
  expect.soft(last.x, "letzte Spalte links im Bereich").toBeGreaterThanOrEqual(area.x - 1);
  expect.soft(last.x + last.width, "letzte Spalte rechts im Bereich").toBeLessThanOrEqual(area.x + area.width + 1);
});
