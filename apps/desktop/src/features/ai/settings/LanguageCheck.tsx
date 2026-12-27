// „Lokale Vorprüfung“ der Seitensprache (08 AI-057) im Konfigurationsdialog, Seite „KI“ (`ai.language_check`): Standard an,
// Mindestkonfidenz 0,95. Sie gilt für die mitgelieferten Sprachfragen, die sich im Fragen-Editor nicht bearbeiten lassen.
import { useState } from "react";
import { useFormat, useT } from "../../../i18n";
import { Checkbox, TextField } from "../../../ui/primitives";
import { useConfig } from "../../config/frame/context";

/** Zahl von 0 bis 1 mit Komma oder Punkt, sonst `null`. */
function parseShare(text: string): number | null {
  const s = text.trim();
  if (!/^(\d+([.,]\d*)?|[.,]\d+)$/.test(s)) return null;
  const n = Number(s.replace(",", "."));
  return n <= 1 ? n : null;
}

export function LanguageCheckSetting() {
  const t = useT();
  const { lang } = useFormat();
  const { draft } = useConfig();
  const enabled = draft.get<boolean>("ai.language_check.enabled") ?? true;
  const min = draft.get<number>("ai.language_check.min_confidence") ?? 0.95;
  // Während der Eingabe steht der getippte Text im Feld. Ein gültiger Wert geht sofort in den Entwurf, ein ungültiger bleibt
  // mit Meldung stehen.
  const [text, setText] = useState<string | null>(null);
  const invalid = text !== null && parseShare(text) === null;
  return (
    <section aria-labelledby="ai-language-check-heading" data-ai-language-check-setting data-setting-anchor="ai.language_check">
      <h4 id="ai-language-check-heading" className="os-settings-heading">{t("ai-language-check-title")}</h4>
      <Checkbox isSelected={enabled} onChange={(v) => draft.set("ai.language_check.enabled", v)}>{t("ai-language-check-label")}</Checkbox>
      <p className="os-hint">{t("ai-language-check-hint")}</p>
      <div onBlur={() => { if (!invalid) setText(null); }}>
        <TextField
          label={t("ai-language-check-min")}
          value={text ?? (lang === "de" ? String(min).replace(".", ",") : String(min))}
          inputMode="decimal"
          isDisabled={!enabled}
          error={invalid ? t("ai-language-check-invalid") : null}
          onChange={(v) => {
            setText(v);
            const n = parseShare(v);
            if (n !== null) draft.set("ai.language_check.min_confidence", n);
          }}
        />
      </div>
    </section>
  );
}
