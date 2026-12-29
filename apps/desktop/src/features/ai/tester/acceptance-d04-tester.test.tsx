// Unabhängige Abnahme M4-D04 (Oberfläche): Fragentester – 08 AI-042 mit AI-018 (Datenfluss bestätigen). Soll nur aus der Spec:
// Auswahl bis 10 URLs, Weg Decisions/Ersatzweg, Testbudget 0,50 USD je Sitzung, bei Erreichen „Testen“ deaktiviert mit
// Hinweis, Anzeige von Eingabe, Body, Antwort, Spaltenwerten, Tokens und Kosten, Vergleich beider Wege mit `Source`.
// Datenweg: MockCore; der Kern selbst wird in `crates/os-app/tests/acceptance_d04_tester.rs` geprüft.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { setLanguage } from "../../../i18n";
import tick from "../../../ipc/__fixtures__/Tick.json";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { AiDialogHost } from "../cost/DialogHost";
import { useConsentDialog } from "../consent/ConsentDialog";
import { q } from "../questions/acceptance-d06.support";
import { useTestBudget, type TestResult } from "./api";
import { QuestionTester } from "./QuestionTester";

const URL_A = "http://d4a.test/a";
const INPUT = "Title: Größe „M“ – 42 €\n  Zeile 2";
let core: MockCore;
let budget: { limitMicroUsd: number; spentMicroUsd: number; exhausted: boolean };
let results: TestResult[];
let nextOp: number;

/** `ai.testerRun`-Aufrufe, die wirklich testen (mit Frage). */
const tests = () => core.calls.filter((c) => c.cmd === "ai.testerRun" && (c.args as { question?: string }).question);

function result(over: Partial<TestResult>): TestResult {
  return {
    path: "decisions",
    url: URL_A,
    alt: null,
    status: "Success",
    source: "decisions-api",
    model: "mock-gpt",
    input: INPUT,
    exchanges: [{ body: { model: "mock-gpt", probe: "body-decisions" }, reply: "reply-decisions" }],
    columns: [{ column: "AI Soft 404", value: true }, { column: "AI Soft 404 Probability", value: 0.91 }],
    cacheHit: false,
    inputTokens: 321,
    outputTokens: 7,
    costMicroUsd: 1234,
    priceUnknown: false,
    ...over,
  };
}

const consentRow = {
  key: { provider: "openai", task: "decision", fields: ["title"] },
  cells: ["decision", "openai", "mock-gpt", "api.example.com", "", "Title", "8000", "no", "off", "no", "no", ""],
  piiNotice: false,
  consentGiven: false,
};
const consent = (open: boolean) => ({
  columns: ["Task", "Provider", "Model", "Host", "Region", "Fields Sent", "Max Chars", "Images", "Redaction", "Training Use (per provider policy)", "Stored by Provider", "Consent Given At"],
  rows: [consentRow],
  requests: open ? [{ row: consentRow, previousFields: null, addedFields: ["title"], piiNotice: false }] : [],
  redaction: false,
  policy: "unrestricted",
  consentedProviders: [],
  csv: "",
});

beforeEach(async () => {
  core = new MockCore();
  nextOp = 0;
  budget = { limitMicroUsd: 500_000, spentMicroUsd: 0, exhausted: false };
  results = [result({})];
  core.handlers.set("ai.questionsList", () => ({ system: [q("soft-404", "AI Soft 404", "system", { active: true })], user: [], active: ["soft-404"], segments: [], storedVersions: {} }));
  core.handlers.set("ai.consentStatus", () => consent(false));
  core.handlers.set("ai.testerRun", (a) => {
    const args = a as { question?: string; budgetMicroUsd?: number };
    if (args.budgetMicroUsd !== undefined) {
      budget = { ...budget, limitMicroUsd: args.budgetMicroUsd, exhausted: budget.spentMicroUsd >= args.budgetMicroUsd };
    }
    const opId = `d04-${++nextOp}`;
    const payload = args.question ? { question: args.question, results, budget } : { results: [], budget };
    // Der Kern meldet das Ergebnis über den Stand der Operation.
    setTimeout(() => act(() => useSession.setState((s) => ({ ops: { ...s.ops, [opId]: { opId, state: "done", result: payload } as never } }))), 0);
    return { opId, labelKey: "ai", cancellable: true };
  });
  setClient(createClient(core.transport("main")));
  useSession.setState({ crawl: { ...tick.crawl, state: "completed" } as CrawlStatus, ops: {} });
  useTestBudget.setState({ limitMicroUsd: 500_000, spentMicroUsd: 0, exhausted: false });
  await act(async () => {
    await setLanguage("en");
  });
});
afterEach(() => {
  cleanup();
  useConsentDialog.setState({ view: null, resolve: null, error: null });
  setClient(null);
});

async function open() {
  render(<><QuestionTester /><AiDialogHost /></>);
  await waitFor(() => expect(core.calls.some((c) => c.cmd === "ai.testerRun")).toBe(true));
  await waitFor(() => expect(screen.queryByText("Test is running…")).toBeNull());
}
const runButton = () => screen.getByRole("button", { name: "Test" });
const enterUrls = (list: string[]) => fireEvent.change(screen.getByRole("textbox", { name: /Page URLs/ }), { target: { value: list.join("\n") } });

// spec: AI-042 [M4]
// acceptance: independent
it("zeigt die gesendete Eingabe unverändert, Body, Antwort, Spaltenwerte, Tokens, Kosten und Source", async () => {
  await open();
  enterUrls([URL_A]);
  await waitFor(() => expect(runButton()).toBeEnabled());
  fireEvent.click(runButton());
  const region = await screen.findByRole("region", { name: "Test results" });
  expect(tests().map((c) => c.args)).toEqual([expect.objectContaining({ question: "soft-404", paths: ["decisions"], urls: [URL_A] })]);
  expect(region.querySelector("pre[data-input]")!.textContent).toBe(INPUT);
  expect(region.querySelector("pre[data-body]")!.textContent).toContain("body-decisions");
  const text = region.textContent!;
  for (const part of ["reply-decisions", "AI Soft 404 Probability", "0.91", "321", "0.001234", "decisions-api"]) expect(text).toContain(part);
});

// spec: AI-042 [M4]
// acceptance: independent
it("Vergleich: für dieselbe URL stehen beide Wege in einer Gruppe, je mit Source", async () => {
  results = [result({}), result({ path: "fallback", source: "self-reported", model: "mock-mini" })];
  await open();
  fireEvent.click(screen.getByRole("checkbox", { name: "Fallback" }));
  enterUrls([URL_A]);
  await waitFor(() => expect(runButton()).toBeEnabled());
  fireEvent.click(runButton());
  const region = await screen.findByRole("region", { name: "Test results" });
  expect((tests()[0]!.args as { paths: string[] }).paths).toEqual(["decisions", "fallback"]);
  const groups = within(region).getAllByRole("article");
  expect(groups).toHaveLength(1);
  expect(groups[0]).toHaveTextContent(URL_A);
  expect([...groups[0]!.querySelectorAll("[data-path]")].map((e) => [e.getAttribute("data-path"), e.querySelector("[data-source]")!.textContent])).toEqual([
    ["decisions", "decisions-api"],
    ["fallback", "self-reported"],
  ]);
});

// spec: AI-042 [M4]
// acceptance: independent
it("bis 10 URLs: mit 10 ist „Test“ möglich, mit 11 gesperrt und begründet", async () => {
  await open();
  const list = Array.from({ length: 11 }, (_, i) => `http://d4a.test/${i}`);
  enterUrls(list.slice(0, 10));
  await waitFor(() => expect(runButton()).toBeEnabled());
  enterUrls(list);
  await waitFor(() => expect(runButton()).toBeDisabled());
  expect(screen.getByRole("alert")).toHaveTextContent("10");
  fireEvent.click(runButton());
  expect(tests()).toEqual([]);
});

// spec: AI-042 [M4]
// acceptance: independent
it.each([
  ["en", "Test", /test budget/i],
  ["de", "Testen", /Testbudget/],
] as const)("Testbudget erreicht (%s): „Testen“ ist deaktiviert mit Hinweis", async (lang, label, hint) => {
  budget = { limitMicroUsd: 500_000, spentMicroUsd: 500_000, exhausted: true };
  await act(async () => {
    await setLanguage(lang);
  });
  render(<QuestionTester />);
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent(hint);
  fireEvent.change(screen.getAllByRole("textbox").find((e) => e.tagName === "TEXTAREA")!, { target: { value: URL_A } });
  const button = screen.getByRole("button", { name: label });
  expect(button).toBeDisabled();
  fireEvent.click(button);
  expect(tests()).toEqual([]);
});

// spec: AI-042 [M4]
// acceptance: independent
it("Budget: Standard 0,50 USD; nach dem Anheben ist „Test“ wieder möglich", async () => {
  await open();
  const field = screen.getByRole("textbox", { name: "Test budget for this session (USD)" });
  expect(Number((field as HTMLInputElement).value)).toBe(0.5);
  cleanup();
  budget = { limitMicroUsd: 500_000, spentMicroUsd: 500_000, exhausted: true };
  await open();
  await screen.findByRole("alert");
  enterUrls([URL_A]);
  fireEvent.change(screen.getByRole("textbox", { name: "Test budget for this session (USD)" }), { target: { value: "1" } });
  fireEvent.click(screen.getByRole("button", { name: "Change budget" }));
  await waitFor(() => expect(runButton()).toBeEnabled());
  expect(core.calls.some((c) => c.cmd === "ai.testerRun" && (c.args as { budgetMicroUsd?: number }).budgetMicroUsd === 1_000_000)).toBe(true);
  expect(screen.queryByRole("alert")).toBeNull();
});

// spec: AI-018 [M4]
// spec: AI-042 [M4]
// acceptance: independent
it("ohne Einwilligung erscheint „Confirm data flow“; Abbrechen startet keinen Test", async () => {
  core.handlers.set("ai.consentStatus", () => consent(true));
  await open();
  enterUrls([URL_A]);
  await waitFor(() => expect(runButton()).toBeEnabled());
  fireEvent.click(runButton());
  const dialog = await screen.findByRole("dialog", { name: "Confirm data flow" });
  expect(tests()).toEqual([]);
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(tests()).toEqual([]);
  expect(core.calls.some((c) => c.cmd === "ai.consentGrant")).toBe(false);
});
