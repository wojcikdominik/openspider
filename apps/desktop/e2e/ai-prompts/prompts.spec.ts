// M4-P02b gegen die echte Bridge (04 INTEG-162 bis -174): Prompt anlegen, prüfen und speichern, ausführen, Ergebnisse im Tab „AI“,
// Fehlgeschlagene neu anfordern. Website und KI-Anbieter sind zwei lokale Server dieses Tests, kein Request verlässt den Rechner.
// Mit `OS_P02B_SHOTS=<ordner>` entstehen Bildschirmfotos.
import { createServer, type Server } from "node:http";
import { mkdirSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test, type Alpha } from "../alpha/fixture";

const SHOTS = process.env.OS_P02B_SHOTS;
const ANSWER = "Deutsch\n<img src=x onerror=\"window.__xss=1\"><b>fett</b>";

let provider: Server;
let site: Server;
let siteUrl = "";
const asked: string[] = [];

const listen = (server: Server) => new Promise<string>((ok) => server.listen(0, "127.0.0.1", () => ok(`http://127.0.0.1:${(server.address() as AddressInfo).port}`)));
const html = (title: string, body: string) => `<!doctype html><html lang="de"><head><title>${title}</title></head><body><nav><a href="/">Start</a> <a href="/zelt">Zelt</a> <a href="/leer">Leer</a></nav><main>${body}</main></body></html>`;
const PAGES: Record<string, string> = {
  "/": html("Start", "<h1>Start</h1><p>Ausrüstung für draußen.</p>"),
  "/zelt": html("Zelt", "<h1>Zelt</h1><p>Ein leichtes Zelt.</p>"),
  "/leer": html("Leer", ""),
};

test.beforeAll(async () => {
  site = createServer((req, res) => {
    const page = PAGES[(req.url ?? "/").split("?")[0]!];
    if (page) res.writeHead(200, { "content-type": "text/html; charset=utf-8" }).end(page);
    else res.writeHead(404).end();
  });
  // Die erste Anfrage zu „Zelt“ scheitert endgültig, jede weitere gelingt.
  let failed = false;
  provider = createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      res.setHeader("content-type", "application/json");
      if (req.method === "GET") return void res.end(JSON.stringify({ object: "list", data: [{ id: "gpt-6-luna", object: "model" }] }));
      asked.push(body);
      if (body.includes("leichtes Zelt") && !failed) {
        failed = true;
        res.statusCode = 400;
        return void res.end(JSON.stringify({ error: { message: "context length exceeded", type: "invalid_request_error", code: "context_length_exceeded" } }));
      }
      res.end(JSON.stringify({
        id: "resp_p02b", object: "response", status: "completed", model: "gpt-6-luna",
        output: [{ type: "message", role: "assistant", content: [{ type: "output_text", text: ANSWER }] }],
        usage: { input_tokens: 50, output_tokens: 5, total_tokens: 55 },
      }));
    });
  });
  siteUrl = await listen(site);
  process.env.OPENSPIDER_API_BASE_OPENAI = `${await listen(provider)}/v1`;
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-P02B-E2E";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  for (const s of [site, provider]) { s.closeAllConnections(); s.close(); }
});

/** Ohne Befund; im gemeinsamen Kostenvoranschlag wie in dessen eigenen Tests ohne schwere Befunde. */
async function axe(page: Page, scope: string, impacts?: string[]) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const found = result.violations.filter((v) => !impacts || impacts.includes(v.impact ?? ""));
  expect(found.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`), scope).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function theme(alpha: Alpha, value: "light" | "dark") {
  await alpha.invoke("settings.set", { patch: { appearance: { theme: value } } });
  await expect(alpha.page.locator("html")).toHaveAttribute("data-theme", value);
}

async function shot(page: Page, name: string) {
  if (!SHOTS) return;
  mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: join(SHOTS, `${name}.png`) });
}

const PROFILE = { ai: { enabled: true, auto_run: false }, extraction: { store_html: true } };

async function crawled(alpha: Alpha, profile: Record<string, Record<string, unknown>>) {
  await alpha.page.setViewportSize({ width: 1440, height: 900 });
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1 } } });
  await alpha.useProfile("p02b", profile);
  await alpha.startFromHeader(`${siteUrl}/`);
  await alpha.waitCompleted();
}

// spec: INTEG-162
// spec: INTEG-164
// spec: INTEG-172
// spec: INTEG-173
// spec: INTEG-174
// spec: AI-012
// spec: AI-018
test("Prompt anlegen, ausführen, Antworten im Tab AI lesen und Fehlgeschlagene neu anfordern; axe de/en", async ({ alpha }) => {
  test.setTimeout(180_000);
  const { page } = alpha;
  await crawled(alpha, PROFILE);
  await alpha.selectTab("AI");
  const panel = page.getByRole("complementary", { name: "AI prompts" });
  await panel.getByRole("button", { name: "Create prompt …" }).click();

  // Anlegen: der neue Prompt ist aufgeklappt, der Fokus steht im Namen; der Rest geht mit der Tastatur.
  const config = page.locator('[data-page-id="ai-prompts"].os-cfg-page');
  await config.getByRole("button", { name: "Add prompt" }).click();
  await expect(config.getByRole("textbox", { name: "Name", exact: true })).toBeFocused();
  await page.keyboard.type("Sprache");
  await config.getByRole("combobox", { name: "Model" }).fill("gpt-6-luna");
  const text = config.getByRole("textbox", { name: "Prompt", exact: true });
  await text.fill("Sprache von {{foo}}");
  await expect(config.getByText("Unknown placeholder: {{foo}}")).toBeVisible();
  await expect(config.getByText("Does not run")).toBeVisible();
  await text.fill("Sprache von ");
  await config.getByRole("button", { name: /Insert placeholder/ }).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("option", { name: "{{title}}" }).click();
  await expect(text).toHaveValue("Sprache von {{title}}");
  await expect(config.getByText("Does not run")).toHaveCount(0);
  await axe(page, ".os-config-dialog");
  await language(page, "de");
  await axe(page, ".os-config-dialog");
  await shot(page, "01-konfiguration-hell-de");
  await language(page, "en");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await expect(page.locator(".os-config-dialog")).toHaveCount(0);

  // Der Tab zeigt Spalten und Filter des neuen Prompts ohne Neustart.
  await expect(panel.getByRole("button", { name: "Sprache" })).toBeVisible();
  const columns = () => page.evaluate(async () => {
    const path = "/src/state/columns.ts";
    const { useColumns } = await import(/* @vite-ignore */ path);
    return (useColumns.getState().byTab.AI ?? []).filter((c: { visible: boolean }) => c.visible).map((c: { key: string }) => c.key) as string[];
  });
  await expect.poll(columns).toEqual(expect.arrayContaining(["Sprache", "Sprache Status"]));

  // Ohne „Bestätigen“ und „Starten“ geht nichts hinaus.
  await panel.getByRole("button", { name: "Run prompts" }).click();
  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  await expect(consent).toBeVisible();
  await consent.getByRole("button", { name: "Confirm" }).click();
  const estimate = page.getByRole("dialog", { name: "Cost estimate" });
  await expect(estimate.getByRole("cell", { name: "Sprache", exact: true })).toBeVisible();
  await axe(page, "[role='dialog']", ["critical", "serious"]);
  await language(page, "de");
  await shot(page, "02-voranschlag-hell-de");
  await language(page, "en");
  expect(asked).toEqual([]);
  await estimate.getByRole("button", { name: "Start" }).click();
  await expect(panel.getByText("1 done · 1 failed · 1 skipped")).toBeVisible({ timeout: 30_000 });
  expect(asked).toHaveLength(2);

  // Antworten stehen als Text in Tabelle und Bereich.
  await panel.getByRole("button", { name: "Sprache" }).click();
  await expect.poll(() => alpha.counter()).toMatch(/^Showing: 2 of /);
  await alpha.settledGrid();
  const grid = page.locator("#data-panel .os-data-grid");
  await grid.click({ position: { x: 160, y: 46 } });
  const answers = panel.getByRole("region", { name: "Answers for the selected URL" });
  await expect(answers.locator(".os-ai-prompts-answer")).toHaveText(ANSWER);
  expect(await page.evaluate(() => [(window as unknown as { __xss?: number }).__xss, document.querySelectorAll("article img").length])).toEqual([undefined, 0]);
  await axe(page, ".os-ai-prompts-host");
  await language(page, "de");
  await axe(page, ".os-ai-prompts-host");
  await shot(page, "03-tab-hell-de");
  await theme(alpha, "dark");
  await axe(page, ".os-ai-prompts-host");
  await shot(page, "04-tab-dunkel-de");
  await theme(alpha, "light");
  await language(page, "en");
  await shot(page, "05-tab-hell-en");

  // INTEG-172: nur die fehlgeschlagene Seite wird neu angefragt.
  await grid.click({ position: { x: 160, y: 46 } });
  await page.keyboard.press("Shift+F10");
  // Mit der Tastatur: Das lange Menü rollt in Chromium unter einem Mausklick weg.
  await page.getByRole("menuitem", { name: "AI → Request failed ones again" }).focus();
  await page.keyboard.press("Enter");
  await expect(estimate).toBeVisible();
  await estimate.getByRole("button", { name: "Start" }).click();
  await expect(panel.getByText("2 done · 1 skipped")).toBeVisible({ timeout: 30_000 });
  expect(asked).toHaveLength(3);
});

// spec: INTEG-162
// spec: INTEG-163
test("Warnung bei nicht gespeichertem HTML führt zur Einstellung; Bild-Eingabe ist wählbar und braucht kein HTML", async ({ alpha }) => {
  test.setTimeout(90_000);
  const { page } = alpha;
  const prompt = (id: string, input: object) => ({ id, name: id, provider: "openai", category: "chat", model: "gpt-6-luna", input, prompt: "x" });
  await crawled(alpha, { ai: { ...PROFILE.ai, prompts: [prompt("text", { type: "pageText" }), prompt("bild", { type: "image" })] }, extraction: { store_html: false } });
  await alpha.selectTab("AI");
  const panel = page.getByRole("complementary", { name: "AI prompts" });
  await expect(panel.locator('[data-prompt="bild"]')).toHaveText("bildNot run yet");
  await panel.getByRole("button", { name: "Edit prompts …" }).click();
  const config = page.locator('[data-page-id="ai-prompts"].os-cfg-page');
  await config.getByRole("button", { name: /^bild / }).click();
  await expect(config.getByRole("button", { name: /What the AI gets/ })).toContainText("Image");
  await expect(config).not.toContainText("not available yet");
  await expect(config.getByText(/once per image instead of once per page/)).toBeVisible();
  await axe(page, ".os-config-dialog");
  await config.getByRole("button", { name: /^text / }).click();
  await config.getByRole("button", { name: "Go to setting" }).click();
  await expect(page.locator('[data-setting-anchor="extraction.store_html"]')).toBeVisible();
  await expect(config).toHaveCount(0);
});
