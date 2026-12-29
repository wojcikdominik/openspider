// Ein Prompt im Entwurf der Konfiguration (`ai.prompts`, Feldnamen wie in `os_model::ai::prompts`). Unbekannte Felder und Werte
// bleiben beim Bearbeiten erhalten.
import type { PromptView } from "./api";

export type PromptInput =
  | { type: "pageText" | "html" | "image" | "none" }
  | { type: "customExtraction"; extractor: string }
  | { type: "urlDetails"; fields: string[] };
export type InputType = PromptInput["type"];

export interface PromptParameter {
  name: string;
  value: unknown;
}

export type SendEmptyInput = "inherit" | "send" | "skip";

/** Einstellungen für alle Prompts eines Anbieters (`ai.prompt_providers`, INTEG-190). */
export type PromptProviders = Record<string, { send_empty_input: boolean }>;

export interface PromptDraft {
  id: string;
  name?: string;
  enabled?: boolean;
  provider: string;
  category: string;
  model?: string;
  input?: PromptInput;
  prompt?: string;
  systemPrompt?: string;
  parameters?: PromptParameter[];
  segment?: string;
  /** Bei leerer Eingabe senden (INTEG-190); ohne Angabe wie der Anbieter. */
  sendEmptyInput?: SendEmptyInput;
  limitContent?: boolean;
  maxContentChars?: number;
}

const INPUTS: readonly InputType[] = ["pageText", "html", "customExtraction", "urlDetails", "image", "none"];

/** Eingaben zur Auswahl. Bilder gibt es nur für Prompts, die Text schreiben (INTEG-163, INTEG-166). */
export const inputsFor = (category: string): readonly InputType[] => (category === "chat" ? INPUTS : INPUTS.filter((i) => i !== "image"));

/** Der Eintrag als Prompt; `null`, wenn ihm Pflichtangaben fehlen. */
export function asPrompt(raw: unknown): PromptDraft | null {
  if (raw === null || typeof raw !== "object") return null;
  const p = raw as Record<string, unknown>;
  return [p.id, p.provider, p.category].every((v) => typeof v === "string") ? (raw as PromptDraft) : null;
}

export function newPrompt(existing: readonly unknown[], provider: string, model: string): PromptDraft {
  const ids = new Set(existing.map((p) => (p as { id?: unknown } | null)?.id));
  let n = 1;
  while (ids.has(`prompt-${n}`)) n++;
  return { id: `prompt-${n}`, name: "", enabled: true, provider, category: "chat", model, input: { type: "pageText" }, prompt: "" };
}

/** Eingabe eines Typs mit leeren Angaben. */
export function inputOf(type: InputType, extractors: readonly string[]): PromptInput {
  if (type === "customExtraction") return { type, extractor: extractors[0] ?? "" };
  if (type === "urlDetails") return { type, fields: ["Address", "Title 1"] };
  return { type };
}

/** „Seiteninhalt begrenzen“ ohne eigene Angabe: an, bei Embeddings aus (INTEG-172). */
export const limitOn = (p: PromptDraft): boolean => p.limitContent ?? p.category !== "embeddings";

/** Namen der Vektorlänge in den Modellparametern (INTEG-187); der Kern versteht beide bei jedem Anbieter. */
const DIMENSIONS = ["dimensions", "outputDimensionality"];
export const isDimensions = (p: PromptParameter): boolean => DIMENSIONS.includes(p.name);

/** Gewünschte Vektorlänge als Text; leer = Standard des Modells. */
export function dimensionsOf(p: PromptDraft): string {
  const value = p.parameters?.find(isDimensions)?.value;
  return value === undefined ? "" : String(value);
}

/** Parameter mit der Vektorlänge `text`; leer entfernt sie. */
export function withDimensions(p: PromptDraft, text: string): PromptParameter[] {
  const others = (p.parameters ?? []).filter((x) => !isDimensions(x));
  return text === "" ? others : [...others, { name: p.provider === "gemini" ? "outputDimensionality" : "dimensions", value: Number(text) }];
}

export type ParameterType = "text" | "number" | "boolean" | "json";

export function typeOf(value: unknown): ParameterType {
  if (typeof value === "string") return "text";
  return typeof value === "number" || typeof value === "boolean" ? (typeof value as ParameterType) : "json";
}

export const textOf = (value: unknown): string => (typeof value === "string" ? value : JSON.stringify(value ?? null));

/** Der eingegebene Wert als JSON; `null`, wenn der Text nicht zum Typ passt (der Kern meldet den Parameter dann als ungültig). */
export function valueOf(type: ParameterType, text: string): unknown {
  if (type === "text") return text;
  if (type === "boolean") return text === "true";
  try {
    const value: unknown = JSON.parse(text);
    return type === "json" || typeof value === "number" ? value : null;
  } catch {
    return null;
  }
}

export interface StatusSummary {
  done: number;
  refused: number;
  failed: number;
  skipped: number;
  open: number;
}

/** Statuszahlen eines Prompts in Gruppen; die Fehler sind dieselben wie im Filter „Errors“ (08 AI-020). */
export function summary(statuses: PromptView["statuses"]): StatusSummary {
  const out: StatusSummary = { done: 0, refused: 0, failed: 0, skipped: 0, open: 0 };
  for (const [status, n] of Object.entries(statuses)) {
    if (status.startsWith("Success")) out.done += n;
    else if (status === "Refusal") out.refused += n;
    else if (status.startsWith("Pending")) out.open += n;
    else if (status.startsWith("Skipped")) out.skipped += n;
    else out.failed += n;
  }
  return out;
}
