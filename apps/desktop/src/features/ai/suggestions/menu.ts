// M4-V01c (08 AI-070, Nachtrag 01.12.2026, K4-105): Eintrag „KI → Vorschläge für markierte URLs erzeugen…“ im Kontextmenü der
// Tabelle der Tabs „Page Titles“, „Meta Description“ und „AI Suggestions“ (über `registerTabContextEntries`). Er öffnet den
// Dialog „Vorschläge erzeugen“ mit „markierte URLs“ vorbelegt; der Dialog hängt im Bereich des Tabs „AI Suggestions“, deshalb
// wechselt der Eintrag aus den beiden anderen Tabs dorthin (dort erscheinen auch die Ergebnisse). Ohne Schalter „KI“ keine
// Einträge; bei laufendem, unterbrochenem oder fremd geführtem Crawl bzw. laufender KI-Operation ausgegraut mit Grund.
import { registerTabContextEntries } from "../../../app/mainRegions";
import { getT, type TFn } from "../../../i18n";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import type { MenuEntry } from "../../../ui/primitives/Menu";
import { useDetailSelection } from "../../detail/frame/selection";
import { aiPreviewNow } from "../preview";
import { SUGGESTIONS_TAB, type ElementId } from "./model";
import { openSuggestStart, startBlocked } from "./start";

// M4-V02: dazu „Images“ für markierte Bilder (AI-070, Nachtrag 22.12.2026), mit dem Element Alt-Text vorgewählt.

/** Tabs mit dem Eintrag. */
export const START_TABS: readonly string[] = ["Page Titles", "Meta Description", SUGGESTIONS_TAB, "Images"];

/** Vorgewähltes Element je Tab; sonst gilt das Profil. */
const TAB_ELEMENTS: Record<string, ElementId[]> = { Images: ["alt"] };

/** Der Eintrag für die aktuelle Auswahl der Tabelle. */
export function suggestContextEntries(t: TFn = getT(), tab?: string): MenuEntry[] {
  if (!aiPreviewNow()) return [];
  const { crawl, ops } = useSession.getState();
  const blocked = startBlocked(crawl, ops, t) ?? undefined;
  const elements = tab === undefined ? undefined : TAB_ELEMENTS[tab];
  // V01c-N3: Die Markierung wird hier nicht gelesen. Das Menü entsteht im selben Rendern, in dem die Tabelle die neue
  // Auswahl übernimmt (ein Rechtsklick markiert die Zeile); die Detailauswahl (`useDetailSelection`) veröffentlicht sie erst
  // danach in einem Effekt – beim Öffnen stand dort noch die vorige (z. B. leere) Auswahl, der Eintrag war ausgegraut. Ohne
  // markierte URLs graut die Tabelle alle Zeileneinträge selbst aus (mit ihrem Grund).
  return [{
    id: "ai-suggest-start", label: t(tab === "Images" ? "ai-suggestions-ctx-start-images" : "ai-suggestions-ctx-start"), separatorBefore: true,
    isDisabled: !!blocked, disabledReason: blocked,
    onAction: () => {
      // Beim Auslösen ist die Auswahl des geöffneten Menüs veröffentlicht; sie geht vor dem Tabwechsel in den Dialog.
      const { urlIds } = useDetailSelection.getState().selection;
      const select = () => { if (useTabs.getState().active !== SUGGESTIONS_TAB) useTabs.getState().select(SUGGESTIONS_TAB); };
      // Erst nach dem Schließen des Menüs öffnen (sonst schließt die Rückgabe des Fokus den Dialog gleich wieder).
      const open = () => setTimeout(() => openSuggestStart({ scope: "selected", urlIds: [...urlIds], ...(elements ? { elements } : {}) }), 0);
      select();
      if (useTabs.getState().active === SUGGESTIONS_TAB || hasSuggestionsTab()) {
        open();
        return;
      }
      // fix ai-tabs-startup: Kurz nach dem Einschalten des Schalters „KI“ kennt die Tab-Leiste den Tab noch nicht (der Katalog
      // lädt nach, `useAiTabsSync`); `select` ging ins Leere und der Dialog hing in einem nicht gezeigten Bereich. Auf den
      // neuesten Katalog warten (`load` liefert erst, wenn der zuletzt gestartete Ladevorgang übernommen ist), dann wechseln.
      void useTabs.getState().load().then(() => { select(); open(); });
    },
  }];
}

const hasSuggestionsTab = (): boolean => useTabs.getState().catalog.some((t) => t.id === SUGGESTIONS_TAB);

/** Meldet den Eintrag an den Tabs an; liefert die Abmeldung. */
export function registerSuggestStart(): () => void {
  const offs = START_TABS.map((tab) => registerTabContextEntries(tab, () => suggestContextEntries(undefined, tab)));
  return () => offs.forEach((off) => off());
}
