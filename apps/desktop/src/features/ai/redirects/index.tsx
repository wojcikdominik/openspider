import { useT } from "../../../i18n";
import { Button } from "../../../ui/primitives";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import type { AiArea } from "../areas";
import { openAiRedirects } from "./RedirectsHost";

/** Einstieg des Bereichs „Redirect-Mapping“ (M4-R01); die Ansicht liegt in einem Dialog. */
function AiRedirects() {
  const t = useT();
  return (
    <div className="os-ai-placeholder" data-ai-area="redirects">
      <h3 className="os-settings-heading">{t("ai-redirects-title")}</h3>
      <EmptyState state={{ code: "NO_DATA_YET" }} />
      <p className="os-hint">{t("ai-redirects-description")}</p>
      <Button onPress={openAiRedirects}>{t("ai-redirects-menu")}</Button>
    </div>
  );
}

export const area: AiArea = { id: "redirects", titleKey: "ai-redirects-title", Component: AiRedirects };
