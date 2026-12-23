// Ein Sprung („In Tabelle zeigen“, UI-090) gilt genau einmal, und „Entfernen“/„Neu crawlen“ wirken auf genau die URLs, die beim
// Auslösen markiert waren (UI-114). Vorher blieb die Sprung-URL dauerhaft gesetzt: Jede neue Ansicht (Tab, Filter, Sortierung,
// Suche) ersetzte die Auswahl durch sie, und „Entfernen“ las die Auswahl erst beim Bestätigen – gelöscht wurde die falsche URL.
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { DataGridProps } from "../../grid/DataGrid";
import { createClient, setClient } from "../../ipc/client";
import { eventBus } from "../../ipc/events";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { LocateArgs } from "../../ipc/gen/LocateArgs";
import type { Tick } from "../../ipc/gen/Tick";
import { useColumns } from "../../state/columns";
import { SelectionModel } from "../../state/selection";
import { useSession } from "../../state/session";
import { useTabs } from "../../state/tabs";
import { flushUiState } from "../../state/uistate";
import { setLanguage } from "../../i18n";
import { TopTabs } from "../toptabs/TopTabs";
import { UpperTable } from "./UpperTable";
import { fixtureTabs, tableFixture } from "./fixtures/core";
import fixture from "./fixtures/u10-contract.json";

const capture = vi.hoisted(() => ({ grid: undefined as DataGridProps | undefined }));
vi.mock("../../grid/DataGrid", async original => {
  const lib = await original<typeof import("../../grid/DataGrid")>();
  return { ...lib, DataGrid: (props: DataGridProps) => { capture.grid = props; return <div data-testid="grid" />; } };
});
let fx: ReturnType<typeof tableFixture>;
const row = (id: number, status = 200) => ({ ...fixture.rows[0]!, id, Address: `https://fixture.invalid/${id}`, "Status Code": status });
beforeEach(async () => {
  fx = tableFixture(); setClient(createClient(fx.core.transport()));
  fx.replaceRows([1, 2, 3, 4, 5, 6, 7, 8, 9].map(id => row(id, id <= 2 ? 404 : 200)));
  useTabs.setState({ catalog: fixtureTabs, order: fixtureTabs.map(t => t.id), active: "Internal", view: "tabs", hidden: [], queries: {}, loaded: true, focusId: undefined, focusRequest: 0, error: null });
  useColumns.setState({ metadata: {}, byTab: {} });
  useSession.setState({ ops: {}, views: {}, crawl: undefined }); capture.grid = undefined;
  await setLanguage("en");
});
afterEach(async () => { await flushUiState(); cleanup(); setClient(null); vi.restoreAllMocks(); });
const mounted = async () => { render(<UpperTable />); await waitFor(() => expect(capture.grid?.source.rowKey(0)).toBe(1)); };
const ids = () => { const { value } = capture.grid!.selection; return value.kind === "ids" ? value.ids : "all"; };
const mark = (...list: number[]) => act(() => capture.grid!.onSelectionChange(SelectionModel.empty().range(list, list.at(-1)!)));
const jump = (id: number, tab = "Internal") => act(() => useTabs.getState().focus(tab, id));
/** All requests answered and the resulting effects run. */
const settle = () => act(async () => { for (let i = 0; i < 20; i++) await new Promise(resolve => setTimeout(resolve, 0)); });
/** Does `change` and waits until the table shows the view opened for it. */
async function newView(change: () => void) {
  const before = capture.grid!.source.viewId;
  act(change);
  await waitFor(() => expect(capture.grid!.source.viewId).not.toBe(before));
  await settle();
}
const removeCalls = () => fx.core.calls.filter(c => c.cmd === "crawl.remove").map(c => c.args);
const openRemove = async (urlId: number) => {
  act(() => capture.grid!.onContextMenu({ column: "Address", urlId, x: 1, y: 1 }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Remove" }));
  await screen.findByRole("dialog", { name: "Remove" });
};
const confirm = async () => { fireEvent.click(await screen.findByRole("button", { name: "Remove" })); await settle(); };

// spec: UI-090
// spec: UI-114
it("after a jump, seven marked URLs stay marked when the table is sorted, and exactly these are removed", async () => {
  await mounted();
  jump(1); await waitFor(() => expect(ids()).toEqual([1])); await settle();
  mark(2, 3, 4, 5, 6, 7, 8);
  await newView(() => useTabs.getState().query({ sort: [{ column: "Word Count", dir: "desc" }] }));
  expect(ids()).toEqual([2, 3, 4, 5, 6, 7, 8]);
  await openRemove(8);
  expect(screen.getByText("Remove 7 selected URLs from this crawl?")).toBeInTheDocument();
  await confirm();
  expect(removeCalls()).toEqual([{ selection: { kind: "ids", ids: [2, 3, 4, 5, 6, 7, 8] } }]);
});

// spec: UI-090
// spec: UI-004
it.each([
  ["tab", () => useTabs.getState().select("Images")],
  ["filter", () => useTabs.getState().query({ filter: "Client Error (4xx)" })],
  ["search", () => useTabs.getState().query({ search: "fixture" })],
] as const)("after a jump, a %s change keeps the URL selected since", async (_name, change) => {
  await mounted();
  jump(1); await waitFor(() => expect(ids()).toEqual([1])); await settle();
  mark(2);
  await newView(change);
  expect(ids()).toEqual([2]);
});

// spec: UI-090
it("a second jump to the same URL selects and shows it again", async () => {
  await mounted();
  const scrollTo = vi.fn();
  act(() => capture.grid!.controller?.({ scrollTo, bounds: () => undefined, visible: () => ({ x: 0, y: 0, width: 1, height: 3 }) }));
  jump(5); await waitFor(() => expect(ids()).toEqual([5])); await settle();
  mark(2, 3); scrollTo.mockClear();
  jump(5); await waitFor(() => expect(ids()).toEqual([5])); await settle();
  expect(scrollTo).toHaveBeenLastCalledWith(4);
});

// spec: UI-090
it("a jump requested while the view is loading waits for it, then counts once", async () => {
  const open = fx.core.handlers.get("view.open")!; let release!: () => void;
  const gate = new Promise<void>(resolve => { release = resolve; });
  fx.core.handlers.set("view.open", async (args, ctx) => { await gate; return open(args, ctx); });
  render(<UpperTable />); await settle();
  jump(5); await settle();
  expect(capture.grid).toBeUndefined();
  release();
  await waitFor(() => expect(capture.grid?.selection.value).toEqual({ kind: "ids", ids: [5] })); await settle();
  mark(2);
  await newView(() => useTabs.getState().select("Images"));
  expect(ids()).toEqual([2]);
});

// spec: UI-090
it("a jump to a URL that only the target tab holds selects it there, then counts once", async () => {
  const locate = fx.core.handlers.get("view.locate")!;
  fx.core.handlers.set("view.locate", (args, ctx) => {
    const { viewId, urlId } = args as LocateArgs; const spec = fx.views.get(viewId);
    return urlId === 9 && spec?.kind === "tab" && spec.tab !== "External" ? null : locate(args, ctx);
  });
  await mounted();
  jump(9, "External");
  await waitFor(() => expect(useTabs.getState().active).toBe("External"));
  await waitFor(() => expect(capture.grid?.selection.value).toEqual({ kind: "ids", ids: [9] })); await settle();
  await newView(() => useTabs.getState().select("Internal"));
  mark(2);
  await newView(() => useTabs.getState().select("External"));
  expect(ids()).toEqual([2]);
});

// spec: UI-090
it("a jump still waiting ends when the user goes to another tab or the crawl changes", async () => {
  const crawl = (crawlId: string) => ({ crawlId, phase: "completed" }) as CrawlStatus;
  useSession.setState({ crawl: crawl("crawl-1") });
  render(<><TopTabs /><UpperTable /></>); await waitFor(() => expect(capture.grid?.source.rowKey(0)).toBe(1)); await settle();
  const open = fx.core.handlers.get("view.open")!; let release!: () => void;
  const hold = () => { const gate = new Promise<void>(resolve => { release = resolve; }); fx.core.handlers.set("view.open", async (args, ctx) => { await gate; return open(args, ctx); }); };
  mark(2);
  hold(); jump(5, "External"); act(() => useTabs.getState().select("Images")); release();
  await waitFor(() => expect(fx.views.get(capture.grid!.source.viewId)).toMatchObject({ tab: "Images" })); await settle();
  expect(ids()).toEqual([2]);
  hold(); jump(5, "External"); act(() => useSession.setState({ crawl: crawl("crawl-2") })); release();
  await waitFor(() => expect(fx.views.get(capture.grid!.source.viewId)).toMatchObject({ tab: "External" })); await settle();
  expect(ids()).toEqual([]);
});

// spec: UI-114
it("Remove runs for the URLs marked when the dialog opened, with the number it names", async () => {
  await mounted(); mark(1, 2);
  await openRemove(2);
  // The table changes behind the dialog: a jump from a visualisation window, then another selection.
  jump(5); await waitFor(() => expect(ids()).toEqual([5])); mark(6, 7, 8); await settle();
  expect(screen.getByText("Remove 2 selected URLs from this crawl?")).toBeInTheDocument();
  await confirm();
  expect(removeCalls()).toEqual([{ selection: { kind: "ids", ids: [1, 2] } }]);
  expect(await screen.findByText("0 / 2")).toBeInTheDocument();
});

// spec: UI-114
it("Remove without a question runs for the URLs marked when it was chosen", async () => {
  fx.core.uiState.state = { tableConfirmRemove: false };
  await mounted(); mark(1, 2);
  act(() => capture.grid!.onContextMenu({ column: "Address", urlId: 2, x: 1, y: 1 }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Remove" }));
  mark(5);
  await waitFor(() => expect(removeCalls()).toEqual([{ selection: { kind: "ids", ids: [1, 2] } }]));
});

// spec: UI-114
it("a select-all that became outdated behind the dialog names its old view and ends as an error", async () => {
  await mounted(); const { viewId } = capture.grid!.source;
  act(() => capture.grid!.onSelectionChange(SelectionModel.empty().all(viewId, 2)));
  await openRemove(1);
  const tick: Tick = { seq: 9, at: "2026-12-23T10:00:00Z", views: [{ viewId, version: 3, total: 9 }], countsVersion: 9, issuesVersion: 9, sidebarVersion: 9, ops: [], notices: [] };
  act(() => eventBus.emit({ kind: "tick", tick }));
  await waitFor(() => expect(capture.grid!.source.version).toBe(3)); await settle();
  expect(screen.getByText("Remove 9 selected URLs from this crawl?")).toBeInTheDocument();
  await confirm();
  expect(removeCalls()).toEqual([{ selection: { kind: "all", viewId, version: 2, except: [] } }]);
  act(() => useSession.setState({ ops: { "crawl.remove-1": { opId: "crawl.remove-1", labelKey: "op-remove", done: 0, total: null, state: "failed", error: { code: "Stale", messageKey: "err-view-stale", args: {}, retryable: false } } } }));
  expect(await screen.findByText("Operation failed")).toBeInTheDocument();
});

// spec: UI-114
it("Recrawl after a jump and a new sort order runs for all marked URLs", async () => {
  await mounted();
  jump(1); await waitFor(() => expect(ids()).toEqual([1])); await settle();
  mark(3, 4, 5);
  await newView(() => useTabs.getState().query({ sort: [{ column: "Address", dir: "desc" }] }));
  act(() => capture.grid!.onContextMenu({ column: "Address", urlId: 4, x: 1, y: 1 }));
  fireEvent.click(await screen.findByRole("menuitem", { name: "Recrawl" }));
  await waitFor(() => expect(fx.core.calls.filter(c => c.cmd === "crawl.recrawl").map(c => c.args)).toEqual([{ selection: { kind: "ids", ids: [3, 4, 5] } }]));
});

// spec: UI-114
it("the question names the address of exactly one URL, and only the number of several", async () => {
  await mounted(); mark(3);
  await openRemove(3);
  const dialog = screen.getByRole("dialog", { name: "Remove" });
  expect(dialog).toHaveTextContent("Remove 1 selected URLs from this crawl?");
  expect(dialog).toHaveTextContent("https://fixture.invalid/3");
  fireEvent.click(screen.getByRole("button", { name: "Cancel" })); await settle();
  mark(3, 4);
  await openRemove(4);
  expect(screen.getByRole("dialog", { name: "Remove" })).not.toHaveTextContent("https://fixture.invalid/");
});

// spec: UI-114
it("the question names the address of the only row of a select-all", async () => {
  fx.replaceRows([row(7)]);
  render(<UpperTable />); await waitFor(() => expect(capture.grid?.source.rowKey(0)).toBe(7));
  const { viewId, version } = capture.grid!.source;
  act(() => capture.grid!.onSelectionChange(SelectionModel.empty().all(viewId, version)));
  await openRemove(7);
  expect(screen.getByRole("dialog", { name: "Remove" })).toHaveTextContent("https://fixture.invalid/7");
});
