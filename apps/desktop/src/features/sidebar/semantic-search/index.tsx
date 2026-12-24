import type { SidebarPanel } from "../frame/SidebarFrame";
import { SemanticSearch } from "./SemanticSearch";

/** Semantische Suche in der rechten Seitenleiste (INTEG-185, UI-072); ohne eingeschaltete Embeddings ausgeblendet. */
export const panel: SidebarPanel = { id: "semanticSearch", titleKey: "sidebar-tab-semanticSearch", Component: SemanticSearch, embeddingsOnly: true };
