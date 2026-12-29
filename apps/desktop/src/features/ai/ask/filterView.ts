// „Als Filteransicht öffnen“ (AI-103): Die Adressen des Ergebnisses werden als Suchregel des passenden Tabs gesetzt;
// „Filter aufheben“ stellt Ansicht, Tab, Filter, Suche und Segment von vorher her.
import { create } from "zustand";
import type { RuleNode } from "../../../ipc/gen/RuleNode";
import type { SegmentFilter } from "../../../ipc/gen/SegmentFilter";
import { defaultQuery, useTabs, type TabQuery } from "../../../state/tabs";
import { useSegments } from "../../table-advanced/stores";

interface Before { view: "tabs" | "overview"; active: string; query: TabQuery; segment: SegmentFilter | null }
interface Open { tab: string; tree: RuleNode; before: Before }

export const useAskFilter = create<{ open: Open | null }>(() => ({ open: null }));

const holds = (o: Open) => useTabs.getState().queries[o.tab]?.rules?.tree === o.tree;

export async function openFilterView(tab: string, tree: RuleNode, label: string): Promise<void> {
  // Eine schon offene Filteransicht wird ersetzt, nicht gestapelt.
  clearFilterView();
  const tabs = useTabs.getState();
  if (tabs.hidden.includes(tab)) await tabs.show(tab, true);
  const before: Before = { view: tabs.view, active: tabs.active, query: tabs.queries[tab] ?? defaultQuery(), segment: useSegments.getState().filter };
  useSegments.getState().setFilter(null);
  tabs.select(tab, "All");
  useTabs.getState().query({ search: "", rules: { tree, caseSensitive: true, text: label } });
  useAskFilter.setState({ open: { tab, tree, before } });
}

/** Stellt die vorherige Ansicht her; hat der Nutzer die Suche inzwischen ersetzt, gilt seine. */
export function clearFilterView(): void {
  const open = useAskFilter.getState().open;
  if (!open) return;
  useAskFilter.setState({ open: null });
  if (!holds(open)) return;
  const { before, tab } = open;
  useTabs.setState((s) => ({ queries: { ...s.queries, [tab]: before.query } }));
  useSegments.getState().setFilter(before.segment);
  if (before.view === "overview") useTabs.getState().showOverview();
  else useTabs.getState().select(before.active);
}

/** Der Hinweis verschwindet, sobald die Suche der Filteransicht nicht mehr gilt. */
export function watchFilterView(): () => void {
  return useTabs.subscribe(() => {
    const open = useAskFilter.getState().open;
    if (open && !holds(open)) useAskFilter.setState({ open: null });
  });
}
