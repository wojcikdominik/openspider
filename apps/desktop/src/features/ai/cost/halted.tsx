// Hinweis bei Sperre (08 AI-013, Nachtrag 08.12.2026, Befund A4-14): Meldet der Ledger die Sperre nach überschrittener Reservierung
// (`halted`, dasselbe Kennzeichen wie im Statusleistenfeld `Kosten` und im Kostenvoranschlag), zeigen die Bereiche „KI-Entscheidungen“
// und „KI-Vorschläge“ bei den Schaltflächen des Laufs denselben Hinweis wie der Kostenvoranschlag (`ai-estimate-halted`).
//
// Quelle ist der Kostenstand `ai.costBudget` (Ledger der Crawl-Datei), gelesen über {@link loadCostSnapshot}, das Statusleistenfeld
// `Kosten` (`./CostField`) und Hinweis gemeinsam nutzen: gleichzeitige Abfragen für denselben Crawl teilen sich eine Antwort, jeder
// gelesene Stand landet im Store. Liest das eingehängte Feld bereits für den Crawl des Fensters, liest
// der Hinweis nur dessen Stand. Ohne Feld (Statusleiste ausgeblendet, Feld inaktiv) liest der Hinweis selbst: beim Einhängen, bei
// Crawl-Wechsel, nach {@link refreshCostHalted} (z. B. „Budget erhöhen und fortsetzen“), wenn das Fenster den Fokus zurückerhält und
// solange sichtbar alle `REFRESH_MS` ms – wie das Feld.
import { useEffect, useState } from "react";
import { create } from "zustand";
import { useT } from "../../../i18n";
import type { AiCostSnapshot } from "../../../ipc/gen/AiCostSnapshot";
import { useSession } from "../../../state/session";
import { aiApi } from "../settings/api";
import { REFRESH_MS } from "./tasks";
import "./halted.css";

interface CostState {
  /** Crawl, zu dem der zuletzt gelesene Stand gehört (`null` = kein Stand). */
  crawl: string | null;
  halted: boolean;
  /** Zähler für „sofort neu lesen“. */
  refresh: number;
  /** Crawl, für den das Statusleistenfeld gerade liest (`null` = Feld nicht aktiv). */
  fieldCrawl: string | null;
}

export const useCostState = create<CostState>(() => ({ crawl: null, halted: false, refresh: 0, fieldCrawl: null }));

/** Gelesener Kostenstand des Crawls `crawl` bzw. `null` (kein Stand, Fehler). */
export function publishCostSnapshot(crawl: string | null, snapshot: AiCostSnapshot | null): void {
  useCostState.setState({ crawl: snapshot ? crawl : null, halted: snapshot?.halted === true });
}

/** Vom Statusleistenfeld: es liest für `crawl` (bzw. `null` = nicht mehr). */
export function setFieldCrawl(crawl: string | null): void {
  useCostState.setState({ fieldCrawl: crawl });
}

/** Kostenstand sofort neu lesen lassen (z. B. nach „Budget erhöhen und fortsetzen“). */
export function refreshCostHalted(): void {
  useCostState.setState((s) => ({ refresh: s.refresh + 1 }));
}

let inFlight: { crawl: string | null; refresh: number; promise: Promise<AiCostSnapshot> } | null = null;

/**
 * Liest den Kostenstand (`ai.costBudget`) für `crawl` und legt ihn im Store ab. Eine noch laufende Abfrage für denselben Crawl (ohne
 * zwischenzeitliches „sofort neu lesen“) wird geteilt, damit Feld und Hinweis nicht doppelt fragen.
 */
export function loadCostSnapshot(crawl: string | null): Promise<AiCostSnapshot> {
  const refresh = useCostState.getState().refresh;
  if (inFlight && inFlight.crawl === crawl && inFlight.refresh === refresh) return inFlight.promise;
  const promise: Promise<AiCostSnapshot> = aiApi.budget().then(
    (s) => {
      if (inFlight?.promise === promise) inFlight = null;
      if ((useSession.getState().crawl?.crawlId ?? null) === crawl) publishCostSnapshot(crawl, s);
      return s;
    },
    (e: unknown) => {
      if (inFlight?.promise === promise) inFlight = null;
      throw e;
    },
  );
  inFlight = { crawl, refresh, promise };
  return promise;
}

/** Gesperrt nach überschrittener Reservierung (`halted`) für den Crawl des Fensters; nur mit `on`. */
export function useCostHalted(on: boolean): boolean {
  const crawl = useSession((s) => s.crawl?.crawlId ?? null);
  const halted = useCostState((s) => (s.crawl !== null && s.crawl === crawl ? s.halted : false));
  const fieldReads = useCostState((s) => s.fieldCrawl !== null && s.fieldCrawl === crawl);
  const refresh = useCostState((s) => s.refresh);
  const [beat, setBeat] = useState(0);
  // Eigenes Lesen nur, solange das Feld nicht für diesen Crawl liest.
  const own = on && crawl !== null && !fieldReads;

  useEffect(() => {
    if (!own) return;
    const bump = () => setBeat((b) => b + 1);
    window.addEventListener("focus", bump);
    const timer = setInterval(() => {
      if (typeof document === "undefined" || document.visibilityState !== "hidden") bump();
    }, REFRESH_MS);
    return () => {
      window.removeEventListener("focus", bump);
      clearInterval(timer);
    };
  }, [own]);

  useEffect(() => {
    if (!own) return;
    // Ein einzelner Fehler lässt den letzten Stand stehen (kein Flackern).
    loadCostSnapshot(crawl).catch(() => undefined);
  }, [own, crawl, refresh, beat]);

  return on && crawl !== null && halted;
}

/** Der Hinweis selbst; nichts ohne Sperre. Eigene Zeile unter der Schaltflächenzeile (kein Layoutsprung der Zeile). */
export function CostHaltedHint({ on }: { on: boolean }) {
  const t = useT();
  const halted = useCostHalted(on);
  if (!halted) return null;
  return <p className="os-hint os-ai-cost-halted" role="note" data-ai-cost-halted>{t("ai-estimate-halted")}</p>;
}
