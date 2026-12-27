import type { AiArea } from "../areas";
import { AskPanel } from "./AskPanel";

/** KI-Bereich „Frag den Crawl“ (08 AI-100 bis AI-105); sichtbar in der rechten Seitenleiste (`features/sidebar/ask`). */
export const area: AiArea = { id: "ask", titleKey: "ai-ask-title", Component: AskPanel };
