// Option „Externe Bilder einbeziehen“ (08 AI-026, K4-109; Entscheidung des Nutzers vom 22.12.2026: Standard aus) im
// Konfigurationsdialog, Seite „KI“ (`ai.images.include_external`). Wer sie einschaltet, wird vor dem nächsten Lauf erneut nach
// der Einwilligung gefragt (Feld `external_image`, AI-018).
import { useT } from "../../../i18n";
import { Checkbox } from "../../../ui/primitives";
import { useConfig } from "../../config/frame/context";

export function ExternalImagesSetting() {
  const t = useT();
  const { draft } = useConfig();
  const value = draft.get<boolean>("ai.images.include_external") ?? false;
  return (
    <section aria-labelledby="ai-external-images-heading" data-ai-external-images-setting data-setting-anchor="ai.images.include_external">
      <h4 id="ai-external-images-heading" className="os-settings-heading">{t("ai-external-images-title")}</h4>
      <Checkbox isSelected={value} onChange={(v) => draft.set("ai.images.include_external", v)}>{t("ai-external-images-label")}</Checkbox>
      <p className="os-hint">{t("ai-external-images-hint")}</p>
    </section>
  );
}
