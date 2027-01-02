// „Frage testen…“ im Fragen-Editor (08 AI-042): getestet wird die gerade bearbeitete, noch nicht gespeicherte Fassung.
// Fixture: `tests/fixtures/ai/questions-ui/product-page.question.json`.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { ConsentDialog } from "../consent/ConsentDialog";
import { DEFAULT_BUDGET, useTestBudget } from "../tester/api";
import { QuestionEditor } from "./QuestionEditor";

type Json = Record<string, unknown>;
const FIXTURE = readFileSync(resolve(process.cwd(), "../../tests/fixtures/ai/questions-ui/product-page.question.json"), "utf8");
const BUDGET = { limitMicroUsd: DEFAULT_BUDGET, spentMicroUsd: 0, exhausted: false };
const CONSENT = { columns: [], rows: [], requests: [] as unknown[], redaction: true, policy: "unrestricted", consentedProviders: [], csv: "" };
const REQUEST = {
  row: { key: { provider: "openai", task: "decision", fields: ["title"], origin: null }, cells: [], customEndpoint: false },
  previousFields: null, addedFields: ["title"], piiNotice: false,
};

let core: MockCore;
let valid: boolean;
let runs: Json[];
let requests: unknown[];

beforeEach(async () => {
  core = new MockCore();
  valid = true;
  runs = [];
  requests = [];
  core.handlers.set("ai.questionsSave", () => ({ ok: valid, saved: false, id: "product-page", version: "1.1.0", errors: valid ? [] : [{ field: "/id", message: "bad" }], warnings: [] }));
  core.handlers.set("ai.settingsGet", () => ({ tasks: [] }));
  core.handlers.set("ai.consentStatus", () => ({ ...CONSENT, requests }));
  core.handlers.set("ai.testerRun", (args) => { runs.push(args as Json); return { opId: `op-${runs.length}`, labelKey: "op-ai-tester", cancellable: true }; });
  setClient(createClient(core.transport("main")));
  useSession.setState({ ops: {}, crawl: null });
  useTestBudget.setState(BUDGET);
  await setLanguage("en");
});
afterEach(() => {
  cleanup();
  setClient(null);
  useSession.setState({ ops: {} });
});

function editor() {
  render(<>
    <QuestionEditor target={{ previousId: "product-page", name: "Product Page", text: FIXTURE }} segments={[]} track={(p) => p} onClose={() => undefined} onSaved={() => undefined} />
    <ConsentDialog />
  </>);
}
const openButton = () => screen.getByRole("button", { name: "Test question…" });

async function openTester() {
  await waitFor(() => expect(openButton()).toBeEnabled());
  fireEvent.click(openButton());
  const tester = await screen.findByRole("dialog", { name: "Question tester" });
  await waitFor(() => expect(runs).toHaveLength(1));
  await act(async () => {
    useSession.setState({ ops: { "op-1": { opId: "op-1", labelKey: "op-ai-tester", state: "done", done: 1, result: { results: [], budget: BUDGET } } } as never });
  });
  fireEvent.change(within(tester).getByRole("textbox", { name: /Page URLs/ }), { target: { value: "https://shop.example/a" } });
  return tester;
}

describe("Fragentester im Fragen-Editor", () => {
  // spec: AI-042 [M4]
  it("sendet die bearbeitete Fassung und merkt sie vorher für die Einwilligung vor; gespeichert wird nichts", async () => {
    editor();
    fireEvent.change(await screen.findByRole("textbox", { name: "Name" }), { target: { value: "Edited Page" } });
    expect(openButton()).toBeDisabled();
    const tester = await openTester();
    expect(within(tester).queryByText("Question")).toBeNull();
    expect(within(tester).getByText(/even before you save it/)).toBeTruthy();
    fireEvent.click(within(tester).getByRole("button", { name: "Test" }));
    await waitFor(() => expect(runs).toHaveLength(3));
    expect(runs[1]).toMatchObject({ prepare: true });
    expect(runs[2]).toEqual({ definition: runs[1]!.definition, paths: ["decisions"], urls: ["https://shop.example/a"] });
    expect(JSON.parse(String(runs[2]!.definition))).toEqual({ ...(JSON.parse(FIXTURE) as Json), name: "Edited Page" });
    const saves = core.calls.filter((c) => c.cmd === "ai.questionsSave").map((c) => c.args as Json);
    expect(saves.every((a) => a.dryRun === true)).toBe(true);
  });

  // spec: AI-042 [M4]
  // spec: AI-018 [M4]
  it("ohne Einwilligung startet kein Test, und die Vormerkung wird verworfen", async () => {
    requests = [REQUEST];
    editor();
    const tester = await openTester();
    fireEvent.click(within(tester).getByRole("button", { name: "Test" }));
    const consent = await waitFor(() => document.querySelector<HTMLElement>("[data-ai-consent-dialog]")!.closest<HTMLElement>("[role='dialog']")!);
    fireEvent.click(within(consent).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(runs).toHaveLength(3));
    expect(runs[1]).toMatchObject({ prepare: true });
    expect(runs[2]).toEqual({});
  });

  // spec: AI-042 [M4]
  it("ist gesperrt, solange die Frage ungültig ist", async () => {
    valid = false;
    editor();
    await waitFor(() => expect(document.querySelector('[data-ai-question-check] [data-field="/id"]')).not.toBeNull());
    expect(openButton()).toBeDisabled();
  });
});
