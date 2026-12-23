import { useT } from "../../../i18n";
import type { AiArea } from "../areas";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import { PromptsPanel, usePrompts } from "./PromptsPanel";

/** KI-Bereich „KI-Prompts“: Stand der Prompts und Antworten; ohne Prompts der Leerzustand (UI-016). */
function AiPrompts() {
  const t = useT();
  const view = usePrompts();
  return (
    <div data-ai-area="prompts">
      <h3 className="os-settings-heading">{t("ai-prompts-title")}</h3>
      {view?.prompts.length ? <PromptsPanel /> : <EmptyState state={{ code: "NO_DATA_YET" }} />}
    </div>
  );
}

export const area: AiArea = { id: "prompts", titleKey: "ai-prompts-title", Component: AiPrompts };
