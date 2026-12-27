import type { SidebarPanel } from "../frame/SidebarFrame";
import { AskPanel } from "../../ai/ask/AskPanel";

/** „Frag den Crawl“ in der rechten Seitenleiste (08 AI-101); ohne Schalter „KI“ ausgeblendet. */
export const panel: SidebarPanel = { id: "askCrawl", titleKey: "ai-ask-title", Component: AskPanel, aiOnly: true };
