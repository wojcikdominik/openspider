import { useT } from "../../../i18n";
import { Button } from "../../../ui/primitives";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import type { AiArea } from "../areas";
import { openAiAudit } from "./AuditHost";

/** Einstieg des Bereichs „Audit und Maßnahmenplan“ (M4-M01); die Ansicht liegt in einem Dialog. */
function AiAudit() {
  const t = useT();
  return (
    <div className="os-ai-placeholder" data-ai-area="audit">
      <h3 className="os-settings-heading">{t("ai-audit-title")}</h3>
      <EmptyState state={{ code: "NO_DATA_YET" }} />
      <p className="os-hint">{t("ai-audit-description")}</p>
      <Button onPress={openAiAudit}>{t("ai-audit-menu")}</Button>
    </div>
  );
}

export const area: AiArea = { id: "audit", titleKey: "ai-audit-title", Component: AiAudit };
