// Prompt-Bibliothek und Prompt-Tester gegen die echte Bridge (04 INTEG-168, INTEG-169, INTEG-170): Vorlage hinzufügen, mit einer URL des
// Crawls testen, in der Benutzerbibliothek ablegen, exportieren und wieder importieren. Website und KI-Anbieter sind zwei lokale Server
// dieses Tests, kein Request verlässt den Rechner.
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";

const TEXT = "Ein leichtes Zelt für zwei Personen.";

let provider: Server;
let site: Server;
let siteUrl = "";
const asked: { input: { content: { text: string }[] }[] }[] = [];

const listen = (server: Server) => new Promise<string>((ok) => server.listen(0, "127.0.0.1", () => ok(`http://127.0.0.1:${(server.address() as AddressInfo).port}`)));

test.beforeAll(async () => {
  site = createServer((req, res) => {
    if (req.url === "/") res.writeHead(200, { "content-type": "text/html; charset=utf-8" }).end(`<!doctype html><html lang="de"><head><title>Zelt</title></head><body><main><p>${TEXT}</p></main></body></html>`);
    else res.writeHead(404).end();
  });
  provider = createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      res.setHeader("content-type", "application/json");
      if (req.method === "GET") return void res.end(JSON.stringify({ object: "list", data: [{ id: "gpt-6-luna", object: "model" }] }));
      asked.push(JSON.parse(body));
      res.end(JSON.stringify({
        id: "resp_p03", object: "response", status: "completed", model: "gpt-6-luna",
        output: [{ type: "message", role: "assistant", content: [{ type: "output_text", text: "de" }] }],
        usage: { input_tokens: 50, output_tokens: 1, total_tokens: 51 },
      }));
    });
  });
  siteUrl = await listen(site);
  process.env.OPENSPIDER_API_BASE_OPENAI = `${await listen(provider)}/v1`;
  process.env.OPENSPIDER_AI_KEY_OPENAI = "sk-TEST-P03-E2E";
});
test.afterAll(() => {
  delete process.env.OPENSPIDER_API_BASE_OPENAI;
  delete process.env.OPENSPIDER_AI_KEY_OPENAI;
  for (const s of [site, provider]) { s.closeAllConnections(); s.close(); }
});

async function axe(page: Page) {
  const result = await new AxeBuilder({ page }).include("[role='dialog']").options({ resultTypes: ["violations"] }).analyze();
  expect(result.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

// spec: INTEG-168
// spec: INTEG-169
// spec: INTEG-170
// spec: INTEG-175
// spec: INTEG-190
test("Vorlage hinzufügen, testen, speichern, exportieren und importieren; ohne axe-Befund", async ({ alpha }) => {
  test.setTimeout(180_000);
  const { page } = alpha;
  await page.setViewportSize({ width: 1440, height: 900 });
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await alpha.useProfile("p03", { ai: { enabled: true, auto_run: false }, extraction: { store_html: true } });
  await alpha.startFromHeader(`${siteUrl}/`);
  await alpha.waitCompleted();
  await alpha.selectTab("AI");
  await page.getByRole("complementary", { name: "AI prompts" }).getByRole("button", { name: "Create prompt …" }).click();
  const config = page.locator('[data-page-id="ai-prompts"].os-cfg-page');

  await config.getByRole("button", { name: "Add from library…" }).click();
  const library = page.getByRole("dialog", { name: "Prompt library" });
  await expect(library.getByRole("listitem")).toHaveCount(20);
  await axe(page);
  await library.locator('[data-library-prompt="openai/page-language"]').getByRole("button").click();
  await expect(library.getByText(/is now in the list of prompts/)).toBeVisible();
  await library.getByRole("button", { name: "Close" }).click();
  const card = config.locator('[data-prompt="page-language"]');
  await expect(card).toBeVisible();

  await card.getByRole("button", { name: /^Test / }).click();
  const tester = page.getByRole("dialog", { name: /^Test prompt/ });
  await tester.getByRole("textbox", { name: "URL" }).fill(`${siteUrl}/`);
  await tester.getByRole("button", { name: "Test", exact: true }).click();
  const consent = page.getByRole("dialog", { name: "Confirm data flow" });
  await consent.getByRole("button", { name: "Confirm" }).click();
  await expect(tester.locator("[data-status]")).toHaveText("Success", { timeout: 30_000 });
  expect(asked).toHaveLength(1);
  const sent = asked[0]!.input[0]!.content.map((c) => c.text);
  expect(await tester.locator("[data-input]").evaluateAll((els) => els.map((e) => e.textContent))).toEqual(sent);
  expect(sent.join("\n")).toContain(TEXT);
  await expect(tester.locator("[data-answer]")).toHaveText("de");
  await axe(page);
  await tester.getByRole("button", { name: "Close" }).click();

  await card.locator(".os-ai-prompt-toggle").click();
  // INTEG-175, INTEG-190: Parameter und Anbietereinstellung gelten schon im Test des Entwurfs.
  // Bei einer Vorlage mit eigenen Angaben steht „Advanced“ schon offen; ein Klick würde es schließen.
  const more = card.getByText("Advanced");
  if (!(await more.evaluate((summary) => (summary.parentElement as HTMLDetailsElement).open))) await more.click();
  await card.getByRole("button", { name: "Add parameter" }).click();
  await card.getByRole("textbox", { name: "Parameter name" }).fill("top_p");
  await card.getByRole("button", { name: /Type$/ }).click();
  await page.getByRole("option", { name: "Number" }).click();
  await card.getByRole("textbox", { name: "Value" }).fill("0.5");
  await config.getByRole("group", { name: "Send prompts even when the input is empty" }).getByRole("checkbox").focus();
  await page.keyboard.press("Space");
  await axe(page);
  await card.getByRole("button", { name: /^Test / }).click();
  await tester.getByRole("textbox", { name: "URL" }).fill(`${siteUrl}/`);
  await tester.getByRole("button", { name: "Test", exact: true }).click();
  await expect.poll(() => asked.length, { timeout: 30_000 }).toBe(2);
  expect(asked[1]).toMatchObject({ top_p: 0.5 });
  await tester.getByRole("button", { name: "Close" }).click();

  await card.getByRole("button", { name: "Save to library" }).click();
  await expect(card.getByText("Saved to the library.")).toBeVisible();
  await config.getByRole("button", { name: "Add from library…" }).click();
  await library.getByRole("tab", { name: "User" }).click();
  await expect(library.getByRole("listitem")).toHaveCount(1);
  await library.getByText("Import and export").click();
  await library.getByRole("button", { name: "Export…" }).click();
  const text = await library.getByRole("textbox", { name: "Content of the export file" }).inputValue();
  expect(text).toContain('"page-language"');
  expect(text).toContain("providerSendEmptyInput");
  expect(text).not.toContain("sk-TEST");
  await library.getByRole("button", { name: /^Delete / }).click();
  await expect(library.getByRole("listitem")).toHaveCount(0);
  await library.getByRole("textbox", { name: /Or paste/ }).fill(text);
  await library.getByRole("button", { name: "Import", exact: true }).click();
  await expect(library.getByRole("listitem")).toHaveCount(1);
  await axe(page);
});
