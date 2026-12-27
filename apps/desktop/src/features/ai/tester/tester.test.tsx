// M4-D04: Fragentester (08 AI-042) gegen MockCore in der Form von `ai.testerRun` (crates/os-app/src/commands/ai_tester.rs).
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { byItem, DEFAULT_BUDGET, parseUrls, useTestBudget, type TestBudget, type TestResult } from "./api";
import { QuestionTester } from "./QuestionTester";

type Json = Record<string, unknown>;
const INPUT = "URL: https://shop.example/a\nTitle: Zelte – \"Größe\"  2";
const FULL: TestBudget = { limitMicroUsd: DEFAULT_BUDGET, spentMicroUsd: 0, exhausted: false };
const result = (path: TestResult["path"], source: string): TestResult => ({
  path, url: "https://shop.example/a", alt: null, status: "Success", source, model: "gpt-6-luna", input: INPUT,
  exchanges: [{ body: { model: "gpt-6-luna", input: INPUT }, reply: "{\"ok\":true}" }],
  columns: [{ column: "AI Page Type", value: "product" }], cacheHit: false, inputTokens: 120, outputTokens: 8, costMicroUsd: 42, priceUnknown: false,
});

let core: MockCore;
let runs: Json[];
let next: number;

beforeEach(async () => {
  core = new MockCore();
  runs = [];
  next = 0;
  core.handlers.set("ai.questionsList", () => ({
    system: [{ id: "page-type", name: "AI Page Type", type: "choice", subject: "page", state: "ok", active: true }], user: [],
  }));
  core.handlers.set("ai.consentStatus", () => ({ columns: [], rows: [], requests: [], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" }));
  core.handlers.set("ai.testerRun", (args) => { runs.push(args as Json); return { opId: `op-${++next}`, labelKey: "op-ai-tester", cancellable: true }; });
  setClient(createClient(core.transport("main")));
  useSession.setState({ ops: {}, crawl: null });
  useTestBudget.setState(FULL);
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); useSession.setState({ ops: {} }); });

/** Beendet die zuletzt gestartete Operation. */
async function finish(value: Json) {
  await waitFor(() => expect(next).toBeGreaterThan(0));
  await act(async () => {
    useSession.setState({ ops: { [`op-${next}`]: { opId: `op-${next}`, labelKey: "op-ai-tester", state: "done", done: 1, result: value } } as never });
  });
}
const testButton = () => screen.getByRole("button", { name: "Test" });

async function open(budget: TestBudget = FULL) {
  render(<QuestionTester />);
  await finish({ results: [], budget });
  fireEvent.change(screen.getByRole("textbox", { name: /Page URLs/ }), { target: { value: "https://shop.example/a" } });
}

describe("Fragentester", () => {
  // spec: AI-042 [M4]
  it("zeigt beide Wege nebeneinander mit Quelle und die unveränderte Eingabe", async () => {
    await open();
    fireEvent.click(screen.getByRole("checkbox", { name: "Fallback" }));
    fireEvent.click(testButton());
    await waitFor(() => expect(runs).toHaveLength(2));
    expect(runs[1]).toEqual({ question: "page-type", paths: ["decisions", "fallback"], urls: ["https://shop.example/a"] });
    await finish({ question: "page-type", results: [result("decisions", "decisions-api"), result("fallback", "self-reported")], budget: { ...FULL, spentMicroUsd: 84 } });
    const region = screen.getByRole("region", { name: "Test results" });
    expect(region.querySelectorAll("article")).toHaveLength(1);
    expect([...region.querySelectorAll("[data-source]")].map((e) => e.textContent)).toEqual(["decisions-api", "self-reported"]);
    expect([...region.querySelectorAll("[data-input]")].map((e) => e.textContent)).toEqual([INPUT, INPUT]);
    expect(within(region).getAllByText("120 input, 8 output")).toHaveLength(2);
    expect(within(region).getAllByText("0.000042")).toHaveLength(2);
  });

  // spec: AI-042 [M4]
  it("sperrt „Testen“ bei erreichtem Testbudget mit Hinweis", async () => {
    await open({ ...FULL, spentMicroUsd: DEFAULT_BUDGET, exhausted: true });
    expect(testButton().hasAttribute("disabled")).toBe(true);
    expect(screen.getByRole("alert").textContent).toContain("test budget has been reached");
    fireEvent.change(screen.getByRole("textbox", { name: /Test budget/ }), { target: { value: "1" } });
    fireEvent.click(screen.getByRole("button", { name: "Change budget" }));
    await waitFor(() => expect(runs[1]).toEqual({ budgetMicroUsd: 1_000_000 }));
    await finish({ results: [], budget: { limitMicroUsd: 1_000_000, spentMicroUsd: DEFAULT_BUDGET, exhausted: false } });
    expect(testButton().hasAttribute("disabled")).toBe(false);
  });

  // spec: AI-042 [M4]
  it("nimmt höchstens zehn URLs an", async () => {
    await open();
    const many = Array.from({ length: 11 }, (_, i) => `https://shop.example/${i}`).join("\n");
    fireEvent.change(screen.getByRole("textbox", { name: /Page URLs/ }), { target: { value: many } });
    expect(testButton().hasAttribute("disabled")).toBe(true);
    expect(screen.getByText("Up to 10 URLs per test.")).toBeTruthy();
  });

  // spec: AI-042 [M4]
  it("sagt bei einem Cache-Treffer, dass nichts gesendet wurde", async () => {
    await open();
    fireEvent.click(testButton());
    await waitFor(() => expect(runs).toHaveLength(2));
    await finish({ question: "page-type", results: [{ ...result("decisions", "decisions-api"), input: null, exchanges: [], cacheHit: true }], budget: FULL });
    expect(screen.getByText(/comes from the cache/)).toBeTruthy();
  });
});

describe("Hilfen", () => {
  // spec: AI-042 [M4]
  it("liest Adressen ohne Doppelte und gruppiert je Adresse", () => {
    expect(parseUrls(" https://a.example/ \nhttps://a.example/\n\nhttps://b.example/")).toEqual(["https://a.example/", "https://b.example/"]);
    const other = { ...result("decisions", "x"), url: "https://b.example/" };
    expect(byItem([result("decisions", "x"), result("fallback", "y"), other]).map((g) => g.length)).toEqual([2, 1]);
  });
});
