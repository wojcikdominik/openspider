// Laufsteuerung des Tabs „AI Decisions“ (M4-D02b). Einbindung: die Leiste `DecisionsRunBar` im Bereich des Tabs (eine Zeile in
// `decisions/host.tsx`, M4-D02a) und die Kontextmenüeinträge „KI → …“ der oberen Tabelle über `registerTabContextEntries`
// (`app/mainRegions.ts`), angemeldet in `features/ai/tabs.ts`.
import { registerTabContextEntries } from "../../../../app/mainRegions";
import { getT, type TFn } from "../../../../i18n";
import { useSession } from "../../../../state/session";
import type { MenuEntry } from "../../../../ui/primitives/Menu";
import { aiPreviewNow } from "../../preview";
import { DECISIONS_TAB } from "../model";
import { startSelection } from "./api";
import { aiOpRunning, availability } from "./model";
import { useRunDialogs } from "./store";

export { DecisionsRunBar } from "./DecisionsRunBar";

/**
 * Einträge „KI → Fehlgeschlagene erneut anfragen“ (08 AI-020), „KI → Refusals erneut versuchen“ (AI-015) und „KI → Refusals
 * mit anderem Modell erneut versuchen…“ (AI-038) im Kontextmenü der Tabelle des Tabs „AI Decisions“. Ohne Schalter „KI
 * (Vorschau)“ keine Einträge; bei laufendem, unterbrochenem oder fremd geführtem Crawl ausgegraut mit Hinweis.
 */
export function decisionsContextEntries(t: TFn = getT()): MenuEntry[] {
  if (!aiPreviewNow()) return [];
  const { crawl, ops } = useSession.getState();
  const avail = availability(crawl, t);
  const reason = avail.reason ?? (aiOpRunning(ops) ? t("ai-run-bar-busy") : undefined);
  const entry = (id: string, key: string, onAction: () => void, separatorBefore = false): MenuEntry =>
    ({ id, label: t(key), separatorBefore, isDisabled: !!reason, disabledReason: reason, onAction });
  return [
    entry("ai-run-failed", "ai-run-ctx-failed", () => void startSelection("failed"), true),
    entry("ai-run-refusals", "ai-run-ctx-refusals", () => void startSelection("refusals")),
    // Erst nach dem Schließen des Menüs öffnen (sonst schließt die Rückgabe des Fokus den Dialog gleich wieder).
    entry("ai-run-refusals-model", "ai-run-ctx-refusals-model", () => { setTimeout(() => useRunDialogs.setState({ model: true }), 0); }),
  ];
}

/** Meldet die Kontextmenüeinträge am Tab „AI Decisions“ an; liefert die Abmeldung. */
export function registerDecisionsRun(): () => void {
  return registerTabContextEntries(DECISIONS_TAB, () => decisionsContextEntries());
}
