import { create } from "zustand";
import type { ScopeArgs } from "../../../ipc/gen/ScopeArgs";
import type { ViewSpec } from "../../../ipc/gen/ViewSpec";

export interface TableNavigation {
  spec: Extract<ViewSpec, { kind: "tab" }>;
  scrollToTop: true;
  focus: boolean;
  revision: number;
}

/**
 * UI-060 (Nachtrag 11.12.2026): a navigation target takes effect exactly once. The table may be unmounted meanwhile (view
 * „Übersicht“); a table mounted later must not apply a target an earlier table already applied, so the mark lives here
 * and not in the component. Targets are compared by identity: every `navigate` creates a new one.
 */
const appliedTargets = new WeakSet<TableNavigation>();

/** Claims `target` for the table: `true` the first time (apply it), `false` once it has been applied. */
export function claimNavigation(target: TableNavigation): boolean {
  if (appliedTargets.has(target)) return false;
  appliedTargets.add(target);
  return true;
}

/** Shared navigation contract: the table consumes this snapshot, including navigation before it mounts. */
export const useSidebarNavigation = create<{
  scope: ScopeArgs;
  target: TableNavigation | null;
  setScope(scope: ScopeArgs): void;
  navigate(tab: string, filter: string, focus?: boolean): void;
}>((set, get) => ({
  scope: {},
  target: null,
  setScope(scope) {
    const target = get().target;
    set({ scope });
    if (target) get().navigate(target.spec.tab, target.spec.filter);
  },
  navigate(tab, filter, focus = false) {
    const target: TableNavigation = {
      spec: { kind: "tab", tab, filter, sort: [], ...get().scope },
      scrollToTop: true,
      focus,
      revision: (get().target?.revision ?? 0) + 1,
    };
    set({ target });
    document.dispatchEvent(new CustomEvent("os:table-navigate", { detail: target }));
    const host = document.querySelector<HTMLElement>('[data-region="table"]');
    host?.scrollTo?.({ top: 0 });
    if (focus && host) {
      const focusable = host.querySelector<HTMLElement>('[role="grid"],button,[tabindex]') ?? host;
      if (focusable === host && !host.hasAttribute("tabindex")) host.tabIndex = -1;
      focusable.focus();
    }
  },
}));
