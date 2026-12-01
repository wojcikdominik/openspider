import { useT } from "../../../i18n";
import type { AiArea } from "../areas";
import { DecisionsPanel } from "./DecisionsPanel";

/** Bereich „KI-Entscheidungen“ (M4-D02a): Schwellwerte je Frage, Meldungen des letzten Laufs, Hinweis auf ältere Versionen;
 * ohne aktive Fragen der Leerzustand (UI-016). */
function AiDecisions() {
  const t = useT();
  return <div className="os-ai-decisions-area" data-ai-area="decisions">
    <h3 className="os-settings-heading">{t("ai-decisions-title")}</h3>
    <DecisionsPanel />
  </div>;
}

export const area: AiArea = { id: "decisions", titleKey: "ai-decisions-title", Component: AiDecisions };
