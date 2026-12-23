// M4-V02 gegen die echte Bridge (08 AI-070, AI-073, AI-026, AI-076): Alt-Text-Vorschläge von „markierte Bilder“ bis zum
// Prüfen mit der Tastatur. Website und KI-Anbieter sind zwei lokale Server dieses Tests; die Bilder sind die erzeugten
// Grafiken aus `tests/fixtures/ai/alt/images/`. Mit `OS_V02_SHOTS=<ordner>` entstehen Bildschirmfotos.
import { createServer, type Server } from "node:http";
import { mkdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, test as base, type Page } from "@playwright/test";
import { startBridge } from "../support/bridge";

const IMAGES = resolve(import.meta.dirname, "../../../../tests/fixtures/ai/alt/images");
const SHOTS = process.env.OS_V02_SHOTS;

const page1 = `<!doctype html><html lang="de"><head><title>Zelte für zwei Personen im großen Vergleich</title></head><body><h1>Zelte</h1>
<figure><img src="/images/zelt.png"><figcaption>Übernachten am See, Zelt</figcaption></figure>
<figure><img src="/images/linie.png" alt=""><figcaption>Zierlinie</figcaption></figure>
<a href="/a/">Rucksäcke</a></body></html>`;
const page2 = `<!doctype html><html lang="de"><head><title>Rucksäcke für Tagestouren und lange Wege</title></head><body><h1>Rucksäcke</h1>
<figure><img src="/images/rucksack.png" alt="rucksack"><figcaption>Für Tagestouren, Rucksack</figcaption></figure>
<figure><img src="/images/zelt.png" alt=""><figcaption>Zelt</figcaption></figure></body></html>`;

function listen(server: Server): Promise<string> {
  return new Promise((done) => server.listen(0, "127.0.0.1", () => done(`http://127.0.0.1:${(server.address() as { port: number }).port}`)));
}

interface World { page: Page; hits: string[]; asked: string[]; invoke<T = unknown>(cmd: string, args?: unknown): Promise<T> }

const test = base.extend<{ world: World }>({
  world: async ({ page }, use) => {
    const hits: string[] = [];
    const asked: string[] = [];
    const site = createServer((req, res) => {
      const path = (req.url ?? "/").split("?")[0]!;
      hits.push(path);
      if (path === "/robots.txt") return void res.writeHead(200, { "content-type": "text/plain" }).end("User-agent: *\nDisallow:\n");
      if (path.startsWith("/images/")) return void res.writeHead(200, { "content-type": "image/png" }).end(readFileSync(join(IMAGES, path.slice(8))));
      if (path !== "/" && path !== "/a/") return void res.writeHead(404).end();
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" }).end(path === "/" ? page1 : page2);
    });
    const ai = createServer((req, res) => {
      let body = "";
      req.on("data", (c) => (body += c));
      req.on("end", () => {
        res.setHeader("content-type", "application/json");
        if (req.method === "GET") return void res.end(JSON.stringify({ object: "list", data: [{ id: "gpt-6-luna", object: "model" }] }));
        asked.push(body);
        const answer = body.includes("Zierlinie") ? { decorative: true, candidates: [] }
          : body.includes("Tagestouren") ? { decorative: false, candidates: ["Roter Rucksack mit dunklen Trageriemen", "Foto von einem Rucksack", "Rucksack mit Vortasche"] }
          : { decorative: false, candidates: ["Grünes Zelt am Seeufer vor zwei Bergen", "Zelt auf einer Wiese am Bergsee", "Aufgebautes Zelt am Wasser"] };
        res.end(JSON.stringify({
          id: "resp_v02", object: "response", status: "completed", model: "gpt-6-luna",
          output: [{ type: "message", role: "assistant", content: [{ type: "output_text", text: JSON.stringify(answer) }] }],
          usage: { input_tokens: 900, output_tokens: 40, total_tokens: 940 },
        }));
      });
    });
    const siteUrl = await listen(site);
    process.env.OPENSPIDER_API_BASE_OPENAI = `${await listen(ai)}/v1`;
    process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-V02-E2E";
    const bridge = await startBridge();
    expect(bridge, "compiled os-app-bridge required").not.toBeNull();
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const invoke = <T,>(cmd: string, args?: unknown) =>
      page.evaluate(async ({ cmd, args }) => {
        const p = "/src/ipc/client.ts";
        const { client } = await import(/* @vite-ignore */ p);
        return client.invoke(cmd, args);
      }, { cmd, args }) as Promise<T>;
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(`/?bridge=${encodeURIComponent(bridge!.url)}`);
    await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
    await invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1 } } });
    const field = page.getByLabel("Start URL", { exact: true });
    await field.fill(`${siteUrl}/`);
    await field.press("Enter");
    await expect(page.getByTestId("crawl-phase")).toHaveText("Completed", { timeout: 60_000 });
    hits.length = 0;
    try {
      await use({ page, hits, asked, invoke });
    } finally {
      await page.goto("about:blank");
      await bridge!.stop();
      for (const s of [site, ai]) { s.closeAllConnections(); s.close(); }
      delete process.env.OPENSPIDER_API_BASE_OPENAI;
      delete process.env.OPENSPIDER_AI_KEY_OPENAI;
    }
    expect(errors).toEqual([]);
  },
});

async function shot(page: Page, name: string) {
  if (!SHOTS) return;
  mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: join(SHOTS, `${name}.png`) });
}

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

async function openTab(page: Page, group: string, name: string) {
  await page.locator(`.u34-nav [data-group="${group}"] .u34-nav-button`).click();
  const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name, exact: true });
  await tab.click();
  await expect(tab).toHaveAttribute("aria-selected", "true");
}

async function chooseFilter(page: Page, name: string) {
  await page.locator("#data-panel").getByRole("button", { name: "Filter", exact: true }).click();
  await page.getByRole("option", { name: new RegExp(`^${name}`) }).first().click();
}

// spec: AI-070
// spec: AI-073
// spec: AI-012
// spec: AI-018
// spec: AI-026
// spec: AI-076
test("Alt-Texte: Dialog, Datenfluss, Voranschlag, Lauf, Bild anzeigen und Prüfen mit der Tastatur", async ({ world }) => {
  test.setTimeout(180_000);
  const { page, hits, asked } = world;
  await openTab(page, "custom", "AI Suggestions");
  await page.getByRole("button", { name: "Generate suggestions…" }).click();
  const dialog = page.getByRole("dialog", { name: "Generate suggestions" });
  await expect(dialog.getByRole("checkbox", { name: "Title" })).toBeChecked();
  await dialog.getByText("Title", { exact: true }).click();
  await dialog.getByText("Alt text", { exact: true }).click();
  await expect(dialog.getByRole("status").filter({ hasText: "2 images · 2 entries" })).toBeVisible({ timeout: 20_000 });
  await axe(page, "[role='dialog']");
  await language(page, "de");
  await shot(page, "1-dialog");
  await language(page, "en");
  await dialog.getByRole("button", { name: "Next" }).click();

  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  await expect(consent).toBeVisible({ timeout: 20_000 });
  await language(page, "de");
  await shot(page, "2-datenfluss");
  await language(page, "en");
  await consent.getByRole("button", { name: "Confirm" }).click();
  const estimate = page.getByRole("dialog", { name: "Cost estimate" });
  await expect(estimate.locator('tr[data-task="suggest-alt"]')).toBeVisible({ timeout: 20_000 });
  await language(page, "de");
  await shot(page, "3-voranschlag");
  await language(page, "en");
  expect(hits, "vor dem Start kein Abruf").toEqual([]);
  await estimate.getByRole("button", { name: "Start" }).click();
  await expect.poll(() => asked.length, { timeout: 60_000 }).toBe(2);
  await expect.poll(async () => (await world.invoke<{ running: boolean }>("ai.runStatus")).running, { timeout: 30_000 }).toBe(false);
  expect(hits.filter((h) => h.startsWith("/images/")).sort()).toEqual(["/images/linie.png", "/images/zelt.png"]);
  hits.length = 0;

  // Filter „Alt Text“; Zeilen nach Adresse: linie.png, zelt.png.
  const panel = page.locator("aside.os-ai-sugg");
  const grid = page.locator("#data-panel .os-data-grid");
  await chooseFilter(page, "Alt Text");
  await expect(page.locator("#data-panel").getByRole("gridcell", { name: /zelt\.png$/ })).toBeAttached({ timeout: 20_000 });
  await grid.click({ position: { x: 160, y: 46 } });
  await expect(panel.locator(".os-ai-sugg-address")).toContainText("linie.png", { timeout: 20_000 });
  await expect(panel.getByTestId("ai-sugg-decorative")).toBeVisible();
  await expect(panel.getByText('Candidate 1: leave empty (alt="")')).toBeVisible();
  await axe(page, "aside.os-ai-sugg");
  await language(page, "de");
  await shot(page, "4-dekorativ");
  await language(page, "en");
  await page.keyboard.press("ArrowDown");
  await expect(panel.locator(".os-ai-sugg-address")).toContainText("zelt.png");
  await expect(panel.getByTestId("ai-sugg-pages")).toHaveText("2 pages");
  expect(hits, "Prüfansicht ohne Abruf").toEqual([]);

  const show = panel.getByRole("button", { name: "Show image" });
  await show.focus();
  await page.keyboard.press("Enter");
  await expect(panel.getByRole("img", { name: "The selected image" })).toBeVisible({ timeout: 20_000 });
  expect(hits.filter((h) => h.startsWith("/images/"))).toEqual(["/images/zelt.png"]);
  await axe(page, "aside.os-ai-sugg");
  await language(page, "de");
  await shot(page, "5-pruefbereich-bild");
  await language(page, "en");

  // Ohne Maus: zweiten Kandidaten wählen, bearbeiten, übernehmen, zurücksetzen, ablehnen.
  await panel.getByRole("radio").first().focus();
  await page.keyboard.press("ArrowDown");
  await expect(panel.getByRole("radio").nth(1)).toBeChecked();
  await panel.getByRole("button", { name: "Edit" }).focus();
  await page.keyboard.press("Enter");
  const edit = panel.getByRole("textbox", { name: "Edited text" });
  await expect(edit).toBeFocused();
  await edit.fill("Foto von einem Zelt");
  await expect(panel.getByTestId("ai-sugg-live")).toContainText("starts with “foto von”");
  await edit.fill("Grünes Zelt am Bergsee");
  await expect(panel.getByTestId("ai-sugg-live")).toHaveAttribute("data-valid", "true");
  await language(page, "de");
  await shot(page, "6-bearbeiten");
  await language(page, "en");
  await panel.getByRole("button", { name: "Accept edited" }).focus();
  await page.keyboard.press("Enter");
  await expect(panel.getByTestId("ai-sugg-review")).toHaveText("Edited");
  await expect.poll(() => panel.evaluate((el) => el.contains(document.activeElement))).toBe(true);
  await panel.getByRole("button", { name: "Reset" }).focus();
  await page.keyboard.press("Enter");
  await expect(panel.getByTestId("ai-sugg-review")).toHaveText("Open");
  await panel.getByRole("button", { name: "Reject" }).focus();
  await page.keyboard.press("Enter");
  await expect(panel.getByTestId("ai-sugg-review")).toHaveText("Rejected");

  // Die Spalten der Alt-Texte stehen rechts von denen für Title, Meta Description und H1; die Tabelle zeichnet nur den sichtbaren Teil.
  const suggestion = page.locator("#data-panel").getByRole("columnheader", { name: "Alt Text Suggestion 1", exact: true });
  await grid.hover({ position: { x: 160, y: 46 } });
  await expect.poll(async () => {
    if (await suggestion.count()) return true;
    await page.mouse.wheel(300, 0);
    return false;
  }, { timeout: 30_000, intervals: [100] }).toBe(true);
  await language(page, "de");
  await shot(page, "7-tab-vorschlaege");
  await language(page, "en");

  await openTab(page, "content", "Images");
  await chooseFilter(page, "AI Alt Text Suggestions");
  await expect(page.locator("#data-panel").getByRole("gridcell", { name: /zelt\.png$/ })).toBeAttached({ timeout: 20_000 });
  await language(page, "de");
  await shot(page, "8-tab-bilder");
  await language(page, "en");
});
