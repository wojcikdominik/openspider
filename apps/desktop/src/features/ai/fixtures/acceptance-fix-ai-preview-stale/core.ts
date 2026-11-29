// Unabhängige Abnahme fix-ai-preview-stale (acceptance: independent): Kern-Attrappe für den Schalter „KI (Vorschau)“.
// Der Kern beantwortet `catalog.tabs` und `catalog.filterCounts` mit dem Schalterstand zum Zeitpunkt der Anfrage. Mit
// `hold` werden Antworten auf `catalog.tabs` zurückgehalten und in frei gewählter Reihenfolge ausgeliefert (überlappende
// Ladungen der Tab-Leiste).
import type { MockCore } from "../../../../ipc/transport/mock";
import type { AppSettingsDto } from "../../../../ipc/gen/AppSettingsDto";
import type { FilterCounts } from "../../../../ipc/gen/FilterCounts";
import type { TabInfo } from "../../../../ipc/gen/TabInfo";
import { usePrefs } from "../../../../state/prefs";
import data from "./core.json";

interface RawTab { id: string; defaultOrder: number; filters: string[] }
const info = (t: RawTab): TabInfo => ({
  id: t.id, defaultOrder: t.defaultOrder, detailCapable: true,
  filters: t.filters.map(id => ({ id, labelTemplate: id, params: {}, count: null, state: { kind: "ready" } })),
}) as TabInfo;

export const fixture = data;
export const PLAIN_TABS: TabInfo[] = data.plainTabs.map(info);
export const AI_TAB_INFOS: TabInfo[] = data.aiTabs.map(info);
export const AI_TAB_IDS: string[] = AI_TAB_INFOS.map(t => t.id);
export const catalogFor = (on: boolean): TabInfo[] => (on ? [...PLAIN_TABS, ...AI_TAB_INFOS] : PLAIN_TABS).map(t => structuredClone(t));
export function countsFor(on: boolean, version: number): FilterCounts {
  const counts = data.counts as Record<string, Record<string, number>>;
  return { version, filters: catalogFor(on).flatMap(t => t.filters.map(f => ({ tab: t.id, filter: { ...f, count: counts[t.id]?.[f.id] ?? 0 } }))) } as FilterCounts;
}

export interface Held { on: boolean; release(): void }

/** Installiert die schalterabhängigen Antworten auf einer MockCore. */
export function switchableCore(core: MockCore) {
  const state = { on: false, hold: false, held: [] as Held[] };
  core.handlers.set("catalog.tabs", () => {
    const on = state.on;
    if (!state.hold) return catalogFor(on);
    return new Promise<TabInfo[]>(resolve => { state.held.push({ on, release: () => resolve(catalogFor(on)) }); });
  });
  core.handlers.set("catalog.filterCounts", () => countsFor(state.on, 1));
  return {
    state,
    /** Der Nutzer schaltet „KI (Vorschau)“: der Kern übernimmt den Wert, danach sieht ihn der Einstellungsspeicher des Fensters. */
    setSwitch(on: boolean) {
      state.on = on;
      core.settings = { ...core.settings, aiApp: { ...(core.settings as { aiApp?: object }).aiApp, previewEnabled: on } } as AppSettingsDto;
      const dto = usePrefs.getState().dto ?? core.settings;
      usePrefs.setState({ dto: { ...dto, aiApp: { ...(dto as { aiApp?: object }).aiApp, previewEnabled: on } } as AppSettingsDto });
    },
  };
}
