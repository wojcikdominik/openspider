// Prompt-Tester (04 INTEG-170): Form von `ai.promptsTest` (`crates/os-app/src/commands/ai_prompt_library.rs`).
import { ai } from "../../../../ipc/ai";
import type { JsonValue } from "../../../../ipc/gen/serde_json/JsonValue";
import type { TestBudget } from "../../tester/api";
import type { PromptDraft, PromptProviders } from "../model";

export interface PromptTestResult {
  url: string;
  status: string;
  /** Gesendete Textteile in der Reihenfolge des Requests; leer = nichts gesendet. */
  input: string[];
  /** Nur bei leerer Eingabe: ob der Prompt trotzdem hinausgeht und ob das am Prompt oder am Anbieter liegt (INTEG-190). */
  empty: { sends: boolean; byPrompt: boolean } | null;
  system: string;
  truncated: boolean;
  answer: unknown;
  exchanges: { body: unknown; reply: string | null }[];
  sent: boolean;
  cacheHit: boolean;
  inputTokens: number | null;
  outputTokens: number | null;
  durationMs: number | null;
  costMicroUsd: number | null;
  priceUnknown: boolean;
}

export interface PromptTestOutcome {
  result: PromptTestResult | null;
  budget: TestBudget;
}

/** `prepare` merkt den Entwurf nur für die Einwilligung vor (08 AI-018). */
export const testPrompt = (prompt: PromptDraft, url: string, providers: PromptProviders, prepare = false) => ai.promptsTest({ prompt, url, providers, prepare } as unknown as JsonValue);

/** Stand des Testbudgets; hebt eine Vormerkung auf. */
export const readTestBudget = () => ai.promptsTest({});
