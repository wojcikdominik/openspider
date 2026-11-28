// M4-N01 C11 (08 AI-013, Nachtrag 28.11.2026, K4-46): Teilbudgets je Aufgabentyp auf der Konfigurationsseite „KI“ im
// Abschnitt Budget – je Aufgabentyp ein Betrag in USD, leer = kein Teilbudget, Eingaberegeln wie „KI gesamt“; gespeichert im
// Entwurf `ai.budget.tasks.ai.<aufgabe>` (Form `BudgetLimits::tasks` des Kerns). Fixture: MockCore mit `ai.settingsSet`
// (Aufgabenzeilen der Modellwahl in der Form des Kerns, gekürzt auf `task`).
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import type { BudgetLimits } from "./api";
import { BudgetSetting } from "./PolicyBudget";

function draftContext(values: Record<string, unknown>) {
  const set = vi.fn((path: string, v: unknown) => {
    values[path] = v;
  });
  const draft = { get: (path: string) => values[path], set };
  return { value: { draft } as unknown as ConfigContextValue, set };
}

const BUDGET: BudgetLimits = { crawl: 5_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 };

beforeEach(async () => {
  const core = new MockCore();
  core.handlers.set("ai.settingsSet", () => ({ tasks: [{ task: "decision" }, { task: "suggest-title" }, { task: "suggest-meta-description" }] }));
  setClient(createClient(core.transport("budget-tasks-n01")));
  await act(async () => {
    await setLanguage("de");
  });
});
afterEach(async () => {
  cleanup();
  setClient(null);
  await act(async () => {
    await setLanguage("en");
  });
});

describe("Teilbudgets je Aufgabentyp", () => {
  // spec: AI-013 [M4]
  it("suggest-title = 0,50 USD eingeben, leeren und ungültige Eingaben", async () => {
    const ctx = draftContext({ "ai.budget": { ...BUDGET, areas: { ai: 2_000_000 }, tasks: { ai: { decision: 1_000_000 } } } });
    render(<ConfigProvider value={ctx.value}><BudgetSetting /></ConfigProvider>);
    const field = await screen.findByRole("textbox", { name: "Teilbudget suggest-title (USD, leer = keines)" });
    expect(field).toHaveValue("");
    expect(screen.getByRole("textbox", { name: "Teilbudget decision (USD, leer = keines)" })).toHaveValue("1,0000");

    fireEvent.change(field, { target: { value: "0,50" } });
    expect(ctx.set).toHaveBeenLastCalledWith("ai.budget", expect.objectContaining({ tasks: { ai: { decision: 1_000_000, "suggest-title": 500_000 } }, areas: { ai: 2_000_000 } }));

    // Ungültig (negativ, keine Zahl): Eingabefehler, nichts gespeichert.
    const calls = ctx.set.mock.calls.length;
    for (const bad of ["-1", "abc"]) {
      fireEvent.change(field, { target: { value: bad } });
      expect(screen.getByText("Bitte einen Betrag in USD eingeben, z. B. 1,00.", { exact: false })).toBeInTheDocument();
    }
    expect(ctx.set.mock.calls.length).toBe(calls);

    // Leeren: kein Teilbudget für suggest-title, das übrige bleibt.
    fireEvent.change(field, { target: { value: "" } });
    expect(ctx.set).toHaveBeenLastCalledWith("ai.budget", expect.objectContaining({ tasks: { ai: { decision: 1_000_000 } } }));
  });

  // spec: AI-013 [M4]
  it("letztes Teilbudget leeren entfernt den Bereich; Englisch", async () => {
    await act(async () => {
      await setLanguage("en");
    });
    const ctx = draftContext({ "ai.budget": { ...BUDGET, tasks: { ai: { "suggest-title": 500_000 } } } });
    render(<ConfigProvider value={ctx.value}><BudgetSetting /></ConfigProvider>);
    expect(await screen.findByRole("group", { name: "Sub-budgets per task type (USD)" })).toBeInTheDocument();
    const field = screen.getByRole("textbox", { name: "Sub-budget suggest-title (USD, empty = none)" });
    expect(field).toHaveValue("0.5000");
    fireEvent.change(field, { target: { value: "" } });
    expect(ctx.set).toHaveBeenLastCalledWith("ai.budget", expect.objectContaining({ tasks: {} }));
  });
});
