// acceptance: independent
// Unabhängige Abnahme Befund A4-15 (zweite Nutzer-Abnahme 1.1), allein aus der Spec geschrieben:
// 08 AI-037, Nachtrag 08.12.2026 „Tastatureingabe in Zahlenfeldern“ (Festlegung und fünf Kriterien), dazu der Nachtrag
// K4-103 (01.12.2026, gültige Schwellwerte: 0 bis 1, Fehler am Feld, nichts gespeichert, eingegebener Wert bleibt stehen)
// und AI-013 (Crawl-Budget, Standard 5,00 USD, Anzeige mit 4 Nachkommastellen in der Oberflächensprache).
//
// Prüfebene: Oberfläche mit deutscher Sprache, Kern als IPC-Attrappe (`MockCore`): `config.get` liefert das Profil der
// Fixture, `config.set` speichert es („gespeichert“ = beim Kern über `config.set` angekommen). Zeichen werden einzeln
// eingegeben: je Zeichen Tastendruck und ein `input`-Ereignis mit dem um dieses Zeichen verlängerten Feldinhalt – der
// danach im Feld stehende Text ist die Grundlage des nächsten Zeichens. „Inhalt markieren“ heißt: das nächste Zeichen
// ersetzt den ganzen Inhalt. Verlassen = echter Fokusverlust (`blur()`), Enter = Tastendruck Enter.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { MockCore } from "../../ipc/transport/mock";
import { useSession } from "../../state/session";
import { ConfigProvider, type ConfigContextValue } from "../config/frame/context";
import { useConfigDraft, type ConfigDraft } from "../config/frame/draft";
import { DecisionsPanel } from "./decisions/DecisionsPanel";
import { BudgetSetting } from "./settings/PolicyBudget";
import profile from "./fixtures/a4-15-acceptance/profile.json";

type Json = Record<string, unknown>;
const obj = (v: unknown): Json => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Json) : {});

let core: MockCore;
/** Gespeichertes Profil des Kerns (Fixture, danach jeweils der zuletzt mit `config.set` geschriebene Stand). */
let stored: Json;
/** Alle beim Kern angekommenen `config.set`-Aufrufe (nur die Konfiguration). */
let writes: Json[];

beforeEach(async () => {
  stored = structuredClone(profile.config) as Json;
  writes = [];
  core = new MockCore();
  core.handlers.set("config.get", () => ({ schemaVersion: profile.schemaVersion, generator: profile.generator, config: structuredClone(stored) }));
  core.handlers.set("config.set", (args) => {
    const config = structuredClone(obj(obj(args).config));
    writes.push(config);
    stored = config;
    return { invalidatedSteps: [], deferred: [] };
  });
  core.handlers.set("config.validate", () => []);
  core.handlers.set("config.schema", () => null);
  core.handlers.set("config.diff", () => []);
  core.handlers.set("ai.settingsSet", () => ({ tasks: [] }));
  setClient(createClient(core.transport("main")));
  useSession.setState({ crawl: { crawlId: "a4-15-acceptance" } as never, ops: {} });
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

// --- Tastatur ---------------------------------------------------------------------------------------------------------

const wholeSelection = new WeakSet<HTMLInputElement>();

/** Fokus ins Feld und den ganzen Inhalt markieren. */
function focusAndSelectAll(field: HTMLInputElement): void {
  act(() => {
    field.focus();
  });
  try {
    field.select();
  } catch {
    // Felder ohne Auswahl-API: die Markierung wird unten nachgebildet.
  }
  wholeSelection.add(field);
}

/** Ein Zeichen tippen: Tastendruck, dann der aktuelle Feldinhalt um das Zeichen verlängert (bzw. die Markierung ersetzt). */
function typeChar(field: HTMLInputElement, ch: string): void {
  fireEvent.keyDown(field, { key: ch });
  const next = wholeSelection.has(field) ? ch : field.value + ch;
  wholeSelection.delete(field);
  fireEvent.input(field, { target: { value: next } });
  fireEvent.keyUp(field, { key: ch });
}

function pressEnter(field: HTMLInputElement): void {
  fireEvent.keyDown(field, { key: "Enter", code: "Enter" });
  fireEvent.keyUp(field, { key: "Enter", code: "Enter" });
}

function leave(field: HTMLInputElement): void {
  act(() => {
    field.blur();
  });
}

/** Tippt die Zeichen einzeln und hält nach jedem Zeichen den Feldinhalt fest. */
function typeEach(field: HTMLInputElement, chars: string[]): string[] {
  return chars.map((ch) => {
    typeChar(field, ch);
    return field.value;
  });
}

// --- Schwellwert-Feld „AI Soft 404: true ab“ (Bereich „KI-Entscheidungen“) -----------------------------------------------

const TRUE_AT = "AI Soft 404: true ab";
const RANGE_MESSAGE = "Wert muss zwischen 0 und 1 liegen.";

/** Das Zahlenfeld (nicht der Schieberegler) mit der Beschriftung „AI Soft 404: true ab“. */
async function thresholdField(): Promise<HTMLInputElement> {
  render(<DecisionsPanel />);
  return waitFor(() => {
    const fields = screen.getAllByLabelText(TRUE_AT).filter((el): el is HTMLInputElement => el instanceof HTMLInputElement && el.type !== "range");
    expect(fields).toHaveLength(1);
    return fields[0]!;
  });
}

const savedTrueAt = (config: Json | undefined): unknown => obj(obj(obj(obj(config).ai).thresholds)["soft-404"]).true_at;
/** Befehle, mit denen der Kern Anfragen an einen KI-Anbieter stellt (Läufe, Verbindungstest, Prüfungen). */
const providerRequests = () => core.calls.filter((c) => /^ai\.\w*(Run|Test|Check|Recheck)$/.test(c.cmd));

describe("Schwellwert-Feld (AI-037, Nachtrag 08.12.2026)", () => {
  // spec: AI-037
  it("Fixture: „0“, „,“, „2“ → nach jedem Zeichen genau der getippte Text; nach dem Verlassen 0.2 gespeichert, Anzeige „0,20“", async () => {
    const field = await thresholdField();
    expect(field.value).toBe("0,50");
    focusAndSelectAll(field);
    const shown = typeEach(field, ["0", ",", "2"]);
    expect.soft(shown).toEqual(["0", "0,", "0,2"]);
    // Während der Eingabe wird nichts übernommen.
    expect.soft(writes).toEqual([]);
    leave(field);
    await waitFor(() => expect(writes.length).toBeGreaterThan(0));
    expect(savedTrueAt(writes.at(-1))).toBe(0.2);
    await waitFor(() => expect(field.value).toBe("0,20"));
    // kein neuer Anbieter-Request
    expect(providerRequests()).toEqual([]);
  });

  // spec: AI-037
  it("„1“, „,“, „5“ und Verlassen → Meldung am Feld, nichts gespeichert, im Feld steht weiter „1,5“", async () => {
    const field = await thresholdField();
    focusAndSelectAll(field);
    const shown = typeEach(field, ["1", ",", "5"]);
    expect.soft(shown).toEqual(["1", "1,", "1,5"]);
    leave(field);
    expect(await screen.findByText(RANGE_MESSAGE)).toBeInTheDocument();
    // „am Feld“ (K4-103: das Feld ist markiert)
    expect.soft(field).toHaveAccessibleDescription(expect.stringContaining(RANGE_MESSAGE));
    expect.soft(field).toHaveAttribute("aria-invalid", "true");
    expect(field.value).toBe("1,5");
    expect(writes).toEqual([]);
    expect(savedTrueAt(stored)).toBeUndefined();
  });

  // spec: AI-037
  it("„0“, „.“, „3“ und Enter → 0.3 gespeichert", async () => {
    const field = await thresholdField();
    focusAndSelectAll(field);
    const shown = typeEach(field, ["0", ".", "3"]);
    expect.soft(shown).toEqual(["0", "0.", "0.3"]);
    pressEnter(field);
    await waitFor(() => expect(writes.length).toBeGreaterThan(0));
    expect(savedTrueAt(writes.at(-1))).toBe(0.3);
    expect(providerRequests()).toEqual([]);
  });
});

// --- Feld „Budget je Crawl (USD)“ (Konfigurationsseite „KI“, Abschnitt Budget) -------------------------------------------

/** Entwurf des Profils, wie ihn der Konfigurationsdialog hält (`useConfigDraft`, geladen über `config.get`). */
let draft: ConfigDraft | null = null;

function BudgetPage() {
  const current = useConfigDraft(true);
  draft = current;
  if (current.status !== "ready") return null;
  const value = {
    draft: current,
    runMode: "idle",
    pauseAndEdit: async () => undefined,
    pausing: false,
    goto: () => undefined,
    profileName: null,
    loadProfile: async () => false,
    profilesRevision: 0,
    bumpProfiles: () => undefined,
  } as unknown as ConfigContextValue;
  return <ConfigProvider value={value}><BudgetSetting /></ConfigProvider>;
}

const BUDGET_LABEL = "Budget je Crawl (USD)";
const draftCrawlBudget = (): unknown => obj(draft?.get<unknown>("ai.budget")).crawl;

async function budgetField(): Promise<HTMLInputElement> {
  draft = null;
  render(<BudgetPage />);
  return (await screen.findByRole("textbox", { name: BUDGET_LABEL })) as HTMLInputElement;
}

describe("Feld „Budget je Crawl (USD)“ (AI-037 Nachtrag 08.12.2026, AI-013)", () => {
  // spec: AI-037
  // spec: AI-013
  it("Fixture: zeigt „5,0000“; „0“, „,“, „2“, „5“ → genau der getippte Text, Entwurf 250.000 µUSD, nach dem Verlassen „0,2500“", async () => {
    const field = await budgetField();
    expect(field.value).toBe("5,0000");
    focusAndSelectAll(field);
    const shown = typeEach(field, ["0", ",", "2", "5"]);
    expect.soft(shown).toEqual(["0", "0,", "0,2", "0,25"]);
    expect(field.value).toBe("0,25");
    expect(draftCrawlBudget()).toBe(250_000);
    leave(field);
    await waitFor(() => expect(field.value).toBe("0,2500"));
    expect(draftCrawlBudget()).toBe(250_000);
  });

  // spec: AI-037
  // spec: AI-013
  it("„1“, „,“, „0“, „0“ → „1,00“ (nicht „1,0000,00“), Entwurf 1.000.000 µUSD", async () => {
    const field = await budgetField();
    focusAndSelectAll(field);
    const shown = typeEach(field, ["1", ",", "0", "0"]);
    expect.soft(shown).toEqual(["1", "1,", "1,0", "1,00"]);
    expect(field.value).toBe("1,00");
    expect(draftCrawlBudget()).toBe(1_000_000);
  });
});
