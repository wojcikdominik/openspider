// Befund A4-15 (08 AI-037, Nachtrag 08.12.2026; Budget nach 08 AI-013): Tastatureingabe in den USD-Feldern der
// Konfigurationsseite „KI“. Während der Eingabe steht genau der getippte Text im Feld, ein gültiger Wert geht sofort in den
// Entwurf des Profils; erst nach dem Verlassen zeigt das Feld vier Nachkommastellen. Ein Wert von außen erscheint nur, wenn
// das Feld nicht den Fokus hat. Fixture: `fixtures/a4-15-budget.json` (Entwurf `ai.budget`, Aufgabenzeilen für `ai.settingsSet`).
//
// Der Entwurf ist hier ein echter Zustand (jede Änderung rendert neu), wie im Konfigurationsdialog – sonst bliebe die
// Umformatierung nach jedem Tastendruck unsichtbar. Eingabe Zeichen für Zeichen: Fokus, Inhalt ersetzen, je Zeichen ein
// `input`-Ereignis mit dem bisher getippten Text.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { ConfigProvider, type ConfigContextValue } from "../../config/frame/context";
import type { BudgetLimits } from "./api";
import { BudgetSetting } from "./PolicyBudget";
import fixture from "./fixtures/a4-15-budget.json";

type Values = Record<string, unknown>;
let setFromOutside: (path: string, v: unknown) => void = () => undefined;
const sets = vi.fn();

function Harness({ initial }: { initial: Values }) {
  const [values, setValues] = useState(initial);
  setFromOutside = (path, v) => setValues((prev) => ({ ...prev, [path]: v }));
  const draft = {
    get: (path: string) => values[path],
    set: (path: string, v: unknown) => {
      sets(path, v);
      setValues((prev) => ({ ...prev, [path]: v }));
    },
  };
  return <ConfigProvider value={{ draft } as unknown as ConfigContextValue}><BudgetSetting /></ConfigProvider>;
}

const budget = (): BudgetLimits => structuredClone(fixture.budget) as BudgetLimits;
const lastBudget = () => sets.mock.calls.filter(([p]) => p === "ai.budget").at(-1)?.[1] as BudgetLimits | undefined;

function typeChars(field: HTMLInputElement, chars: string[]): string[] {
  act(() => field.focus());
  const seen: string[] = [];
  let typed = "";
  for (const ch of chars) {
    typed += ch;
    fireEvent.keyDown(field, { key: ch });
    fireEvent.input(field, { target: { value: typed } });
    fireEvent.keyUp(field, { key: ch });
    seen.push(field.value);
  }
  return seen;
}

async function mount(): Promise<void> {
  render(<Harness initial={{ "ai.budget": budget() }} />);
  await screen.findByRole("group", { name: "Teilbudgets je Aufgabentyp (USD)" }).catch(() => undefined);
}

const crawlField = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Budget je Crawl (USD)" });

beforeEach(async () => {
  sets.mockReset();
  const core = new MockCore();
  core.handlers.set("ai.settingsSet", () => ({ tasks: fixture.tasks }));
  setClient(createClient(core.transport("a4-15-usd")));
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

// spec: AI-037 [M4]
// spec: AI-013 [M4]
it("Budget je Crawl: „0“, „,“, „2“, „5“ zeigt genau den getippten Text, Entwurf 250.000 µUSD, nach dem Verlassen „0,2500“", async () => {
  await mount();
  const field = crawlField();
  expect(field.value).toBe("5,0000");
  expect(typeChars(field, ["0", ",", "2", "5"])).toEqual(["0", "0,", "0,2", "0,25"]);
  expect(lastBudget()?.crawl).toBe(250_000);
  act(() => field.blur());
  expect(field.value).toBe("0,2500");
  expect(lastBudget()?.crawl).toBe(250_000);
});

// spec: AI-037 [M4]
// spec: AI-013 [M4]
it("Budget je Crawl: „1“, „,“, „0“, „0“ ergibt „1,00“ (nicht „1,0000,00“), Entwurf 1.000.000 µUSD", async () => {
  await mount();
  const field = crawlField();
  expect(typeChars(field, ["1", ",", "0", "0"])).toEqual(["1", "1,", "1,0", "1,00"]);
  expect(lastBudget()?.crawl).toBe(1_000_000);
  act(() => field.blur());
  expect(field.value).toBe("1,0000");
});

// spec: AI-037 [M4]
// spec: AI-013 [M4]
it("Teilbudgets: gleiches Verhalten; leeren entfernt das Teilbudget; ungültiger Text bleibt mit Meldung stehen", async () => {
  await mount();
  const total = screen.getByRole<HTMLInputElement>("textbox", { name: "Teilbudget „KI gesamt“ (USD, leer = keines)" });
  expect(total.value).toBe("2,0000");
  expect(typeChars(total, ["0", ",", "7"])).toEqual(["0", "0,", "0,7"]);
  expect(lastBudget()?.areas).toEqual({ ai: 700_000 });
  act(() => total.blur());
  expect(total.value).toBe("0,7000");

  const task = await screen.findByRole<HTMLInputElement>("textbox", { name: "Teilbudget decision (USD, leer = keines)" });
  expect(task.value).toBe("1,0000");
  expect(typeChars(task, ["2", ","])).toEqual(["2", "2,"]);
  expect(lastBudget()?.tasks).toEqual({ ai: { decision: 2_000_000 } });
  fireEvent.input(task, { target: { value: "" } });
  expect(task.value).toBe("");
  expect(lastBudget()?.tasks).toEqual({});
  act(() => task.blur());
  expect(task.value).toBe("");

  // Ungültig: Meldung am Feld (auch schon während der Eingabe), nichts in den Entwurf, Text bleibt nach dem Verlassen stehen.
  const calls = sets.mock.calls.length;
  expect(typeChars(total, ["1", ",", "x"])).toEqual(["1", "1,", "1,x"]);
  expect(sets.mock.calls.length).toBe(calls + 2);
  expect(screen.getByText("Bitte einen Betrag in USD eingeben, z. B. 1,00.")).toBeInTheDocument();
  expect(total).toHaveAttribute("aria-invalid", "true");
  act(() => total.blur());
  expect(total.value).toBe("1,x");
  expect(lastBudget()?.areas).toEqual({ ai: 1_000_000 });
});

// spec: AI-037 [M4]
// spec: AI-013 [M4]
it("Wert von außen (Profil geladen): das Feld folgt ohne Fokus, mit Fokus bleibt der getippte Text bis zum Verlassen", async () => {
  await mount();
  const field = crawlField();
  act(() => setFromOutside("ai.budget", { ...budget(), crawl: 3_210_000 }));
  expect(field.value).toBe("3,2100");

  expect(typeChars(field, ["4"])).toEqual(["4"]);
  act(() => setFromOutside("ai.budget", { ...budget(), crawl: 9_000_000 }));
  expect(field.value).toBe("4");
  act(() => field.blur());
  // Nach dem Verlassen zeigt das Feld den Wert des Entwurfs in der üblichen Schreibweise.
  expect(field.value).toBe("9,0000");
  act(() => setFromOutside("ai.budget", { ...budget(), crawl: 1_500_000 }));
  expect(field.value).toBe("1,5000");
});
