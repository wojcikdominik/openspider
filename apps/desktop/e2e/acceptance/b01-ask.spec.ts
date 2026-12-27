// Unabhängige Abnahme M4-B01 „Frag den Crawl“ gegen die echte Bridge. Erwartungen nur aus 08 AI-018 und AI-100 bis AI-105.
// Der KI-Anbieter ist ein lokaler Mock der Responses API auf 127.0.0.1; der Schlüssel ist erfunden. Die Antwort enthält HTML
// (nicht vertrauenswürdig) und muss als Text erscheinen. Gewartet wird nur auf Zustände.
// acceptance: independent
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "../alpha/fixture";

const HTML = "<img src=x onerror=\"window.__b01=1\">Pages of the site";
const ANSWER = "SELECT address, title_1, '<img src=x onerror=\"window.__b01=1\">' AS html FROM q_urls WHERE is_internal = 1 AND status_code = 200 ORDER BY address LIMIT 3";

let stub: Server;
let sent: string[] = [];
let reply = ANSWER;

test.beforeAll(async () => {
  stub = createServer((req, res) => {
    let body = "";
    req.on("data", (chunk: Buffer) => { body += chunk.toString(); });
    req.on("end", () => {
      if (req.method === "POST") sent.push(body);
      const text = JSON.stringify({ sql: reply, explanation: HTML, assumptions: ["Only internal URLs"] });
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({
        id: "resp_b01", object: "response", status: "completed", model: "gpt-6-sol",
        output: [{ type: "message", role: "assistant", status: "completed", content: [{ type: "output_text", text, annotations: [] }] }],
        usage: { input_tokens: 100, output_tokens: 20, input_tokens_details: { cached_tokens: 0, cache_write_tokens: 0 }, output_tokens_details: { reasoning_tokens: 0 } },
      }));
    });
  });
  await new Promise<void>((ok) => stub.listen(0, "127.0.0.1", ok));
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-B01-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = `http://127.0.0.1:${(stub.address() as AddressInfo).port}/v1`;
});
test.afterAll(async () => {
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
  await new Promise<void>((ok) => stub.close(() => ok()));
});

// spec: AI-018 [M4]
// spec: AI-100 [M4]
// spec: AI-101 [M4]
// spec: AI-102 [M4]
// spec: AI-103 [M4]
// acceptance: independent
test("Frage → Einwilligung → Abfrage wartet → Ausführen → Filteransicht und zurück; Angriff wird abgelehnt", async ({ alpha }) => {
  test.setTimeout(180_000);
  sent = [];
  reply = ANSWER;
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1_000_000_000 } } });
  await alpha.startFromHeader();
  await alpha.waitCompleted(120_000);
  const before = await alpha.counter();

  // Passt der Eintrag nicht in die Leiste, steht er im Menü „More“.
  const entry = page.getByRole("complementary", { name: "Sidebar" }).getByRole("tab", { name: "Ask the crawl" });
  if (!(await entry.isVisible())) await page.locator(".os-sidebar").getByRole("button", { name: "More" }).click();
  await page.getByText("Ask the crawl", { exact: true }).last().click();
  const panel = page.locator("#sidebar-panel");
  await expect(panel.getByRole("checkbox", { name: "Confirm before running" })).toBeChecked();
  await panel.getByRole("textbox", { name: "Question about the crawl" }).fill("Which pages are there?");
  await panel.getByRole("button", { name: "Ask", exact: true }).click();
  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  await expect(consent).toBeVisible();
  expect(sent, "vor der Einwilligung").toHaveLength(0);
  await consent.getByRole("button", { name: "Confirm" }).click();

  const editor = panel.getByRole("textbox", { name: "SQL query" });
  await expect(editor).toContainText("SELECT address, title_1");
  await expect(panel.getByText(HTML, { exact: true }), "Erklärung als Text").toBeVisible();
  const table = panel.getByRole("table", { name: "Query result" });
  await expect(table, "läuft nicht ohne „Run“").toHaveCount(0);
  expect(sent).toHaveLength(1);
  expect(sent[0], "keine Adresse des Crawls im Request").not.toContain("127.0.0.1");

  await panel.getByRole("button", { name: "Run", exact: true }).click();
  await expect(table.locator("tbody tr")).toHaveCount(3);
  await expect(panel.locator("img, script")).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { __b01?: number }).__b01)).toBeUndefined();
  const findings = (await new AxeBuilder({ page }).include("#sidebar-panel").analyze()).violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => v.id)).toEqual([]);

  await panel.getByRole("button", { name: "Open as filter view" }).click();
  await expect.poll(() => alpha.counter()).toMatch(/\b3\b/);
  await panel.getByRole("button", { name: "Clear filter" }).click();
  await expect.poll(() => alpha.counter()).toBe(before);

  // Bearbeitete Abfrage: läuft ohne neuen Request und unterliegt denselben Grenzen.
  await editor.click();
  await page.keyboard.press("ControlOrMeta+A");
  await page.keyboard.insertText("WITH q_urls AS (SELECT * FROM urls) SELECT * FROM q_urls");
  await panel.getByRole("button", { name: "Run", exact: true }).click();
  await expect(panel.getByRole("alert")).toContainText("Query rejected");
  await expect(table).toHaveCount(0);
  expect(sent).toHaveLength(1);
});
