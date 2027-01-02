// Lauf eigener Prompts aus der Oberfläche: Einwilligung → Kostenvoranschlag → `ai.promptsRun` über `startAiRun` (08 AI-012, AI-018),
// dazu „Fehlgeschlagene neu anfordern“ (04 INTEG-172) im Kontextmenü des Tabs „AI“.
import { registerTabContextEntries } from "../../../app/mainRegions";
import { getT, type TFn } from "../../../i18n";
import type { AiRunArgs } from "../../../ipc/gen/AiRunArgs";
import { ai } from "../../../ipc/ai";
import { config as configApi } from "../../../ipc/config";
import { toCmdError } from "../../../ipc/errors";
import { useSession } from "../../../state/session";
import type { MenuEntry } from "../../../ui/primitives/Menu";
import { requestConsent } from "../consent/ConsentDialog";
import { showCostEstimate } from "../cost/EstimateDialog";
import { aiOpRunning, availability } from "../decisions/run/model";
import { aiPreviewNow } from "../preview";
import { runMessage, startAiRun, useAiRunMessage, type AiRunStart } from "../run";
import { aiApi } from "../settings/api";
import { promptsApi, PROMPTS_TAB } from "./api";

/** Alle eingeschalteten Prompts in `AiRunArgs.tasks`. */
const ALL = "prompt";

/** Startet alle eingeschalteten Prompts bzw. den Prompt `id`. */
export function startPrompts(selection: "open" | "failed", id?: string): Promise<AiRunStart> {
  const args: AiRunArgs = { tasks: [id === undefined ? ALL : `prompt:${id}`], sample: null, budgetMicroUsd: null, selection };
  return startAiRun(args, "ai.promptsRun", { prepare: () => promptsApi.list() });
}

/** Sind in dieser Konfiguration eigene Prompts eingeschaltet? */
export function hasPrompts(config: unknown): boolean {
  const prompts = (config as { ai?: { prompts?: unknown } } | null | undefined)?.ai?.prompts;
  return Array.isArray(prompts) && prompts.some((p) => (p as { enabled?: unknown } | null)?.enabled !== false);
}

/**
 * Der KI-Teil des laufenden Crawls wartet auf die Kostenbestätigung (08 AI-012): zeigt den Voranschlag über alles, was die
 * Bestätigung freigibt, also Prompts und aktive Fragen, und gibt erst nach „Starten“ frei.
 */
export async function confirmCrawlCosts(): Promise<void> {
  useAiRunMessage.setState({ message: null, error: null });
  try {
    await promptsApi.list();
    const config = (await configApi.get()).config as { ai?: { active_questions?: string[] } } | null;
    if (!(await requestConsent())) return;
    const tasks = [ALL, ...(config?.ai?.active_questions ?? [])];
    if (!(await showCostEstimate(await aiApi.estimate({ tasks, sample: null, budgetMicroUsd: null })))) return;
    await ai.promptsRun({ tasks: [], sample: null, budgetMicroUsd: null, confirmed: true } as AiRunArgs);
  } catch (e) {
    const error = toCmdError(e);
    useAiRunMessage.setState({ message: runMessage(error), error });
  }
}

export function promptsContextEntries(t: TFn = getT()): MenuEntry[] {
  if (!aiPreviewNow()) return [];
  const { crawl, ops } = useSession.getState();
  const reason = availability(crawl, t).reason ?? (aiOpRunning(ops) ? t("ai-run-bar-busy") : undefined);
  return [{ id: "ai-prompts-failed", label: t("ai-prompts-ctx-failed"), separatorBefore: true, isDisabled: !!reason, disabledReason: reason, onAction: () => void startPrompts("failed") }];
}

/** Meldet den Eintrag am Tab „AI“ an; liefert die Abmeldung. */
export function registerPromptsRun(): () => void {
  return registerTabContextEntries(PROMPTS_TAB, () => promptsContextEntries());
}
