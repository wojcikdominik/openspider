// fix ai-preview-stale: the switch „KI (Vorschau)“ turns on while the tab bar's first load is still in flight; that load
// answers with the catalog from before the switch. The AI tab sync checks again once the tab bar has loaded.
// Fixture: table contract core (`features/table/fixtures/core.ts`) plus the AI Suggestions catalog entry
// (`features/table/fixtures/ai-preview-stale.json`).
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, render, waitFor } from "@testing-library/react";
import { createClient, setClient } from "../../ipc/client";
import { catalog } from "../../ipc/catalog";
import type { AppSettingsDto } from "../../ipc/gen/AppSettingsDto";
import type { TabInfo } from "../../ipc/gen/TabInfo";
import { usePrefs } from "../../state/prefs";
import { useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { fixtureTabs, tableFixture } from "../table/fixtures/core";
import ai from "../table/fixtures/ai-preview-stale.json";
import { useAiTabsSync } from "./tabs";

function Sync() {
  useAiTabsSync();
  return null;
}
const prefs = (on: boolean) => ({ aiApp: { previewEnabled: on } }) as unknown as AppSettingsDto;
let savedDto: AppSettingsDto | null = null;

beforeEach(() => {
  savedDto = usePrefs.getState().dto;
  setClient(createClient(tableFixture().core.transport()));
  useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, error: null, view: "tabs", groupActive: {} });
  usePrefs.setState({ dto: prefs(false) });
});
afterEach(async () => {
  await flushUiState(); cleanup(); vi.restoreAllMocks(); setClient(null);
  usePrefs.setState({ dto: savedDto });
});

// spec: UI-004 [M4]
// spec: AI-070 [M4]
it("loads the catalog again when the first load finished with the catalog from before the switch", async () => {
  let release!: (tabs: TabInfo[]) => void;
  const tabs = vi.spyOn(catalog, "tabs")
    .mockImplementationOnce(() => new Promise<TabInfo[]>(r => { release = r; }))
    .mockResolvedValue([...fixtureTabs, ai.aiTab as TabInfo]);
  render(<Sync />);
  const first = useTabs.getState().load();
  await waitFor(() => expect(tabs).toHaveBeenCalledTimes(1));
  // The switch turns on while the first load is in flight: the tab bar has not loaded yet, so the sync cannot load.
  act(() => usePrefs.setState({ dto: prefs(true) }));
  await act(async () => { release(fixtureTabs); await first; });
  await waitFor(() => expect(useTabs.getState().catalog.map(t => t.id)).toContain("AI Suggestions"));
  expect(tabs).toHaveBeenCalledTimes(2);
});
