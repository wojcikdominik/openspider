// Datenwege der Embeddings (04 INTEG-180 bis INTEG-185, INTEG-188): Zustand und Sätze der Crawl-Datei, Lauf, Satzwahl, Suche.
import { ai } from "../../../ipc/ai";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import { startAiRun, type AiRunStart } from "../run";
import { currentLanguage, type TFn } from "../../../i18n";
import type { CmdError } from "../../../ipc/errors";

/** Aufgabe, mit der Voranschlag und Lauf die Embeddings meinen. */
export const EMBEDDING_TASK = "embedding";
/** Bezeichnung der Operation (os-app `ai_semantic::OP_LABEL`). */
export const EMBEDDING_OP = "op-ai-embeddings";
/** Teilschritt der Crawl-Analyse. */
export const EMBEDDING_STEP = "embeddings";
/** Voraussetzung „Vektoren vorhanden“ (os-analyze `semantic::VECTORS_MISSING`); kein Konfigurationsschlüssel. */
export const VECTORS_MISSING = "embeddings.vectors";

export interface EmbeddingSet {
  promptId: string;
  promptVersion: string;
  /** Name eines eigenen Prompts; fehlt beim mitgelieferten. */
  promptName?: string | null;
  provider: string;
  model: string;
  dimensions: number;
  vectors: number;
  selected: boolean;
}
export interface SemanticStatus {
  enabled: boolean;
  /** Fehlende Voraussetzung: Einstellung(en) oder {@link VECTORS_MISSING}. */
  missing: string | null;
  sets: EmbeddingSet[];
  /** Seiten je `Embedding Status`. */
  statuses: Record<string, number>;
  similarState: string | null;
  relevanceState: string | null;
  /** Die Vektoren stammen von einer früheren Adresse des eigenen Endpunkts. */
  addressChanged: boolean;
  /** Das gespeicherte Ergebnis ist genähert, weil mehr als so viele Seiten verglichen wurden. */
  approximateAbove: number | null;
  minScore: number;
}
export interface SearchHit { urlId: number; address: string; title: string | null; score: number }
export interface SearchResult { hits: SearchHit[]; total: number; searched: number; model: string | null; costMicroUsd: number }
export type SearchView = "query" | "nearest" | "farthest";

/** Beschriftung eines Satzes in den Auswahllisten; bei eigenen Prompts mit deren Namen. */
export const setLabel = (s: Pick<EmbeddingSet, "promptName" | "provider" | "model" | "dimensions" | "vectors">, t: TFn): string =>
  `${s.promptName ? `${s.promptName}: ` : ""}${t("semantic-set-option", { provider: s.provider, model: s.model, dimensions: s.dimensions, vectors: s.vectors })}`;

export const setKey = (s: EmbeddingSet): string => [s.promptId, s.promptVersion, s.provider, s.model, s.dimensions].join("|");

export const semanticApi = {
  status: async (signal?: AbortSignal) => (await ai.semanticStatus(signal)) as unknown as SemanticStatus,
  select: (set: EmbeddingSet) => ai.semanticSelect(set as unknown as JsonValue),
  search: async (args: { view: SearchView; query: string; minScore: number; confirmed: boolean }, signal?: AbortSignal) =>
    (await ai.semanticSearch(args as unknown as JsonValue, signal)) as unknown as SearchResult,
  /** Einwilligung → Kostenvoranschlag → Lauf, wie jeder KI-Lauf. */
  run: (selection: "open" | "failed"): Promise<AiRunStart> =>
    startAiRun({ tasks: [EMBEDDING_TASK], sample: null, budgetMicroUsd: null, selection }, "ai.semanticRun"),
};

const failed = (status: string) => status.startsWith("Error: ") || status === "Quota exceeded" || status === "Budget exceeded";
const open = (status: string) => status.startsWith("Pending");

/** Zahl der gescheiterten und der offenen Seiten. */
export function statusSummary(statuses: Record<string, number>): { failed: number; open: number; reason: string | null } {
  const sum = (test: (s: string) => boolean) => Object.entries(statuses).filter(([s]) => test(s)).reduce((n, [, c]) => n + c, 0);
  const worst = Object.entries(statuses).filter(([s]) => failed(s)).sort((a, b) => b[1] - a[1])[0];
  return { failed: sum(failed), open: sum(open), reason: worst?.[0] ?? null };
}

/** Meldungen des Kerns, die `ai/run` nicht kennt; `null` = dort nachsehen. */
export function semanticMessage(error: CmdError, t: TFn): string | null {
  const args = (error.args ?? {}) as Record<string, unknown>;
  switch (error.messageKey) {
    case "err-embeddings-disabled": return t("semantic-err-disabled");
    case "err-embeddings-prompt": return t("semantic-err-prompt", { prompt: String(args.prompt ?? "") });
    case "err-embeddings-prompt-unusable": return t("semantic-err-prompt-unusable", { prompt: String(args.prompt ?? ""), reason: String(args[currentLanguage() === "de" ? "de" : "en"] ?? "") });
    case "err-embeddings-text": return t("semantic-err-text", { settings: String(args.settings ?? "") });
    case "err-embeddings-rule": return t("semantic-err-rule", { key: String(args.key ?? "") });
    case "err-embeddings-no-vectors": return t("semantic-err-no-vectors");
    case "err-embeddings-no-current": return t("semantic-err-no-current");
    case "err-embeddings-address": return t("semantic-address-changed");
    case "err-embeddings-no-provider": return t("semantic-err-no-provider");
    case "err-embeddings-no-relevance": return t("semantic-err-no-relevance");
    case "err-embeddings-consent": return t("semantic-err-consent");
    case "err-embeddings-status": return t("semantic-err-status", { status: String(args.status ?? "") });
    default: return null;
  }
}
