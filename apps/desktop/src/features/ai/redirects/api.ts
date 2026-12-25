// Anbindung des Redirect-Mappings (M4-R01; 08 AI-080 bis AI-084) an `ai.redirects*`. Zuordnung, Schwellen, Prüfungen und
// Dateiinhalt kommen aus dem Kern (`os_ai::tasks::redirects`); die Oberfläche rechnet nichts nach.
import { ai } from "../../../ipc/ai";
import { client } from "../../../ipc/client";
import type { CmdError } from "../../../ipc/errors";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import { describeError } from "../../../ipc/errors";
import type { TFn } from "../../../i18n";
import { runMessage } from "../run";

export const STATUSES = ["Mapped", "Review", "Unmapped", "Still Live", "Excluded"] as const;
export type MappingStatus = (typeof STATUSES)[number];
export type Method = "exact-path" | "slug" | "title" | "embedding" | "llm" | "fallback-parent" | "fallback-default" | "manual";
export type Fallback = "none" | "parent" | "default";

export interface Thresholds {
  accept: number;
  review: number;
  fallback: Fallback;
  defaultPage: string | null;
}

export interface Settings {
  source: { kind: "crawl" | "list"; path: string };
  target: string | null;
  hostRewrites: { from: string; to: string }[];
  sourceSegment: string | null;
  sourceRegex: string | null;
  targetSegment: string | null;
  targetRegex: string | null;
  methods: { exactPath: boolean; slug: boolean; title: boolean; embedding: boolean };
  maxCandidates: number;
  minSimilarity: number;
  excerptChars: number;
  thresholds: Thresholds;
}

export interface Notes {
  computedAt: string | null;
  duplicates: number;
  invalidLines: number[];
  urlFeaturesOnly: boolean;
  noEmbeddings: boolean;
}

export interface Candidate {
  address: string;
  method: Method;
  similarity: number | null;
}

export interface Row {
  oldAddress: string;
  oldStatusCode: number | null;
  oldTitle: string | null;
  newAddress: string | null;
  newTitle: string | null;
  method: Method | null;
  confidence: number | null;
  similarity: number | null;
  probabilitySource: string | null;
  mappingStatus: MappingStatus;
  alternatives: string[];
  candidates: Candidate[];
  hint: { kind: "no-embeddings" | "no-candidate" | "none-fits" | "refusal" | "unconfirmed"; status?: string } | null;
}

export interface List {
  settings: Settings | null;
  notes: Notes | null;
  counts: Partial<Record<MappingStatus, number>>;
  total: number;
  rows: Row[];
}

export interface ExportOptions {
  format: "htaccess" | "nginx" | "csv";
  statusCode: 301 | 308;
  relative: boolean;
  includeReview: boolean;
  includeFallback: boolean;
  resolveChains: boolean;
}

export interface Issue {
  issue: "chain" | "loop" | "self" | "target-not-indexable" | "duplicate-source";
  oldAddress: string;
  newAddress: string;
}

export interface RunResult {
  end: string;
  requests: number;
  commitErrors: string[];
}

/** Zeilen je Seite der Tabelle. */
export const PAGE_SIZE = 100;

export const DEFAULT_THRESHOLDS: Thresholds = { accept: 0.85, review: 0.5, fallback: "none", defaultPage: null };

export const DEFAULT_SETTINGS: Settings = {
  source: { kind: "crawl", path: "" },
  target: null,
  hostRewrites: [],
  sourceSegment: null,
  sourceRegex: null,
  targetSegment: null,
  targetRegex: null,
  methods: { exactPath: true, slug: true, title: true, embedding: true },
  maxCandidates: 5,
  minSimilarity: 0.5,
  excerptChars: 600,
  thresholds: DEFAULT_THRESHOLDS,
};

export const DEFAULT_EXPORT: ExportOptions = { format: "htaccess", statusCode: 301, relative: false, includeReview: false, includeFallback: false, resolveChains: false };

const json = (v: unknown) => v as JsonValue;

export const redirectsApi = {
  plan: (s: Settings) => ai.redirectsPlan(json(s)),
  list: async (q: { status: MappingStatus | null; search: string; offset: number }, signal?: AbortSignal) =>
    (await ai.redirectsList(json({ ...q, limit: PAGE_SIZE }), signal)) as unknown as List,
  thresholds: (t: Thresholds) => ai.redirectsSet(json({ thresholds: t })),
  manual: (source: string, target: string | null) => ai.redirectsSet(json({ manual: { source, target } })),
  check: async (o: ExportOptions) => (await ai.redirectsCheck(json(o))) as unknown as { issues: Issue[]; written: number },
  export: async (o: ExportOptions, path: string, reportPath: string | null) =>
    (await ai.redirectsExport(json({ ...o, path, reportPath }))) as unknown as { issues: Issue[]; written: number; path: string; reportPath: string | null },
};

/** Dateiauswahl der App; `null` = keine native Auswahl (Browser/Bridge), dann nur das Pfadfeld. */
export interface RedirectsDesktop {
  open(title: string, kind: "crawl" | "list"): Promise<string | null> | null;
  save(title: string, name: string): Promise<string | null> | null;
}

export const nativeRedirectsDesktop: RedirectsDesktop = {
  open(title, kind) {
    if (client.transportName !== "tauri") return null;
    const filters = kind === "crawl" ? [{ name: "OpenSpider", extensions: ["ospider"] }] : [{ name: "CSV/TXT", extensions: ["csv", "txt"] }];
    return client.invoke<string | null>("dialog.open", { options: { title, multiple: false, directory: false, filters } });
  },
  save(title, name) {
    if (client.transportName !== "tauri") return null;
    return client.invoke<string | null>("dialog.save", { options: { title, defaultPath: name } });
  },
};

const FIELDS = new Set(["maxCandidates", "minSimilarity", "excerptChars", "accept", "review", "defaultPage", "sourceRegex", "targetRegex", "hostRewrites", "statusCode"]);

/** Fehlertext in der UI-Sprache. */
export function redirectsErrorText(t: TFn, e: CmdError): string {
  const path = String((e.args as Record<string, unknown> | null)?.path ?? "");
  switch (e.messageKey) {
    case "err-ai-redirects-setting": return t("ai-redirects-err-setting", { field: FIELDS.has(e.field ?? "") ? t(`ai-redirects-field-${e.field}`) : (e.field ?? "") });
    case "err-ai-redirects-address": return t("ai-redirects-err-address");
    case "err-ai-redirects-no-source": return t("ai-redirects-err-no-source");
    case "err-ai-redirects-no-mapping": return t("ai-redirects-err-no-mapping");
    case "err-crawl-readonly": return t("ai-redirects-err-readonly");
    case "err-not-a-crawl-file": return t("ai-redirects-err-not-crawl", { path });
    case "err-crawl-corrupt": return t("ai-redirects-err-corrupt", { path });
    case "err-crawl-newer-version": return t("ai-redirects-err-newer", { path });
    case "err-crawl-migration-required": return t("ai-redirects-err-old", { path });
    case "err-ai-redirects-disk-full": return t("ai-redirects-err-disk-full");
    case "err-file-not-found": return t("ai-redirects-err-missing", { path });
    case "err-io": return t("ai-redirects-err-io", { path });
    case "err-no-crawl": return t("ai-redirects-no-crawl");
    default: {
      if (e.messageKey.startsWith("err-ai-")) return runMessage(e, t);
      const text = describeError(t, e).text;
      return text && text !== e.messageKey ? text : t("ai-redirects-err-other", { detail: e.detail ?? e.code });
    }
  }
}
