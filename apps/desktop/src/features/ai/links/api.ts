// Anbindung der internen Linkvorschläge (M4-L01; 08 AI-090 bis AI-093) an `ai.links*` und den Export. Kandidaten, Prüfung,
// Reihenfolge und Höchstzahlen kommen aus dem Kern; die Oberfläche rechnet nichts nach.
import type { TFn } from "../../../i18n";
import { ai } from "../../../ipc/ai";
import { client } from "../../../ipc/client";
import { describeError, type CmdError } from "../../../ipc/errors";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import { runMessage } from "../run";

export type SegmentRule = { kind: "any" } | { kind: "same" } | { kind: "pairs"; pairs: { from: string; to: string }[] };

export interface Limits {
  minFit: number;
  maxPerTarget: number;
  maxPerSource: number;
}

export interface Settings extends Limits {
  segment: string | null;
  maxLinkScore: number;
  maxInlinks: number;
  orphans: boolean;
  candidates: number;
  minSimilarity: number;
  maxSourceChars: number;
  segmentRule: SegmentRule;
  exclude: string[];
}

export const FILTERS = ["all", "open", "accepted", "rejected", "lowFit"] as const;
export type Filter = (typeof FILTERS)[number];
export type Group = "target" | "source";
export type Decision = "accept" | "reject" | "reset";

export interface Row {
  id: number;
  sourceAddress: string;
  targetAddress: string;
  anchor: string;
  sentence: string;
  similarity: number;
  fit: number;
  sourceLinkScore: number | null;
  targetLinkScore: number | null;
  targetUniqueInlinks: number;
  review: "Open" | "Accepted" | "Rejected";
  lowFit: boolean;
  model: string | null;
}

export interface List {
  /** `null` vor dem ersten Lauf. */
  settings: Settings | null;
  /** Gibt es Embeddings (INTEG-180)? */
  available: boolean;
  segments: string[];
  counts: Record<Filter, number>;
  /** Paare je Status, auch ohne Vorschlag. */
  statuses: Record<string, number>;
  total: number;
  rows: Row[];
}

export interface RunResult {
  end: string;
  requests: number;
  pairs: number;
  commitErrors: string[];
}

/** Zeilen je Seite der Tabelle. */
export const PAGE_SIZE = 100;
/** Operationen der Linkvorschläge im Kern: Paarsuche vor dem Voranschlag und Lauf. */
export const LINK_OPS: readonly string[] = ["op-ai-links-search", "op-ai-links"];
/** Name im Exportkatalog. */
export const EXPORT_NAME = "AI Suggestions:AI Link Suggestions";

export const DEFAULT_SETTINGS: Settings = {
  segment: null,
  maxLinkScore: 20,
  maxInlinks: 3,
  orphans: true,
  candidates: 10,
  minSimilarity: 0.6,
  maxSourceChars: 8000,
  minFit: 0.6,
  maxPerTarget: 5,
  maxPerSource: 3,
  segmentRule: { kind: "any" },
  exclude: [],
};

const json = (v: unknown) => v as JsonValue;

export const linksApi = {
  plan: (s: Settings) => ai.linksPlan(json(s)),
  list: async (q: { filter: Filter; group: Group; search: string; offset: number }, signal?: AbortSignal) =>
    (await ai.linksList(json({ ...q, filter: q.filter === "all" ? null : q.filter, limit: PAGE_SIZE }), signal)) as unknown as List,
  limits: (l: Limits) => ai.linksSet(json(l)),
  review: async (ids: number[], decision: Decision) => (await ai.linksReview(json({ ids, decision }))) as unknown as { changed: number; overLimit: number },
};

/** Ordnerauswahl der App; `null` = keine native Auswahl (Browser/Bridge), dann das Pfadfeld. */
export type ChooseFolder = (title: string) => Promise<string | null> | null;

export const nativeFolder: ChooseFolder = (title) =>
  client.transportName === "tauri" ? client.invoke<string | null>("dialog.open", { options: { title, multiple: false, directory: true } }) : null;

/** Teilt den Satz am ersten ganzen Vorkommen des Ankers. */
export function splitAnchor(sentence: string, anchor: string): [string, string, string] {
  const word = /[\p{L}\p{N}]/u;
  const inside = (a: string | undefined, b: string | undefined) => !!a && !!b && word.test(a) && word.test(b);
  for (let at = sentence.indexOf(anchor); anchor !== "" && at >= 0; at = sentence.indexOf(anchor, at + 1)) {
    const end = at + anchor.length;
    if (!inside(sentence[at - 1], anchor[0]) && !inside(anchor.at(-1), sentence[end])) return [sentence.slice(0, at), anchor, sentence.slice(end)];
  }
  return [sentence, "", ""];
}

const FIELDS = new Set(["maxLinkScore", "maxInlinks", "candidates", "minSimilarity", "maxSourceChars", "minFit", "maxPerTarget", "maxPerSource", "segmentRule", "exclude"]);

/** Fehlertext in der UI-Sprache. */
export function linksErrorText(t: TFn, e: CmdError): string {
  switch (e.messageKey) {
    case "err-ai-links-setting": return t("ai-links-err-setting", { field: FIELDS.has(e.field ?? "") ? t(`ai-links-field-${e.field}`) : (e.field ?? "") });
    case "err-ai-links-settings": return t("ai-links-err-settings");
    case "err-ai-links-no-embeddings": return t("ai-links-no-embeddings");
    case "err-crawl-readonly": return t("ai-links-err-readonly");
    case "err-cancelled": return t("ai-links-cancelled");
    case "err-no-crawl": return t("ai-links-no-crawl");
    default: {
      if (e.messageKey.startsWith("err-ai-")) return runMessage(e, t);
      const text = describeError(t, e).text;
      return text && text !== e.messageKey ? text : t("ai-links-err-other", { detail: e.detail ?? e.code });
    }
  }
}
