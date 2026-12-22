// Unabhängige Abnahme M4-U03 (Oberfläche), nur aus der Spec abgeleitet: INTEG-001 (Status-Texte der vier Zustände, ein
// Test-Request je Klick, zehn Einträge im Dialog „API-Zugriff“ in 1.1), INTEG-002/AI-009 (maskierte Anzeige, „aus
// Umgebungsvariable“, kein Klartext im DOM), AI-005 (Kontostand, Spalten der Modellauswahl, `Long Context From`, ausgegraut),
// AI-001 (Spalten der Fähigkeitsmatrix), AI-010 (Spalten der Preistabelle, „Preis unbekannt“, „Preis möglicherweise
// veraltet“, Meldung „nicht mehr verfügbar“ nach INTEG-160), UI-004 (Schalter aus = nichts von den Konten sichtbar).
// Fixture: MockCore mit Handlern für `ai.accountsList` und `ai.accountsTest` (Operationen über `useSession().ops`).
// acceptance: independent
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { setAiPreview } from "../../preview";
import type { ModelOption, TaskRow } from "../api";
import { AccountPanel } from "./AccountPanel";
import { AiAccounts } from "./AiAccounts";
import type { AccountView, AccountsView, ModelView } from "./api";
import { useAccounts } from "./api";
import { CapabilityMatrix } from "./CapabilityMatrix";
import { ModelPicker, UnavailableNotice } from "./ModelPicker";
import { PricesTable } from "./PricesTable";
import { ApiAccessDialog } from "../../../integrations/ApiAccessDialog";
import { openApiAccess, useIntegrations } from "../../../integrations/store";
import integFixture from "../../../integrations/fixtures/integ-ui.json";

const MASK = "••••••••";
const SECRET = "sk-TEST-U03-UI-abcd";

const key = (over: Partial<AccountView["key"]> = {}): AccountView["key"] => ({
  status: "missing",
  source: null,
  masked: null,
  envVar: "OPENSPIDER_AI_KEY_OPENAI",
  message: null,
  ...over,
});

const acc = (provider: AccountView["provider"], over: Partial<AccountView> = {}): AccountView => ({
  provider,
  state: "disconnected",
  error: null,
  key: provider === "ollama" ? key({ status: "not-required", envVar: null }) : key(),
  modelCount: null,
  balance: null,
  serverUrl: null,
  defaultServerUrl: provider === "ollama" ? "http://localhost:11434" : null,
  live: false,
  ...over,
});

const price = (over: Partial<NonNullable<ModelView["price"]>> = {}): NonNullable<ModelView["price"]> => ({
  inputPerMillion: "1.00",
  outputPerMillion: "5.00",
  cacheReadPerMillion: "0.00",
  cacheWritePerMillion: "0.00",
  batchDiscountPercent: null,
  longContextFrom: null,
  regionalUpliftPercent: null,
  perRequest: "0.0000",
  perImage: "0.0000",
  source: "api",
  verifiedAt: null,
  stale: false,
  ...over,
});

const caps = { text: true, structuredOutput: true, vision: false, embeddings: false, decisions: false, batch: false, pricesViaApi: true, local: false };
const model = (m: string, over: Partial<ModelView> = {}): ModelView => ({
  provider: "openrouter",
  model: m,
  endpoint: "chat-completions",
  name: null,
  context: 200000,
  live: true,
  capabilities: caps,
  capabilitiesKnown: true,
  capabilitySource: "live",
  price: price(),
  overridden: false,
  ...over,
});

let core: MockCore;
let view: AccountsView;
let opSeq = 0;
const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);

function finish(opId: string, result: AccountsView) {
  act(() => {
    useSession.setState((s) => ({
      ops: { ...s.ops, [opId]: { opId, labelKey: "op-ai-accounts", done: 1, total: 1, state: "done", result: result as never, error: null } },
    }));
  });
}

beforeEach(async () => {
  core = new MockCore();
  view = { accounts: ["anthropic", "openai", "openrouter", "ollama"].map((p) => acc(p as AccountView["provider"])), models: [], live: {} };
  core.handlers.set("ai.accountsList", () => structuredClone(view));
  core.handlers.set("ai.accountsTest", () => ({ opId: `u03-op-${++opSeq}`, labelKey: "op-ai-accounts", cancellable: false }));
  setClient(createClient(core.transport("main")));
  useSession.setState({ ops: {} });
  useAccounts.setState({ view: null, error: null, pending: {} });
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "de", languageSetting: "system" });
  await usePrefs.getState().load();
  await act(async () => {
    await setAiPreview(true);
    await setLanguage("de");
  });
});

afterEach(() => {
  cleanup();
  setClient(null);
});

const setView = (v: AccountsView) => act(() => useAccounts.setState({ view: v, error: null, pending: {} }));
const status = (p: string) => screen.getByTestId(`ai-account-status-${p}`);

describe("INTEG-001 Status eines KI-Eintrags", () => {
  // spec: INTEG-001 [M4]
  it("zeigt genau einen der vier Zustände mit den Texten aus INTEG-001", () => {
    setView(view);
    render(<AccountPanel provider="openai" />);
    expect(status("openai").textContent).toBe("Nicht verbunden");
    setView({ ...view, accounts: [acc("openai", { state: "connecting" })] });
    expect(status("openai").textContent).toBe("Verbinde…");
    setView({ ...view, accounts: [acc("openai", { state: "connected", modelCount: 2, live: true })] });
    expect(status("openai").textContent).toMatch(/^Verbunden \(.+\)$/);
    setView({ ...view, accounts: [acc("openai", { state: "error", error: { kind: "http", status: 401, message: "Invalid fixture credentials" } })] });
    expect(status("openai").textContent).toBe("Fehler: 401 Invalid fixture credentials");
    setView({ ...view, accounts: [acc("openai", { state: "error", error: { kind: "timeout", seconds: 30 } })] });
    expect(status("openai").textContent).toBe("Fehler: Zeitüberschreitung nach 30 s");
  });

  // spec: INTEG-160 [M4]
  // spec: AI-006 [M4]
  it("Ollama ohne Server: `Fehler: Server nicht erreichbar (http://localhost:11434)`", () => {
    setView({ ...view, accounts: [acc("ollama", { state: "error", error: { kind: "unreachable", url: "http://localhost:11434" } })] });
    render(<AccountPanel provider="ollama" />);
    expect(status("ollama").textContent).toBe("Fehler: Server nicht erreichbar (http://localhost:11434)");
    expect(screen.queryByLabelText(/API-Schlüssel/)).toBeNull();
  });

  // spec: INTEG-001 [M4]
  it("zwei schnelle Klicks auf „Verbinden“ lösen genau einen Test aus; währenddessen `Verbinde…`", async () => {
    setView(view);
    render(<AccountPanel provider="anthropic" />);
    const btn = screen.getByRole("button", { name: "Verbinden" });
    fireEvent.click(btn);
    fireEvent.click(btn);
    await waitFor(() => expect(calls("ai.accountsTest")).toHaveLength(1));
    expect(status("anthropic").textContent).toBe("Verbinde…");
    fireEvent.click(screen.getByRole("button", { name: "Verbinden" }));
    expect(calls("ai.accountsTest")).toHaveLength(1);
    finish("u03-op-1", { ...view, accounts: [acc("anthropic", { state: "connected", modelCount: 4, live: true })] });
    await waitFor(() => expect(status("anthropic").textContent).toMatch(/^Verbunden/));
    expect(screen.getByText("4 Modelle verfügbar")).toBeTruthy();
  });
});

describe("AI-009 / INTEG-002 Schlüsselanzeige", () => {
  // spec: AI-009 [M4]
  // spec: INTEG-002 [M4]
  it("maskiert (letzte vier Zeichen), „aus Umgebungsvariable“, eingegebener Schlüssel verschwindet nach dem Speichern", async () => {
    setView({ ...view, accounts: [acc("openai", { key: key({ status: "present", source: "environment", masked: `${MASK}-009` }) })] });
    const { container, unmount } = render(<AccountPanel provider="openai" />);
    expect(container.textContent).toContain(`${MASK}-009`);
    expect(container.textContent).toMatch(/aus Umgebungsvariable/);
    unmount();

    setView(view);
    const r = render(<AccountPanel provider="anthropic" />);
    const field = screen.getByLabelText(/API-Schlüssel Anthropic/) as HTMLInputElement;
    expect(field.type).toBe("password");
    fireEvent.change(field, { target: { value: SECRET } });
    fireEvent.click(screen.getByRole("button", { name: "Schlüssel speichern" }));
    await waitFor(() => expect(calls("ai.accountsTest")).toHaveLength(1));
    expect(calls("ai.accountsTest")[0]?.args).toMatchObject({ action: "saveKey", provider: "anthropic", key: SECRET, remember: true });
    finish(`u03-op-${opSeq}`, { ...view, accounts: [acc("anthropic", { key: key({ status: "present", source: "keychain", masked: `${MASK}abcd` }) })] });
    await waitFor(() => expect(r.container.textContent).toContain(`${MASK}abcd`));
    expect((screen.getByLabelText(/API-Schlüssel Anthropic/) as HTMLInputElement).value).toBe("");
    expect(r.container.innerHTML).not.toContain(SECRET);
    expect(document.body.innerHTML).not.toContain(SECRET);
  });
});

describe("AI-005 Kontostand", () => {
  // spec: AI-005 [M4]
  it("zeigt `Limit Remaining 5.80` und `Limit Reset monthly`; ohne Limit „unbegrenzt“", () => {
    const balance = { limit: "10.00", limitRemaining: "5.80", unlimited: false, limitReset: "monthly", usageTotal: "42.00", usageDay: "1.50", usageWeek: "7.25", usageMonth: "30.00", error: null };
    setView({ ...view, accounts: [acc("openrouter", { state: "connected", modelCount: 8, balance, live: true })] });
    const { container, unmount } = render(<AccountPanel provider="openrouter" />);
    const cell = (c: string) => container.querySelector(`[data-col="${c}"] dd`)?.textContent;
    expect(cell("Limit Remaining")).toBe("5.80");
    expect(cell("Limit Reset")).toBe("monthly");
    for (const c of ["Limit", "Limit Remaining", "Limit Reset", "Usage (Total)", "Usage (Day)", "Usage (Week)", "Usage (Month)"]) {
      expect(container.querySelector(`[data-col="${c}"]`), c).not.toBeNull();
    }
    unmount();
    setView({ ...view, accounts: [acc("openrouter", { state: "connected", modelCount: 8, live: true, balance: { ...balance, limit: null, limitRemaining: null, unlimited: true, limitReset: null } })] });
    const r = render(<AccountPanel provider="openrouter" />);
    expect(r.container.querySelector(`[data-col="Limit Remaining"] dd`)?.textContent).toBe("unbegrenzt");
  });
});

describe("AI-001 / AI-010 Dialoge", () => {
  // spec: AI-001 [M4]
  it("Fähigkeitsmatrix: Spalten Text … Local, Werte je Modell", () => {
    render(<CapabilityMatrix models={[model("mock/vision", { capabilities: { ...caps, vision: true } })]} />);
    const heads = screen.getAllByRole("columnheader").map((h) => h.textContent);
    for (const c of ["Text", "Structured Output", "Vision", "Embeddings", "Decisions", "Batch", "Prices via API", "Local"]) expect(heads).toContain(c);
    const row = screen.getByRole("row", { name: /mock\/vision/ });
    expect(within(row).getAllByRole("cell").find((c) => c.getAttribute("data-col") === "Vision")?.textContent).toBe("ja");
    expect(within(row).getAllByRole("cell").find((c) => c.getAttribute("data-col") === "Local")?.textContent).toBe("nein");
  });

  // spec: AI-010 [M4]
  it("Preistabelle: Spalten aus AI-010, „Preis unbekannt“, Quelle und Hinweis „Preis möglicherweise veraltet“", () => {
    render(
      <PricesTable
        models={[
          model("gpt-6-luna", { provider: "openai", endpoint: "decisions", price: price({ source: "table", verifiedAt: "2026-07-01", stale: true }) }),
          model("mock-claude-b", { provider: "anthropic", endpoint: "messages", price: null }),
          model("mock/text", { price: price({ source: "user" }), overridden: true }),
        ]}
      />,
    );
    const heads = screen.getAllByRole("columnheader").map((h) => h.textContent).filter((t) => t);
    expect(heads.slice(0, 13)).toEqual([
      "Provider", "Model", "Endpoint", "Input $/1M", "Output $/1M", "Cache Read $/1M", "Batch Discount", "Long Context From",
      "Regional Uplift %", "Per Request $", "Per Image $", "Price Source", "Verified At",
    ]);
    expect(screen.getByRole("row", { name: /mock-claude-b/ }).textContent).toContain("Preis unbekannt");
    const stale = screen.getByRole("row", { name: /gpt-6-luna/ });
    expect(stale.textContent).toContain("Preis möglicherweise veraltet");
    expect(stale.textContent).toContain("table");
    expect(screen.getByRole("row", { name: /mock\/text/ }).textContent).toContain("user");
  });

  // spec: AI-010 [M4]
  it("Preis speichern sendet die Eingabe als Überschreibung je (Modell, Endpunkt); „Preise zurücksetzen“ sendet `resetPrices`", async () => {
    render(<PricesTable models={[model("mock-claude-b", { provider: "anthropic", endpoint: "messages", price: null }), model("mock/text", { overridden: true })]} />);
    fireEvent.click(screen.getByRole("button", { name: "Preis für mock-claude-b eingeben" }));
    fireEvent.change(screen.getByLabelText("Input $/1M"), { target: { value: "2" } });
    fireEvent.change(screen.getByLabelText("Output $/1M"), { target: { value: "10" } });
    fireEvent.click(screen.getByRole("button", { name: "Preis speichern" }));
    await waitFor(() => expect(calls("ai.accountsTest")).toHaveLength(1));
    expect(calls("ai.accountsTest")[0]?.args).toMatchObject({
      action: "setPrice", provider: "anthropic", model: "mock-claude-b", endpoint: "messages",
      price: { inputPerMillion: "2", outputPerMillion: "10" },
    });
    finish(`u03-op-${opSeq}`, view);
    fireEvent.click(screen.getByRole("button", { name: "Preise zurücksetzen" }));
    await waitFor(() => expect(calls("ai.accountsTest")).toHaveLength(2));
    expect(calls("ai.accountsTest")[1]?.args).toMatchObject({ action: "resetPrices" });
  });
});

const option = (m: string, over: Partial<ModelOption> = {}): ModelOption => ({
  provider: "openrouter",
  model: m,
  endpoint: "chat-completions",
  source: "live",
  capabilitiesKnown: true,
  assignable: true,
  missing: [],
  reasoningLevels: [],
  maxOutputTokens: null,
  ...over,
});

const taskRow = (over: Partial<TaskRow> = {}): TaskRow =>
  ({
    task: "decision",
    model: null,
    fallback: [],
    defaultModel: null,
    defaultFallback: [],
    isDefault: true,
    effectiveModel: null,
    effectiveFallback: [],
    models: [],
    reasoning: null,
    maxTokens: null,
    temperature: null,
    maxInputChars: null,
    status: null,
    plannedModel: null,
    assignmentError: null,
    ...over,
  }) as TaskRow;

describe("AI-005 / AI-010 Modellwahl", () => {
  // spec: AI-005 [M4]
  it("Spalten Model, Context, Input/Output $/1M, Per Request/Image $, Long Context From 1000, Structured Output, Vision; ohne Structured Output ausgegraut", async () => {
    const v: AccountsView = {
      ...view,
      models: [
        model("mock/global-a", { price: price({ longContextFrom: 1000, inputPerMillion: "1.00", outputPerMillion: "2.00" }) }),
        model("mock/embedding", { capabilities: { ...caps, structuredOutput: false } }),
      ],
      live: { openrouter: true },
    };
    const row = taskRow({ models: [option("mock/global-a"), option("mock/embedding", { assignable: false, missing: ["Structured Output"] })] });
    render(<ModelPicker row={row} view={v} onPick={() => undefined} />);
    fireEvent.click(screen.getByRole("button", { name: /Modelle für decision durchsuchen/ }));
    const dialog = await screen.findByRole("dialog");
    const heads = within(dialog).getAllByRole("columnheader").map((h) => h.textContent);
    for (const c of ["Model", "Context", "Input $/1M", "Output $/1M", "Per Request $", "Per Image $", "Long Context From", "Structured Output", "Vision"]) {
      expect(heads).toContain(c);
    }
    const lc = within(dialog).getByRole("row", { name: /mock\/global-a/ });
    expect(lc.querySelector('[data-col="Long Context From"]')?.textContent).toBe("1000");
    const grey = within(dialog).getByRole("row", { name: /mock\/embedding/ });
    expect(grey.getAttribute("aria-disabled")).toBe("true");
    expect(grey.textContent).toContain("Structured Output");
    expect((within(grey).getByRole("button", { name: /mock\/embedding wählen/ }) as HTMLButtonElement).disabled || within(grey).getByRole("button", { name: /mock\/embedding wählen/ }).getAttribute("aria-disabled") === "true").toBe(true);
  });

  // spec: AI-010 [M4]
  // spec: INTEG-160 [M4]
  it("gewähltes Modell fehlt in der Live-Liste → „Modell <name> ist beim Anbieter nicht mehr verfügbar“; ohne Liste keine Meldung", () => {
    const v: AccountsView = { ...view, models: [model("mock/text")], live: { openrouter: true } };
    const row = taskRow({ model: { provider: "openrouter", model: "retired-model-1", endpoint: "chat-completions" }, models: [option("mock/text")] });
    const r = render(<UnavailableNotice row={row} view={v} onReplace={() => undefined} />);
    expect(screen.getByRole("alert").textContent).toBe("Modell retired-model-1 ist beim Anbieter nicht mehr verfügbar");
    r.unmount();
    render(<UnavailableNotice row={row} view={{ ...v, live: {} }} onReplace={() => undefined} />);
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("UI-004 Schalter „KI (Vorschau)“ und INTEG-001 Einträge in 1.1", () => {
  // spec: UI-004 [M4]
  it("Schalter aus: Reiter „Konten“ zeigt nichts und ruft keinen Konten-Command", async () => {
    await act(async () => {
      await setAiPreview(false);
    });
    const { container } = render(<AiAccounts />);
    expect(container.innerHTML).toBe("");
    await new Promise((r) => setTimeout(r, 20));
    expect(calls("ai.accountsList")).toHaveLength(0);
    expect(calls("ai.accountsTest")).toHaveLength(0);
  });

  // spec: INTEG-001 [M4]
  // spec: UI-004 [M4]
  it("Dialog „API-Zugriff“: mit Schalter zehn Einträge (vier unter „KI“, kein Gemini), ohne Schalter sechs", async () => {
    core.handlers.set("api.list", () => structuredClone(integFixture.sources));
    core.handlers.set("api.status", () => []);
    core.handlers.set("api.getSettings", (args) => {
      const kind = (args as { kind: string }).kind;
      return { kind, values: structuredClone((integFixture.settings as Record<string, unknown>)[kind]) };
    });
    useIntegrations.setState({ dialog: null, apiMode: false, crawlUrl: null });
    render(<ApiAccessDialog />);
    act(() => openApiAccess("psi"));
    const dialog = await screen.findByRole("dialog");
    // Nur die Einträge der Liste (Unterreiter eines Eintrags zählen nicht).
    const entries = (d: HTMLElement) =>
      within(d)
        .getAllByRole("tab")
        .filter((t) => /^(ga4|gsc|psi|majestic|ahrefs|moz|ai-[a-z]+)$/.test(t.getAttribute("data-key") ?? ""));
    await waitFor(() => expect(entries(dialog)).toHaveLength(11));
    const names = entries(dialog).map((t) => t.textContent ?? "");
    for (const p of ["Anthropic", "OpenAI", "OpenRouter", "Ollama", "Gemini"]) expect(names.some((n) => n.includes(p))).toBe(true);
    expect(names.some((n) => /Gemini/i.test(n))).toBe(false);
    await act(async () => {
      await setAiPreview(false);
    });
    await waitFor(() => expect(entries(screen.getByRole("dialog"))).toHaveLength(6));
  });
});
