// Bereich „KI-Suche“ (M4-S02) neben der Tabelle des Tabs „AI Search“: über `registerTabPanel` als tab-eigener Bereich der
// Tabellenregion registriert (`features/ai/tabs.ts`, wie M4-N01 C10); nur mit Schalter „KI (Vorschau)“ und aktivem Tab.
import { useT } from "../../../i18n";
import { useTabs } from "../../../state/tabs";
import { useAiPreview } from "../preview";
import { AiSearchPanel } from "./AiSearchPanel";

/** Kanonische Kennung des Tabs. */
export const SEARCH_TAB = "AI Search";

export function AiSearchHost() {
  const t = useT();
  const on = useAiPreview();
  const active = useTabs((s) => s.active);
  if (!on || active !== SEARCH_TAB) return null;
  return <aside className="os-ai-search-host" aria-label={t("ai-search-region")}>
    <h2>{t("ai-search-title")}</h2>
    <AiSearchPanel />
  </aside>;
}
