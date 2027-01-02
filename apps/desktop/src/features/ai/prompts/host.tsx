// Bereich „KI-Prompts“ am Tab „AI“, angemeldet über `registerTabPanel` (`features/ai/tabs.ts`).
import { useT } from "../../../i18n";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { useAiPreview } from "../preview";
import { PROMPTS_TAB } from "./api";
import { PromptsPanel } from "./PromptsPanel";

export function PromptsHost() {
  const t = useT();
  const on = useAiPreview();
  const active = useTabs((s) => s.active);
  const crawl = useSession((s) => s.crawl?.crawlId);
  if (!on || active !== PROMPTS_TAB || !crawl) return null;
  return (
    <aside className="os-ai-prompts-host" aria-label={t("ai-prompts-title")}>
      <h2>{t("ai-prompts-title")}</h2>
      <PromptsPanel />
    </aside>
  );
}
