import { useT } from "../../../i18n";
import type { AiArea } from "../areas";
import { AiSearchPanel } from "./AiSearchPanel";

/** Bereich „KI-Suche“ (Plan M4 3.3; M4-S02): Zugriff der KI-Crawler (AI-121) und llms.txt (AI-123). */
function AiSearch() {
  const t = useT();
  return <div className="os-ai-placeholder" data-ai-area="search">
    <h3 className="os-settings-heading">{t("ai-search-title")}</h3>
    <AiSearchPanel />
  </div>;
}

export const area: AiArea = { id: "search", titleKey: "ai-search-title", Component: AiSearch };
