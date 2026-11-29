// acceptance: independent – fix ai-preview-stale, Tab-Leiste und Schalter „KI (Vorschau)“.
// Soll aus der Spec: UI-004 (KI-Tabs AI, AI Decisions, AI Suggestions, AI Search ab [M4]); Schalter aus = keine KI-Oberfläche
// (06 OUT-203, 10 AGENT-030, settings.schema `aiApp.previewEnabled`). Erwartung des Auftrags: Umschalten wirkt ohne Neustart,
// auch bei schon geöffnetem Crawl, in beiden Richtungen; am Ende entspricht die Tab-Leiste dem aktuellen Schalterstand.
import { act, cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createClient, setClient } from "../../ipc/client";
import { MockCore } from "../../ipc/transport/mock";
import { useTabs } from "../../state/tabs";
import { usePrefs } from "../../state/prefs";
import { flushUiState } from "../../state/uistate";
import { useAiTabsSync } from "./tabs";
import { AI_TAB_IDS, switchableCore } from "./fixtures/acceptance-fix-ai-preview-stale/core";

function Sync() {
  useAiTabsSync();
  return null;
}

let core: MockCore;
let fx: ReturnType<typeof switchableCore>;
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); });
const catalogIds = () => useTabs.getState().catalog.map(t => t.id);
const hasAll = (ids: readonly string[]) => AI_TAB_IDS.every(id => ids.includes(id));
const hasNone = (ids: readonly string[]) => AI_TAB_IDS.every(id => !ids.includes(id));

beforeEach(() => {
  core = new MockCore();
  fx = switchableCore(core);
  setClient(createClient(core.transport()));
  usePrefs.setState({ dto: structuredClone(core.settings) });
  fx.setSwitch(false);
  useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, error: null, view: "tabs", groupActive: {} });
});
afterEach(async () => {
  fx.state.hold = false;
  for (const h of fx.state.held.splice(0)) h.release();
  await flushUiState().catch(() => undefined);
  cleanup();
  setClient(null);
});

/** Wartet, bis eine `catalog.tabs`-Anfrage mit diesem Schalterstand zurückgehalten wird. */
async function heldWith(on: boolean) {
  await waitFor(() => expect(fx.state.held.some(h => h.on === on)).toBe(true));
}
/** Liefert zuerst alle Antworten mit Schalterstand `first`, danach die übrigen (die ältere Antwort trifft zuletzt ein). */
async function releaseNewerFirst(first: boolean) {
  fx.state.hold = false;
  const held = fx.state.held.splice(0);
  for (const h of held.filter(h => h.on === first)) h.release();
  await settle();
  for (const h of held.filter(h => h.on !== first)) h.release();
  await settle();
}

describe("Schalter „KI (Vorschau)“ bei geöffneter Tab-Leiste", () => {
  // spec: UI-004 [M4]
  // acceptance: independent
  it("Einschalten: eine vor dem Schalter gestartete, zuletzt eintreffende Ladung entfernt die KI-Tabs nicht wieder", async () => {
    await act(async () => { await useTabs.getState().load(); });
    expect(useTabs.getState().loaded).toBe(true);
    expect(hasNone(catalogIds())).toBe(true);
    render(<Sync />);
    await settle();
    // Eine Ladung aus anderem Anlass (z. B. neue Crawl-ID) startet noch mit ausgeschaltetem Schalter; ihre Antwort hängt.
    fx.state.hold = true;
    let stale!: Promise<void>;
    act(() => { stale = useTabs.getState().load(); });
    await heldWith(false);
    act(() => fx.setSwitch(true));
    await heldWith(true);
    await releaseNewerFirst(true);
    await act(async () => { await stale; });
    await settle();
    expect(catalogIds()).toEqual(expect.arrayContaining(AI_TAB_IDS));
    expect(hasAll(useTabs.getState().order)).toBe(true);
    expect(useTabs.getState().hidden.filter(id => AI_TAB_IDS.includes(id))).toEqual([]);
    // Ein KI-Tab ist wählbar.
    act(() => useTabs.getState().select("AI Suggestions"));
    expect(useTabs.getState().active).toBe("AI Suggestions");
  });

  // spec: UI-004 [M4]
  // acceptance: independent
  it("Ausschalten: eine vor dem Schalter gestartete, zuletzt eintreffende Ladung bringt die KI-Tabs nicht zurück", async () => {
    act(() => fx.setSwitch(true));
    await act(async () => { await useTabs.getState().load(); });
    expect(hasAll(catalogIds())).toBe(true);
    act(() => useTabs.getState().select("AI Suggestions"));
    render(<Sync />);
    await settle();
    expect(useTabs.getState().active).toBe("AI Suggestions");
    fx.state.hold = true;
    let stale!: Promise<void>;
    act(() => { stale = useTabs.getState().load(); });
    await heldWith(true);
    act(() => fx.setSwitch(false));
    await heldWith(false);
    await releaseNewerFirst(false);
    await act(async () => { await stale; });
    await settle();
    const s = useTabs.getState();
    expect(hasNone(s.catalog.map(t => t.id))).toBe(true);
    expect(hasNone(s.order)).toBe(true);
    expect(hasNone(s.hidden)).toBe(true);
    expect(AI_TAB_IDS).not.toContain(s.active);
    expect(s.catalog.map(t => t.id)).toContain(s.active);
  });

  // spec: UI-004 [M4]
  // acceptance: independent
  it("Schalter wechselt, bevor die Tab-Leiste zum ersten Mal geladen ist: danach erscheinen die KI-Tabs ohne Neustart", async () => {
    render(<Sync />);
    fx.state.hold = true;
    let first!: Promise<void>;
    act(() => { first = useTabs.getState().load(); });
    await heldWith(false);
    expect(useTabs.getState().loaded).toBe(false);
    act(() => fx.setSwitch(true));
    await releaseNewerFirst(true);
    await act(async () => { await first; });
    await waitFor(() => expect(catalogIds()).toEqual(expect.arrayContaining(AI_TAB_IDS)));
    expect(hasAll(useTabs.getState().order)).toBe(true);
  });
});
