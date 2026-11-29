// acceptance: independent – fix ai-preview-stale, Zählanzeige eines KI-Tabs nach dem Einschalten von „KI (Vorschau)“.
// Soll aus der Spec: UI-014 („Angezeigt: N von M“, M = Gesamtzahl des Filters „All“ des Tabs; en „Showing: N of M“),
// UI-004 [M4] / AI-070 (KI-Tabs mit eigenen Filtern). Erwartung des Auftrags: nach dem Einschalten bei geöffnetem Crawl zeigt
// ein KI-Tab eine vollständige Zählanzeige mit Gesamtzahl, ohne dass etwas anderes die Zähler neu laden muss.
// Daten: fixtures/acceptance-fix-ai-preview-stale/core.json (Zähler je Tab und Filter, erwartete Anzeige).
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { DataGridProps } from "../../grid/DataGrid";
import { createClient, setClient } from "../../ipc/client";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import { useTabs } from "../../state/tabs";
import { useColumns } from "../../state/columns";
import { usePrefs } from "../../state/prefs";
import { useSession } from "../../state/session";
import { setLanguage } from "../../i18n";
import { flushUiState } from "../../state/uistate";
import fixtureTick from "../../ipc/__fixtures__/Tick.json";
import { useAiTabsSync } from "../ai/tabs";
import { AI_TAB_IDS, catalogFor, fixture, switchableCore } from "../ai/fixtures/acceptance-fix-ai-preview-stale/core";
import { UpperTable } from "./UpperTable";
import { tableFixture } from "./fixtures/core";

const capture = vi.hoisted(() => ({ grid: undefined as DataGridProps | undefined }));
vi.mock("../../grid/DataGrid", async original => {
  const lib = await original<typeof import("../../grid/DataGrid")>();
  return { ...lib, DataGrid: (props: DataGridProps) => { capture.grid = props; return <div data-testid="grid" />; } };
});

function Sync() {
  useAiTabsSync();
  return null;
}

let fx: ReturnType<typeof tableFixture>;
let sw: ReturnType<typeof switchableCore>;
beforeEach(async () => {
  fx = tableFixture();
  sw = switchableCore(fx.core);
  setClient(createClient(fx.core.transport()));
  usePrefs.setState({ dto: structuredClone(fx.core.settings) });
  sw.setSwitch(false);
  const plain = catalogFor(false);
  useTabs.setState({ catalog: plain, order: plain.map(t => t.id), active: "Internal", hidden: [], queries: {}, loaded: true, focusId: undefined, focusRequest: 0, error: null, view: "tabs", groupActive: {} });
  useColumns.setState({ metadata: {}, byTab: {} });
  // Ein abgeschlossener Crawl ist geöffnet.
  useSession.setState({ seq: -1, views: {}, ops: {}, crawl: { ...(fixtureTick.crawl as CrawlStatus), phase: "completed", activeThreads: 0 } });
  capture.grid = undefined;
  await setLanguage("en");
});
afterEach(async () => { await flushUiState().catch(() => undefined); cleanup(); setClient(null); vi.restoreAllMocks(); });

// spec: AI-070 [M4]
// spec: UI-014
// acceptance: independent
it("nach dem Einschalten bei geöffnetem Crawl zeigt ein KI-Tab (Filter „Errors“) „Showing: N of M“ mit Gesamtzahl, nicht mit Platzhalter", async () => {
  render(<><Sync /><UpperTable /></>);
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Showing: 3 of 3"));
  expect(fx.core.calls.some(c => c.cmd === "catalog.filterCounts")).toBe(true);

  act(() => sw.setSwitch(true));
  await waitFor(() => expect(useTabs.getState().catalog.map(t => t.id)).toEqual(expect.arrayContaining(AI_TAB_IDS)));
  // Filter „Errors“ des Tabs „AI“ (AI-020): M kommt aus dem Filter „All“ desselben Tabs (UI-014), nicht aus den Zeilen der Ansicht.
  act(() => useTabs.getState().select(fixture.expected.aiTabShownAfterSwitch, fixture.expected.aiFilterShownAfterSwitch));
  expect(useTabs.getState().active).toBe(fixture.expected.aiTabShownAfterSwitch);
  expect(useTabs.getState().queries[fixture.expected.aiTabShownAfterSwitch]?.filter).toBe(fixture.expected.aiFilterShownAfterSwitch);
  // Kein Tick, kein Crawl- oder Segmentwechsel: die Anzeige muss allein nach dem Einschalten vollständig sein.
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent(fixture.expected.counter));
  expect(screen.getByRole("status").textContent).not.toMatch(/–/);
});
