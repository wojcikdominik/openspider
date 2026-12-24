// Eigene Endpunkte (04 INTEG-161; 08 AI-001, AI-010, AI-011, AI-013, AI-018) gegen den Mock-Kern: anlegen mit Feldfehlern,
// Eintrag in Liste und Dialog, Modelle, Prüfung, geänderte Adresse, Löschen, „Für alle Aufgaben verwenden“, Kosten „+ unbekannt“.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getFormatters, getT, setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { IntegrationsHost } from "../../../integrations/IntegrationsHost";
import { openApiAccess, useIntegrations } from "../../../integrations/store";
import { ConsentBody } from "../../consent/ConsentDialog";
import { EstimateBody } from "../../cost/EstimateDialog";
import { fieldText } from "../../cost/format";
import { setAiPreview } from "../../preview";
import type { ConsentView, CostEstimateView } from "../api";
import { AiSettingsSection } from "../AiSettingsSection";
import { UseForAll } from "../UseForAll";
import { AccountPanel } from "./AccountPanel";
import { AiAccounts } from "./AiAccounts";
import { CapabilityMatrix } from "./CapabilityMatrix";
import { newDefinition, newModel } from "./CustomEndpoint";
import { PROVIDERS, useAccounts, type AccountId, type AccountView, type AccountsView, type CustomDefinition, type ModelView } from "./api";

function account(provider: AccountId, over: Partial<AccountView> = {}): AccountView {
  return {
    provider,
    state: "disconnected",
    error: null,
    key: { status: "missing", source: null, masked: null, envVar: null, message: null },
    modelCount: null,
    balance: null,
    serverUrl: null,
    defaultServerUrl: null,
    live: false,
    ...over,
  };
}
const DEF: CustomDefinition = { ...newDefinition(), id: "gw", name: "Gateway", baseUrl: "http://192.168.1.5:8080/v1", usesKey: true, models: [newModel("mein-modell")] };
function custom(over: Partial<AccountView> = {}, def: CustomDefinition = DEF): AccountView {
  return account("custom:gw", {
    key: { status: "present", source: "keychain", masked: "••••••••abcd", envVar: null, message: null },
    custom: {
      definition: def, origin: "http://192.168.1.5:8080", host: "192.168.1.5:8080", loopback: false, unencrypted: true, concurrentRequests: 2, timeoutSeconds: 300,
      models: def.models.map((m) => ({ name: m.name, text: true, structured: "none" as const, vision: false, embeddings: false, billing: "unknown" as const })),
    },
    ...over,
  });
}
const model = (over: Partial<ModelView> = {}): ModelView => ({
  provider: "custom:gw", model: "mein-modell", endpoint: "chat-completions", name: null, context: null, live: true,
  capabilities: { text: true, structuredOutput: true, vision: false, embeddings: false, decisions: false, batch: false, pricesViaApi: false, local: false },
  capabilitiesKnown: true, capabilitySource: "custom", structuredMode: "json", price: null, overridden: false, ...over,
});
const view = (...extra: AccountView[]): AccountsView => ({ accounts: [...PROVIDERS.map((p) => account(p)), ...extra], models: [], live: {} });

let core: MockCore;
let current: AccountsView;
let opSeq = 0;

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
  core.handlers.set("ai.accountsTest", () => ({ opId: `op-ep-${++opSeq}`, labelKey: "op-ai-accounts", cancellable: false }));
  await act(async () => {
    await setAiPreview(true);
  });
});
afterEach(async () => {
  cleanup();
  await act(async () => {
    await setLanguage("en");
  });
});

function finish(result: AccountsView) {
  const opId = `op-ep-${opSeq}`;
  act(() => {
    useSession.setState((s) => ({ ops: { ...s.ops, [opId]: { opId, labelKey: "op-ai-accounts", done: 1, total: 1, state: "done", result: result as never, error: null } } }));
  });
}
const lastAction = () => core.calls.filter((c) => c.cmd === "ai.accountsTest").at(-1)?.args as Record<string, unknown> | undefined;

describe("Eigene Endpunkte", () => {
  // spec: INTEG-161
  it("behält einen geheimen Header-Wert, wenn der Name erst danach eingegeben oder geändert wird", async () => {
    current = view(custom());
    useAccounts.setState({ view: current });
    render(<AccountPanel provider="custom:gw" />);
    document.querySelectorAll("details").forEach((d) => (d.open = true));
    const add = screen.getByRole("button", { name: "Add header" });
    const change = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
    fireEvent.click(add);
    fireEvent.click(add);
    change("Value of header 1", "erster-wert");
    change("Value of header 2", "zweiter-wert");
    change("Name of header 1", "X-Eins");
    change("Name of header 2", "X-Zwei");
    fireEvent.click(screen.getByRole("button", { name: "Remove header 1" }));
    change("Name of header 1", "X-Neu");
    fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() => expect(lastAction()).toMatchObject({ action: "saveEndpoint", secretHeaders: { "X-Neu": "zweiter-wert" } }));
    expect(JSON.stringify(lastAction()?.endpointDefinition)).not.toContain("-wert");
  });

  // spec: INTEG-161
  it("anlegen: Definition, Schlüssel und Modell gehen an den Kern; danach steht der Eintrag in der Liste", async () => {
    render(<AiAccounts />);
    const add = await screen.findByRole("button", { name: "Add custom endpoint …" });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    const dialog = await screen.findByRole("dialog", { name: "Add custom endpoint" });
    const field = (name: string) => within(dialog).getByLabelText(name);
    fireEvent.change(field("Display name"), { target: { value: "Gateway" } });
    fireEvent.change(field("Identifier"), { target: { value: "gw" } });
    fireEvent.change(field("Base URL"), { target: { value: "http://192.168.1.5:8080/v1" } });
    fireEvent.click(field("The endpoint requires an API key"));
    fireEvent.change(field("API key of the endpoint"), { target: { value: "sk-UI-SECRET" } });
    fireEvent.change(field("Model name (for Azure the deployment name)"), { target: { value: "mein-modell" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Add model" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Create endpoint" }));
    await waitFor(() => expect(lastAction()).toMatchObject({ action: "saveEndpoint", create: true, key: "sk-UI-SECRET", remember: true }));
    expect(lastAction()?.endpointDefinition).toEqual(DEF);
    current = view(custom());
    finish(current);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Add custom endpoint" })).toBeNull());
    expect(screen.getByRole("tab", { name: /Gateway/ })).toHaveAttribute("aria-selected", "true");
    expect(document.body.textContent).toContain("Unencrypted: the key and page content are readable on the local network");
    expect(document.body.innerHTML).not.toContain("sk-UI-SECRET");
  });

  // spec: INTEG-161
  it("abgelehnte Felder tragen den Grund, das Formular bleibt offen", async () => {
    core.handlers.set("ai.accountsTest", () => {
      throw { code: "InvalidInput", messageKey: "err-ai-endpoint-invalid", args: { issues: [{ path: "baseUrl", message: "url-userinfo" }, { path: "id", message: "id-invalid" }] }, field: "baseUrl", detail: null };
    });
    render(<AiAccounts />);
    const add = await screen.findByRole("button", { name: "Add custom endpoint …" });
    await waitFor(() => expect(add).toBeEnabled());
    fireEvent.click(add);
    const dialog = await screen.findByRole("dialog", { name: "Add custom endpoint" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create endpoint" }));
    expect(await within(dialog).findByText("Credentials do not belong in the address. Use the key field.")).toBeInTheDocument();
    expect(within(dialog).getByText("Use 1 to 32 characters: a–z, 0–9 and hyphen.")).toBeInTheDocument();
  });

  // spec: INTEG-161
  // spec: INTEG-001
  it("Dialog „API-Zugriff“: eigene Endpunkte stehen nach den elf Einträgen, geänderte Adresse als Fehler", async () => {
    current = view(custom({ key: { status: "origin-changed", source: null, masked: null, envVar: null, message: null } }));
    render(<IntegrationsHost />);
    act(() => openApiAccess("ga4"));
    const dialog = await screen.findByRole("dialog", { name: "API access" });
    const tabs = () => within(within(dialog).getByRole("tablist", { name: "Integrations" })).getAllByRole("tab");
    // Elf feste Einträge, der eigene Endpunkt, zuletzt evnxt (CLOUD-002).
    await waitFor(() => expect(tabs()).toHaveLength(13));
    expect(tabs()[11]).toHaveTextContent("AI · Custom endpointsGatewayError: Address changed – enter the key again");
  });

  // spec: INTEG-161
  it("„Fähigkeiten prüfen“ sendet erst nach Klick und nur mit gespeichertem Stand; Löschen fragt nach", async () => {
    current = view(custom());
    render(<AiAccounts />);
    fireEvent.click(await screen.findByRole("tab", { name: /Gateway/ }));
    const check = await screen.findByRole("button", { name: "Check capabilities" });
    expect(screen.getByText(/the provider may charge for them/)).toBeInTheDocument();
    expect(lastAction()).toBeUndefined();
    fireEvent.change(screen.getByLabelText("Display name"), { target: { value: "Anders" } });
    expect(check).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Display name"), { target: { value: "Gateway" } });
    fireEvent.click(check);
    await waitFor(() => expect(lastAction()).toEqual({ action: "checkCapabilities", provider: "custom:gw", model: "mein-modell" }));
    finish(current);
    fireEvent.click(await screen.findByRole("button", { name: "Delete endpoint" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete Gateway?" });
    fireEvent.click(within(dialog).getByRole("button", { name: "Delete endpoint" }));
    await waitFor(() => expect(lastAction()).toEqual({ action: "removeEndpoint", provider: "custom:gw" }));
    current = view();
    finish(current);
    await waitFor(() => expect(screen.queryByRole("tab", { name: /Gateway/ })).toBeNull());
  });

  // spec: AI-001
  it("Fähigkeitsmatrix: json und none als „checked JSON“, schema als yes", () => {
    render(<CapabilityMatrix models={[model(), model({ model: "b", structuredMode: "schema" })]} />);
    const cell = (name: string, col: string) => document.querySelector(`tr[data-model="custom:gw|${name}|chat-completions"] td[data-col="${col}"]`)?.textContent;
    expect(cell("mein-modell", "Structured Output")).toBe("checked JSON");
    expect(cell("b", "Structured Output")).toBe("yes");
    for (const col of ["Decisions", "Batch", "Prices via API"]) expect(cell("mein-modell", col)).toBe("no");
  });

  // spec: AI-011
  it("„Für alle Aufgaben verwenden“ nennt geänderte und unveränderte Aufgaben; Abbrechen ändert nichts", async () => {
    core.handlers.set("ai.settingsSet", () => ({ ai: { tasks: { "suggest-title": { fallback: [] } } }, tasks: [], changed: ["suggest-title"], unchanged: ["embedding"] }));
    const onApply = vi.fn();
    const accounts = { ...view(custom()), models: [model()] };
    render(<UseForAll draftAi={{ tasks: {} }} accounts={accounts} onApply={onApply} />);
    const open = async () => {
      fireEvent.click(screen.getByRole("button", { name: "Use for all tasks" }));
      return screen.findByRole("dialog", { name: "Use for all tasks" });
    };
    let dialog = await open();
    expect(dialog).toHaveTextContent("Will change: suggest-title");
    expect(dialog).toHaveTextContent("Stay unchanged (missing capability): embedding");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(onApply).not.toHaveBeenCalled();
    dialog = await open();
    fireEvent.click(within(dialog).getByRole("button", { name: "Apply" }));
    expect(onApply).toHaveBeenCalledWith({ "suggest-title": { fallback: [] } });
    expect(core.calls.find((c) => c.cmd === "ai.settingsSet")?.args).toEqual({ ai: { tasks: {} }, useForAll: { provider: "custom:gw", model: "mein-modell" } });
  });

  // spec: INTEG-161
  it("Voranschlag nennt einen auf diesem Rechner nicht eingerichteten Endpunkt", () => {
    const totals = { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 };
    const row = { task: "decision", model: "llm", reasoning: null, items: 5, cached: 0, estInputTokens: 0, estOutputTokens: 0, lowMicroUsd: null, expectedMicroUsd: null, highMicroUsd: null, batchSavingsMicroUsd: null, executable: false, reason: "Missing API key", calibrated: false, requests: 0 };
    const estimate: CostEstimateView = {
      sections: [{ id: "ai", rows: [{ ...row, missingEndpoint: "fremd" }, { ...row, task: "suggest-title" }], totals }],
      totals, budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false }, thresholdMicroUsd: 1_000_000, confirmationRequired: false,
    };
    render(<EstimateBody view={estimate} />);
    const cells = document.querySelectorAll('td[data-col="Executable"]');
    expect(cells[0]).toHaveTextContent("no (Missing API key) Endpoint fremd is not set up on this computer");
    expect(cells[1]).toHaveTextContent("no (Missing API key)");
    expect(cells[1]!.querySelector("[data-ai-estimate-endpoint]")).toBeNull();
  });

  // spec: AI-013
  it("Kosten ohne Preis: Voranschlag und Statusleiste tragen „+ unknown“", async () => {
    const totals = { lowMicroUsd: 0, expectedMicroUsd: 0, highMicroUsd: 0 };
    const estimate: CostEstimateView = {
      sections: [{ id: "ai", rows: [{ task: "decision", model: "mein-modell", reasoning: null, items: 5, cached: 0, estInputTokens: 100, estOutputTokens: 20, lowMicroUsd: null, expectedMicroUsd: null, highMicroUsd: null, batchSavingsMicroUsd: null, executable: true, reason: "", calibrated: false, requests: 5 }], totals }],
      totals, budget: { budgetMicroUsd: 5_000_000, consumedMicroUsd: 0, remainingMicroUsd: 5_000_000, warning: false, halted: false }, thresholdMicroUsd: 1_000_000_000, confirmationRequired: true, priceUnknown: true,
    } as unknown as CostEstimateView;
    render(<EstimateBody view={estimate} />);
    expect(document.querySelector("[data-ai-estimate-unknown]")).toHaveTextContent("Price unknown · 5 requests · The budget does not limit this task");
    expect(document.querySelector("[data-ai-estimate-total]")).toHaveTextContent("+ unknown");
    expect(document.querySelector("[data-ai-estimate-confirm]")).toBeNull();
    const snapshot = { spentMicroUsd: 1_000_000, budgetMicroUsd: null, aiMicroUsd: 0, dataForSeoMicroUsd: 0, reservedMicroUsd: 0 };
    expect(fieldText(getT(), { ...snapshot, priceUnknown: true }, "en")).toContain(`${getFormatters("en").decimal(1, 4)} + unknown`);
    expect(fieldText(getT(), snapshot, "en")).not.toContain("unknown");
  });

  // spec: AI-018
  it("Datenfluss: Empfänger mit Adresse, unverschlüsselt und Hinweis auf den Betreiber", () => {
    const columns = ["Task", "Provider", "Model", "Host"];
    const row = { key: { provider: "custom:gw", task: "decision", fields: ["url"], origin: "http://192.168.1.5:8080" }, cells: ["decision", "Gateway (custom endpoint)", "m", "192.168.1.5:8080"], piiNotice: false, consentGiven: false, customEndpoint: true, unencrypted: true };
    const consent: ConsentView = { columns, rows: [row], requests: [{ row, previousFields: null, addedFields: ["url"], piiNotice: false }], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" };
    render(<ConsentBody view={consent} />);
    expect(document.querySelector('td[data-col="Host"]')).toHaveTextContent("192.168.1.5:8080 (unencrypted)");
    expect(document.body.textContent).toContain("http://192.168.1.5:8080");
    expect(document.querySelector("[data-ai-custom-notice]")).toHaveTextContent("OpenSpider does not know this operator’s terms.");
  });

  // spec: INTEG-179
  it("Request-Timeout je Anbieter: Bereich 10–3600 wird geprüft, gültige Werte gehen an den Kern", async () => {
    const advanced = [{ provider: "openai", concurrentDefault: 4, concurrentMin: 1, concurrentMax: 50, concurrent: 4, timeoutDefault: 120, timeout: 120 }];
    core.handlers.set("ai.settingsGet", () => ({ previewEnabled: true, keys: {}, listsLoaded: {}, tasks: [], policy: "unrestricted", policyAvailable: false, budget: {}, crawlBudget: null, eu: [], advanced, confirmationThresholdMicroUsd: 0, redactPersonalData: true, redactionPatterns: [] }));
    render(<AiSettingsSection />);
    fireEvent.click(await screen.findByRole("tab", { name: "Advanced" }));
    const input = await screen.findByLabelText("Request timeout for OpenAI (seconds)");
    const row = input.closest("[data-ai-timeout-row]") as HTMLElement;
    fireEvent.change(input, { target: { value: "9" } });
    fireEvent.click(within(row).getByRole("button", { name: "Apply" }));
    expect(await within(row).findByText(/^Please enter a whole number from 10 to 3,?600\.$/)).toBeInTheDocument();
    expect(core.calls.some((c) => c.cmd === "settings.set" && JSON.stringify(c.args).includes("timeoutSeconds"))).toBe(false);
    fireEvent.change(input, { target: { value: "600" } });
    fireEvent.click(within(row).getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(core.calls.filter((c) => c.cmd === "settings.set").at(-1)?.args).toMatchObject({ patch: { aiApp: { providerEndpoints: { openai: { timeoutSeconds: 600 } } } } }));
  });
});
