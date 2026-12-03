// fix ai-tabs-startup (08 AI-070, K4-105; 05 UI-004 [M4]): Der Eintrag „KI → Vorschläge für markierte URLs erzeugen…“ erscheint,
// sobald der Schalter „KI“ an ist; die Tab-Leiste lädt den Katalog mit den KI-Tabs danach (`useAiTabsSync`). Wird der Eintrag in
// dieser Lücke ausgelöst, wartet er auf den neuesten Katalog, statt ins Leere zu wählen (E2E v01c-start, CI int/w6m-1202).
// Fixture: MockCore mit `catalog.tabs` in der Form des Kerns (os-app `commands::catalog`, `ai_preview::visible_tabs`).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createClient, setClient } from "../../../ipc/client";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { TabInfo } from "../../../ipc/gen/TabInfo";
import { MockCore } from "../../../ipc/transport/mock";
import { usePrefs } from "../../../state/prefs";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { flushUiState } from "../../../state/uistate";
import { useDetailSelection } from "../../detail/frame/selection";
import { setAiPreview } from "../preview";
import { suggestContextEntries } from "./menu";
import { SUGGESTIONS_TAB } from "./model";
import { closeSuggestStart, useSuggestStart } from "./start";

const tab = (id: string, defaultOrder: number) => ({ id, defaultOrder }) as unknown as TabInfo;
const WITHOUT_AI = [tab("Internal", 0), tab("Page Titles", 1), tab("Meta Description", 2)];
const WITH_AI = [...WITHOUT_AI, tab(SUGGESTIONS_TAB, 3)];

let core: MockCore;
let catalog: TabInfo[];

beforeEach(async () => {
  core = new MockCore();
  catalog = WITH_AI;
  core.handlers.set("catalog.tabs", () => structuredClone(catalog));
  setClient(createClient(core.transport("main")));
  await setAiPreview(true);
  useSession.setState({ ops: {}, crawl: { crawlId: "c1", phase: "completed", owner: { kind: "app", pid: 1, live: true, controllable: true } } as CrawlStatus });
  // Stand kurz nach dem Einschalten: Schalter an, die Tab-Leiste zeigt noch den Katalog von vorher (ohne KI-Tabs).
  useTabs.setState({ catalog: WITHOUT_AI, order: WITHOUT_AI.map((t) => t.id), hidden: [], active: "Page Titles", groupActive: {}, view: "tabs", loaded: true, error: null });
  useDetailSelection.setState({ selection: { urlIds: [1, 2, 3, 4, 5, 6, 7] } });
});

afterEach(async () => {
  closeSuggestStart();
  await flushUiState();
  setClient(null);
  useSession.setState({ ops: {}, crawl: null });
  usePrefs.setState({ dto: null });
});

describe("Kontextmenü, während der Katalog den Tab „AI Suggestions“ nachlädt", () => {
  // spec: AI-070 [M4]
  // spec: UI-004 [M4]
  it("wechselt nach dem Laden in den Tab und öffnet den Dialog mit den markierten URLs", async () => {
    const entry = suggestContextEntries()[0]!;
    expect(entry.isDisabled).toBe(false);
    entry.onAction!();
    await vi.waitFor(() => expect(useTabs.getState().active).toBe(SUGGESTIONS_TAB));
    await vi.waitFor(() => expect(useSuggestStart.getState().open).toBe(true));
    expect(useSuggestStart.getState().preset).toEqual({ scope: "selected", urlIds: [1, 2, 3, 4, 5, 6, 7] });
    expect(core.calls.filter((c) => c.cmd === "catalog.tabs")).toHaveLength(1);
  });

  // spec: AI-070 [M4]
  it("kennt auch der neueste Katalog den Tab nicht (Schalter inzwischen aus), bleibt der Tab, wie er ist", async () => {
    catalog = WITHOUT_AI;
    suggestContextEntries()[0]!.onAction!();
    await vi.waitFor(() => expect(useSuggestStart.getState().open).toBe(true));
    expect(core.calls.filter((c) => c.cmd === "catalog.tabs")).toHaveLength(1);
    expect(useTabs.getState().active).toBe("Page Titles");
  });

  // spec: AI-070 [M4]
  it("ist der Tab schon im Katalog, wechselt der Eintrag sofort, ohne den Katalog neu zu laden", async () => {
    useTabs.setState({ catalog: WITH_AI, order: WITH_AI.map((t) => t.id) });
    suggestContextEntries()[0]!.onAction!();
    expect(useTabs.getState().active).toBe(SUGGESTIONS_TAB);
    await vi.waitFor(() => expect(useSuggestStart.getState().open).toBe(true));
    expect(core.calls.some((c) => c.cmd === "catalog.tabs")).toBe(false);
  });
});
