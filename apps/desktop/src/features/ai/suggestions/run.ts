// M4-N01 (C2): Start eines Vorschlagslaufs aus der Oberfläche (08 AI-012, AI-018, AI-070, AI-071) in derselben Reihenfolge
// wie `startAiRun` (features/ai/run): Einwilligung (`requestConsent`, Dialog „Datenfluss bestätigen“, nur bei offenen
// Anfragen) → Kostenbestätigung (`requestCostConfirmation`, Dialog „Kostenvoranschlag“, nur über der Schwelle) →
// `ai.suggestRun` mit `confirmed: true`. Ohne „Bestätigen“ bzw. „Starten“ geht kein Request hinaus. Meldungen der Ablehnung
// (unterbrochener bzw. fremd geführter Crawl, Schalter aus) über `runMessage` wie beim KI-Lauf.
import { client } from "../../../ipc/client";
import { toCmdError } from "../../../ipc/errors";
import type { OpHandle } from "../../../ipc/gen/OpHandle";
import { requestConsent } from "../consent/ConsentDialog";
import { requestCostConfirmation } from "../cost/EstimateDialog";
import { runMessage, useAiRunMessage, type AiRunStart } from "../run";
import { aiApi } from "../settings/api";
import type { ElementId } from "./model";

/** Geltungsbereich eines Vorschlagslaufs (AI-070). */
export type SuggestScope =
  | { kind: "default" }
  | { kind: "all" }
  | { kind: "selected"; urlIds: number[] }
  | { kind: "segment"; segmentId: number };

/** Argumente von {@link startSuggestRun}. */
export interface SuggestRunArgs {
  /** Aufgaben `suggest-title`, `suggest-meta` (wie `AiRunArgs.tasks`). */
  tasks: string[];
  elements?: ElementId[];
  scope?: SuggestScope;
  sample?: number | null;
}

/** Startet einen Vorschlagslauf über die Crawl-Datei des Fensters (nach dem Crawl bzw. in der Pause). */
export async function startSuggestRun(args: SuggestRunArgs = { tasks: ["suggest-title"] }): Promise<AiRunStart> {
  useAiRunMessage.setState({ message: null, error: null });
  try {
    // Meldet die Schätzer im Kern an (Lesezugriff, sendet nichts).
    await aiApi.budget();
    await client.invoke("ai.suggestPlan", { tasks: args.tasks, elements: args.elements ?? [], scope: args.scope ?? { kind: "default" } });
    if (!(await requestConsent())) return { state: "declined", step: "consent" };
    if (!(await requestCostConfirmation({ tasks: args.tasks, sample: args.sample ?? null, budgetMicroUsd: null }))) {
      return { state: "declined", step: "confirmation" };
    }
    const op = await client.invoke<OpHandle>("ai.suggestRun", { ...args, confirmed: true });
    return { state: "started", op };
  } catch (e) {
    const error = toCmdError(e);
    const message = runMessage(error);
    useAiRunMessage.setState({ message, error });
    return { state: "failed", error, message };
  }
}
