// Tab „AI Decisions“ in der Oberfläche (08 AI-036 … AI-039, AI-031; M4-D02a): aktive Fragen, Schwellwerte je Frage
// (AI-037, Profil `ai.thresholds.<id>`, Klärung K4-72), Meldungen des letzten KI-Laufs (`notices` von `ai.decisionsRun`,
// AI-020 Nachtrag 28.11.2026 (d), AI-031 Nachtrag K4-95) und der Hinweis „Frage aktualisiert (…) – neu analysieren?“
// (AI-031). Spalten, Filter und Werte kommen vom Kern (Tab-Register); hier wird nichts berechnet, was der Kern zeigt.
import type { OpStatus } from "../../../ipc/gen/OpStatus";

/** Kanonische Kennung des Tabs. */
export const DECISIONS_TAB = "AI Decisions";
/** Bezeichnung der Operation von `ai.decisionsRun` (os-app `ai_run::OP_LABEL`). */
export const RUN_OP_LABEL = "op-ai-decisions";

/** Standardwerte aus AI-037. */
export const DEFAULTS = { trueAt: 0.5, uncertain: [0.35, 0.65] as [number, number], lowConfidenceBelow: 0.6 };

export type QuestionType = "predicate" | "choice" | "score";

/** Schwellwerte einer Frage im Profil (Schlüssel wie `os_model::config::QuestionThresholds`). */
export interface ProfileThresholds {
  true_at?: number;
  uncertain?: [number, number];
  low_confidence_below?: number;
  below?: number;
}

export interface Thresholds {
  trueAt: number;
  uncertain: [number, number];
  lowConfidenceBelow: number;
  below: number | null;
}

export interface QuestionInfo {
  id: string;
  name: string;
  version: string;
  type: QuestionType;
  /** `thresholds` der Definition (roh). */
  definition: Record<string, unknown>;
  /** Systemfrage (Bibliothek, schreibgeschützt; Schwellwerte nur im Profil). */
  system: boolean;
}

type Json = Record<string, unknown>;
const obj = (v: unknown): Json => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Json) : {});
const num = (v: unknown): number | undefined => (typeof v === "number" && Number.isFinite(v) ? v : undefined);
const band = (v: unknown): [number, number] | undefined =>
  Array.isArray(v) && v.length === 2 && num(v[0]) !== undefined && num(v[1]) !== undefined ? [v[0] as number, v[1] as number] : undefined;

// Dieselben Bibliotheksdateien, die der Kern einbettet (`resources/ai/questions/library/`).
const library = import.meta.glob<Json>("../../../../../../resources/ai/questions/library/*.question.json", { eager: true, import: "default" });

function parse(v: unknown, system: boolean): QuestionInfo | null {
  const d = obj(v);
  const type = d.type;
  if (typeof d.id !== "string" || typeof d.name !== "string" || typeof d.version !== "string") return null;
  if (type !== "predicate" && type !== "choice" && type !== "score") return null;
  // Bildfragen laufen in 1.1 nicht (08 AI-030, Nachtrag 28.11.2026).
  if (d.subject !== "page") return null;
  return { id: d.id, name: d.name, version: d.version, type, definition: obj(d.thresholds), system };
}

/** Systemfragen der Bibliothek. */
export function libraryQuestions(): QuestionInfo[] {
  return Object.values(library).flatMap((v) => {
    const q = parse(v, true);
    return q ? [q] : [];
  });
}

/** Aktive Seitenfragen der Konfiguration (`CrawlConfigDto.config`) in Reihenfolge von `ai.active_questions`; die Systemfrage
 * gewinnt bei gleicher `id` (AI-031, K4-63). Ohne `ai.enabled` keine. */
export function activeQuestions(config: unknown, system: QuestionInfo[] = libraryQuestions()): QuestionInfo[] {
  const ai = obj(obj(config).ai);
  if (ai.enabled !== true || !Array.isArray(ai.active_questions)) return [];
  const profile = Array.isArray(ai.questions) ? ai.questions : [];
  const out: QuestionInfo[] = [];
  for (const id of ai.active_questions) {
    if (typeof id !== "string" || out.some((q) => q.id === id)) continue;
    const q = system.find((s) => s.id === id) ?? parse(profile.find((p) => obj(p).id === id), false);
    if (q) out.push(q);
  }
  return out;
}

/** Profileintrag der Schwellwerte einer Frage. */
export function profileThresholds(config: unknown, id: string): ProfileThresholds {
  return obj(obj(obj(obj(config).ai).thresholds)[id]) as ProfileThresholds;
}

/** Schwellwerte: Profil vor Definition vor Standard, je Feld (gleiche Regel wie der Kern, K4-72). */
export function resolveThresholds(profile: ProfileThresholds, definition: Json): Thresholds {
  return {
    trueAt: num(profile.true_at) ?? num(definition.true_at) ?? DEFAULTS.trueAt,
    uncertain: band(profile.uncertain) ?? band(definition.uncertain) ?? DEFAULTS.uncertain,
    lowConfidenceBelow: num(profile.low_confidence_below) ?? num(definition.low_confidence_below) ?? DEFAULTS.lowConfidenceBelow,
    below: num(profile.below) ?? num(definition.below) ?? null,
  };
}

/** Neue Konfiguration mit geänderten Schwellwerten der Frage `id` (`patch` ersetzt die genannten Felder; `null` entfernt). */
export function withThresholds(config: unknown, id: string, patch: Partial<Record<keyof ProfileThresholds, number | [number, number] | null>>): Json {
  const c = obj(config);
  const ai = obj(c.ai);
  const all = { ...obj(ai.thresholds) };
  const entry: Json = { ...obj(all[id]) };
  for (const [k, v] of Object.entries(patch)) {
    if (v === null || v === undefined) delete entry[k];
    else entry[k] = v;
  }
  if (Object.keys(entry).length) all[id] = entry;
  else delete all[id];
  return { ...c, ai: { ...ai, thresholds: all } };
}

/** Meldung eines KI-Laufs (`notices` von `ai.decisionsRun`). */
export interface RunNotice {
  question: string;
  text: string;
}

/** Meldungen des zuletzt beendeten Laufs von `ai.decisionsRun` in der UI-Sprache (`de`, sonst `en`). */
export function runNotices(ops: Record<string, OpStatus>, lang: string): RunNotice[] {
  const done = Object.values(ops).filter((o) => o.labelKey === RUN_OP_LABEL && o.state === "done" && o.result);
  const last = done[done.length - 1];
  const notices = obj(last?.result).notices;
  if (!Array.isArray(notices)) return [];
  return notices.flatMap((n) => {
    const d = obj(n);
    const text = lang === "de" ? d.de : d.en;
    return typeof d.question === "string" && typeof text === "string" ? [{ question: d.question, text }] : [];
  });
}

/** Ergebnisse aus einer älteren Version (AI-031): je Frage die älteste gespeicherte Version, wenn sie von der aktuellen
 * abweicht. `stored` = Versionen aus der Spalte `<Q> Version` (Kern). */
export function outdated(question: QuestionInfo, stored: readonly string[]): { from: string; to: string } | null {
  const key = (v: string) => v.split(/[.+-]/).map((p) => Number.parseInt(p, 10) || 0);
  const older = stored
    .filter((v) => v && v !== question.version)
    .sort((a, b) => {
      const ka = key(a);
      const kb = key(b);
      for (let i = 0; i < Math.max(ka.length, kb.length); i++) {
        const d = (ka[i] ?? 0) - (kb[i] ?? 0);
        if (d) return d;
      }
      return 0;
    });
  return older.length ? { from: older[0]!, to: question.version } : null;
}
