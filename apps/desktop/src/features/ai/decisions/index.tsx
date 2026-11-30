import type { AiArea } from "../areas";
import { DecisionsPanel } from "./DecisionsPanel";

/** Bereich „KI-Entscheidungen“ (M4-D02a): Schwellwerte je Frage, Meldungen des letzten Laufs, Hinweis auf ältere Versionen. */
function AiDecisions() {
  return <DecisionsPanel />;
}

export const area: AiArea = { id: "decisions", titleKey: "ai-decisions-title", Component: AiDecisions };
