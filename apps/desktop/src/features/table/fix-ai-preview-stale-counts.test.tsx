// fix ai-preview-stale: the switch „KI (Vorschau)“ changes neither the crawl nor the counts version of the core; the upper
// table must still fetch the filter counts again once the catalog lists the AI tabs, otherwise the total stays „–“
// (`Showing: 7 of –` in e2e/ai-suggestions). Fixture: table contract core (`fixtures/core.ts`) plus the AI Suggestions
// catalog entry and its counts (`fixtures/ai-preview-stale.json`); the fixture core answers by the switch state.
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { DataGridProps } from "../../grid/DataGrid";
import { createClient, setClient } from "../../ipc/client";
import type { TabInfo } from "../../ipc/gen/TabInfo";
import type { ViewOpenArgs } from "../../ipc/gen/ViewOpenArgs";
import type { RowsArgs } from "../../ipc/gen/RowsArgs";
import { useTabs } from "../../state/tabs";
import { useColumns } from "../../state/columns";
import { useSession } from "../../state/session";
import { setLanguage } from "../../i18n";
import { flushUiState } from "../../state/uistate";
import { UpperTable } from "./UpperTable";
import { fixtureColumns, fixtureTabs, tableFixture } from "./fixtures/core";
import ai from "./fixtures/ai-preview-stale.json";

const capture = vi.hoisted(() => ({ grid: undefined as DataGridProps | undefined }));
vi.mock("../../grid/DataGrid", async original => {
  const lib = await original<typeof import("../../grid/DataGrid")>();
  return { ...lib, DataGrid: (props: DataGridProps) => { capture.grid = props; return <div data-testid="grid" />; } };
});

const AI_TAB = ai.aiTab as TabInfo;
let fx: ReturnType<typeof tableFixture>;
let preview = false;
const countCalls = () => fx.core.calls.filter(c => c.cmd === "catalog.filterCounts").length;

beforeEach(async () => {
  preview = false;
  fx = tableFixture();
  const plainTabs = fx.core.handlers.get("catalog.tabs")!;
  const plainCounts = fx.core.handlers.get("catalog.filterCounts")!;
  const plainOpen = fx.core.handlers.get("view.open")!;
  const plainRows = fx.core.handlers.get("view.rows")!;
  const aiViews = new Map<string, number>();
  // Like the core (`catalog.tabs`, `catalog.filterCounts`): AI tab and AI filter counts only while the switch is on.
  fx.core.handlers.set("catalog.tabs", async (args, ctx) => preview ? [...(await plainTabs(args, ctx) as TabInfo[]), AI_TAB] : plainTabs(args, ctx));
  fx.core.handlers.set("catalog.filterCounts", async (args, ctx) => {
    const counts = await plainCounts(args, ctx) as { version: number; filters: unknown[] };
    if (!preview) return counts;
    const rows = AI_TAB.filters.map(filter => ({ tab: AI_TAB.id, filter: { ...filter, count: ai.aiCounts[filter.id as keyof typeof ai.aiCounts] } }));
    return { ...counts, filters: [...counts.filters, ...rows] };
  });
  fx.core.handlers.set("view.open", (args, ctx) => {
    const { spec } = args as ViewOpenArgs;
    if (spec.kind !== "tab" || spec.tab !== AI_TAB.id) return plainOpen(args, ctx);
    const viewId = `ai-${aiViews.size + 1}`; const total = ai.aiCounts[spec.filter as keyof typeof ai.aiCounts];
    aiViews.set(viewId, total);
    return { viewId, version: 1, total, state: "ready", columns: fixtureColumns };
  });
  fx.core.handlers.set("view.rows", (args, ctx) => {
    const a = args as RowsArgs; const total = aiViews.get(a.viewId);
    if (total === undefined) return plainRows(args, ctx);
    const keys = Array.from({ length: Math.max(0, Math.min(a.limit, total - a.offset)) }, (_, i) => a.offset + i + 1);
    return { viewId: a.viewId, version: a.version, offset: a.offset, columns: a.columns, rowKeys: keys,
      cells: keys.map(id => a.columns.map(c => c === "Row" ? id : c === "Address" ? `http://ai.test/${id}` : null)) };
  });
  setClient(createClient(fx.core.transport()));
  useTabs.setState({ catalog: [], order: [], hidden: [], active: "Internal", queries: {}, loaded: false, focusId: undefined, focusRequest: 0, error: null, view: "tabs", groupActive: {} });
  useColumns.setState({ metadata: {}, byTab: {} });
  useSession.setState({ seq: -1, views: {}, ops: {}, crawl: null });
  capture.grid = undefined;
  await setLanguage("en");
  await useTabs.getState().load();
});
afterEach(async () => { await flushUiState(); cleanup(); setClient(null); vi.restoreAllMocks(); });

// spec: UI-004 [M4]
// spec: AI-070 [M4]
it("fetches the filter counts again after the switch adds the AI tab, so the total of a filter reads 7 of 12", async () => {
  render(<UpperTable />);
  await waitFor(() => expect(capture.grid?.source.rowKey(0)).toBe(1));
  await waitFor(() => expect(countCalls()).toBeGreaterThan(0));
  const before = countCalls();
  // Counts without AI filters; the switch is turned on in the core, then the tab bar reloads the catalog.
  preview = true;
  await act(async () => { await useTabs.getState().load(); });
  expect(useTabs.getState().catalog.map(t => t.id)).toContain(AI_TAB.id);
  await waitFor(() => expect(countCalls()).toBeGreaterThan(before));
  act(() => useTabs.getState().select(AI_TAB.id, "Titles"));
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Showing: 7 of 12"));
  expect(screen.getByRole("status")).not.toHaveTextContent("–");
});

// spec: UI-004 [M4]
it("does not fetch the counts again for a catalog reload that leaves the AI tabs unchanged", async () => {
  render(<UpperTable />);
  await waitFor(() => expect(capture.grid?.source.rowKey(0)).toBe(1));
  await waitFor(() => expect(countCalls()).toBeGreaterThan(0));
  await act(async () => { await capture.grid!.source.settled(); });
  const before = countCalls();
  await act(async () => { await useTabs.getState().load(); });
  await act(async () => { await capture.grid!.source.settled(); });
  expect(countCalls()).toBe(before);
});
