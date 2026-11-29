// Prüfbereich der KI-Vorschläge (M4-V01, AI-076) neben der Tabelle des Tabs „AI Suggestions“. M4-N01 C10 (Nachtrag
// 28.11.2026, K4-39): der Bereich ist über `registerTabPanel` als tab-eigener Bereich der Tabellenregion registriert
// (`features/ai/tabs.ts`), keine eigene React-Wurzel; er erscheint nur mit Schalter „KI (Vorschau)“ und aktivem Tab.
import { useState } from "react";
import { useT } from "../../../i18n";
import { useTabs } from "../../../state/tabs";
import { useDetailSelection } from "../../detail/frame/selection";
import { useAiPreview } from "../preview";
import { SUGGESTIONS_TAB } from "./model";
import { ReviewPanel } from "./ReviewPanel";

/** Der Bereich selbst: sichtbar nur mit Schalter an und aktivem Tab „AI Suggestions“; einklappbar. */
export function SuggestionsReviewHost() {
  const t = useT();
  const on = useAiPreview();
  const active = useTabs((s) => s.active);
  const selection = useDetailSelection((s) => s.selection);
  const [open, setOpen] = useState(true);
  if (!on || active !== SUGGESTIONS_TAB) return null;
  const focus = selection.focus ?? selection.urlIds[0];
  return <aside className="os-ai-sugg" aria-label={t("ai-suggestions-review-region")} data-open={open ? "true" : "false"}>
    <div className="os-ai-sugg-head">
      <h2>{t("ai-suggestions-review-title")}</h2>
      <button type="button" className="os-btn" aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? t("ai-suggestions-collapse") : t("ai-suggestions-expand")}
      </button>
    </div>
    {open && <ReviewPanel urlId={focus} selected={selection.urlIds} />}
  </aside>;
}
