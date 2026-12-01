import type { DetailPlugin } from "../frame/types";
import { AiDecisionsDetail } from "./AiDecisionsDetail";

/** M4-D02a (AI-039): Detail-Tab „KI-Entscheidungen“ (nur mit Schalter „KI (Vorschau)“, siehe `frame/DetailFrame.tsx`). */
export const detailTab: DetailPlugin = { id: "aiDecisions", Component: AiDecisionsDetail };
