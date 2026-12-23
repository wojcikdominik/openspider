// M4-N01 (C2): Start eines Vorschlagslaufs aus der Oberfläche (08 AI-012, AI-018, AI-070, AI-071) in derselben Reihenfolge
// wie `startAiRun` (features/ai/run): Einwilligung (`requestConsent`, Dialog „Datenfluss bestätigen“, nur bei offenen
// Anfragen) → Kostenbestätigung (`requestCostConfirmation`, Dialog „Kostenvoranschlag“, nur über der Schwelle) →
// `ai.suggestRun` mit `confirmed: true`. Ohne „Bestätigen“ bzw. „Starten“ geht kein Request hinaus. Meldungen der Ablehnung
// (unterbrochener bzw. fremd geführter Crawl, Schalter aus) über `runMessage` wie beim KI-Lauf.
import { client } from "../../../ipc/client";
import { startAiRun, type AiRunStart } from "../run";
import type { ElementId } from "./model";

/** Geltungsbereich eines Vorschlagslaufs (AI-070). */
export type SuggestScope =
  | { kind: "default" }
  | { kind: "all" }
  | { kind: "selected"; urlIds: number[] }
  | { kind: "segment"; segmentId: number };

/** Argumente von {@link startSuggestRun}. */
export interface SuggestRunArgs {
  /** Aufgaben `suggest-title`, `suggest-meta`, `suggest-h1`, `suggest-alt` (wie `AiRunArgs.tasks`). */
  tasks: string[];
  elements?: ElementId[];
  scope?: SuggestScope;
  sample?: number | null;
}

/** Startet einen Vorschlagslauf über die Crawl-Datei des Fensters (nach dem Crawl bzw. in der Pause); über
 * {@link startAiRun} mit `ai.suggestRun`, vorbereitet durch `ai.suggestPlan` (meldet die Schätzer an). */
export function startSuggestRun(args: SuggestRunArgs = { tasks: ["suggest-title"] }): Promise<AiRunStart> {
  return startAiRun(args, "ai.suggestRun", {
    prepare: () => client.invoke("ai.suggestPlan", { tasks: args.tasks, elements: args.elements ?? [], scope: args.scope ?? { kind: "default" } }),
  });
}
