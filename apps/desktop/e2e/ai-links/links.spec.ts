// M4-L01 gegen die echte Bridge: Site `ai/links` crawlen, Embeddings und Antworten über einen lokalen Endpunkt mit den Werten aus
// `mock-answers.d/l01.json`, Vorschläge erstellen, prüfen und exportieren (08 AI-090 bis AI-093); axe ohne critical/serious, de und
// en. Kein Request verlässt den Rechner.
import AxeBuilder from "@axe-core/playwright";
import { mkdirSync, readFileSync, readdirSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { join, resolve } from "node:path";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";
import { startSite, type Site } from "../alpha/support";

const answers = JSON.parse(readFileSync(resolve(import.meta.dirname, "../../../../tests/fixtures/ai/mock-answers.d/l01.json"), "utf8")) as Record<string, { embedding: number[]; default?: unknown }>;
const answerFor = (text: string) => answers[/MOCK-ID:([\w-]+)/.exec(text)?.[1] ?? ""];

let server: Server;
let site: Site;
let asked = 0;
test.beforeAll(async () => {
  server = createServer((req, res) => {
    let body = "";
    req.on("data", (c: Buffer) => (body += c.toString()));
    req.on("end", () => {
      res.setHeader("content-type", "application/json");
      if (req.url?.endsWith("/embeddings")) {
        const input = (JSON.parse(body) as { input: string[] }).input;
        const data = input.map((text, index) => ({ object: "embedding", index, embedding: answerFor(text)!.embedding }));
        return res.end(JSON.stringify({ object: "list", data, model: "text-embedding-3-small", usage: { prompt_tokens: 7, total_tokens: 7 } }));
      }
      if (!req.url?.endsWith("/responses")) return res.end(JSON.stringify({ object: "list", data: [] }));
      asked += 1;
      const text = JSON.stringify(answerFor(JSON.stringify((JSON.parse(body) as { input: unknown }).input))?.default ?? { sentence: "", anchor: "", fit: 0, abstain: true });
      return res.end(JSON.stringify({
        id: "resp_l01", object: "response", status: "completed", model: "gpt-6-luna",
        output: [{ type: "message", role: "assistant", status: "completed", content: [{ type: "output_text", text, annotations: [] }] }],
        usage: { input_tokens: 100, output_tokens: 20, total_tokens: 120 },
      }));
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-L01-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = `http://127.0.0.1:${(server.address() as { port: number }).port}/v1`;
  site = await startSite("ai/links");
});
test.beforeEach(() => { asked = 0; });
test.afterAll(async () => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
  await site.stop();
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

// spec: AI-090, AI-091, AI-092, AI-093, AI-012, AI-018
test("Linkvorschläge: ohne Embeddings gesperrt, dann erstellen, prüfen, begrenzen und exportieren", async ({ alpha }) => {
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1 } } });
  await alpha.useProfile("l01", { embeddings: { enabled: true }, ai: { enabled: true, auto_run: false } });
  await alpha.startFromHeader(`${site.base}/`);
  await alpha.waitCompleted();
  const open = () => page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    (await import(/* @vite-ignore */ path)).runAction("ai.links.open", { source: "menu" });
  });
  await open();
  const dialog = page.getByRole("dialog", { name: "Internal link suggestions" });
  await expect(dialog.locator("[data-ai-links-no-embeddings]")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Create suggestions" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();

  // Embeddings wie nach der Bestätigung im Bereich „Semantische Analysen“.
  await alpha.invoke("ai.costBudget");
  const consentRows = (await alpha.invoke<{ requests: { row: { key: unknown } }[] }>("ai.consentStatus")).requests;
  await alpha.invoke("ai.consentGrant", { grant: consentRows.map((r) => r.row.key) });
  await alpha.invoke("ai.semanticRun", { tasks: ["embedding"], confirmed: true });
  await expect.poll(async () => (await alpha.invoke<{ sets: { vectors: number }[] }>("ai.semanticStatus")).sets[0]?.vectors ?? 0, { timeout: 30_000 }).toBeGreaterThanOrEqual(18);
  await open();
  await expect(dialog.getByRole("button", { name: "Create suggestions" })).toBeEnabled({ timeout: 15_000 });
  await axe(page);

  // Ohne Bestätigung geht nichts hinaus.
  await dialog.getByRole("button", { name: "Create suggestions" }).click();
  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  await consent.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog.getByText("Cancelled. Nothing was sent.")).toBeVisible();
  expect(asked).toBe(0);
  await dialog.getByRole("button", { name: "Create suggestions" }).click();
  await consent.getByRole("button", { name: "Confirm" }).click();
  await page.getByRole("dialog", { name: "Cost estimate" }).getByRole("button", { name: "Start" }).click();
  await expect(dialog.getByText("Suggestions finished. Requests sent: 8.")).toBeVisible({ timeout: 30_000 });
  expect(asked).toBe(8);
  await expect(dialog.locator("[data-ai-links-row]")).toHaveCount(4);
  await expect(dialog.locator("[data-ai-links-group]")).toHaveCount(2);

  await dialog.getByRole("button", { name: "dichtes Zelt", exact: true }).click();
  await expect(dialog.locator("[data-ai-links-sentence]")).toHaveText("Wer im Frühling zeltet, braucht ein dichtes Zelt – auch bei gutem Wetter!");
  await expect(dialog.locator("[data-ai-links-sentence] mark")).toHaveText("dichtes Zelt");
  await axe(page);
  await dialog.locator("[data-ai-links-detail]").getByRole("button", { name: "Accept" }).click();
  await expect(dialog.getByText("Suggestions changed: 1.")).toBeVisible();
  await expect(dialog.locator('[data-ai-links-row][data-review="Accepted"]')).toHaveCount(1);
  await dialog.getByLabel("Suggestions per source").fill("1");
  await dialog.getByRole("button", { name: "Apply" }).click();
  await expect(dialog.locator("[data-ai-links-row]")).toHaveCount(3);

  await dialog.getByRole("button", { name: "Export…" }).click();
  const folder = join(alpha.bridge.home, "linkvorschlaege");
  mkdirSync(folder, { recursive: true });
  await dialog.getByLabel("Target folder").fill(folder);
  await dialog.getByRole("button", { name: "Write file" }).click();
  await expect(dialog.getByText("Saved:").last()).toBeVisible({ timeout: 15_000 });
  const files = readdirSync(folder);
  expect(files).toHaveLength(1);
  expect(readFileSync(join(folder, files[0]!), "utf8")).toContain("dichtes Zelt");
  expect(asked).toBe(8);
  await language(page, "de");
  await expect(page.getByRole("dialog", { name: "Interne Linkvorschläge" }).getByText("Auswahl der Vorschläge")).toBeVisible();
  await axe(page);
  await language(page, "en");
  expect(alpha.consoleErrors).toEqual([]);
});
