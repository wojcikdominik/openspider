// fix-ai-endpunkt: Reiter „Erweitert“ (INTEG-005 [M4]) speichert die gleichzeitigen Anfragen je Anbieter über `settings.set`
// und meldet am Feld, wenn der Kern das Speichern ablehnt. Fixture: `ai.settingsGet`-Antwort mit den App-Vorgaben.
import { afterEach, beforeEach, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createClient, setClient } from "../../../ipc/client";
import { IpcError, localError } from "../../../ipc/errors";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { AiSettingsSection } from "./AiSettingsSection";
import type { SettingsView } from "./api";

const row = (provider: string, concurrent: number, timeout: number) => ({ provider, concurrentDefault: concurrent, concurrentMin: 1, concurrentMax: 50, concurrent, timeoutDefault: timeout, timeout });
const VIEW: SettingsView = {
  previewEnabled: true,
  keys: { anthropic: "missing", openai: "missing", openrouter: "missing", ollama: "local" },
  listsLoaded: {},
  tasks: [],
  policy: "unrestricted",
  policyAvailable: false,
  budget: { crawl: 5_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 },
  crawlBudget: null,
  eu: [],
  advanced: [row("anthropic", 4, 120), row("openai", 4, 120), row("openrouter", 4, 120), row("ollama", 1, 300)],
  confirmationThresholdMicroUsd: 1_000_000,
  redactPersonalData: true,
  redactionPatterns: [],
};

let core: MockCore;
beforeEach(async () => {
  core = new MockCore();
  setClient(createClient(core.transport("endpoint-save")));
  core.handlers.set("ai.settingsGet", () => VIEW);
  usePrefs.setState({ loaded: false, dto: null, error: null, language: "en", languageSetting: "system" });
  await usePrefs.getState().load();
});
afterEach(() => {
  cleanup();
  setClient(null);
});

async function enter(provider: string, value: string): Promise<HTMLElement> {
  render(<AiSettingsSection />);
  fireEvent.click(await screen.findByRole("tab", { name: "Advanced" }));
  const input = await screen.findByRole("textbox", { name: `Concurrent requests to ${provider}` });
  const line = input.closest("[data-ai-advanced-row]") as HTMLElement;
  fireEvent.change(input, { target: { value } });
  fireEvent.click(within(line).getByRole("button", { name: "Apply" }));
  return line;
}

// spec: INTEG-005 [M4]
it.each([["Anthropic", "anthropic"], ["OpenAI", "openai"], ["OpenRouter", "openrouter"], ["Ollama", "ollama"]])("%s: Übernehmen sendet den Wert unter der Anbieterkennung, ohne Fehlermeldung", async (name, id) => {
  const line = await enter(name, "7");
  await waitFor(() => expect(core.calls.filter((c) => c.cmd === "ai.settingsGet").length).toBeGreaterThan(1));
  const sent = core.calls.find((c) => c.cmd === "settings.set")!.args as { patch: { aiApp: { providerEndpoints: Record<string, unknown> } } };
  expect(Object.keys(sent.patch.aiApp.providerEndpoints)).toEqual([id]);
  expect(sent.patch.aiApp.providerEndpoints[id]).toMatchObject({ concurrentRequests: 7 });
  expect(within(line).queryByText("The setting could not be saved.")).toBeNull();
});

// spec: INTEG-005 [M4]
it("lehnt der Kern das Speichern ab, steht das am Feld", async () => {
  core.handlers.set("settings.set", () => {
    throw new IpcError(localError("InvalidInput", "err-unknown-setting"));
  });
  const line = await enter("OpenAI", "7");
  expect(await within(line).findByText("The setting could not be saved.")).toBeVisible();
});
