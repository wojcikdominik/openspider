// Fragentester (08 AI-042, M4-D04): Form von `ai.testerRun` (os-app `commands/ai_tester.rs`) und Stand des Testbudgets.
import { create } from "zustand";
import { ai } from "../../../ipc/ai";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";

/** Höchstzahl Adressen je Test (Kern: `tester::MAX_ITEMS`). */
export const MAX_URLS = 10;
/** Testbudget je Sitzung (Standard 0,50 USD). */
export const DEFAULT_BUDGET = 500_000;
export const PENDING_CONSENT = "Pending (consent)";

export type TestPath = "decisions" | "fallback";

export interface TestResult {
  path: TestPath;
  url: string;
  alt: string | null;
  status: string | null;
  source: string | null;
  model: string | null;
  /** Gesendeter Textteil; `null`, wenn nichts gesendet wurde (z. B. Cache-Treffer). */
  input: string | null;
  exchanges: { body: unknown; reply: string | null }[];
  columns: { column: string; value: string | number | boolean | null }[];
  cacheHit: boolean;
  inputTokens: number;
  outputTokens: number;
  costMicroUsd: number;
  priceUnknown: boolean;
}

export interface TestBudget {
  limitMicroUsd: number;
  spentMicroUsd: number;
  exhausted: boolean;
}

export interface TestOutcome {
  question?: string;
  results: TestResult[];
  budget: TestBudget;
}

export interface TestSample {
  title?: string;
  metaDescription?: string;
  h1?: string;
  text?: string;
  alt?: string;
  imageBase64?: string;
}

/** Noch nicht gespeicherte Frage aus dem Fragen-Editor (JSON-Text, vom Kern bereits als gültig gemeldet). */
export interface TestDraft {
  text: string;
  subject: string;
}

export interface TestArgs {
  question?: string;
  /** Entwurf statt `question`. */
  definition?: string;
  /** Entwurf nur für die Einwilligung vormerken (AI-018), nichts senden. */
  prepare?: boolean;
  paths: TestPath[];
  urls?: string[];
  sample?: TestSample;
  budgetMicroUsd?: number;
}

/** Testbudget der Sitzung, wie der Kern es zuletzt gemeldet hat. */
export const useTestBudget = create<TestBudget>(() => ({ limitMicroUsd: DEFAULT_BUDGET, spentMicroUsd: 0, exhausted: false }));

export const runTest = (args: TestArgs) => ai.testerRun(args as unknown as JsonValue);

/** Setzt das Testbudget bzw. liest seinen Stand (ohne Frage sendet der Kern nichts). */
export const readBudget = (budgetMicroUsd?: number) => ai.testerRun((budgetMicroUsd === undefined ? {} : { budgetMicroUsd }) as JsonValue);

/** Adressen aus dem Textfeld: eine je Zeile, ohne Doppelte. */
export function parseUrls(text: string): string[] {
  return [...new Set(text.split(/\s+/).filter(Boolean))];
}

/** Ergebnisse je Adresse, die Wege nebeneinander (Vergleich Decisions und Ersatzweg). */
export function byItem(results: readonly TestResult[]): TestResult[][] {
  const groups: TestResult[][] = [];
  for (const r of results) {
    const last = groups[groups.length - 1];
    if (last && last[0]!.url === r.url && !last.some((x) => x.path === r.path)) last.push(r);
    else groups.push([r]);
  }
  return groups;
}
