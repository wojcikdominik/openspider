// Bereich „KI-Entscheidungen“ (M4-D02a) neben der Tabelle des Tabs „AI Decisions“: über `registerTabPanel` als tab-eigener
// Bereich der Tabellenregion registriert (`features/ai/tabs.ts`, wie M4-S02); nur mit Schalter „KI (Vorschau)“ und aktivem Tab.
import { useT } from "../../../i18n";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { useAiPreview } from "../preview";
import { DecisionsPanel } from "./DecisionsPanel";
import { DecisionsRunBar } from "./run"; // M4-D02b: Laufsteuerung (eine Zeile, owns-Zusatz 01.12.2026)
import { SegmentsFromQuestion } from "./segments/SegmentsFromQuestion"; // M4-D04 (AI-040)
import { TesterButton } from "../tester/TesterButton"; // M4-D04 (AI-042)
import { DECISIONS_TAB } from "./model";

export { DECISIONS_TAB };

export function DecisionsHost() {
  const t = useT();
  const on = useAiPreview();
  const active = useTabs((s) => s.active);
  const crawl = useSession((s) => s.crawl?.crawlId);
  // Ohne Crawl zeigt die Tabelle den Leerzustand (UI-016); der Bereich erscheint erst mit einem Crawl.
  if (!on || active !== DECISIONS_TAB || !crawl) return null;
  return <aside className="os-ai-decisions-host" aria-label={t("ai-decisions-region")}>
    <h2>{t("ai-decisions-title")}</h2>
    <DecisionsRunBar />
    <div className="os-ai-decisions-tools"><SegmentsFromQuestion /><TesterButton /></div>
    <DecisionsPanel />
  </aside>;
}
