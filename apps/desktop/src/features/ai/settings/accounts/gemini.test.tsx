// Gemini als fünfter KI-Anbieter (AI-007, AI-009, INTEG-001 ab 1.2) gegen den Mock-Kern: Dialog „API-Zugriff“ mit elf Einträgen,
// Schlüssel speichern, Verbinden mit Modellanzahl und Fehlermeldung des Anbieters, Texte de und en.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { MockCore } from "../../../../ipc/transport/mock";
import { usePrefs } from "../../../../state/prefs";
import { useSession } from "../../../../state/session";
import { DEFAULT_APPEARANCE } from "../../../../ui/tokens/theme";
import { IntegrationsHost } from "../../../integrations/IntegrationsHost";
import { openApiAccess, useIntegrations } from "../../../integrations/store";
import { setAiPreview } from "../../preview";
import { AiAccounts } from "./AiAccounts";
import { PROVIDERS, useAccounts, type AccountView, type AccountsView, type Provider } from "./api";

function account(provider: Provider, over: Partial<AccountView> = {}): AccountView {
  const local = provider === "ollama";
  return {
    provider,
    state: "disconnected",
    error: null,
    key: { status: local ? "not-required" : "missing", source: null, masked: null, envVar: local ? null : `OPENSPIDER_AI_KEY_${provider.toUpperCase()}`, message: null },
    modelCount: null,
    balance: null,
    serverUrl: null,
    defaultServerUrl: local ? "http://localhost:11434" : null,
    live: false,
    ...over,
  };
}
const view = (gemini: Partial<AccountView> = {}): AccountsView => ({
  accounts: PROVIDERS.map((p) => account(p, p === "gemini" ? gemini : {})),
  models: [],
  live: Object.fromEntries(PROVIDERS.map((p) => [p, false])),
});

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
  core.handlers.set("ai.accountsTest", () => ({ opId: `op-gem-${++opSeq}`, labelKey: "op-ai-accounts", cancellable: false }));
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
  const opId = `op-gem-${opSeq}`;
  act(() => {
    useSession.setState((s) => ({ ops: { ...s.ops, [opId]: { opId, labelKey: "op-ai-accounts", done: 1, total: 1, state: "done", result: result as never, error: null } } }));
  });
}
const lastAction = () => core.calls.filter((c) => c.cmd === "ai.accountsTest").at(-1)?.args;

describe("KI-Konto Gemini", () => {
  // spec: INTEG-001 [M4]
  // spec: AI-009 [M4]
  it("Dialog „API-Zugriff“: elf Einträge, fünf unter „KI“", async () => {
    render(<IntegrationsHost />);
    act(() => openApiAccess("ga4"));
    const dialog = await screen.findByRole("dialog", { name: "API access" });
    const tabs = () => within(within(dialog).getByRole("tablist", { name: "Integrations" })).getAllByRole("tab");
    await waitFor(() => expect(tabs()).toHaveLength(12));
    expect(tabs().slice(6).map((t) => t.textContent)).toEqual([...["Anthropic", "OpenAI", "OpenRouter", "Ollama", "Gemini"].map((n) => `AI${n}Not connected`), "AccountevnxtNot connected"]);
  });

  // spec: AI-007
  // spec: AI-009 [M4]
  it("Schlüssel speichern und verbinden, Status in en und de; ungültiger Schlüssel zeigt die Meldung des Anbieters", async () => {
    render(<AiAccounts />);
    fireEvent.click(await screen.findByRole("tab", { name: /Gemini/ }));
    fireEvent.change(await screen.findByLabelText("API key Gemini"), { target: { value: "TEST-GEMINI-UI" } });
    fireEvent.click(screen.getByRole("button", { name: "Save key" }));
    await waitFor(() => expect(lastAction()).toEqual({ action: "saveKey", provider: "gemini", key: "TEST-GEMINI-UI", remember: true }));
    const key = { status: "present", source: "keychain", masked: "••••••••I-UI", envVar: "OPENSPIDER_AI_KEY_GEMINI", message: null } as const;
    current = view({ key });
    finish(current);
    await screen.findByText("Key ••••••••I-UI in the keychain");

    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(lastAction()).toEqual({ action: "connect", provider: "gemini" }));
    current = view({ key, state: "connected", modelCount: 2, live: true });
    finish(current);
    const status = screen.getByTestId("ai-account-status-gemini");
    await waitFor(() => expect(status).toHaveTextContent("Connected (2 models)"));
    act(() => useAccounts.setState({ view: view({ key, state: "error", error: { kind: "http", status: 400, message: "API key not valid." } }) }));
    expect(status).toHaveTextContent("Error: 400 API key not valid.");
    await act(async () => {
      await setLanguage("de");
    });
    expect(status).toHaveTextContent("Fehler: 400 API key not valid.");
    expect(screen.getByLabelText("API-Schlüssel Gemini")).toBeInTheDocument();
    expect(document.body.textContent).not.toContain("TEST-GEMINI-UI");
  });
});
