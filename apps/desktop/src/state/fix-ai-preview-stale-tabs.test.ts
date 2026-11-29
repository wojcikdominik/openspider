// fix ai-preview-stale: overlapping `useTabs.load()` (TopTabs after a new crawl id, the AI tab sync after the switch
// „KI (Vorschau)“). Only the most recently started load may apply its catalog, also when its answer arrives first.
// Fixture: table contract catalog (`features/table/fixtures/u10-contract.json`) plus the AI Suggestions entry
// (`features/table/fixtures/ai-preview-stale.json`).
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createClient, setClient } from "../ipc/client";
import { catalog } from "../ipc/catalog";
import type { TabInfo } from "../ipc/gen/TabInfo";
import { fixtureTabs, tableFixture } from "../features/table/fixtures/core";
import ai from "../features/table/fixtures/ai-preview-stale.json";
import { flushUiState } from "./uistate";
import { useTabs } from "./tabs";

const withAi = [...fixtureTabs, ai.aiTab as TabInfo];
function deferred() {
  let resolve!: (tabs: TabInfo[]) => void;
  const promise = new Promise<TabInfo[]>(r => { resolve = r; });
  return { promise, resolve };
}

beforeEach(() => {
  setClient(createClient(tableFixture().core.transport()));
  useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, focusId: undefined, focusRequest: 0, error: null, view: "tabs", groupActive: {} });
});
afterEach(async () => { await flushUiState(); vi.restoreAllMocks(); setClient(null); });

// spec: UI-004 [M4]
// spec: AI-070 [M4]
it("keeps the catalog of the most recently started load when an older load answers last", async () => {
  await useTabs.getState().load();
  const older = deferred(); const newer = deferred();
  const tabs = vi.spyOn(catalog, "tabs").mockImplementationOnce(() => older.promise).mockImplementationOnce(() => newer.promise);
  // Older load: requested before the switch (no AI tabs). Newer load: requested after it (with AI Suggestions).
  const first = useTabs.getState().load();
  const second = useTabs.getState().load();
  await vi.waitFor(() => expect(tabs).toHaveBeenCalledTimes(2));
  newer.resolve(withAi);
  await second;
  expect(useTabs.getState().catalog.map(t => t.id)).toContain("AI Suggestions");
  older.resolve(fixtureTabs);
  await first;
  const state = useTabs.getState();
  expect(state.catalog.map(t => t.id)).toEqual(withAi.map(t => t.id));
  expect(state.order).toContain("AI Suggestions");
  expect(state.error).toBeNull();
});

// spec: UI-004 [M4]
it("a superseded load resolves only after the newest load has applied its catalog", async () => {
  await useTabs.getState().load();
  const older = deferred(); const newer = deferred();
  vi.spyOn(catalog, "tabs").mockImplementationOnce(() => older.promise).mockImplementationOnce(() => newer.promise);
  const first = useTabs.getState().load();
  const second = useTabs.getState().load();
  let firstDone = false;
  void first.then(() => { firstDone = true; });
  older.resolve(fixtureTabs);
  await Promise.resolve(); await Promise.resolve();
  expect(firstDone).toBe(false);
  newer.resolve(withAi);
  await first;
  expect(useTabs.getState().catalog.map(t => t.id)).toContain("AI Suggestions");
  await second;
});
