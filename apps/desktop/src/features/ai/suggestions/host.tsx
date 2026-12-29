// Prüfbereich der KI-Vorschläge (M4-V01, AI-076) neben der Tabelle des Tabs „AI Suggestions“. M4-N01 C10 (Nachtrag
// 28.11.2026, K4-39): der Bereich ist über `registerTabPanel` als tab-eigener Bereich der Tabellenregion registriert
// (`features/ai/tabs.ts`), keine eigene React-Wurzel; er erscheint nur mit Schalter „KI (Vorschau)“ und aktivem Tab.
import { useEffect, useRef } from "react";
import { ChevronsLeft } from "lucide-react";
import { useT } from "../../../i18n";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { Button, IconButton } from "../../../ui/primitives";
import { useDetailSelection } from "../../detail/frame/selection";
import { CostHaltedHint } from "../cost/halted";
import { useAiPreview } from "../preview";
import { RunProblems } from "../run/problems";
import { setReviewOpen, useReviewOpen } from "./layout";
import { SUGGESTIONS_TAB } from "./model";
import { ReviewPanel } from "./ReviewPanel";
// M4-V01c (K4-105): Start eines Vorschlagslaufs.
import { ImplementationButton } from "./Implementation";
import { StartDialog } from "./StartDialog";
import { openSuggestStart, startBlocked, withMarkedUrls } from "./start";

/**
 * Der Bereich selbst: sichtbar nur mit Schalter an und aktivem Tab „AI Suggestions“; einklappbar. Eingeklappt (AI-076,
 * Nachtrag 09.12.2026) bleibt nur die Schaltfläche „Ausklappen“ (Symbol, höchstens 48 px breit); Überschrift, „Vorschläge
 * erzeugen …“, Hinweise und Inhalt sind dann nicht gerendert. Der Zustand gilt je Installation (`./layout`).
 */
export function SuggestionsReviewHost() {
  const t = useT();
  const on = useAiPreview();
  const active = useTabs((s) => s.active);
  const selection = useDetailSelection((s) => s.selection);
  const open = useReviewOpen();
  // Nach dem Umschalten per Schaltfläche steht der Fokus auf der Gegenschaltfläche (nicht beim ersten Anzeigen).
  const toggled = useRef(false);
  const region = useRef<HTMLElement>(null);
  const toggle = (next: boolean) => { toggled.current = true; setReviewOpen(next); };
  useEffect(() => {
    if (!toggled.current) return;
    toggled.current = false;
    region.current?.querySelector<HTMLElement>(`[data-ai-suggest="${open ? "collapse" : "expand"}"]`)?.focus();
  }, [open]);
  const crawl = useSession((s) => s.crawl);
  const ops = useSession((s) => s.ops);
  if (!on || active !== SUGGESTIONS_TAB) return null;
  if (!open) {
    return <aside ref={region} className="os-ai-sugg" aria-label={t("ai-suggestions-review-region")} data-open="false">
      <IconButton label={t("ai-suggestions-expand")} icon={<ChevronsLeft size={16} aria-hidden />}
        aria-expanded={false} onPress={() => toggle(true)} data-ai-suggest="expand" />
      {/* „Vorschläge erzeugen …“ bleibt über das Kontextmenü der Tabelle erreichbar; der Dialog liegt als Modal darüber. */}
      <StartDialog />
    </aside>;
  }
  const focus = selection.focus ?? selection.urlIds[0];
  const blocked = startBlocked(crawl, ops, t);
  return <aside ref={region} className="os-ai-sugg" aria-label={t("ai-suggestions-review-region")} data-open="true">
    <div className="os-ai-sugg-head">
      <h2>{t("ai-suggestions-review-title")}</h2>
      <Button isDisabled={!!blocked} aria-describedby={blocked ? "os-ai-sugg-start-reason" : undefined}
        onPress={() => withMarkedUrls((urlIds) => openSuggestStart({ urlIds }))}
        data-ai-suggest="start">{t("ai-suggestions-start")}</Button>
      <ImplementationButton />
      <button type="button" className="os-btn" aria-expanded={true} onClick={() => toggle(false)} data-ai-suggest="collapse">
        {t("ai-suggestions-collapse")}
      </button>
    </div>
    {blocked && <p id="os-ai-sugg-start-reason" className="os-ai-sugg-start-reason" role="status">{blocked}</p>}
    {/* AI-013, Nachtrag 08.12.2026: Hinweis bei Sperre nach überschrittener Reservierung, unter der Kopfzeile mit „Start“. */}
    <CostHaltedHint on={on} />
    <RunProblems op="op-ai-suggest" notices />
    <ReviewPanel urlId={focus} selected={selection.urlIds} />
    <StartDialog />
  </aside>;
}
