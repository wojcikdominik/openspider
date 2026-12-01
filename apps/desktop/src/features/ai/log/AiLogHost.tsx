// Host der Ansicht „KI-Protokoll“ im Hauptfenster (M4-U02; Einhängen in `App.tsx` freigegeben vom Orchestrator 01.12.2026, F1).
// Nur mit Schalter „KI (Vorschau)“ (Plan M4 E1, E-2 b): Schalter aus → der Host rendert nichts, meldet weder Menüeintrag noch
// Aktion an und ruft keinen Command auf. Schalter an → Menüeintrag „KI-Protokoll“ im Menü „Ansicht“ (08 AI-014, Klärung K4-57)
// und die Aktion `ai.log.open`; die Ansicht liegt in einem Dialog. Ein Wechsel des Schalters wirkt sofort (ohne Neustart).
import { useEffect } from "react";
import { create } from "zustand";
import { useT } from "../../../i18n";
import { useAction } from "../../../ui/actions";
import { registerMenuContributions } from "../../../ui/menu/registry";
import type { MenuContribution } from "../../../ui/menu/types";
import { Dialog } from "../../../ui/primitives";
import { useAiPreview } from "../preview";
import { LogBody, nativeLogDesktop, type LogDesktop } from "./LogView";

/** Aktion des Menüeintrags. */
export const AI_LOG_ACTION = "ai.log.open";

/** Besitzer der Menübeiträge. */
export const AI_LOG_MENU_OWNER = "features/ai/log";

/** Menüeintrag im Menü „Ansicht“ (nur mit geöffnetem Crawl bedienbar). */
export const AI_LOG_MENU: readonly MenuContribution[] = [
  {
    menu: "view",
    group: "ai",
    order: 60,
    items: [{ id: "view.aiLog", labelKey: "ai-log-menu", action: AI_LOG_ACTION, enabled: (c) => c.hasCrawl === true, disabledReasonKey: "menu-reason-no-crawl" }],
  },
];

export const useAiLog = create<{ open: boolean }>(() => ({ open: false }));

/** Öffnet die Ansicht (Menü, Tests). */
export function openAiLog(): void {
  useAiLog.setState({ open: true });
}

function closeAiLog(): void {
  useAiLog.setState({ open: false });
}

function AiLogInner({ desktop }: { desktop: LogDesktop }) {
  const t = useT();
  const open = useAiLog((s) => s.open);
  useAction(AI_LOG_ACTION, openAiLog);
  useEffect(() => {
    const off = registerMenuContributions(AI_LOG_MENU_OWNER, AI_LOG_MENU);
    return () => {
      off();
      // Schalter aus (oder Fenster weg): die Ansicht ist zu und öffnet beim nächsten Einschalten nicht von selbst.
      closeAiLog();
    };
  }, []);
  return (
    <Dialog title={t("ai-log-title")} isOpen={open} onOpenChange={(o) => { if (!o) closeAiLog(); }} size="large" isDismissable>
      {open && <LogBody desktop={desktop} />}
    </Dialog>
  );
}

export function AiLogHost({ desktop = nativeLogDesktop }: { desktop?: LogDesktop }) {
  const on = useAiPreview();
  return on ? <AiLogInner desktop={desktop} /> : null;
}
