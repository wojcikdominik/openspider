// Laufsteuerung des Tabs „AI Decisions“ (M4-D02b): wann „KI-Analyse starten“ und die übrigen KI-Aktionen möglich sind
// (08 AI-039, Nachtrag 26.11.2026 K4-13; AI-020 „Crawl in einem fremden Writer-Prozess“, „Kein KI-Lauf auf einem
// unterbrochenen Crawl“) und ob gerade ein KI-Lauf auf der Crawl-Datei läuft (für „Stoppen“, E14 (2)). Der Kern prüft
// dasselbe noch einmal (`ai.decisionsRun`); die Oberfläche verlässt sich nicht darauf, sondern deaktiviert vorher.
import type { TFn } from "../../../../i18n";
import type { CrawlStatus } from "../../../../ipc/gen/CrawlStatus";
import type { OpStatus } from "../../../../ipc/gen/OpStatus";

/** Auswahl der Einträge eines Laufs (`AiRunArgs.selection`, os-app `ai_run::selection_of`). */
export type RunSelection = "open" | "failed" | "budgetExceeded" | "refusals";

/** Modell nur für einen Lauf (`AiRunArgs.model`). */
export interface RunModel {
  provider: string;
  model: string;
  endpoint: string;
}

/** Bezeichnungen der lang laufenden KI-Operationen der App (os-app `ai_run`, `ai_suggest`, `ai_search`, `ai_prompts`, `ai_semantic` `OP_LABEL`). */
export const AI_RUN_OPS: readonly string[] = ["op-ai-decisions", "op-ai-suggest", "op-ai-search", "op-ai-prompts", "op-ai-embeddings"];

export type Availability = { enabled: true; reason: null } | { enabled: false; reason: string };

/** Besitzerart in der Schreibweise des Hinweises aus AGENT-020 („gestartet von <cli|mcp-stdio> (PID <n>)“). */
export function ownerKindLabel(kind: string): string {
  return kind === "mcp" ? "mcp-stdio" : kind;
}

/**
 * Sind „KI-Analyse starten“ und die KI-Aktionen dieses Pakets möglich? Aktiv bei pausiertem und beendetem Crawl, nicht bei
 * laufendem (dort gilt die automatische Ausführung), deaktiviert mit Hinweis bei einem fremden Writer und bei einem
 * unterbrochenen Crawl (08 AI-039, Nachtrag 26.11.2026).
 */
export function availability(crawl: CrawlStatus | null | undefined, t: TFn): Availability {
  if (!crawl || crawl.phase === "idle") return { enabled: false, reason: t("ai-run-bar-no-crawl") };
  // Ältere Statusmeldungen ohne Besitzerangaben gelten als steuerbar.
  if (crawl.owner && !crawl.owner.controllable) {
    return { enabled: false, reason: t("ai-run-foreign", { kind: ownerKindLabel(crawl.owner.kind), pid: String(crawl.owner.pid ?? "") }) };
  }
  if (crawl.phase === "running") return { enabled: false, reason: t("ai-run-crawl-running") };
  if (crawl.phase === "incomplete") return { enabled: false, reason: t("ai-run-interrupted") };
  return { enabled: true, reason: null };
}

/** Läuft eine KI-Operation der App (Decision-, Vorschlags- bzw. Suchlauf)? */
export function aiOpRunning(ops: Record<string, OpStatus>): boolean {
  return Object.values(ops).some((o) => AI_RUN_OPS.includes(o.labelKey) && o.state === "running");
}

/** Argumente eines Laufs mit Auswahl und optionalem Modell (`AiRunArgs` des Kerns). */
export function runArgs(selection: RunSelection, tasks: string[] = [], model: RunModel | null = null) {
  return { tasks, sample: null, budgetMicroUsd: null, selection, model };
}

/** USD-Eingabe (Punkt oder Komma) → Mikro-USD; `null` bei ungültiger oder negativer Eingabe. */
export function usdToMicro(text: string): number | null {
  const normalized = text.trim().replace(",", ".");
  if (!/^\d+(\.\d{0,6})?$/.test(normalized)) return null;
  const value = Math.round(Number(normalized) * 1_000_000);
  return Number.isSafeInteger(value) && value >= 0 ? value : null;
}

/** Mikro-USD → Eingabetext mit 4 Nachkommastellen (UI-013) im Dezimaltrenner der UI-Sprache. */
export function microToUsd(micro: number, lang: string): string {
  const text = (micro / 1_000_000).toFixed(4);
  return lang === "de" ? text.replace(".", ",") : text;
}
