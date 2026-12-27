import { useT } from "../../../i18n";
import { Button } from "../../../ui/primitives";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import type { AiArea } from "../areas";
import { openAiLinks } from "./LinksHost";

/** Einstieg des Bereichs „Interne Linkvorschläge“ (M4-L01); die Ansicht liegt in einem Dialog. */
function AiLinks() {
  const t = useT();
  return (
    <div className="os-ai-placeholder" data-ai-area="links">
      <h3 className="os-settings-heading">{t("ai-links-title")}</h3>
      <EmptyState state={{ code: "NO_DATA_YET" }} />
      <p className="os-hint">{t("ai-links-description")}</p>
      <Button onPress={openAiLinks}>{t("ai-links-menu")}</Button>
    </div>
  );
}

export const area: AiArea = { id: "links", titleKey: "ai-links-title", Component: AiLinks };
