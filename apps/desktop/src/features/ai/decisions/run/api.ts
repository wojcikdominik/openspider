// Datenwege der Laufsteuerung (M4-D02b): Start ausschließlich über `startAiRun` (M4-D05: Einwilligung → Kostenvoranschlag
// derselben Auswahl → `ai.decisionsRun`), „Stoppen“ über `crawl.stop` (erreicht auch einen KI-Lauf auf dem abgeschlossenen
// Crawl, E14 (2)), „Budget erhöhen“ über `ai.settingsSet { raiseBudget }` (U01), automatische Ausführung als Profilfeld
// `ai.auto_run` (`config.get`/`config.set`).
import { config as configApi } from "../../../../ipc/config";
import { crawl } from "../../../../ipc/crawl";
import type { CrawlConfigDto } from "../../../../ipc/gen/CrawlConfigDto";
import type { JsonValue } from "../../../../ipc/gen/serde_json/JsonValue";
import { startAiRun, type AiRunStart } from "../../run";
import { aiApi, type BudgetLimits, type ModelRef, type TaskRow } from "../../settings/api";
import { runArgs, type RunModel, type RunSelection } from "./model";

/** Startet einen Decision-Lauf mit Auswahl `selection` (Fragen `tasks`, leer = alle aktiven) und optionalem Modell. */
export function startSelection(selection: RunSelection, tasks: string[] = [], model: RunModel | null = null): Promise<AiRunStart> {
  return startAiRun(runArgs(selection, tasks, model));
}

/** „Stoppen“: kein weiterer KI-Request, laufende werden übernommen (08 AI-020, „Gestoppt (endgültig)“). */
export function stopRun(): Promise<void> {
  return crawl.stop();
}

/** Grenzen der Crawl-Datei (bzw. des Profils, solange die Datei keine gespeichert hat). */
export async function currentLimits(): Promise<BudgetLimits> {
  const view = await aiApi.settings();
  return view.crawlBudget ?? view.budget;
}

/** „Budget erhöhen“: neues Crawl-Budget in Mikro-USD (übrige Grenzen unverändert). */
export async function raiseCrawlBudget(limits: BudgetLimits, crawlMicroUsd: number): Promise<void> {
  await aiApi.raiseBudget({ ...limits, crawl: crawlMicroUsd });
}

/** Modelle für „Refusals mit anderem Modell erneut versuchen“: zuweisbare Modelle der Aufgabe `decision` außer dem aktuellen. */
export async function otherModels(): Promise<ModelRef[]> {
  const view = await aiApi.settings();
  const row: TaskRow | undefined = view.tasks.find((r) => r.task === "decision");
  if (!row) return [];
  const current = row.effectiveModel;
  const same = (m: ModelRef) => !!current && m.provider === current.provider && m.model === current.model && m.endpoint === current.endpoint;
  return row.models.filter((m) => m.assignable && !same(m)).map(({ provider, model, endpoint }) => ({ provider, model, endpoint }));
}

type Json = Record<string, unknown>;
const obj = (v: unknown): Json => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Json) : {});

/** Automatische Ausführung während des Crawls (`ai.auto_run`, Standard an, 08 AI-039). */
export function autoRunOf(dto: CrawlConfigDto | null): boolean {
  return obj(obj(dto?.config).ai).auto_run !== false;
}

export async function loadConfig(): Promise<CrawlConfigDto> {
  return configApi.get();
}

/** Speichert `ai.auto_run` im Profil und in der Crawl-Datei des Fensters. */
export async function saveAutoRun(on: boolean): Promise<CrawlConfigDto> {
  const dto = await configApi.get();
  const cfg = obj(dto.config);
  const next: CrawlConfigDto = { ...dto, config: { ...cfg, ai: { ...obj(cfg.ai), auto_run: on } } as unknown as JsonValue };
  await configApi.set(next);
  return next;
}
