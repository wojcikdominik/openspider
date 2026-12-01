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
import { SUGGESTIONS_TAB } from "./model";
import { openSuggestStart, startBlocked } from "./start";

/** Tabs mit dem Eintrag. */
export const START_TABS: readonly string[] = ["Page Titles", "Meta Description", SUGGESTIONS_TAB];

/** Der Eintrag für die aktuelle Auswahl der Tabelle. */
export function suggestContextEntries(t: TFn = getT()): MenuEntry[] {
  if (!aiPreviewNow()) return [];
  const { crawl, ops } = useSession.getState();
  // M4-V01c-N2: ohne markierte URLs ausgegraut (08 AI-070, Nachtrag K4-105).
  const selected = useDetailSelection.getState().selection.urlIds.length > 0;
  const reason = startBlocked(crawl, ops, t) ?? (selected ? undefined : t("ai-suggestions-ctx-no-selection"));
  return [{
    id: "ai-suggest-start", label: t("ai-suggestions-ctx-start"), separatorBefore: true,
    isDisabled: !!reason, disabledReason: reason,
    onAction: () => {
      const { urlIds } = useDetailSelection.getState().selection;
      if (useTabs.getState().active !== SUGGESTIONS_TAB) useTabs.getState().select(SUGGESTIONS_TAB);
      // Erst nach dem Schließen des Menüs öffnen (sonst schließt die Rückgabe des Fokus den Dialog gleich wieder).
      setTimeout(() => openSuggestStart({ scope: "selected", urlIds: [...urlIds] }), 0);
    },
  }];
}

/** Meldet den Eintrag an den drei Tabs an; liefert die Abmeldung. */
export function registerSuggestStart(): () => void {
  const offs = START_TABS.map((tab) => registerTabContextEntries(tab, () => suggestContextEntries()));
  return () => offs.forEach((off) => off());
}
