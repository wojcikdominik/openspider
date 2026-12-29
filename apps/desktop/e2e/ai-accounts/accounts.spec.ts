// M4-U03 gegen die echte Bridge: KI-Konten im Dialog „API-Zugriff“ (Gruppe „KI“, K4-58) und im Reiter „Konten“ der
// KI-Einstellungen, Preisdialog, Fähigkeitsmatrix und Modellwahl mit Preisspalten. Kein echter Anbieter: die Basis-URLs
// (`OPENSPIDER_API_BASE_<ANBIETER>`, nur Test-/Debug-Builds, INTEG-019) zeigen auf einen lokalen Stub mit den Fixtures aus
// `tests/fixtures/ai/accounts` (Loopback). Schlüssel nur erfunden, Geheimnisse der Bridge immer im Arbeitsspeicher (C13).
// Die 30-s-Frist prüft `crates/os-app/tests/ai_accounts.rs` mit Testuhr (hier kein Warten von 30 s).
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test, type Alpha } from "../alpha/fixture";

const KEY = "sk-TEST-U03-E2E";
const BAD = "sk-TEST-U03-BAD";
const fixture = (name: string) => readFileSync(new URL(`../../../../tests/fixtures/ai/accounts/${name}`, import.meta.url), "utf8");

let stub: Server;
let base = "";
const hits: string[] = [];
const ENV = ["ANTHROPIC", "OPENAI", "OPENROUTER"] as const;

test.beforeAll(async () => {
  stub = createServer((req, res) => {
    const path = (req.url ?? "").split("?")[0] ?? "";
    hits.push(path);
    const auth = `${req.headers.authorization ?? ""} ${req.headers["x-api-key"] ?? ""}`;
    const json = (status: number, body: string) => {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(body);
    };
    if (auth.includes(BAD)) {
      const message = "Invalid fixture credentials";
      return json(401, path.startsWith("/anthropic") ? JSON.stringify({ type: "error", error: { type: "authentication_error", message } }) : JSON.stringify({ error: { message, type: "authentication_error", code: 401 } }));
    }
    switch (path) {
      case "/anthropic/v1/models":
        return json(200, fixture("anthropic-models.json"));
      case "/openai/v1/models":
        return json(200, fixture("openai-models.json"));
      case "/openrouter/api/v1/models":
        return json(200, fixture("openrouter-models.json"));
      case "/openrouter/api/v1/key":
        return json(200, fixture("openrouter-key-periodic.json"));
      case "/ollama/api/tags":
        return json(200, fixture("ollama-tags.json"));
      default:
        return json(404, JSON.stringify({ error: { message: "not found" } }));
    }
  });
  await new Promise<void>((ok) => stub.listen(0, "127.0.0.1", ok));
  base = `http://127.0.0.1:${(stub.address() as AddressInfo).port}`;
  process.env.OPENSPIDER_API_BASE_ANTHROPIC = `${base}/anthropic`;
  process.env.OPENSPIDER_API_BASE_OPENAI = `${base}/openai/v1`;
  process.env.OPENSPIDER_API_BASE_OPENROUTER = `${base}/openrouter/api/v1`;
  for (const p of ENV) delete process.env[`OPENSPIDER_AI_KEY_${p}`];
});

test.afterAll(async () => {
  for (const p of ENV) delete process.env[`OPENSPIDER_API_BASE_${p}`];
  await new Promise<void>((ok) => stub.close(() => ok()));
});

async function axe(page: Page, scope: string) {
  const result = await new AxeBuilder({ page }).include(scope).options({ resultTypes: ["violations"] }).analyze();
  const findings = result.violations.filter((v) => v.impact === "critical" || v.impact === "serious");
  expect(findings.map((v) => ({ rule: v.id, impact: v.impact, nodes: v.nodes.map((n) => n.target) })), scope).toEqual([]);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function setPreview(alpha: Alpha, on: boolean) {
  await alpha.invoke("settings.set", { patch: { aiApp: { previewEnabled: on } } });
}

async function openApiAccess(page: Page) {
  await page.evaluate(async () => {
    const path = "/src/features/integrations/store.ts";
    (await import(/* @vite-ignore */ path)).openApiAccess("ga4");
  });
  const dialog = page.getByRole("dialog", { name: /^(API access|API-Zugriff)$/ });
  await expect(dialog).toBeVisible();
  return dialog;
}

// spec: INTEG-001 [M4]
// spec: AI-009 [M4]
test("Dialog API-Zugriff: ohne Schalter sechs Einträge, mit Schalter zehn (vier unter KI); axe de/en", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  let dialog = await openApiAccess(page);
  const tabs = dialog.getByRole("tablist", { name: "Integrations" }).getByRole("tab");
  await expect(tabs).toHaveCount(7);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await setPreview(alpha, true);
  dialog = await openApiAccess(page);
  await expect(tabs).toHaveCount(12);
  await expect(tabs.nth(6)).toHaveText("AIAnthropicNot connected");
  await expect(tabs.nth(9)).toHaveText("AIOllamaNot connected");
  await dialog.getByRole("tab", { name: /OpenRouter/ }).click();
  await expect(dialog.getByTestId("ai-account-status-openrouter")).toHaveText("Not connected");
  await axe(page, "[role='dialog']");
  await language(page, "de");
  await expect(dialog.getByTestId("ai-account-status-openrouter")).toHaveText("Nicht verbunden");
  await axe(page, "[role='dialog']");
  await language(page, "en");
  await setPreview(alpha, false);
  await expect(tabs).toHaveCount(7);
});

// spec: INTEG-001 [M4]
// spec: AI-009 [M4]
// spec: AI-005 [M4]
// OpenRouter: Schlüssel speichern (nur maskiert sichtbar), Verbinden → Verbinde… → Verbunden (8 Modelle) nach genau einem
// Request an `/models`, danach Kontostand über `/key`; Trennen → Nicht verbunden.
test("OpenRouter: Schlüssel, Verbinden mit genau einem Test-Request, Modellanzahl, Kontostand, Trennen", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await setPreview(alpha, true);
  const dialog = await openApiAccess(page);
  await dialog.getByRole("tab", { name: /OpenRouter/ }).click();
  await dialog.getByLabel("API key OpenRouter").fill(`  ${KEY}  `);
  await dialog.getByRole("button", { name: "Save key" }).click();
  await expect(dialog.getByText("Key ••••••••-E2E in the keychain")).toBeVisible();
  await expect(dialog.getByText(KEY)).toHaveCount(0);
  const before = hits.filter((h) => h === "/openrouter/api/v1/models").length;
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  const status = dialog.getByTestId("ai-account-status-openrouter");
  await expect(status).toHaveText("Connected (8 models)", { timeout: 15_000 });
  expect(hits.filter((h) => h === "/openrouter/api/v1/models").length - before).toBe(1);
  await expect(dialog.locator('[data-col="Limit Remaining"] dd')).toHaveText("5.80");
  await expect(dialog.locator('[data-col="Limit Reset"] dd')).toHaveText("monthly");
  await expect(dialog.getByTestId("integ-status-ai-openrouter")).toHaveText("Connected (8 models)");
  await axe(page, "[role='dialog']");
  await dialog.getByRole("button", { name: "Disconnect" }).click();
  await expect(status).toHaveText("Not connected");
});

// spec: INTEG-001 [M4]
// Ungültiger Schlüssel (HTTP 401) → `Fehler: 401 <Meldung des Anbieters>`.
test("Anthropic mit ungültigem Schlüssel: Fehler: 401 mit Meldung des Anbieters (de/en)", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await setPreview(alpha, true);
  const dialog = await openApiAccess(page);
  await dialog.getByRole("tab", { name: /Anthropic/ }).click();
  await dialog.getByLabel("API key Anthropic").fill(BAD);
  await dialog.getByRole("button", { name: "Save key" }).click();
  // Erst der gespeicherte Schlüssel, dann „Verbinden“: Mit ihm kommt eine Zeile dazu, und der Knopf rutscht nach unten.
  await expect(dialog.locator('[data-ai-key-state="present"]')).toBeVisible();
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  const status = dialog.getByTestId("ai-account-status-anthropic");
  await expect(status).toHaveText(/^Error: 401 .*Invalid fixture credentials/, { timeout: 15_000 });
  await language(page, "de");
  await expect(status).toHaveText(/^Fehler: 401 .*Invalid fixture credentials/);
  await language(page, "en");
});

// spec: AI-006 [M4]
// Server-URL von Ollama im Konto (gemeinsames Feld): nicht erreichbarer Server → Meldung mit URL; Stub-Server → Verbunden.
test("Ollama: Server-URL einstellen, nicht erreichbar mit URL, danach verbunden", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await setPreview(alpha, true);
  const dialog = await openApiAccess(page);
  await dialog.getByRole("tab", { name: /Ollama/ }).click();
  const url = dialog.getByLabel("Server URL");
  await expect(url).toHaveValue("http://localhost:11434");
  await url.fill("http://127.0.0.1:9");
  await dialog.getByRole("button", { name: "Apply" }).click();
  await expect(dialog.getByText("Saved")).toBeVisible();
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  const status = dialog.getByTestId("ai-account-status-ollama");
  await expect(status).toHaveText("Error: Server not reachable (http://127.0.0.1:9)", { timeout: 15_000 });
  await language(page, "de");
  await expect(status).toHaveText("Fehler: Server nicht erreichbar (http://127.0.0.1:9)");
  await language(page, "en");
  await dialog.getByRole("button", { name: "Disconnect" }).click();
  await url.fill(`${base}/ollama`);
  await expect(url).toHaveValue(`${base}/ollama`);
  await dialog.getByRole("button", { name: "Apply" }).click();
  await expect(dialog.getByText("Saved")).toBeVisible();
  type Settings = { aiApp: { providerEndpoints: Record<string, { baseUrl: string | null }> } };
  await expect.poll(async () => (await alpha.invoke<Settings>("settings.get")).aiApp.providerEndpoints.ollama?.baseUrl).toBe(`${base}/ollama`);
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(status).toHaveText("Connected (2 models)", { timeout: 15_000 });
});

// spec: AI-010 [M4]
// spec: AI-001 [M4]
// Preisdialog über die Oberfläche: Modell ohne Preis („Preis unbekannt“) erhält einen Preis (Quelle `user`), „Preise
// zurücksetzen“ entfernt ihn; Fähigkeitsmatrix zeigt die Quellen. Reiter „Konten“ der KI-Einstellungen (gleiche Komponente).
test("Einstellungen KI › Konten: Preis eingeben und zurücksetzen, Fähigkeitsmatrix; axe de/en", async ({ alpha }) => {
  await alpha.open();
  await setPreview(alpha, true);
  const settings = await alpha.openSettings();
  await settings.getByRole("tab", { name: "AI", exact: true }).click();
  const area = settings.locator("[data-ai-area='settings']");
  await area.getByRole("tab", { name: "Accounts", exact: true }).click();
  const accounts = settings.locator("[data-ai-accounts]");
  await accounts.getByRole("tab", { name: /OpenAI/ }).click();
  await accounts.getByLabel("API key OpenAI").fill(KEY);
  await accounts.getByRole("button", { name: "Save key" }).click();
  // Erst der gespeicherte Schlüssel, dann „Verbinden“: Mit ihm kommt eine Zeile dazu, und der Knopf rutscht nach unten.
  await expect(accounts.locator('[data-ai-key-state="present"]')).toBeVisible();
  await accounts.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(accounts.getByTestId("ai-account-status-openai")).toHaveText("Connected (2 models)", { timeout: 15_000 });
  await axe(settings, "[data-ai-accounts]");

  await accounts.getByRole("button", { name: "Prices …" }).click();
  const prices = settings.getByRole("dialog", { name: /^(AI providers|KI-Anbieter) › (Prices|Preise)$/ });
  const unpriced = prices.locator('tr[data-model="openai|fx-unpriced|responses"]');
  await expect(unpriced.locator("[data-ai-price-unknown]")).toHaveText("Price unknown");
  await expect(prices.locator('tr[data-model="openai|gpt-6-luna|responses"] [data-col="Price Source"]')).toHaveText("table");
  await axe(settings, "[role='dialog']");
  await unpriced.getByRole("button", { name: "Enter price for fx-unpriced" }).click();
  await prices.getByLabel("Input $/1M").fill("0.5");
  await prices.getByLabel("Output $/1M").fill("1.5");
  await prices.getByRole("button", { name: "Save price" }).click();
  await expect(unpriced.locator('[data-col="Price Source"]')).toHaveText("user");
  await expect(unpriced.locator('[data-col="Input $/1M"]')).toHaveText("0.50");
  await language(settings, "de");
  await axe(settings, "[role='dialog']");
  await prices.getByRole("button", { name: "Preise zurücksetzen" }).click();
  await expect(unpriced.locator("[data-ai-price-unknown]")).toHaveText("Preis unbekannt");
  await prices.locator("[data-role='ok']").click();

  await accounts.getByRole("button", { name: "Fähigkeiten …" }).click();
  const caps = settings.getByRole("dialog", { name: "KI-Anbieter › Fähigkeiten" });
  await expect(caps.locator('tr[data-model="openai|gpt-6-luna|responses"] [data-col="Structured Output"]')).toHaveText("ja");
  await expect(caps.locator('tr[data-model="openai|gpt-6-luna|responses"] [data-col="Source"]')).toHaveText("Modellkatalog");
  await axe(settings, "[role='dialog']");
});

// spec: AI-005 [M4]
// spec: AI-010 [M4]
// Modellwahl je Aufgabe mit Suche und Preisspalten auf der Konfigurationsseite KI: Werte der verbundenen OpenRouter-Liste,
// `Long Context From 1000` für `M-LC`, Modelle ohne Structured Output ausgegraut mit Hinweis; ein gespeichertes Modell,
// das in der Live-Liste fehlt, wird als „nicht mehr verfügbar“ gemeldet.
test("Konfigurationsseite KI: Modellwahl mit Suche, Preisspalten, Long Context From, nicht mehr verfügbar; axe", async ({ alpha }) => {
  const { page } = alpha;
  await alpha.open();
  await setPreview(alpha, true);
  const dto = await alpha.invoke<{ config: Record<string, Record<string, unknown>> }>("config.get");
  await alpha.invoke("config.set", {
    ...dto,
    config: {
      ...dto.config,
      ai: { ...(dto.config.ai ?? {}), tasks: { "suggest-title": { model: { provider: "openrouter", model: "retired-model-1", endpoint: "chat-completions" }, fallback: [] } } },
    },
  });
  await alpha.invoke("ai.accountsTest", { action: "saveKey", provider: "openrouter", key: KEY, remember: true });
  const handle = await alpha.invoke<{ opId: string }>("ai.accountsTest", { action: "connect", provider: "openrouter" });
  expect(handle.opId).toBeTruthy();
  await expect.poll(async () => {
    const v = await alpha.invoke<{ accounts: { provider: string; state: string }[] }>("ai.accountsList");
    return v.accounts.find((a) => a.provider === "openrouter")?.state;
  }, { timeout: 15_000 }).toBe("connected");
  await page.evaluate(async () => {
    const path = "/src/features/config/frame/store.ts";
    (await import(/* @vite-ignore */ path)).openConfig({ anchor: "ai.tasks" });
  });
  const title = page.locator('[data-ai-tasks] tr[data-task="suggest-title"]');
  await expect(title.locator("[data-ai-unavailable] [role='alert']")).toHaveText("Model retired-model-1 is no longer available from the provider");
  await title.getByRole("button", { name: "Search models for suggest-title" }).click();
  const picker = page.getByRole("dialog", { name: "Model selection for suggest-title" });
  await expect(picker.locator('tr[data-model="openrouter|fx/priced|chat-completions"] [data-col="Input $/1M"]')).toHaveText("3.00");
  await expect(picker.locator('tr[data-model="openrouter|fx/fees-vision|chat-completions"] [data-col="Per Request $"]')).toHaveText("0.0010");
  await expect(picker.locator('tr[data-model="openrouter|fx/m-lc|chat-completions"] [data-col="Long Context From"]')).toHaveText("1000");
  const plain = picker.locator('tr[data-model="openrouter|fx/plain-1|chat-completions"]');
  await expect(plain).toHaveAttribute("aria-disabled", "true");
  await expect(plain.locator("[data-ai-picker-blocked]")).toContainText("structured_output");
  await axe(page, "[data-ai-picker]");
  await picker.getByRole("searchbox").fill("m-lc");
  await expect(picker.locator("tbody tr")).toHaveCount(1);
  await picker.getByRole("button", { name: "Choose fx/m-lc" }).click();
  await expect(title.locator("[data-ai-unavailable]")).toHaveCount(0);
  await axe(page, "[data-page-id='ai']");
});
