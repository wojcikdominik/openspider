// M4-U03: KI-Konten in der Oberfläche gegen den Mock-Kern. Dialog „API-Zugriff“ mit Gruppe „KI“ (zehn Einträge in 1.1, K4-58),
// Statusautomat und -texte (INTEG-001), Herkunft „aus Umgebungsvariable“ (AI-009), Kontostand (AI-005), Modellauswahl mit Suche,
// Preisspalten und `Long Context From` (AI-005, K4-59 (a)), Meldung „nicht mehr verfügbar“ (AI-010), Preisdialog (AI-010),
// Hinweis „Preis möglicherweise veraltet“ im Kostenvoranschlag (AI-010), Fähigkeitsmatrix (AI-001), Schalter aus.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { makeT, setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { IntegrationsHost } from "../../../integrations/IntegrationsHost";
import { openApiAccess, useIntegrations } from "../../../integrations/store";
import { EstimateBody } from "../../cost/EstimateDialog";
import { setAiPreview } from "../../preview";
import type { CostEstimateView, ModelOption, TaskRow } from "../api";
import { TaskTableView } from "../TaskTable";
import { AiAccounts } from "./AiAccounts";
import type { AccountView, AccountsView, ModelView } from "./api";
import { useAccounts } from "./api";
import { CapabilityMatrix } from "./CapabilityMatrix";
import { ModelPicker, PICKER_COLUMNS, UnavailableNotice } from "./ModelPicker";
import { PRICE_COLUMNS, PricesTable } from "./PricesTable";
import { allowedActions, errorMessage, statusText } from "./status";

const NO_KEY = { status: "missing", source: null, masked: null, envVar: null, message: null } as const;

function account(provider: AccountView["provider"], over: Partial<AccountView> = {}): AccountView {
  return {
    provider,
    state: "disconnected",
    error: null,
    key: provider === "ollama" ? { ...NO_KEY, status: "not-required" } : { ...NO_KEY, envVar: `OPENSPIDER_AI_KEY_${provider.toUpperCase()}` },
    modelCount: null,
    balance: null,
    serverUrl: null,
    defaultServerUrl: provider === "ollama" ? "http://localhost:11434" : null,
    live: false,
    ...over,
  };
}

const CAPS = { text: true, structuredOutput: true, vision: false, embeddings: false, decisions: false, batch: false, pricesViaApi: true, local: false };

function orModel(model: string, over: Partial<ModelView> = {}): ModelView {
  return {
    provider: "openrouter",
    model,
    endpoint: "chat-completions",
    name: null,
    context: 128000,
    live: true,
    capabilities: CAPS,
    capabilitiesKnown: true,
    capabilitySource: "live",
    price: {
      inputPerMillion: "1.00",
      outputPerMillion: "2.00",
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
    },
    overridden: false,
    ...over,
  };
}

const PRICED = orModel("fx/priced", { price: { ...orModel("x").price!, inputPerMillion: "3.00", outputPerMillion: "15.00" } });
const FEES = orModel("fx/fees-vision", { capabilities: { ...CAPS, vision: true }, price: { ...orModel("x").price!, perRequest: "0.0010", perImage: "0.0020" } });
const MLC = orModel("fx/m-lc", { price: { ...orModel("x").price!, longContextFrom: 1000 } });
const PLAIN = orModel("fx/plain-1", { capabilities: { ...CAPS, structuredOutput: false } });
const UNPRICED = orModel("mock-embedding", { provider: "openai", endpoint: "responses", capabilitySource: "catalog", price: null, capabilities: { ...CAPS, pricesViaApi: false } });

function view(over: Partial<AccountsView> = {}): AccountsView {
  return {
    accounts: [account("anthropic"), account("openai"), account("openrouter"), account("ollama")],
    models: [PRICED, FEES, MLC, PLAIN, UNPRICED],
    live: { anthropic: false, openai: false, openrouter: true, ollama: false },
    ...over,
  };
}

const option = (m: ModelView, assignable = true, missing: string[] = []): ModelOption => ({
  provider: m.provider,
  model: m.model,
  endpoint: m.endpoint as ModelOption["endpoint"],
  source: "live",
  capabilitiesKnown: true,
  assignable,
  missing,
  reasoningLevels: [],
  maxOutputTokens: null,
});

function row(over: Partial<TaskRow> = {}): TaskRow {
  return {
    task: "suggest-title",
    model: null,
    fallback: [],
    defaultModel: null,
    defaultFallback: [],
    isDefault: true,
    effectiveModel: null,
    effectiveFallback: [],
    models: [option(PRICED), option(FEES), option(MLC), option(PLAIN, false, ["structured_output"])],
    reasoning: null,
    maxTokens: null,
    temperature: null,
    maxInputChars: null,
    status: null,
    plannedModel: null,
    assignmentError: null,
    ...over,
  };
}

let core: MockCore;
let current: AccountsView;
let opSeq = 0;
const calls = (action: string) => core.calls.filter((c) => c.cmd === "ai.accountsTest" && (c.args as { action?: string }).action === action);

function finishOp(opId: string, result: AccountsView) {
  act(() => {
    useSession.setState((s) => ({ ops: { ...s.ops, [opId]: { opId, labelKey: "op-ai-accounts", done: 1, total: 1, state: "done", result: result as never, error: null } } }));
  });
}

beforeEach(async () => {
  core = new MockCore();
  setClient(createClient(core.transport("main")));
  usePrefs.setState({ loaded: false, dto: null, appearance: DEFAULT_APPEARANCE, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
  await setLanguage("en");
  useSession.setState({ ops: {} });
  useAccounts.setState({ view: null, error: null, pending: {} });
  useIntegrations.setState({ dialog: null, apiMode: false, crawlUrl: null });
  current = view();
  core.handlers.set("ai.accountsList", () => structuredClone(current));
  core.handlers.set("api.list", () => []);
  core.handlers.set("api.getSettings", (args) => ({ kind: (args as { kind: string }).kind, values: {} }));
  core.handlers.set("ai.accountsTest", () => ({ opId: `op-acc-${++opSeq}`, labelKey: "op-ai-accounts", cancellable: false }));
});

afterEach(async () => {
  cleanup();
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Dialog „API-Zugriff“, Gruppe „KI“", () => {
  // spec: INTEG-001 [M4]
  // spec: AI-009 [M4]
  it("zeigt mit Schalter zehn Einträge (vier unter KI, ohne Gemini), ohne Schalter die sechs bisherigen und keinen KI-Aufruf", async () => {
    render(<IntegrationsHost />);
    act(() => openApiAccess("ga4"));
    const dialog = await screen.findByRole("dialog", { name: "API access" });
    const tabs = () => within(within(dialog).getByRole("tablist", { name: "Integrations" })).getAllByRole("tab");
    expect(tabs()).toHaveLength(7);
    expect(core.calls.some((c) => c.cmd.startsWith("ai."))).toBe(false);

    await act(async () => {
      await setAiPreview(true);
    });
    await waitFor(() => expect(tabs()).toHaveLength(12));
    expect(tabs().slice(6).map((t) => t.textContent)).toEqual([
      "AIAnthropicNot connected",
      "AIOpenAINot connected",
      "AIOpenRouterNot connected",
      "AIOllamaNot connected",
      "AIGeminiNot connected",
      "AccountevnxtNot connected",
    ]);
    expect(tabs().some((t) => /Gemini/.test(t.textContent ?? ""))).toBe(true);

    await act(async () => {
      await setAiPreview(false);
    });
    await waitFor(() => expect(tabs()).toHaveLength(7));
  });

  // spec: INTEG-001 [M4]
  // Verbinden → Verbinde… → Verbunden (n Modelle); genau ein Aufruf je Klick; Trennen → Nicht verbunden.
  it("Verbinden zeigt Verbinde… bis zum Ende der Operation, dann Verbunden mit Modellanzahl; Trennen", async () => {
    await act(async () => {
      await setAiPreview(true);
    });
    render(<IntegrationsHost />);
    act(() => openApiAccess("ga4"));
    const dialog = await screen.findByRole("dialog", { name: "API access" });
    fireEvent.click(within(dialog).getByRole("tab", { name: /OpenRouter/ }));
    const status = () => screen.getByTestId("ai-account-status-openrouter");
    await waitFor(() => expect(status()).toHaveTextContent("Not connected"));
    fireEvent.click(within(dialog).getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(status()).toHaveTextContent("Connecting…"));
    expect(screen.getByTestId("integ-status-ai-openrouter")).toHaveTextContent("Connecting…");
    expect(calls("connect")).toHaveLength(1);
    current = view({
      accounts: [account("anthropic"), account("openai"), account("openrouter", { state: "connected", modelCount: 8, live: true }), account("ollama")],
    });
    finishOp(`op-acc-${opSeq}`, current);
    await waitFor(() => expect(status()).toHaveTextContent("Connected (8 models)"));
    expect(within(dialog).getByRole("button", { name: "Connect" })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole("button", { name: "Disconnect" }));
    await waitFor(() => expect(calls("disconnect")).toHaveLength(1));
    current = view();
    finishOp(`op-acc-${opSeq}`, current);
    await waitFor(() => expect(status()).toHaveTextContent("Not connected"));
    expect(calls("connect")).toHaveLength(1);
  });
});

describe("Statusautomat und Texte", () => {
  // spec: INTEG-001 [M4]
  it("genau einer der vier Status; Fehlertexte für 401, Zeitüberschreitung, nicht erreichbaren Server (de/en)", () => {
    const en = makeT("en");
    const de = makeT("de");
    expect(statusText(de, account("openai"))).toBe("Nicht verbunden");
    expect(statusText(de, account("openai"), true)).toBe("Verbinde…");
    expect(statusText(de, account("openai", { state: "connected", modelCount: 2 }))).toBe("Verbunden (2 Modelle)");
    expect(statusText(en, account("openai", { state: "error", error: { kind: "http", status: 401, message: "Invalid fixture credentials" } }))).toBe(
      "Error: 401 Invalid fixture credentials",
    );
    expect(statusText(de, account("openai", { state: "error", error: { kind: "http", status: 403, message: "Forbidden" } }))).toBe("Fehler: 403 Forbidden");
    expect(statusText(de, account("openai", { state: "error", error: { kind: "timeout", seconds: 30 } }))).toBe("Fehler: Zeitüberschreitung nach 30 s");
    expect(statusText(en, account("openai", { state: "error", error: { kind: "timeout", seconds: 30 } }))).toBe("Error: Timed out after 30 s");
    expect(errorMessage(de, { kind: "unreachable", url: "http://localhost:11434" })).toBe("Server nicht erreichbar (http://localhost:11434)");
    expect(allowedActions("disconnected")).toEqual({ connect: true, disconnect: false });
    expect(allowedActions("connecting")).toEqual({ connect: false, disconnect: false });
    expect(allowedActions("connected")).toEqual({ connect: false, disconnect: true });
    expect(allowedActions("error")).toEqual({ connect: false, disconnect: true });
    expect(allowedActions("disconnected", true)).toEqual({ connect: false, disconnect: false });
  });
});

describe("Reiter „Konten“", () => {
  // spec: AI-009 [M4]
  it("zeigt „aus Umgebungsvariable“, maskiert; Schlüssel speichern sendet saveKey mit „merken“", async () => {
    current = view({
      accounts: [
        account("anthropic", { key: { status: "present", source: "environment", masked: "••••••••-009", envVar: "OPENSPIDER_AI_KEY_ANTHROPIC", message: null } }),
        account("openai"),
        account("openrouter"),
        account("ollama"),
      ],
    });
    await act(async () => {
      await setAiPreview(true);
    });
    render(<AiAccounts />);
    await waitFor(() => expect(screen.getByText("Key ••••••••-009 from environment variable (OPENSPIDER_AI_KEY_ANTHROPIC)")).toBeInTheDocument());
    fireEvent.change(screen.getByLabelText("API key Anthropic"), { target: { value: "sk-TEST-AI-009" } });
    fireEvent.click(screen.getByRole("button", { name: "Save key" }));
    await waitFor(() => expect(calls("saveKey")).toHaveLength(1));
    expect(calls("saveKey")[0]!.args).toEqual({ action: "saveKey", provider: "anthropic", key: "sk-TEST-AI-009", remember: true });
  });

  // spec: AI-005 [M4]
  it("Kontostand: Limit Remaining 5.80, Limit Reset monthly; Variante unbegrenzt", async () => {
    const balance = { limit: "10.00", limitRemaining: "5.80", unlimited: false, limitReset: "monthly", usageTotal: "42.00", usageDay: "1.50", usageWeek: "7.25", usageMonth: "30.00", error: null };
    current = view({ accounts: [account("anthropic"), account("openai"), account("openrouter", { state: "connected", modelCount: 8, balance }), account("ollama")] });
    await act(async () => {
      await setAiPreview(true);
    });
    const { container } = render(<AiAccounts />);
    fireEvent.click(await screen.findByRole("tab", { name: /OpenRouter/ }));
    await waitFor(() => expect(container.querySelector('[data-col="Limit Remaining"]')).not.toBeNull());
    expect(container.querySelector('[data-col="Limit Remaining"]')!.textContent).toBe("Limit Remaining5.80");
    expect(container.querySelector('[data-col="Limit Reset"]')!.textContent).toBe("Limit Resetmonthly");
    act(() => {
      useAccounts.setState({
        view: view({ accounts: [account("anthropic"), account("openai"), account("openrouter", { state: "connected", modelCount: 8, balance: { ...balance, limit: null, limitRemaining: null, unlimited: true, limitReset: null } }), account("ollama")] }),
      });
    });
    await act(async () => {
      await setLanguage("de");
    });
    expect(container.querySelector('[data-col="Limit Remaining"]')!.textContent).toBe("Limit Remainingunbegrenzt");
  });

  // spec: AI-009 [M4]
  it("Schalter aus: keine Oberfläche, kein KI-Aufruf", () => {
    const { container } = render(<AiAccounts />);
    expect(container.innerHTML).toBe("");
    expect(core.calls.some((c) => c.cmd.startsWith("ai."))).toBe(false);
  });
});

describe("Modellwahl mit Suche und Preisspalten", () => {
  // spec: AI-005 [M4]
  it("Spalten der Spec, Preise je 1 Mio., Gebühren, Long Context From 1000 für M-LC, ausgegraut mit Hinweis, Suche", async () => {
    const onPick = vi.fn();
    render(<ModelPicker row={row()} view={view()} onPick={onPick} />);
    fireEvent.click(screen.getByRole("button", { name: "Search models for suggest-title" }));
    const dialog = await screen.findByRole("dialog", { name: "Model selection for suggest-title" });
    const headers = within(dialog).getAllByRole("columnheader").map((h) => h.textContent);
    expect(headers.slice(1, 1 + PICKER_COLUMNS.length)).toEqual([...PICKER_COLUMNS]);
    const tr = (m: string) => dialog.querySelector(`tr[data-model="openrouter|${m}|chat-completions"]`)!;
    expect(tr("fx/priced").querySelector('[data-col="Input $/1M"]')!.textContent).toBe("3.00");
    expect(tr("fx/fees-vision").querySelector('[data-col="Per Request $"]')!.textContent).toBe("0.0010");
    expect(tr("fx/fees-vision").querySelector('[data-col="Per Image $"]')!.textContent).toBe("0.0020");
    expect(tr("fx/fees-vision").querySelector('[data-col="Vision"]')!.textContent).toBe("yes");
    expect(tr("fx/m-lc").querySelector('[data-col="Long Context From"]')!.textContent).toBe("1000");
    expect(tr("fx/plain-1").getAttribute("aria-disabled")).toBe("true");
    expect(tr("fx/plain-1").querySelector("[data-ai-picker-blocked]")!.textContent).toBe("Not selectable – missing: structured_output");
    expect(within(tr("fx/plain-1") as HTMLElement).getByRole("button", { name: "Choose fx/plain-1" })).toBeDisabled();
    fireEvent.change(within(dialog).getByRole("searchbox"), { target: { value: "m-lc" } });
    await waitFor(() => expect(dialog.querySelectorAll("tbody tr")).toHaveLength(1));
    fireEvent.click(within(dialog).getByRole("button", { name: "Choose fx/m-lc" }));
    expect(onPick).toHaveBeenCalledWith({ provider: "openrouter", model: "fx/m-lc", endpoint: "chat-completions" });
  });

  // spec: AI-010 [M4]
  it("Modell ohne Preis ist wählbar und zeigt „Preis unbekannt“", async () => {
    const onPick = vi.fn();
    render(<ModelPicker row={row({ models: [option(UNPRICED)] })} view={view()} onPick={onPick} />);
    fireEvent.click(screen.getByRole("button", { name: "Search models for suggest-title" }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog.querySelector("[data-ai-price-unknown]")!.textContent).toBe("Price unknown");
    fireEvent.click(within(dialog).getByRole("button", { name: "Choose mock-embedding" }));
    expect(onPick).toHaveBeenCalled();
  });

  // spec: AI-010 [M4]
  // Ein gespeichertes, in der Live-Liste fehlendes Modell wird wie in INTEG-160 gemeldet, mit Auswahlliste; ohne Auswahl bleibt
  // die Aufgabe unverändert. Ohne geladene Live-Liste keine Meldung.
  it("meldet „Modell … ist beim Anbieter nicht mehr verfügbar“ mit Auswahlliste (de/en)", async () => {
    const retired = { provider: "openrouter", model: "retired-model-1", endpoint: "chat-completions" } as const;
    const onReplace = vi.fn();
    const r = row({ model: retired, effectiveModel: retired });
    const { container, rerender } = render(<UnavailableNotice row={r} view={view()} onReplace={onReplace} />);
    expect(screen.getByRole("alert").textContent).toBe("Model retired-model-1 is no longer available from the provider");
    await act(async () => {
      await setLanguage("de");
    });
    expect(screen.getByRole("alert").textContent).toBe("Modell retired-model-1 ist beim Anbieter nicht mehr verfügbar");
    fireEvent.click(screen.getByRole("button", { name: /Ersatz für retired-model-1/ }));
    const options = within(await screen.findByRole("listbox")).getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual(["Unverändert lassen", "openrouter · fx/priced (chat-completions)", "openrouter · fx/fees-vision (chat-completions)", "openrouter · fx/m-lc (chat-completions)"]);
    expect(onReplace).not.toHaveBeenCalled();
    rerender(<UnavailableNotice row={r} view={view({ live: { openrouter: false } })} onReplace={onReplace} />);
    expect(container.querySelector("[data-ai-unavailable]")).toBeNull();
  });

  // spec: AI-005 [M4]
  it("die Tabelle Aufgabe → Modell zeigt die Auswahl nur mit Konten-Stand; Wahl schreibt den Entwurf", async () => {
    const set = vi.fn();
    const { rerender } = render(<TaskTableView rows={[row()]} onSetTask={set} onReset={() => undefined} />);
    expect(screen.queryByRole("button", { name: /Search models/ })).toBeNull();
    rerender(<TaskTableView rows={[row()]} onSetTask={set} onReset={() => undefined} accounts={view()} />);
    fireEvent.click(screen.getByRole("button", { name: "Search models for suggest-title" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Choose fx/priced" }));
    expect(set).toHaveBeenCalledWith("suggest-title", { model: { provider: "openrouter", model: "fx/priced", endpoint: "chat-completions" }, fallback: [] });
  });
});

describe("Preise und Fähigkeiten", () => {
  // spec: AI-010 [M4]
  it("Preistabelle mit den Spalten der Spec; Preis eingeben für ein Modell ohne Preis; Preise zurücksetzen", async () => {
    current = view({ models: [UNPRICED, { ...PRICED, overridden: true, price: { ...PRICED.price!, source: "user" } }] });
    useAccounts.setState({ view: current });
    const { container } = render(<PricesTable models={current.models} />);
    expect(screen.getAllByRole("columnheader").slice(0, PRICE_COLUMNS.length).map((h) => h.textContent)).toEqual([...PRICE_COLUMNS]);
    expect(container.querySelector('tr[data-model="openai|mock-embedding|responses"] [data-ai-price-unknown]')!.textContent).toBe("Price unknown");
    expect(container.querySelector('tr[data-model="openrouter|fx/priced|chat-completions"] [data-col="Price Source"]')!.textContent).toBe("user");
    fireEvent.click(screen.getByRole("button", { name: "Enter price for mock-embedding" }));
    fireEvent.change(screen.getByLabelText("Input $/1M"), { target: { value: "0.02" } });
    fireEvent.change(screen.getByLabelText("Output $/1M"), { target: { value: "0" } });
    fireEvent.click(screen.getByRole("button", { name: "Save price" }));
    await waitFor(() => expect(calls("setPrice")).toHaveLength(1));
    expect(calls("setPrice")[0]!.args).toEqual({
      action: "setPrice",
      provider: "openai",
      model: "mock-embedding",
      endpoint: "responses",
      price: { inputPerMillion: "0.02", outputPerMillion: "0" },
    });
    finishOp(`op-acc-${opSeq}`, current);
    await waitFor(() => expect(screen.getByRole("button", { name: "Reset prices" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Reset prices" }));
    await waitFor(() => expect(calls("resetPrices")).toHaveLength(1));
  });

  // spec: AI-001 [M4]
  it("Fähigkeitsmatrix mit den Spalten der Spec und der Quelle je Modell", () => {
    render(<CapabilityMatrix models={[PRICED, { ...UNPRICED, capabilitiesKnown: false }]} />);
    expect(screen.getAllByRole("columnheader").map((h) => h.textContent)).toEqual([
      "Provider", "Model", "Text", "Structured Output", "Vision", "Embeddings", "Decisions", "Batch", "Prices via API", "Local", "Source",
    ]);
    const rows = screen.getAllByRole("row").slice(1);
    expect(within(rows[0]!).getAllByRole("cell").map((c) => c.textContent)).toEqual(["OpenRouter", "yes", "yes", "no", "no", "no", "no", "yes", "no", "Provider model list"]);
    expect(within(rows[1]!).getAllByRole("cell")[1]!.textContent).toBe("unknown");
  });

  // spec: AI-010 [M4]
  it("Kostenvoranschlag: Hinweis „Preis möglicherweise veraltet“ nur bei markierten Zeilen (de/en)", async () => {
    const base: CostEstimateView = {
      sections: [{ id: "ai", rows: [], totals: { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 } }],
      totals: { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 },
      budget: { budgetMicroUsd: null, consumedMicroUsd: 0, remainingMicroUsd: null, warning: false, halted: false },
      thresholdMicroUsd: 1000000,
      confirmationRequired: false,
    } as unknown as CostEstimateView;
    const line = { task: "decision", model: "gpt-6-luna", reasoning: null, items: 1, cached: 0, estInputTokens: 1000, estOutputTokens: 1, lowMicroUsd: 100, expectedMicroUsd: 100, highMicroUsd: 100, batchSavingsMicroUsd: 0, executable: true, reason: "", calibrated: false, requests: 1 };
    const withRows = (rows: unknown[]) => ({ ...base, sections: [{ ...base.sections[0]!, rows }] }) as unknown as CostEstimateView;
    const { container, rerender } = render(<EstimateBody view={withRows([line])} />);
    expect(container.querySelector("[data-ai-estimate-stale]")).toBeNull();
    rerender(<EstimateBody view={withRows([{ ...line, priceStale: true }])} />);
    expect(container.querySelector("[data-ai-price-stale]")!.textContent).toBe(" (Price possibly outdated)");
    await act(async () => {
      await setLanguage("de");
    });
    expect(container.querySelector("[data-ai-price-stale]")!.textContent).toBe(" (Preis möglicherweise veraltet)");
    expect(container.querySelector("[data-ai-estimate-stale]")!.textContent).toMatch(/^Preis möglicherweise veraltet/);
  });
});
