// acceptance: independent – M4-D02a, Bereich neben der Tabelle des Tabs „AI Decisions“.
// Soll aus der Spec: 08 AI-039 Nachtrag K4-101 (berichtigte Fassung 01.12.2026: ohne aktive Fragen Hinweis de „Keine aktiven
// Fragen. Fragen in der Fragenbibliothek aktivieren.“, en „No active questions. Activate questions in the question
// library.“), AI-031 (Hinweis „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“, wenn Ergebnisse aus einer älteren
// Version stammen), AI-037 (Schwellwertfelder je Frage; ungültige Werte – außerhalb [0, 1] bzw. „von > bis“ – werden
// nicht gespeichert und am Feld gemeldet; Auslegung, siehe Bericht U-1).
// Datenwege (`./api`) werden ersetzt; geprüft wird nur, was die Oberfläche zeigt bzw. speichert.
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { setLanguage } from "../../../i18n";
import { useSession } from "../../../state/session";

const api = vi.hoisted(() => ({
  config: {} as Record<string, unknown>,
  stored: [] as string[],
  saved: [] as { id: string; patch: Record<string, unknown> }[],
}));

vi.mock("./api", () => ({
  loadConfig: async () => ({ schema_version: 2, generator: "test", config: api.config }),
  saveThresholds: async (id: string, patch: Record<string, unknown>) => {
    api.saved.push({ id, patch });
    return { schema_version: 2, generator: "test", config: api.config };
  },
  storedVersions: async () => api.stored,
  urlCells: async () => null,
}));

import { DecisionsPanel } from "./DecisionsPanel";

const PRED = {
  id: "d2a-pred",
  version: "2.0.0",
  name: "D2A Pred",
  type: "predicate",
  instructions: "Abnahmefrage",
  subject: "page",
  inputs: ["url"],
};

beforeEach(() => {
  api.config = {};
  api.stored = [];
  api.saved = [];
  useSession.setState({ crawl: { crawlId: "c-d02a" } as never, ops: {} });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

// spec: AI-039 [M4]
// acceptance: independent
it("ohne aktive Fragen zeigt der Bereich den Hinweis (de und en)", async () => {
  api.config = { ai: { enabled: true, active_questions: [], questions: [PRED] } };
  await setLanguage("de");
  render(<DecisionsPanel />);
  expect(await screen.findByText("Keine aktiven Fragen. Fragen in der Fragenbibliothek aktivieren.")).toBeInTheDocument();
  cleanup();
  await setLanguage("en");
  render(<DecisionsPanel />);
  expect(await screen.findByText("No active questions. Activate questions in the question library.")).toBeInTheDocument();
});

// spec: AI-031 [M4]
// acceptance: independent
it("Ergebnisse aus einer älteren Version → Hinweis „Frage aktualisiert (1.0.0 → 2.0.0) – neu analysieren?“", async () => {
  api.config = { ai: { enabled: true, active_questions: [PRED.id], questions: [PRED] } };
  api.stored = ["1.0.0"];
  await setLanguage("de");
  render(<DecisionsPanel />);
  await waitFor(() => expect(document.body.textContent).toContain("Frage aktualisiert (1.0.0 → 2.0.0) – neu analysieren?"));
});

// spec: AI-031 [M4]
// acceptance: independent
it("Ergebnisse nur aus der aktuellen Version → kein Hinweis", async () => {
  api.config = { ai: { enabled: true, active_questions: [PRED.id], questions: [PRED] } };
  api.stored = ["2.0.0"];
  await setLanguage("de");
  render(<DecisionsPanel />);
  await screen.findByText("D2A Pred");
  await new Promise(r => setTimeout(r, 50));
  expect(document.body.textContent).not.toContain("Frage aktualisiert");
});

// spec: AI-037 [M4]
// acceptance: independent
it("gültiger Schwellwert wird für die Frage-id gespeichert", async () => {
  api.config = { ai: { enabled: true, active_questions: [PRED.id], questions: [PRED] } };
  await setLanguage("de");
  render(<DecisionsPanel />);
  // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
  const field = await screen.findByRole("textbox", { name: "D2A Pred: true ab" });
  fireEvent.change(field, { target: { value: "0.45" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(api.saved).toEqual([{ id: PRED.id, patch: { true_at: 0.45 } }]));
});

// spec: AI-037 [M4]
// acceptance: independent
it("Schwellwert außerhalb von [0, 1] wird nicht (still korrigiert) gespeichert, sondern am Feld gemeldet", async () => {
  api.config = { ai: { enabled: true, active_questions: [PRED.id], questions: [PRED] } };
  await setLanguage("de");
  render(<DecisionsPanel />);
  // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
  const field = await screen.findByRole("textbox", { name: "D2A Pred: true ab" });
  fireEvent.change(field, { target: { value: "1.5" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await new Promise(r => setTimeout(r, 50));
  expect(api.saved).toEqual([]);
  expect(field.getAttribute("aria-invalid") === "true" || screen.queryByRole("alert") !== null).toBe(true);
});

// spec: AI-037 [M4]
// acceptance: independent
it("Unsicherheitsband mit „von > bis“ wird nicht gespeichert, sondern am Feld gemeldet", async () => {
  api.config = { ai: { enabled: true, active_questions: [PRED.id], questions: [PRED] } };
  await setLanguage("de");
  render(<DecisionsPanel />);
  // AI-037, Nachtrag 08.12.2026 (A4-15): Textfeld statt Zahlenfeld
  const from = await screen.findByRole("textbox", { name: "D2A Pred: unsicher von" });
  fireEvent.change(from, { target: { value: "0.8" } });
  fireEvent.keyDown(from, { key: "Enter" });
  await new Promise(r => setTimeout(r, 50));
  expect(api.saved).toEqual([]);
  expect(from.getAttribute("aria-invalid") === "true" || screen.queryByRole("alert") !== null).toBe(true);
});
