import type { FC } from "react";
import type { ViewSpec } from "../../../ipc/gen/ViewSpec";
import type { Selection } from "../../../ipc/gen/Selection";

export const DETAIL_TABS = ["urlDetails", "inlinks", "outlinks", "images", "resources", "serp", "rendered", "consoleLog", "source", "headers", "cookies", "duplicates", "structuredData", "lighthouse", "spelling", "a11y", "nGrams"] as const;
/** M4-D02a (AI-039): KI-Abschnitte des Detailbereichs, nur mit Schalter „KI (Vorschau)“ (hinter den übrigen Tabs). */
export const AI_DETAIL_TABS = ["aiDecisions"] as const;
export type DetailTabId = typeof DETAIL_TABS[number] | typeof AI_DETAIL_TABS[number];
/** Alle bekannten Detail-Tabs (Anforderung eines Tabs über `DETAIL_SHOW_TAB_EVENT`); die gespeicherte Reihenfolge kennt nur
 * {@link DETAIL_TABS}, die KI-Abschnitte stehen dahinter. */
export const ALL_DETAIL_TABS: readonly DetailTabId[] = [...DETAIL_TABS, ...AI_DETAIL_TABS];
export interface DetailSelection {
  /** URL ids in selection order; all top tabs publish through this same interface. */
  urlIds: number[];
  focus?: number;
  topTab?: string;
  related?: boolean;
  /** Changes when the open crawl changes, even if its URL ids are identical. */
  crawlId?: string;
}
export interface NavigationRequest { address: string; tab: "auto"; linkPath?: string; source?: boolean }
export interface DetailActions {
  navigate: (request: NavigationRequest) => void;
  back: () => void;
  openBrowser: (address: string) => void;
  export: (spec: ViewSpec, selection: Selection) => void;
  reportError: (error: unknown) => void;
}
export interface DetailPanelProps {
  selection: DetailSelection;
  actions: DetailActions;
  rendering: boolean;
  htmlStored: boolean;
  storeUncrawlable: boolean;
  positions: readonly string[];
  /** Der Crawl hat Regeln „Nicht verfolgen“ (INTEG-085): Spalte `Position Rule` und Filteroption. */
  positionRules?: boolean;
  listMode: boolean;
}
export interface DetailPlugin { id: DetailTabId; Component: FC<DetailPanelProps> }
