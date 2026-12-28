// „Fehler erneut prüfen…“ (CRAWL-131, UI-114, Nachtrag 27.12.2026): offener Dialog und laufende Prüfung.
import { create } from "zustand";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { LinkingPages } from "../../ipc/gen/LinkingPages";
import type { OpStatus } from "../../ipc/gen/OpStatus";

export interface RecheckState {
  /** Crawl, für den der Auswahldialog offen ist. */
  dialog: string | null;
  /** Laufende oder beendete Prüfung, bis der Nutzer die Zusammenfassung schließt. */
  operation: { id: string; total: number; linkingPages: LinkingPages } | null;
  /** Seit der letzten Prüfung ist die Crawl-Analyse nicht neu gelaufen (Hinweis über der Tabelle). */
  stale: boolean;
}
export const useRecheck = create<RecheckState>(() => ({ dialog: null, operation: null, stale: false }));

export const closeRecheckDialog = () => useRecheck.setState({ dialog: null });
export const closeRecheckSummary = () => useRecheck.setState({ operation: null });

/** Vorgänge, die wie diese Prüfung URLs des Crawls ändern: Der Kern führt sie nacheinander aus. */
const CHANGING = new Set(["op-recrawl", "op-remove", "op-error-recheck", "op-crawl-add-urls"]);

/** Grund, warum die Prüfung nicht möglich ist (Fluent-Schlüssel), sonst `null`. */
export function recheckBlocker(crawl: CrawlStatus | null, ops: Record<string, OpStatus>): string | null {
  if (!crawl || crawl.phase === "idle") return "recheck-blocked-no-crawl";
  if (crawl.phase === "running") return "recheck-blocked-running";
  if (!crawl.owner.controllable) return "recheck-blocked-read-only";
  if (crawl.mode === "serp") return "recheck-blocked-serp";
  if (Object.values(ops).some((op) => op.state === "running" && CHANGING.has(op.labelKey))) return "recheck-blocked-busy";
  return null;
}
