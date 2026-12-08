// Hinweis bei Sperre (08 AI-013, Nachtrag 08.12.2026, Befund A4-14): Meldet der Ledger die Sperre nach überschrittener Reservierung
// (`halted`, dasselbe Kennzeichen wie im Statusleistenfeld `Kosten` und im Kostenvoranschlag), zeigen die Bereiche „KI-Entscheidungen“
// und „KI-Vorschläge“ bei den Schaltflächen des Laufs denselben Hinweis wie der Kostenvoranschlag (`ai-estimate-halted`).
//
// Quelle ist der Kostenstand, den das Statusleistenfeld `Kosten` liest (`ai.costBudget`, Ledger der Crawl-Datei; `./CostField`): Das
// Feld legt jeden gelesenen Stand hier ab, die Bereiche lesen ihn nur – keine eigene Abfrage, kein neuer Command. Das Feld liest beim
// Öffnen eines Crawls (auch einer schon gesperrten Datei), bei jedem Nachlesen der Fensterkonfiguration (alle `REFRESH_MS` ms, bei
// Fokus) und sofort nach „Budget erhöhen und fortsetzen“ ({@link refreshCostHalted}); danach verschwindet der Hinweis.
import { create } from "zustand";
import { useT } from "../../../i18n";
import type { AiCostSnapshot } from "../../../ipc/gen/AiCostSnapshot";
import { useSession } from "../../../state/session";
import "./halted.css";

interface CostState {
  /** Crawl, zu dem der zuletzt gelesene Stand gehört (`null` = kein Stand). */
  crawl: string | null;
  halted: boolean;
  /** Zähler für „sofort neu lesen“ (das Statusleistenfeld liest bei jeder Änderung). */
  refresh: number;
}

export const useCostState = create<CostState>(() => ({ crawl: null, halted: false, refresh: 0 }));

/** Vom Statusleistenfeld: gelesener Kostenstand des Crawls `crawl` bzw. `null` (kein Stand, Feld ausgeblendet, Fehler). */
export function publishCostSnapshot(crawl: string | null, snapshot: AiCostSnapshot | null): void {
  useCostState.setState({ crawl: snapshot ? crawl : null, halted: snapshot?.halted === true });
}

/** Kostenstand sofort neu lesen lassen (z. B. nach „Budget erhöhen und fortsetzen“). */
export function refreshCostHalted(): void {
  useCostState.setState((s) => ({ refresh: s.refresh + 1 }));
}

/** Gesperrt nach überschrittener Reservierung (`halted`) für den Crawl des Fensters; nur mit `on`. */
export function useCostHalted(on: boolean): boolean {
  const crawl = useSession((s) => s.crawl?.crawlId ?? null);
  const state = useCostState((s) => (s.crawl !== null && s.crawl === crawl ? s.halted : false));
  return on && crawl !== null && state;
}

/** Der Hinweis selbst; nichts ohne Sperre. Eigene Zeile unter der Schaltflächenzeile (kein Layoutsprung der Zeile). */
export function CostHaltedHint({ on }: { on: boolean }) {
  const t = useT();
  const halted = useCostHalted(on);
  if (!halted) return null;
  return <p className="os-hint os-ai-cost-halted" role="note" data-ai-cost-halted>{t("ai-estimate-halted")}</p>;
}
