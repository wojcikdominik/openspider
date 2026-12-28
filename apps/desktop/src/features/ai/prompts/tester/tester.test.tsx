// Prompt-Tester (04 INTEG-170) gegen MockCore in der Form von `ai.promptsTest` (`crates/os-app/src/commands/ai_prompt_library.rs`).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import { localError } from "../../../../ipc/errors";
import type { CrawlStatus } from "../../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { DEFAULT_BUDGET, useTestBudget } from "../../tester/api";
import type { PromptDraft } from "../model";
import type { PromptTestResult } from "./api";
import { PromptTestButton } from "./PromptTester";

type Json = Record<string, unknown>;
const URL = "https://shop.example/a";
const PROMPT: PromptDraft = { id: "a", name: "Zusammenfassung", provider: "openai", category: "chat", model: "gpt-6-luna", prompt: "Titel: {{title}}" };
const INPUT = ["Titel: Zelte – \"Größe\"  2", "Zeile 1\n  Zeile 2"];
const RESULT: PromptTestResult = {
  url: URL, status: "Success", input: INPUT, empty: null, system: "Antworte kurz.", truncated: true, answer: "Ein Zelt.",
  exchanges: [{ body: { model: "gpt-6-luna" }, reply: "{\"ok\":true}" }], sent: true, cacheHit: false,
  inputTokens: 1200, outputTokens: 8, durationMs: 345, costMicroUsd: 42, priceUnknown: false,
};
const BUDGET = { limitMicroUsd: DEFAULT_BUDGET, spentMicroUsd: 42, exhausted: false };

const PROVIDERS = { openai: { send_empty_input: true } };

let core: MockCore;
let calls: Json[];

beforeEach(async () => {
  core = new MockCore();
  calls = [];
  core.handlers.set("ai.consentStatus", () => ({ columns: [], rows: [], requests: [], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" }));
  core.handlers.set("ai.promptsTest", (args) => { calls.push(args as Json); return { opId: `op-${calls.length}`, labelKey: "op-ai-prompts-test", cancellable: true }; });
  setClient(createClient(core.transport("main")));
  useSession.setState({ ops: {}, crawl: { crawlId: "c1", phase: "completed", owner: { kind: "app", pid: 1, live: true, controllable: true } } as unknown as CrawlStatus });
  useTestBudget.setState({ ...BUDGET, spentMicroUsd: 0 });
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); useSession.setState({ ops: {}, crawl: null }); });

/** Beendet die zuletzt gestartete Operation. */
async function finish(end: Json) {
  const opId = `op-${calls.length}`;
  await act(async () => { useSession.setState({ ops: { [opId]: { opId, labelKey: "op-ai-prompts-test", done: 1, ...end } } as never }); });
}
const run = () => screen.getByRole("button", { name: "Test" });

async function open() {
  render(<PromptTestButton prompt={PROMPT} name="Zusammenfassung" providers={PROVIDERS} />);
  fireEvent.click(screen.getByRole("button", { name: "Test Zusammenfassung" }));
  await waitFor(() => expect(calls).toEqual([{}]));
  await finish({ state: "done", result: { result: null, budget: BUDGET } });
  fireEvent.change(screen.getByRole("textbox", { name: "URL" }), { target: { value: ` ${URL}` } });
}

describe("Prompt-Tester", () => {
  // spec: INTEG-170
  // spec: INTEG-177
  it("zeigt gesendete Eingabe, System-Prompt, Antwort, Tokens und Laufzeit", async () => {
    await open();
    fireEvent.click(run());
    await waitFor(() => expect(calls).toHaveLength(3));
    expect(calls.slice(1)).toEqual([{ prompt: PROMPT, url: URL, providers: PROVIDERS, prepare: true }, { prompt: PROMPT, url: URL, providers: PROVIDERS, prepare: false }]);
    await finish({ state: "done", result: { result: RESULT, budget: BUDGET } });
    const region = screen.getByRole("region", { name: "Test result" });
    expect([...region.querySelectorAll("[data-input]")].map((e) => e.textContent)).toEqual(INPUT);
    expect(region.querySelector("[data-answer]")).toHaveTextContent("Ein Zelt.");
    expect(region.querySelector("[data-system]")).toHaveTextContent("Antworte kurz.");
    expect(region).toHaveTextContent("1,200 input, 8 output");
    expect(region).toHaveTextContent("345 ms");
    expect(region).toHaveTextContent("The page content was shortened.");
  });

  // spec: INTEG-170
  it("zeigt Fehler des Anbieters im Klartext und fremde URLs als Hinweis", async () => {
    await open();
    fireEvent.click(run());
    await waitFor(() => expect(calls).toHaveLength(3));
    const status = "Error: 400 maximum context length exceeded";
    await finish({ state: "done", result: { result: { ...RESULT, status, answer: null, outputTokens: null }, budget: BUDGET } });
    expect(screen.getByText(status)).toBeVisible();
    fireEvent.click(run());
    await waitFor(() => expect(calls).toHaveLength(5));
    await finish({ state: "failed", error: { ...localError("InvalidInput", "err-ai-tester-url"), detail: URL } });
    expect(screen.getByRole("alert")).toHaveTextContent(`This URL is not part of the crawl: ${URL}`);
  });

  // spec: INTEG-190
  it("sagt bei leerer Eingabe, ob der Prompt hinausgeht und welche Einstellung das bestimmt", async () => {
    await open();
    let started = 1;
    for (const [sends, byPrompt, text] of [
      [true, true, /sent anyway because the prompt/],
      [true, false, /sent anyway because the provider/],
      [false, true, /not sent because the prompt/],
      [false, false, /not switched on for the provider/],
    ] as const) {
      fireEvent.click(run());
      started += 2;
      await waitFor(() => expect(calls).toHaveLength(started));
      await finish({ state: "done", result: { result: { ...RESULT, empty: { sends, byPrompt } }, budget: BUDGET } });
      expect(screen.getByText(text)).toBeVisible();
    }
  });

  // spec: INTEG-170
  it("testet nur mit geöffnetem Crawl und innerhalb des Testbudgets", async () => {
    await open();
    expect(run()).toBeEnabled();
    act(() => useTestBudget.setState({ ...BUDGET, exhausted: true }));
    expect(run()).toBeDisabled();
    act(() => { useTestBudget.setState(BUDGET); useSession.setState({ crawl: null }); });
    expect(run()).toBeDisabled();
    expect(screen.getByText(/Open a crawl first/)).toBeVisible();
  });
});
