// Eigener KI-Endpunkt gegen die echte Bridge (04 INTEG-161). Kein echter Anbieter: ein lokaler Stub (Loopback) mit
// OpenAI-kompatibler Form; der Schlüssel ist erfunden und liegt im Arbeitsspeicher der Bridge.
import { createServer, type IncomingHttpHeaders, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "../alpha/fixture";

const KEY = "TEST-P01-ENDPOINT-E2E";
let stub: Server;
let base = "";
const hits: { path: string; headers: IncomingHttpHeaders }[] = [];

test.beforeAll(async () => {
  stub = createServer((req, res) => {
    hits.push({ path: req.url ?? "", headers: req.headers });
    const ok = req.headers["api-key"] === KEY && req.url === "/gateway/v1/models";
    res.writeHead(ok ? 200 : 401, { "content-type": "application/json" });
    res.end(JSON.stringify(ok ? { data: [{ id: "mein-modell" }, { id: "zweites" }] } : { error: { message: `bad key ${req.headers["api-key"] ?? ""}` } }));
  });
  await new Promise<void>((done) => stub.listen(0, "127.0.0.1", done));
  base = `http://127.0.0.1:${(stub.address() as AddressInfo).port}/gateway/v1`;
});
test.afterAll(() => new Promise<void>((done) => stub.close(() => done())));

// spec: INTEG-161
// spec: INTEG-001 [M4]
test("Eigenen Endpunkt anlegen, verbinden, Modell übernehmen, Adresse ändern und löschen; axe", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await page.evaluate(async () => {
    const path = "/src/features/integrations/store.ts";
    (await import(/* @vite-ignore */ path)).openApiAccess("ga4");
  });
  const dialog = page.getByRole("dialog", { name: "API access" });
  const tabs = dialog.getByRole("tablist", { name: "Integrations" }).getByRole("tab");
  // Elf feste Einträge und evnxt (CLOUD-002).
  await expect(tabs).toHaveCount(12);
  await dialog.getByRole("button", { name: "Add custom endpoint …" }).click();

  const form = page.getByRole("dialog", { name: "Add custom endpoint" });
  await form.getByLabel("Display name").fill("Gateway");
  await form.getByLabel("Identifier").fill("Gateway!");
  await form.getByLabel("Base URL").fill("https://user:pass@example.test/v1");
  await form.getByRole("button", { name: "Create endpoint" }).click();
  await expect(form.getByText("Credentials do not belong in the address. Use the key field.")).toBeVisible();
  await expect(form.getByText("Use 1 to 32 characters: a–z, 0–9 and hyphen.")).toBeVisible();
  const axe = await new AxeBuilder({ page }).include("[role='dialog']").options({ resultTypes: ["violations"] }).analyze();
  expect(axe.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => v.id)).toEqual([]);

  await form.getByLabel("Identifier").fill("gw");
  await form.getByLabel("Base URL").fill(base);
  await form.getByText("The endpoint requires an API key").click();
  await form.getByLabel("API key of the endpoint").fill(KEY);
  await form.getByLabel("Key header").fill("api-key");
  await form.getByRole("button", { name: "Create endpoint" }).click();
  await expect(form).toBeHidden();
  await expect(tabs).toHaveCount(12);
  expect(hits).toHaveLength(0);

  const status = dialog.getByTestId("ai-account-status-custom:gw");
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(status).toHaveText("Connected (Gateway)", { timeout: 15_000 });
  expect(hits).toHaveLength(1);
  expect(hits[0].headers.authorization).toBeUndefined();
  await expect(dialog.getByText("Add from the model list (2)").first()).toBeVisible();

  // Anderer Host ohne neue Eingabe: gesperrt, der Schlüssel geht nirgendwohin.
  await dialog.getByLabel("Base URL").fill(base.replace("127.0.0.1", "localhost"));
  await dialog.getByRole("button", { name: "Save changes" }).click();
  await expect(status).toHaveText("Error: Address changed – enter the key again");
  expect(hits).toHaveLength(1);

  await dialog.getByRole("button", { name: "Delete endpoint" }).click();
  await page.getByRole("dialog", { name: "Delete Gateway?" }).getByRole("button", { name: "Delete endpoint" }).click();
  await expect(tabs).toHaveCount(12);
});
