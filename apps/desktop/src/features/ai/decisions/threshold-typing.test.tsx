// Befund A4-15 (08 AI-037, Nachtrag 08.12.2026): Tastatureingabe im Schwellwert-Feld. Solange das Feld den Fokus hat, zeigt
// es genau den getippten Text; geprüft und gespeichert wird beim Verlassen oder mit Enter, erst danach steht der Wert in der
// üblichen Schreibweise (zwei Nachkommastellen) im Feld. Ein ungültiger Wert bleibt mit Meldung stehen.
// Fixture: `fixtures/a4-15-soft-404.json` (Systemfrage „AI Soft 404“) gegen den MockCore (`config.get`/`config.set`).
//
// Eingabe Zeichen für Zeichen wie mit der Tastatur: Fokus ins Feld, Inhalt ersetzen, je Zeichen ein `input`-Ereignis mit dem
// bisher getippten Text. Das Feld ist ein Zahlenfeld (`type=number`): Was es aus einem Zwischenstand wie „0.“ macht, entscheidet
// der Browser (`value` ist dann leer, sichtbar bleibt der Text). Geprüft wird deshalb, dass das Feld nach jedem Zeichen genau
// den Wert trägt, den der Browser für den getippten Text meldet – und nicht eine umformatierte Zahl („0.00“, „0.20“).
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { DecisionsPanel } from "./DecisionsPanel";
import fixture from "./fixtures/a4-15-soft-404.json";

type Json = Record<string, unknown>;
let core: MockCore;
let config: Json;

const saved = () => core.calls.filter((c) => c.cmd === "config.set").map((c) => (((c.args as { config: Json }).config.ai as Json).thresholds as Json | undefined)?.[fixture.question.id]);
const providerCalls = () => core.calls.filter((c) => c.cmd.startsWith("ai."));

/** Wert, den ein Zahlenfeld des Browsers (hier jsdom) für den getippten Text meldet. */
function browserValue(text: string): string {
  const probe = document.createElement("input");
  probe.type = "number";
  probe.value = text;
  return probe.value;
}

/** Tippt `chars` nacheinander in das Feld (Inhalt vorher markiert, also ersetzt) und meldet den Feldwert nach jedem Zeichen. */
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

const settle = () => act(async () => {
  for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
});

async function mount(): Promise<HTMLInputElement> {
  render(<DecisionsPanel />);
  return screen.findByRole<HTMLInputElement>("spinbutton", { name: fixture.question.label.de });
}

beforeEach(async () => {
  config = structuredClone(fixture.config) as Json;
  core = new MockCore();
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "test", config: structuredClone(config) }));
  core.handlers.set("config.set", (args) => {
    config = structuredClone((args as { config: Json }).config);
    return { invalidatedSteps: [], deferred: [] };
  });
  // Versionshinweis (AI-031) ohne Ansicht: kein Hinweis.
  core.handlers.set("view.open", () => { throw new Error("keine Ansicht"); });
  setClient(createClient(core.transport("a4-15")));
  useSession.setState({ crawl: { crawlId: "a4-15" } as never, ops: {} });
  await act(async () => {
    await setLanguage("de");
  });
});

afterEach(async () => {
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null, ops: {} });
  await act(async () => {
    await setLanguage("en");
  });
});

// spec: AI-037 [M4]
it("„0“, Trenner, „2“: das Feld zeigt nach jedem Zeichen den getippten Text; nach dem Verlassen 0.2 gespeichert und „0.20“", async () => {
  const field = await mount();
  expect(field.value).toBe("0.50");
  const seen = typeChars(field, ["0", ".", "2"]);
  expect(seen).toEqual([browserValue("0"), browserValue("0."), browserValue("0.2")]);
  // Ohne Umformatierung: nicht „0.00“ nach der „0“, nicht „0.20“ nach der „2“.
  expect([seen[0], seen[2]]).toEqual(["0", "0.2"]);
  expect(saved()).toEqual([]);
  expect(field).not.toHaveAttribute("aria-invalid");
  act(() => field.blur());
  await waitFor(() => expect(saved()).toEqual([{ true_at: 0.2 }]));
  expect(field.value).toBe("0.20");
  expect(screen.queryByRole("alert")).toBeNull();
  // Spalte und Filterzähler folgen aus dem Profil; die Oberfläche fragt keinen KI-Anbieter.
  expect(providerCalls()).toEqual([]);
});

// spec: AI-037 [M4]
it("„1.5“ tippen und verlassen: Meldung am Feld, nichts gespeichert, „1.5“ bleibt stehen", async () => {
  const field = await mount();
  expect(typeChars(field, ["1", ".", "5"])).toEqual([browserValue("1"), browserValue("1."), "1.5"]);
  act(() => field.blur());
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("Wert muss zwischen 0 und 1 liegen.");
  expect(field).toHaveAttribute("aria-invalid", "true");
  expect(field).toHaveAttribute("aria-describedby", alert.id);
  expect(field.value).toBe("1.5");
  expect(saved()).toEqual([]);
  // Auch ein erneuter Fokus und ein weiteres Verlassen ersetzen den ungültigen Text nicht.
  act(() => field.focus());
  act(() => field.blur());
  expect(field.value).toBe("1.5");
  expect(saved()).toEqual([]);
});

// spec: AI-037 [M4]
it("„0.3“ und Enter speichert 0.3; der getippte Text bleibt bis zum Verlassen stehen", async () => {
  const field = await mount();
  expect(typeChars(field, ["0", ".", "3"])).toEqual([browserValue("0"), browserValue("0."), "0.3"]);
  fireEvent.keyDown(field, { key: "Enter" });
  await waitFor(() => expect(saved()).toEqual([{ true_at: 0.3 }]));
  // Der gespeicherte Wert kommt zurück, während das Feld den Fokus hat: keine Umformatierung.
  await settle();
  expect(field.value).toBe("0.3");
  act(() => field.blur());
  expect(field.value).toBe("0.30");
  // Verlassen mit unverändertem Wert speichert nicht ein zweites Mal.
  expect(saved()).toEqual([{ true_at: 0.3 }]);
});

// spec: AI-037 [M4]
it("leeres Feld verlassen: Meldung statt still 0 zu speichern", async () => {
  const field = await mount();
  act(() => field.focus());
  fireEvent.input(field, { target: { value: "" } });
  act(() => field.blur());
  expect(await screen.findByRole("alert")).toHaveTextContent("Wert muss zwischen 0 und 1 liegen.");
  expect(saved()).toEqual([]);
});

// spec: AI-037 [M4]
it("Schieberegler wirkt wie bisher; ein Wert von außen erscheint nur, wenn das Feld nicht den Fokus hat", async () => {
  const field = await mount();
  const range = screen.getByRole<HTMLInputElement>("slider", { name: fixture.question.label.de });
  fireEvent.change(range, { target: { value: "0.4" } });
  expect(field.value).toBe("0.40");
  fireEvent.pointerUp(range);
  await waitFor(() => expect(saved()).toEqual([{ true_at: 0.4 }]));
  await settle();
  // Während der Eingabe wird das Profil neu geladen (anderer Crawl im Fenster, Wert 0.7): der getippte Text bleibt.
  typeChars(field, ["0", ".", "6"]);
  config = { ai: { ...(config.ai as Json), thresholds: { [fixture.question.id]: { true_at: 0.7 } } } };
  act(() => useSession.setState({ crawl: { crawlId: "a4-15-b" } as never }));
  await settle();
  expect(field.value).toBe("0.6");
  // Verlassen übernimmt den getippten Wert.
  act(() => field.blur());
  await waitFor(() => expect(saved()).toEqual([{ true_at: 0.4 }, { true_at: 0.6 }]));
  expect(field.value).toBe("0.60");
  await settle();
  // Ohne Fokus folgt das Feld einem Wert von außen.
  config = { ai: { ...(config.ai as Json), thresholds: { [fixture.question.id]: { true_at: 0.8 } } } };
  act(() => useSession.setState({ crawl: { crawlId: "a4-15-c" } as never }));
  await waitFor(() => expect(field.value).toBe("0.80"));
  expect(range.value).toBe("0.8");
  expect(providerCalls()).toEqual([]);
});
