// Fix-Paket 1.1.1, Nachträge 11.12.2026 (Tester-Rückmeldung): ruhige Filterleiste (UI-006) und „ein Navigationsziel wirkt
// genau einmal“ (UI-060), gegen die Vertrags-Fixture der Tabelle (u10-contract) und die Overview-Fixture der Seitenleiste.
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { DataGridProps } from "../../grid/DataGrid";
import { Providers, createQueryClient } from "../../app/Providers";
import { createClient, setClient } from "../../ipc/client";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { FilterCounts } from "../../ipc/gen/FilterCounts";
import type { OverviewDto } from "../../ipc/gen/OverviewDto";
import type { TabInfo } from "../../ipc/gen/TabInfo";
import tick from "../../ipc/__fixtures__/Tick.json";
import overviewFixture from "../../../e2e/sidebar/sidebar-dto.json";
import { setLanguage } from "../../i18n";
import { useColumns } from "../../state/columns";
import { useSession } from "../../state/session";
import { useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { useSegments } from "../table-advanced/stores";
import { useSidebarNavigation } from "../sidebar/frame/state";
import { navigateToTable } from "../sidebar/site-structure/navigate";
import { UpperTable } from "./UpperTable";
import { fixtureTabs, tableFixture } from "./fixtures/core";

const capture = vi.hoisted(() => ({ grid: undefined as DataGridProps | undefined }));
vi.mock("../../grid/DataGrid", async original => {
  const lib = await original<typeof import("../../grid/DataGrid")>();
  return { ...lib, DataGrid: (props: DataGridProps) => { capture.grid = props; return <div data-testid="grid" />; } };
});

const crawl = { ...(tick.crawl as CrawlStatus), phase: "paused" } as CrawlStatus;
// The core's tab catalog carries no counts; they come from the table's count answer (catalog.filterCounts).
const uncounted: TabInfo[] = fixtureTabs.map(tab => ({ ...tab, filters: tab.filters.map(f => ({ ...f, count: null })) }));
/** The shared count of the sidebar (UI-061) for the fixture: Overview fixture summary, filters of the table fixture. */
const overview = (): OverviewDto => ({
  ...(overviewFixture.overview as unknown as OverviewDto),
  tabs: fixtureTabs.map(tab => ({ tab: tab.id, filters: tab.filters.map(f => ({ ...f })) })),
});

let fx: ReturnType<typeof tableFixture>;
let release: () => void;
let held: Promise<void>;
beforeEach(async () => {
  fx = tableFixture(); setClient(createClient(fx.core.transport()));
  held = new Promise(resolve => { release = resolve; });
  const counts = fx.core.handlers.get("catalog.filterCounts")!;
  // The table's count answer arrives late (held until the test releases it).
  fx.core.handlers.set("catalog.filterCounts", async (args, ctx) => { await held; return counts(args, ctx) as FilterCounts; });
  useTabs.setState({ catalog: uncounted, order: uncounted.map(t => t.id), active: "Internal", hidden: [], queries: {}, loaded: true, focusId: undefined, focusRequest: 0, error: null, view: "tabs", groupActive: {} });
  useColumns.setState({ metadata: {}, byTab: {} });
  useSession.setState({ ops: {}, crawl });
  useSegments.setState({ filter: null });
  useSidebarNavigation.setState({ scope: {}, target: null });
  capture.grid = undefined;
  await setLanguage("en");
});
afterEach(async () => { release(); await flushUiState(); cleanup(); setClient(null); useSession.setState({ crawl: null }); vi.restoreAllMocks(); });

const activeChip = () => document.querySelector<HTMLButtonElement>('.u34-chips button[aria-pressed="true"]');

// spec: UI-006 (Nachtrag 11.12.2026: ruhige Filterleiste)
it("with the shared count at hand, the active filter's chip carries its count from the first frame and keeps it when the late table answer arrives", async () => {
  const client = createQueryClient();
  client.setQueryData(["sidebar", "overview", crawl.crawlId, {}], overview());
  render(<Providers queryClient={client}><UpperTable /></Providers>);
  // First frame after mounting (tab change): the table answer is still held, the chip shows the shared count.
  expect(activeChip()).toHaveTextContent("All (3)");
  expect(screen.getByRole("button", { name: /^Client Error \(4xx\)$/i })).toBeVisible();
  release();
  await waitFor(() => expect(screen.getByRole("button", { name: /^Client Error \(4xx\) \(1\)$/i })).toBeVisible());
  expect(activeChip()).toHaveTextContent("All (3)");
});

// spec: UI-006 (Nachtrag 11.12.2026: ruhige Filterleiste, Filterwechsel)
it("a filter change before the table answer shows the shared count of the newly active filter", async () => {
  const client = createQueryClient();
  client.setQueryData(["sidebar", "overview", crawl.crawlId, {}], overview());
  render(<Providers queryClient={client}><UpperTable /></Providers>);
  act(() => useTabs.getState().query({ filter: "Client Error (4xx)" }));
  expect(activeChip()).toHaveTextContent(/^Client Error \(4xx\) \(1\)$/i);
  release();
  await waitFor(() => expect(screen.getByRole("button", { name: "All (3)" })).toBeVisible());
  expect(activeChip()).toHaveTextContent(/^Client Error \(4xx\) \(1\)$/i);
});

// spec: UI-006 (Nachtrag 11.12.2026: ohne Wert der gemeinsamen Zählung wie bisher)
it("without a value in the shared count („–“, no answer, other segment) the filter bar behaves as before", async () => {
  // No sidebar answer at all.
  const first = render(<Providers queryClient={createQueryClient()}><UpperTable /></Providers>);
  expect(activeChip()).toHaveTextContent(/^All$/);
  first.unmount();
  // The shared count has no value for the filter yet („–“).
  const pending = overview();
  pending.tabs[0]!.filters[0] = { ...pending.tabs[0]!.filters[0]!, count: null, state: { kind: "needsCrawlAnalysis" } };
  let client = createQueryClient();
  client.setQueryData(["sidebar", "overview", crawl.crawlId, {}], pending);
  const second = render(<Providers queryClient={client}><UpperTable /></Providers>);
  expect(activeChip()).toHaveTextContent(/^All$/);
  second.unmount();
  // The sidebar counts another segment than the table: its numbers do not describe the table's view.
  client = createQueryClient();
  client.setQueryData(["sidebar", "overview", crawl.crawlId, { segment: { kind: "segment", name: "Blog" } }], overview());
  useSidebarNavigation.setState({ scope: { segment: { kind: "segment", name: "Blog" } } });
  render(<Providers queryClient={client}><UpperTable /></Providers>);
  expect(activeChip()).toHaveTextContent(/^All$/);
  release();
  await waitFor(() => expect(activeChip()).toHaveTextContent("All (3)"));
});

// spec: UI-060 (Nachtrag 11.12.2026: ein Navigationsziel wirkt genau einmal)
it("a navigation target applied once is not applied again by a table mounted later; the user's group choice and the search stay", async () => {
  release();
  fx.core.handlers.set("sidebar.overview", () => overview());
  fx.core.handlers.set("sidebar.issues", () => overviewFixture.issues);
  render(<Providers><UpperTable /></Providers>);
  await screen.findByTestId("grid");
  // Click on a filter row of a „Technik“ tab (AMP) in the sidebar.
  act(() => useSidebarNavigation.getState().navigate("AMP", "Client Error (4xx)"));
  await waitFor(() => expect(useTabs.getState()).toMatchObject({ active: "AMP", queries: { AMP: { filter: "Client Error (4xx)" } } }));
  // A search entered in the target tab before leaving it.
  act(() => useTabs.getState().query({ search: "missing" }));
  // View „Übersicht“: the table is not shown (unmounted).
  act(() => useTabs.getState().showOverview());
  await waitFor(() => expect(screen.queryByTestId("grid")).toBeNull());
  // Group „URLs“ in the navigation (UI-004): the table mounts again.
  act(() => useTabs.getState().selectGroup("urls"));
  await screen.findByTestId("grid");
  await waitFor(() => expect(fx.core.calls.filter(c => c.cmd === "view.open").at(-1)?.args).toMatchObject({ spec: { tab: "Internal" } }));
  expect(useTabs.getState().active).toBe("Internal");
  expect(useTabs.getState().view).toBe("tabs");
  // Back to the target tab: the search is unchanged.
  act(() => useTabs.getState().selectGroup("technical"));
  await waitFor(() => expect(screen.getByRole("searchbox", { name: "Search Address" })).toHaveValue("missing"));
  expect(useTabs.getState().queries.AMP).toMatchObject({ filter: "Client Error (4xx)", search: "missing" });
});

// spec: UI-060 (Nachtrag 11.12.2026: ein Ziel vor dem Einhängen wirkt beim Einhängen, aber nur einmal)
it("a target requested before the table mounts is applied when it mounts, and not again after a remount", async () => {
  release();
  act(() => useSidebarNavigation.getState().navigate("External", "Client Error (4xx)"));
  const first = render(<UpperTable />);
  await waitFor(() => expect(useTabs.getState()).toMatchObject({ active: "External", queries: { External: { filter: "Client Error (4xx)" } } }));
  first.unmount();
  act(() => useTabs.getState().select("Internal", "All"));
  render(<UpperTable />);
  await screen.findByTestId("grid");
  await waitFor(() => expect(fx.core.calls.filter(c => c.cmd === "view.open").at(-1)?.args).toMatchObject({ spec: { tab: "Internal", filter: "All" } }));
  expect(useTabs.getState().active).toBe("Internal");
});

// spec: UI-060 (Ergänzung 11.12.2026: Klick bei offener Ansicht „Übersicht“ wirkt sofort)
it("with „Übersicht“ open a sidebar click shows the table at once with tab, filter and search; afterwards another group shows its own tab", async () => {
  release();
  fx.core.handlers.set("sidebar.overview", () => overview());
  fx.core.handlers.set("sidebar.issues", () => overviewFixture.issues);
  act(() => useTabs.getState().showOverview());
  render(<Providers><UpperTable /></Providers>);
  expect(screen.queryByTestId("grid")).toBeNull();
  // A click with its own search (e.g. Site Structure, diagram) on a „Technik“ tab.
  act(() => navigateToTable("AMP", "Client Error (4xx)", { kind: "simple", text: "missing" }));
  expect(useTabs.getState()).toMatchObject({ view: "tabs", active: "AMP" });
  await screen.findByTestId("grid");
  await waitFor(() => expect(fx.core.calls.filter(c => c.cmd === "view.open").at(-1)?.args).toMatchObject({ spec: { tab: "AMP", filter: "Client Error (4xx)", search: { kind: "simple", text: "missing" } } }));
  expect(screen.getByRole("searchbox", { name: "Search Address" })).toHaveValue("missing");
  // Then „Übersicht“ and another group: its tab, not the earlier click's.
  act(() => useTabs.getState().showOverview());
  await waitFor(() => expect(screen.queryByTestId("grid")).toBeNull());
  act(() => useTabs.getState().selectGroup("urls"));
  await screen.findByTestId("grid");
  await waitFor(() => expect(fx.core.calls.filter(c => c.cmd === "view.open").at(-1)?.args).toMatchObject({ spec: { tab: "Internal" } }));
  expect(useTabs.getState().active).toBe("Internal");
  // The same with a plain filter click (Overview, Issues).
  act(() => useTabs.getState().showOverview());
  await waitFor(() => expect(screen.queryByTestId("grid")).toBeNull());
  act(() => useSidebarNavigation.getState().navigate("External", "Client Error (4xx)"));
  await screen.findByTestId("grid");
  await waitFor(() => expect(fx.core.calls.filter(c => c.cmd === "view.open").at(-1)?.args).toMatchObject({ spec: { tab: "External", filter: "Client Error (4xx)" } }));
  act(() => useTabs.getState().showOverview());
  await waitFor(() => expect(screen.queryByTestId("grid")).toBeNull());
  act(() => useTabs.getState().selectGroup("technical"));
  await screen.findByTestId("grid");
  await waitFor(() => expect(fx.core.calls.filter(c => c.cmd === "view.open").at(-1)?.args).toMatchObject({ spec: { tab: "AMP" } }));
  expect(useTabs.getState().active).toBe("AMP");
});
