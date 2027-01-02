import { create } from "zustand";
import { view } from "../../ipc/view";
import { SelectionModel } from "../../state/selection";
/** Read-only integration point for detail panes and sidebars; the upper table publishes URL ids. */
export const useTableSelection = create<{ selection: SelectionModel; viewId?: string; version?: number }>(() => ({ selection: SelectionModel.empty() }));
const PAGE = 200;
/**
 * URL ids of a select-all in the upper table (UI-012), read from the core in pages; `null` for a selection of explicit
 * ids. The detail selection holds only the focus row in that case. Call it before a tab switch closes the view.
 */
export function allSelectedIds(): Promise<number[]> | null {
  const { selection: { value }, viewId, version } = useTableSelection.getState();
  if (value.kind !== "all") return null;
  return (async () => {
    if (value.viewId !== viewId || value.version !== version) return [];
    const except = new Set(value.except);
    const ids: number[] = [];
    for (let offset = 0; ; offset += PAGE) {
      const rows = await view.rows({ viewId: value.viewId, version: value.version, offset, limit: PAGE, columns: [] });
      if (rows.version !== value.version) return [];
      for (const id of rows.rowKeys) if (!except.has(id)) ids.push(id);
      if (rows.rowKeys.length < PAGE) return ids;
    }
  })();
}
