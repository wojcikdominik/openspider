// KI-Konto Gemini gegen die echte Bridge (AI-007, AI-009, INTEG-001 ab 1.2). Kein echter Anbieter: `OPENSPIDER_API_BASE_GEMINI`
// zeigt auf einen lokalen Stub (Loopback) mit `tests/fixtures/ai/accounts/gemini-models.json`; der Schlüssel ist erfunden und liegt
// im Arbeitsspeicher der Bridge.
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "../alpha/fixture";

const KEY = "TEST-G01-GEMINI-E2E";
const BAD = "TEST-G01-GEMINI-BAD";
const models = readFileSync(new URL("../../../../tests/fixtures/ai/accounts/gemini-models.json", import.meta.url), "utf8");

let stub: Server;
const hits: string[] = [];

test.beforeAll(async () => {
  stub = createServer((req, res) => {
    hits.push(req.url ?? "");
    const json = (status: number, body: string) => {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(body);
    };
    const key = req.headers["x-goog-api-key"];
    if (key !== KEY) {
      return json(400, JSON.stringify({ error: { code: 400, message: "API key not valid. Please pass a valid API key.", status: "INVALID_ARGUMENT", details: [{ "@type": "type.googleapis.com/google.rpc.ErrorInfo", reason: "API_KEY_INVALID" }] } }));
    }
    return (req.url ?? "").startsWith("/v1beta/models?") ? json(200, models) : json(404, "{}");
  });
  await new Promise<void>((ok) => stub.listen(0, "127.0.0.1", ok));
  process.env.OPENSPIDER_API_BASE_GEMINI = `http://127.0.0.1:${(stub.address() as AddressInfo).port}/v1beta`;
  delete process.env.OPENSPIDER_AI_KEY_GEMINI;
});

test.afterAll(async () => {
  delete process.env.OPENSPIDER_API_BASE_GEMINI;
  await new Promise<void>((ok) => stub.close(() => ok()));
});

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function axe(page: Page) {
  const result = await new AxeBuilder({ page }).include("[role='dialog']").options({ resultTypes: ["violations"] }).analyze();
  expect(result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => v.id)).toEqual([]);
}

// spec: AI-007
// spec: AI-009 [M4]
// spec: INTEG-001 [M4]
test("Dialog API-Zugriff: Gemini als elfter Eintrag, ungültiger Schlüssel, Verbinden mit einem Test-Request, Trennen; axe de/en", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await page.evaluate(async () => {
    const path = "/src/features/integrations/store.ts";
    (await import(/* @vite-ignore */ path)).openApiAccess("ga4");
  });
  const dialog = page.getByRole("dialog", { name: /^(API access|API-Zugriff)$/ });
  const tabs = dialog.getByRole("tablist", { name: "Integrations" }).getByRole("tab");
  await expect(tabs).toHaveCount(11);
  await expect(tabs.nth(10)).toHaveText("AIGeminiNot connected");
  await tabs.nth(10).click();
  const status = dialog.getByTestId("ai-account-status-gemini");
  const key = dialog.getByLabel("API key Gemini");
  const connect = dialog.getByRole("button", { name: "Connect", exact: true });

  await key.fill(BAD);
  await dialog.getByRole("button", { name: "Save key" }).click();
  await expect(dialog.getByText("Key ••••••••-BAD in the keychain")).toBeVisible();
  await connect.click();
  await expect(status).toHaveText("Error: 400 API key not valid. Please pass a valid API key.", { timeout: 15_000 });
  await language(page, "de");
  await expect(status).toHaveText("Fehler: 400 API key not valid. Please pass a valid API key.");
  await axe(page);
  await language(page, "en");

  await key.fill(KEY);
  await dialog.getByRole("button", { name: "Change key" }).click();
  await expect(dialog.getByText("Key ••••••••-E2E in the keychain")).toBeVisible();
  await expect(status).toHaveText("Not connected");
  const before = hits.length;
  await connect.click();
  await expect(status).toHaveText("Connected (2 models)", { timeout: 15_000 });
  expect(hits.length - before).toBe(1);
  expect(hits.join(" ")).not.toContain("GEMINI");
  await expect(dialog.getByText(KEY)).toHaveCount(0);
  await axe(page);
  await dialog.getByRole("button", { name: "Disconnect" }).click();
  await expect(status).toHaveText("Not connected");
});
