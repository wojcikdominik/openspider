// Prüfbereich der KI-Vorschläge (M4-V01, AI-076) neben der Tabelle des Tabs „AI Suggestions“. M4-N01 C10 (Nachtrag
// 28.11.2026, K4-39): der Bereich ist über `registerTabPanel` als tab-eigener Bereich der Tabellenregion registriert
// (`features/ai/tabs.ts`), keine eigene React-Wurzel; er erscheint nur mit Schalter „KI (Vorschau)“ und aktivem Tab.
import { useState } from "react";
import { useT } from "../../../i18n";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { Button } from "../../../ui/primitives";
import { useDetailSelection } from "../../detail/frame/selection";
import { CostHaltedHint } from "../cost/halted";
import { useAiPreview } from "../preview";
import { SUGGESTIONS_TAB } from "./model";
import { ReviewPanel } from "./ReviewPanel";
// M4-V01c (K4-105): Start eines Vorschlagslaufs.
import { StartDialog } from "./StartDialog";
import { openSuggestStart, startBlocked } from "./start";

/** Der Bereich selbst: sichtbar nur mit Schalter an und aktivem Tab „AI Suggestions“; einklappbar. */
export function SuggestionsReviewHost() {
  const t = useT();
  const on = useAiPreview();
  const active = useTabs((s) => s.active);
  const selection = useDetailSelection((s) => s.selection);
  const [open, setOpen] = useState(true);
  const crawl = useSession((s) => s.crawl);
  const ops = useSession((s) => s.ops);
  if (!on || active !== SUGGESTIONS_TAB) return null;
  const focus = selection.focus ?? selection.urlIds[0];
  const blocked = startBlocked(crawl, ops, t);
  return <aside className="os-ai-sugg" aria-label={t("ai-suggestions-review-region")} data-open={open ? "true" : "false"}>
    <div className="os-ai-sugg-head">
      <h2>{t("ai-suggestions-review-title")}</h2>
      <Button isDisabled={!!blocked} aria-describedby={blocked ? "os-ai-sugg-start-reason" : undefined}
        onPress={() => openSuggestStart(selection.urlIds.length ? { scope: "default", urlIds: [...selection.urlIds] } : {})}
        data-ai-suggest="start">{t("ai-suggestions-start")}</Button>
      <button type="button" className="os-btn" aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? t("ai-suggestions-collapse") : t("ai-suggestions-expand")}
      </button>
    </div>
    {blocked && <p id="os-ai-sugg-start-reason" className="os-ai-sugg-start-reason" role="status">{blocked}</p>}
    {/* AI-013, Nachtrag 08.12.2026: Hinweis bei Sperre nach überschrittener Reservierung, unter der Kopfzeile mit „Start“. */}
    <CostHaltedHint on={on} />
    {open && <ReviewPanel urlId={focus} selected={selection.urlIds} />}
    <StartDialog />
  </aside>;
}
