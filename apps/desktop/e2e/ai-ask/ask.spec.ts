// M4-B01 gegen die echte Bridge (fx-ui-basic, Loopback): Frage, Bestätigung, Editor mit Vorschlägen, Ergebnis aus dem SQL-Hilfsprozess,
// Filteransicht, Korrektur (08 AI-101 bis AI-104); axe ohne critical/serious. Der KI-Anbieter ist ein lokaler Endpunkt.
import { createServer, type Server } from "node:http";
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "../alpha/fixture";

const HTML = "SELECT address, status_code FROM q_urls WHERE is_internal = 1 AND content_type LIKE 'text/html%' ORDER BY address";
let server: Server;
let requests: string[] = [];
const saved = new Map<string, string | undefined>();

test.beforeAll(async () => {
  server = createServer((req, res) => {
    let body = "";
    req.on("data", (c: Buffer) => (body += c.toString()));
    req.on("end", () => {
      res.setHeader("content-type", "application/json");
      if (!req.url?.endsWith("/responses")) { res.end(JSON.stringify({ object: "list", data: [] })); return; }
      requests.push(body);
      const sql = body.includes("Korrektur") && !body.includes("SELECT titel") ? "SELECT titel FROM q_urls" : HTML;
      const text = JSON.stringify({ sql, explanation: "Alle internen HTML-Seiten.", assumptions: ["Seiten sind HTML-Dokumente."] });
      res.end(JSON.stringify({ id: "resp_b01", object: "response", status: "completed", model: "mock",
        output: [{ type: "message", id: "msg_1", status: "completed", role: "assistant", content: [{ type: "output_text", text, annotations: [] }] }],
        usage: { input_tokens: 100, output_tokens: 50, total_tokens: 150 } }));
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  const env = { OPENSPIDER_AI_KEY_OPENAI: "sk-TEST-B01-E2E", OPENSPIDER_API_BASE_OPENAI: `http://127.0.0.1:${(server.address() as { port: number }).port}/v1` };
  for (const [name, value] of Object.entries(env)) { saved.set(name, process.env[name]); process.env[name] = value; }
});
test.afterAll(async () => {
  for (const [name, value] of saved) { if (value === undefined) delete process.env[name]; else process.env[name] = value; }
  await new Promise<void>((done) => server.close(() => done()));
});

// spec: AI-101, AI-102, AI-103, AI-104
test("Frage stellen, bestätigen, ausführen, als Filteransicht öffnen und korrigieren", async ({ alpha }) => {
  test.setTimeout(120_000);
  requests = [];
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1_000_000_000 } } });
  await alpha.startFromHeader(alpha.startUrl);
  await alpha.waitCompleted();
  const tab = page.getByRole("tab", { name: "Ask the crawl" });
  if (!(await tab.isVisible())) {
    await page.locator(".os-sidebar").getByRole("button", { name: "More sidebar tabs" }).click();
    await page.getByRole("menuitem", { name: "Ask the crawl" }).first().click();
  } else await tab.click();
  const panel = page.locator(".os-ask");
  await panel.getByRole("textbox", { name: "Question about the crawl" }).fill("Welche HTML-Seiten gibt es?");
  await panel.getByRole("button", { name: "Ask", exact: true }).click();
  const consent = page.getByRole("dialog");
  await expect(consent).toContainText("ask-sql");
  expect(requests).toHaveLength(0);
  await consent.getByRole("button", { name: "Confirm" }).click();

  await expect(panel.getByRole("region", { name: "Explanation" })).toContainText("Alle internen HTML-Seiten.");
  expect(requests).toHaveLength(1);
  expect(requests[0]).not.toContain(new URL(alpha.startUrl).host);
  await expect(panel.getByRole("table")).toHaveCount(0);
  await panel.getByRole("button", { name: "Run", exact: true }).click();
  const table = panel.getByRole("table");
  await expect(table.locator("tbody tr[aria-rowindex='2']")).toContainText("200");
  const total = Number(await table.getAttribute("aria-rowcount")) - 1;
  expect(total).toBeGreaterThan(1);

  // Filteransicht: genau diese Zeilen, danach die Ansicht von vorher.
  await panel.getByRole("button", { name: "Open as filter view" }).click();
  await expect(page.locator('[data-region="table"]')).toContainText(new RegExp(`\\b${total}\\b`));
  await panel.getByRole("button", { name: "Clear filter" }).click();
  await expect(panel.getByRole("button", { name: "Clear filter" })).toHaveCount(0);

  // Eigene Abfrage mit Vorschlag, ohne neue Frage.
  const editor = panel.getByRole("textbox", { name: "SQL query" });
  await editor.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("SELECT count(*) AS n FROM q_ur");
  await expect(panel.getByRole("option", { name: "q_urls" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(editor).toHaveText("SELECT count(*) AS n FROM q_urls");
  await panel.getByRole("button", { name: "Run", exact: true }).click();
  await expect(table.getByRole("columnheader")).toHaveText(["n"]);
  await expect(panel.getByRole("button", { name: "Open as filter view" })).toHaveCount(0);
  expect(requests).toHaveLength(1);

  // Interne Tabellen bleiben gesperrt.
  await editor.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("SELECT * FROM urls");
  await panel.getByRole("button", { name: "Run", exact: true }).click();
  await expect(panel.getByRole("alert")).toContainText("Query rejected");

  await panel.getByRole("textbox", { name: "Question about the crawl" }).fill("Korrektur bitte");
  await panel.getByText("Confirm before running").click();
  await panel.getByRole("button", { name: "Ask", exact: true }).click();
  await expect(panel.locator(".os-ask-steps li")).toHaveCount(2);
  await expect(panel.locator(".os-ask-steps")).toContainText("no such column");
  await expect(table).toHaveAttribute("aria-rowcount", String(total + 1));
  expect(requests).toHaveLength(3);

  const axe = await new AxeBuilder({ page }).include(".os-ask").analyze();
  expect(axe.violations.filter((v) => v.impact === "critical" || v.impact === "serious")).toEqual([]);
  expect(alpha.consoleErrors).toEqual([]);
});
