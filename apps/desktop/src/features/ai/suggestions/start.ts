// M4-V01c (08 AI-070, Nachtrag 01.12.2026, K4-105): Start eines Vorschlagslaufs in der Oberfläche – Zustand des Dialogs
// „Vorschläge erzeugen“, Sperren (laufender, unterbrochener, fremd geführter Crawl, laufende KI-Operation; AI-020, AI-071)
// und die Argumente je Geltungsbereich (AI-070). Gestartet wird über `startSuggestRun` (= `startAiRun` mit
// `ai.suggestRun`: Planung → Einwilligung → Kostenvoranschlag mit demselben Bereich → Lauf).
import { create } from "zustand";
import type { TFn } from "../../../i18n";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import { useDetailSelection } from "../../detail/frame/selection";
import { allSelectedIds } from "../../table/selection";
import { aiOpRunning, availability } from "../decisions/run/model";
import type { ElementId } from "./model";
import type { SuggestRunArgs, SuggestScope } from "./run";

export type ScopeKind = SuggestScope["kind"];

/** Vorbelegung des Dialogs (aus dem Kontextmenü: markierte URLs). */
export interface StartPreset {
  scope: ScopeKind;
  urlIds: number[];
  /** Vorgewählte Elemente statt derer des Profils (Tab „Images“). */
  elements?: ElementId[];
}

export const useSuggestStart = create<{ open: boolean; preset: StartPreset }>(() => ({
  open: false,
  preset: { scope: "default", urlIds: [] },
}));

/** Öffnet den Dialog „Vorschläge erzeugen“. */
export function openSuggestStart(preset: Partial<StartPreset> = {}): void {
  useSuggestStart.setState({ open: true, preset: { ...preset, scope: preset.scope ?? "default", urlIds: preset.urlIds ?? [] } });
}

/**
 * Ruft `then` mit den Kennungen der markierten URLs auf, sofort oder – bei „Alles markieren“ (UI-012) – sobald sie gelesen
 * sind: Die Detailauswahl nennt dann nur die Fokuszeile. Lassen sie sich nicht lesen, ist die Liste leer; der Dialog zeigt
 * 0 Einträge und startet nichts.
 */
export function withMarkedUrls(then: (urlIds: number[]) => void): void {
  const all = allSelectedIds();
  if (all) void all.catch(() => []).then(then);
  else then([...useDetailSelection.getState().selection.urlIds]);
}

export function closeSuggestStart(): void {
  useSuggestStart.setState({ open: false });
}

/** Grund, aus dem Schaltfläche und Kontextmenüeintrag ausgegraut sind; `null` = verfügbar. */
export function startBlocked(crawl: CrawlStatus | null | undefined, ops: Record<string, OpStatus>, t: TFn): string | null {
  // M4-V01c-N2 (B2): Vorschläge laufen nicht in der KI-Warteschlange des Crawls (08 AI-071, K4-32) – eigener Grund.
  if (crawl?.phase === "running" && crawl.owner?.controllable !== false) return t("ai-suggestions-blocked-running");
  const avail = availability(crawl, t);
  if (!avail.enabled) return avail.reason;
  return aiOpRunning(ops) ? t("ai-run-bar-busy") : null;
}

/** Aufgabe eines Elements (`AiRunArgs.tasks`). */
export const TASK_OF: Record<ElementId, string> = { title: "suggest-title", meta_description: "suggest-meta", h1: "suggest-h1", alt: "suggest-alt" };

/** Geltungsbereich aus der Wahl im Dialog. */
export function scopeOf(kind: ScopeKind, urlIds: number[], segmentId: number | null): SuggestScope {
  switch (kind) {
    case "selected":
      return { kind, urlIds };
    case "segment":
      return { kind, segmentId: segmentId ?? 0 };
    case "all":
      return { kind };
    default:
      return { kind: "default" };
  }
}

/** Argumente von `startSuggestRun` bzw. `ai.suggestPlan` aus der Wahl im Dialog. */
export function runArgsOf(elements: ElementId[], scope: SuggestScope): SuggestRunArgs {
  return { tasks: elements.map((e) => TASK_OF[e]), elements, scope };
}

/** Elemente der Vorbelegung aus dem Profil (`ai.suggestions.title`/`meta`/`h1`/`alt`); ohne Angabe Title. */
export function profileElements(config: unknown): ElementId[] {
  const s = ((config as { ai?: { suggestions?: { title?: boolean; meta?: boolean; h1?: boolean; alt?: boolean } } })?.ai?.suggestions) ?? {};
  const out: ElementId[] = [];
  if (s.title !== false) out.push("title");
  if (s.meta === true) out.push("meta_description");
  if (s.h1 === true) out.push("h1");
  if (s.alt === true) out.push("alt");
  return out.length ? out : ["title"];
}

/** Segmente der Konfiguration (Kennung = Position, AI-020 Nachtrag (c) 3). */
export function segmentsOf(config: unknown): { id: number; name: string }[] {
  const list = (config as { segments?: { list?: { name?: unknown }[] } })?.segments?.list ?? [];
  return list.flatMap((s, id) => (typeof s?.name === "string" ? [{ id, name: s.name }] : []));
}
