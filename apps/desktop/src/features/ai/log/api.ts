// Formen der Commands der Ansicht „KI-Protokoll“ (M4-U02): `ai.costLog`, `ai.cacheImport`, `ai.cacheClear`. Der Kern liefert
// JSON nach `crates/os-app/src/dto/ai_log.rs`; Filter und Summen rechnet ausschließlich der Kern (aus den protokollierten
// Zeilen, nicht aus Preisen) – die Oberfläche zeigt nur an.
import { ai } from "../../../ipc/ai";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";

/** Filter der Ansicht; leer bzw. `null` = kein Filter. Zeitraum als Tag `YYYY-MM-DD` (UTC, einschließlich). */
export interface LogFilter {
  task: string;
  model: string;
  status: string;
  from: string;
  to: string;
}

export const NO_FILTER: LogFilter = { task: "", model: "", status: "", from: "", to: "" };

export interface LogTotals {
  task: string;
  model: string;
  requests: number;
  inputTokens: number;
  cachedInputTokens: number;
  cacheWriteTokens: number;
  outputTokens: number;
  reasoningTokens: number;
  images: number;
  tokenCostMicroUsd: number;
  fixedFeesMicroUsd: number;
  regionalUpliftMicroUsd: number;
  costMicroUsd: number;
  computedCostMicroUsd: number;
}

export interface CacheStats {
  hits: number;
  entries: number;
  refusals: number;
  sizeBytes: number;
  definitions: { id: string; entries: number }[];
}

export interface LogView {
  /** Kanonische Spalten aus AI-014 (wie der Export `AI:Request Log`). */
  columns: string[];
  /** Zellen als Text wie in der Exportdatei. */
  rows: string[][];
  rowCount: number;
  rowLimit: number;
  totals: LogTotals[];
  total: LogTotals;
  options: { tasks: string[]; models: string[]; statuses: string[]; first: string | null; last: string | null };
  cache: CacheStats;
  writable: boolean;
}

export interface ImportResult {
  read: number;
  imported: number;
  keptExisting: number;
}

/** Argumente für den Kern: leere Felder entfallen. */
export function filterArgs(f: LogFilter): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(f)) if (v.trim() !== "") out[k] = v.trim();
  return out;
}

/** Kanonischer Name des Exports der Ansicht (08 AI-014, Nachtrag 28.11.2026; den Export baut M4-N01). */
export const REQUEST_LOG_EXPORT = "AI:Request Log";

export const logApi = {
  view: (f: LogFilter, signal?: AbortSignal) => ai.costLog(filterArgs(f) as JsonValue, signal) as Promise<unknown> as Promise<LogView>,
  importCache: (path: string) => ai.cacheImport({ path } as JsonValue) as Promise<unknown> as Promise<ImportResult>,
  clearCache: (definitionId: string) =>
    ai.cacheClear({ definitionId } as JsonValue) as Promise<unknown> as Promise<{ removed: number }>,
};

/** Spalten der Summenzeile (AI-014) und ihr Wert aus den Summen. */
export const SUM_COLUMNS: Readonly<Record<string, (t: LogTotals) => number>> = {
  "Input Tokens": (t) => t.inputTokens,
  "Cached Input Tokens": (t) => t.cachedInputTokens,
  "Cache Write Tokens": (t) => t.cacheWriteTokens,
  "Output Tokens": (t) => t.outputTokens,
  "Reasoning Tokens": (t) => t.reasoningTokens,
  Images: (t) => t.images,
  "Token Cost (USD)": (t) => t.tokenCostMicroUsd,
  "Fixed Fees (USD)": (t) => t.fixedFeesMicroUsd,
  "Regional Uplift (USD)": (t) => t.regionalUpliftMicroUsd,
  "Cost (USD)": (t) => t.costMicroUsd,
  "Computed Cost (USD)": (t) => t.computedCostMicroUsd,
};

export const isMoneyColumn = (column: string): boolean => column.endsWith("(USD)");

/** Mikro-USD → USD mit sechs Nachkommastellen (ganzzahlig gerechnet, ohne Rundung), Dezimaltrenner `sep`. */
export function usd6(micro: number, sep = "."): string {
  const whole = Math.floor(micro / 1_000_000);
  const frac = String(micro % 1_000_000).padStart(6, "0");
  return `${whole}${sep}${frac}`;
}
