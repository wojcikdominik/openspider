// M4-M01 gegen die echte Bridge: Fixture `out-issues` crawlen, Maßnahmenplan über einen lokalen Endpunkt erstellen (08 AI-106),
// Zahlprüfung sehen und als HTML exportieren (AI-107); axe ohne critical/serious. Kein Request verlässt den Rechner.
import AxeBuilder from "@axe-core/playwright";
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";
import { startSite, type Site } from "../alpha/support";

let server: Server;
let site: Site;
let bodies: string[] = [];
test.beforeAll(async () => {
  server = createServer((req, res) => {
    let body = "";
    req.on("data", (c: Buffer) => (body += c.toString()));
    req.on("end", () => {
      bodies.push(body);
      const input = (JSON.parse(body) as { input: unknown }).input;
      const ids = [...JSON.stringify(input).matchAll(/\\"id\\":\\"([a-z0-9-_.]+)\\"/g)].map((m) => m[1]!);
      const answer = {
        summary: "Start with the first action. 4711 pages are affected.",
        actions: ids.map((id) => ({ issue_ids: [id], title: "Fix <b>this</b>", rationale: `Affects {{count:${id}}} pages.`, steps: ["Check the template"], effort: "S" })),
      };
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify({
        id: "resp_m01", object: "response", status: "completed", model: "mock",
        output: [{ type: "message", role: "assistant", status: "completed", content: [{ type: "output_text", text: JSON.stringify(answer), annotations: [] }] }],
        usage: { input_tokens: 100, output_tokens: 100, total_tokens: 200 },
      }));
    });
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-M01-E2E";
  process.env.OPENSPIDER_API_BASE_OPENAI = `http://127.0.0.1:${(server.address() as { port: number }).port}/v1`;
  site = await startSite("out-issues");
});
test.beforeEach(() => { bodies = []; });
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

// spec: AI-106, AI-107, AI-012, AI-018
test("Maßnahmenplan: bestätigen, erstellen, geprüfte Zahlen sehen und als HTML exportieren", async ({ alpha }) => {
  test.setTimeout(120_000);
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true, confirmationThreshold: 1 } } });
  await alpha.useProfile("m01", { ai: { enabled: true, auto_run: false, tasks: { "audit-summary": { model: { provider: "openai", model: "gpt-6-luna", endpoint: "responses" } } } } });
  await alpha.startFromHeader(`${site.base}/`);
  await alpha.waitCompleted();
  await page.evaluate(async () => {
    const path = "/src/ui/actions.ts";
    (await import(/* @vite-ignore */ path)).runAction("ai.audit.open", { source: "menu" });
  });
  const dialog = page.getByRole("dialog", { name: "Audit and action plan" });
  await axe(page);

  // Ohne Bestätigung geht nichts hinaus.
  await dialog.getByRole("button", { name: "Create plan" }).click();
  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  await consent.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog.getByText("Cancelled. Nothing was sent.")).toBeVisible();
  expect(bodies).toEqual([]);
  await dialog.getByRole("button", { name: "Create plan" }).click();
  await consent.getByRole("button", { name: "Confirm" }).click();
  await page.getByRole("dialog", { name: "Cost estimate" }).getByRole("button", { name: "Start" }).click();
  const report = dialog.locator("[data-ai-audit-report]");
  await expect(report).toBeVisible({ timeout: 30_000 });
  await expect(report).toContainText("[number removed]");
  await expect(report).not.toContainText("4711");
  await expect(report.locator("h5").first()).toHaveText("1. Fix <b>this</b>");
  await axe(page);

  await dialog.getByRole("button", { name: "Export…" }).click();
  const path = join(alpha.bridge.home, "plan.html");
  await dialog.getByLabel("Path of the export file").fill(path);
  await dialog.getByRole("button", { name: "Write file" }).click();
  await expect(dialog.getByText("Saved:")).toBeVisible();
  const html = readFileSync(path, "utf8");
  expect(html).toContain("1. Fix &lt;b&gt;this&lt;/b&gt;");
  expect(html).not.toContain("4711");
  expect(alpha.consoleErrors).toEqual([]);
});
