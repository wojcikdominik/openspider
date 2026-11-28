import type { ComponentType } from "react";

/** Optional main-window regions; absent registrations retain the scaffold defaults. */
export const mainRegions: { tabs?: ComponentType; table?: ComponentType; detail?: ComponentType } = {};

export function registerMainRegions(regions: Partial<typeof mainRegions>): void {
  Object.assign(mainRegions, regions);
}

// M4-N01 C10 (08 AI-076, Nachtrag 28.11.2026, K4-39): tab-own panels in the table region. A feature registers a component for
// its tab; the upper table shows it next to the grid while that tab is active. No own React root per feature.
const tabPanels = new Map<string, ComponentType>();
const tabPanelListeners = new Set<() => void>();
let tabPanelVersion = 0;

/** Registers `Component` as the panel of tab `tabId`; returns the unregistration. */
export function registerTabPanel(tabId: string, Component: ComponentType): () => void {
  tabPanels.set(tabId, Component);
  tabPanelVersion++;
  tabPanelListeners.forEach((listener) => listener());
  return () => {
    if (tabPanels.get(tabId) !== Component) return;
    tabPanels.delete(tabId);
    tabPanelVersion++;
    tabPanelListeners.forEach((listener) => listener());
  };
}

/** Registered panel of `tabId`, if any. */
export function tabPanel(tabId: string): ComponentType | undefined {
  return tabPanels.get(tabId);
}

/** Subscription for `useSyncExternalStore`: the version changes with every (un)registration. */
export const tabPanelStore = {
  subscribe(listener: () => void): () => void {
    tabPanelListeners.add(listener);
    return () => tabPanelListeners.delete(listener);
  },
  version: (): number => tabPanelVersion,
};
