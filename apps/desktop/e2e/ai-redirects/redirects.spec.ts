// M4-R01 gegen die echte Bridge: neuen Shop `ai/relaunch/new` crawlen, alte Adressen aus `old-urls.csv` zuordnen (08 AI-080 bis
// AI-083), die eine unklare Adresse über einen lokalen Endpunkt bestätigen, manuell zuordnen, prüfen und exportieren (AI-084);
// axe ohne critical/serious, de und en. Kein Request verlässt den Rechner.
import AxeBuilder from "@axe-core/playwright";
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { join, resolve } from "node:path";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";
import { startSite, type Site } from "../alpha/support";

const LIST = resolve(import.meta.dirname, "../../../../tests/fixtures/ai/relaunch/old-urls.csv");
type Question = { id?: string; name: string; choices: { value: string; description: string }[] };

let server: Server;
let shop: Site;
let asked: Question[] = [];
test.beforeAll(async () => {
  server = createServer((req, res) => {
    let body = "";
    req.on("data", (c: Buffer) => (body += c.toString()));
    req.on("end", () => {
      const questions = (body ? (JSON.parse(body) as { questions?: Question[] }).questions : undefined) ?? [];
      asked.push(...questions);
      const answers = questions.map((q) => ({
        type: "choice", name: q.name, choice: "c2", confidence: 0.92,
        probabilities: q.choices.map((c) => ({ value: c.value, probability: c.value === "c2" ? 0.92 : 0.04 })),
      }));
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify({ id: "dec_r01", object: "decision", model: "mock", answers, usage: { input_tokens: 100, output_tokens: 0, total_tokens: 100 } }));
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-R01-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = `http://127.0.0.1:${(server.address() as { port: number }).port}/v1`;
  shop = await startSite("ai/relaunch/new");
});
test.beforeEach(() => { asked = []; });
test.afterAll(async () => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
  await shop.stop();
  await new Promise<void>((done) => server.close(() => done()));
});

async function axe(page: Page) {
  const result = await new AxeBuilder({ page }).include("[role='dialog']").options({ resultTypes: ["violations"] }).analyze();
  expect(result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => v.id)).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

// spec: AI-080, AI-081, AI-082, AI-083, AI-084, AI-012, AI-018
test("Redirect-Mapping: Liste zuordnen, unklare Adresse bestätigen, manuell zuordnen, prüfen und exportieren", async ({ alpha }) => {
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1 } } });
  await alpha.useProfile("r01", { ai: { enabled: true, auto_run: false, tasks: { "redirect-confirm": { model: { provider: "openai", model: "gpt-6-luna", endpoint: "decisions" } } } } });
  await alpha.startFromHeader(`${shop.base}/`);
  await alpha.waitCompleted();
  await page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    (await import(/* @vite-ignore */ path)).runAction("ai.redirects.open", { source: "menu" });
  });
  const dialog = page.getByRole("dialog", { name: "Redirect mapping" });
  await dialog.getByText("URL list (TXT/CSV)").click();
  await dialog.getByLabel("File of the old website").fill(LIST);
  await dialog.getByLabel("Old host 1").fill("http://www.alt.test");
  await dialog.getByLabel("New host 1").fill(shop.base);
  await axe(page);

  // Ohne Bestätigung geht nichts hinaus.
  await dialog.getByRole("button", { name: "Map addresses" }).click();
  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  await consent.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog.getByText("Cancelled. Nothing was sent.")).toBeVisible();
  expect(asked).toEqual([]);
  await dialog.getByRole("button", { name: "Map addresses" }).click();
  await consent.getByRole("button", { name: "Confirm" }).click();
  await page.getByRole("dialog", { name: "Cost estimate" }).getByRole("button", { name: "Start" }).click();
  await expect(dialog.getByText("Mapping finished. Requests sent: 1.")).toBeVisible({ timeout: 30_000 });
  expect(asked.map((q) => q.choices.map((c) => c.value))).toEqual([["c1", "c2", "none"]]);
  const row = (path: string) => dialog.locator(`[data-ai-redirects-row="http://www.alt.test${path}"]`);
  await expect(row("/mode/sneaker.html")).toHaveAttribute("data-status", "Mapped");
  await expect(row("/mode/sneaker.html").locator('[data-col="new-address"]')).toHaveText(`${shop.base}/herren/sneaker.html`);
  await expect(row("/kontakt.html")).toHaveAttribute("data-status", "Still Live");
  await expect(dialog.locator("[data-ai-redirects-url-only]")).toBeVisible();
  await axe(page);

  await row("/archiv/n1.html").getByRole("button").click();
  await dialog.getByLabel("Set new address").fill(`${shop.base}/shop/zelt.html`);
  await dialog.getByRole("button", { name: "Assign", exact: true }).click();
  await expect(row("/archiv/n1.html").locator('[data-col="method"]')).toHaveText("manual");

  await dialog.getByRole("button", { name: "Check", exact: true }).click();
  await expect(dialog.getByText("Redirects in the file: 22. Issues: 0.")).toBeVisible();
  await dialog.getByRole("button", { name: "Export…" }).click();
  const path = join(alpha.bridge.home, "weiterleitungen.htaccess");
  await dialog.getByLabel("Path of the export file").fill(path);
  await dialog.getByRole("button", { name: "Write file" }).click();
  await expect(dialog.getByText("22 redirects saved:")).toBeVisible();
  expect(readFileSync(path, "utf8")).toContain("/herren/sneaker.html");
  await language(page, "de");
  await expect(page.getByRole("dialog", { name: "Redirect-Mapping" }).getByText("Prüfen und exportieren")).toBeVisible();
  await axe(page);
  await language(page, "en");
  expect(alpha.consoleErrors).toEqual([]);
});
