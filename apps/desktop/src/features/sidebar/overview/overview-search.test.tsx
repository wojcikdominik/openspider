// UI-149: search in the Overview. Fixture: Overview answer of fx-ui-basic (e2e/sidebar/sidebar-dto.json) plus a Hreflang block.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { Providers } from "../../../app/Providers";
import { makeT, setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { FilterInfo } from "../../../ipc/gen/FilterInfo";
import type { OverviewDto } from "../../../ipc/gen/OverviewDto";
import type { Tick } from "../../../ipc/gen/Tick";
import tick from "../../../ipc/__fixtures__/Tick.json";
import fixture from "../../../../e2e/sidebar/sidebar-dto.json";
import { SidebarFrame } from "../frame/SidebarFrame";
import { useSidebarNavigation } from "../frame/state";
import { blockHeight } from "./lazyBlocks";
import { matchParts, searchOverview, useOverviewSearch } from "./search";
import { useOverviewSelection } from "./selection";

const filter = (id: string, count: number): FilterInfo => ({ id, labelTemplate: id, params: {}, count, pct: 4, state: { kind: "ready" }, issue: null }) as unknown as FilterInfo;
const overview = (): OverviewDto => {
  const data = structuredClone(fixture.overview) as unknown as OverviewDto;
  data.tabs.push({ tab: "Hreflang", filters: [filter("All", 25), filter("Missing", 3)] } as OverviewDto["tabs"][number]);
  return data;
};

let core: MockCore;
let answer: OverviewDto;
beforeEach(async () => {
  core = new MockCore();
  answer = overview();
  core.handlers.set("sidebar.overview", () => structuredClone(answer));
  core.handlers.set("sidebar.issues", () => fixture.issues);
  core.handlers.set("analysis.status", () => fixture.analysis);
  setClient(createClient(core.transport()));
  useSession.setState({ seq: -1, crawl: tick.crawl as CrawlStatus, analysis: null, countsVersion: 1, issuesVersion: 1, sidebarVersion: 1, ops: {} });
  useSidebarNavigation.setState({ scope: {}, target: null });
  useOverviewSelection.setState({ crawl: null, entry: null });
  useOverviewSearch.setState({ text: "" });
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); useOverviewSearch.setState({ text: "" }); });

const field = () => screen.getByRole("searchbox", { name: /Search filters|Filter suchen/ });
const type = (text: string) => fireEvent.change(field(), { target: { value: text } });
const mount = async () => { const view = render(<Providers><SidebarFrame /></Providers>); await screen.findByRole("table", { name: "Hreflang" }); return view; };
/** Visible tree entries as `block` and `block/filter`. */
const visible = () => [...document.querySelectorAll<HTMLElement>(".os-sidebar-overview [data-ovc-entry]")].map(e => e.dataset.ovcEntry!.replace(/^(tab|filter):/, "").replace("\u001f", "/"));
const summaryRows = () => [...document.querySelectorAll('.os-sidebar-overview > table tbody th')].map(e => e.textContent);
const marks = () => [...document.querySelectorAll(".os-sidebar-overview mark")].map(e => e.textContent);
const newVersion = (seq: number) => act(() => useSession.getState().applyTick({ ...tick, seq, countsVersion: seq, issuesVersion: seq, sidebarVersion: seq } as unknown as Tick));

// spec: UI-149
it("„dup“ keeps the matching filters of several tabs with their tab headers, counts unchanged, matches highlighted", async () => {
  await mount();
  expect(field()).toHaveAttribute("placeholder", "Search filters");
  const before = within(screen.getByRole("table", { name: "Page Titles" })).getByRole("row", { name: /Duplicate/ }).textContent;
  const calls = core.calls.length;
  type("  DUP ");
  expect(visible()).toEqual(["Page Titles", "Page Titles/Duplicate", "Content", "Content/Near Duplicates"]);
  expect(marks()).toEqual(["Dup", "Dup"]);
  const row = within(screen.getByRole("table", { name: "Page Titles" })).getByRole("row", { name: /Duplicate/ });
  expect(row.textContent).toBe(before);
  expect(within(row).getByRole("button", { name: "Duplicate" })).toBeVisible();
  // Only the display changes: no command of the core.
  expect(core.calls.slice(calls).filter(c => c.cmd.startsWith("sidebar."))).toEqual([]);
});

// spec: UI-149
it("a matching tab header keeps its whole block, a Summary row stands for itself", async () => {
  await mount();
  type("hreflang");
  expect(visible()).toEqual(["Hreflang", "Hreflang/All", "Hreflang/Missing"]);
  type("robots.txt");
  expect(visible()).toEqual(["summary"]);
  expect(summaryRows()).toEqual(["Total Internal Blocked by robots.txt", "Total External Blocked by robots.txt"]);
});

// spec: UI-149
it("German UI: finds the displayed name and the canonical English name", async () => {
  await setLanguage("de");
  await mount();
  expect(field()).toHaveAttribute("placeholder", "Filter suchen");
  type("duplikat");
  expect(visible()).toEqual(["Page Titles", "Page Titles/Duplicate", "Content", "Content/Near Duplicates"]);
  expect(marks()).toEqual(["Duplikat", "Duplikat"]);
  type("missing");
  expect(visible()).toEqual(["Hreflang", "Hreflang/Missing"]);
  expect(marks()).toEqual([]);
  // The search term of the test fixture in the spec, on a filter whose German name carries it.
  const data = { ...answer, tabs: [{ tab: "PageSpeed", filters: [filter("Duplicated JavaScript", 1), filter("All", 2)] }] } as unknown as OverviewDto;
  expect([...searchOverview(data, makeT("de"), "de", "Doppelt")!.tabs.values()].flat().map(f => f.id)).toEqual(["Duplicated JavaScript"]);
});

// spec: UI-149
it("without a match shows the hint and „Clear search“, which restores the tree and focuses the field", async () => {
  await mount();
  const all = visible();
  type("xyz");
  expect(visible()).toEqual([]);
  expect(screen.queryByRole("table", { name: "Summary" })).toBeNull();
  expect(screen.getByText("No filters found").closest("[aria-live='polite']")).not.toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
  expect(screen.queryByText("No filters found")).toBeNull();
  expect(visible()).toEqual(all);
  expect(field()).toHaveValue("");
  expect(field()).toHaveFocus();
});

// spec: UI-149
// spec: UI-061
it("opens collapsed blocks only for the search and restores the saved state afterwards", async () => {
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "Collapse Page Titles" }));
  expect(visible()).not.toContain("Page Titles/Duplicate");
  type("dup");
  expect(visible()).toContain("Page Titles/Duplicate");
  // Closing a block meanwhile holds for this search only.
  fireEvent.click(screen.getByRole("button", { name: "Collapse Content" }));
  expect(visible()).toEqual(["Page Titles", "Page Titles/Duplicate", "Content"]);
  type("dupl");
  expect(visible()).toContain("Content/Near Duplicates");
  type("");
  expect(visible()).not.toContain("Page Titles/Duplicate");
  expect(visible()).toContain("Content/Near Duplicates");
});

// spec: UI-149
// spec: UI-102
it("arrow keys skip hidden rows, a click navigates as before, and a hidden selection comes back", async () => {
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "Non-Indexable" }));
  type("dup");
  expect(useOverviewSelection.getState().entry).toEqual({ kind: "filter", tab: "Internal", filter: "Non-Indexable" });
  const duplicate = screen.getByRole("button", { name: "Duplicate" });
  duplicate.focus();
  fireEvent.keyDown(duplicate, { key: "ArrowDown" });
  expect(document.activeElement).toHaveAttribute("data-ovc-entry", "tab:Content");
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toHaveTextContent("Near Duplicates");
  fireEvent.click(document.activeElement!);
  expect(useSidebarNavigation.getState().target?.spec).toMatchObject({ tab: "Content", filter: "Near Duplicates" });
  act(() => useOverviewSelection.getState().select({ kind: "filter", tab: "Internal", filter: "Non-Indexable" }));
  type("");
  expect(screen.getByRole("button", { name: "Non-Indexable" })).toHaveAttribute("aria-current", "true");
});

// spec: UI-149
// spec: UI-018
it("live updates change the counts of the visible rows, not the list of matches; the text survives a tab change", async () => {
  await mount();
  type("dup");
  const list = visible();
  answer.tabs.find(t => t.tab === "Page Titles")!.filters.find(f => f.id === "Duplicate")!.count = 4_242;
  newVersion(10);
  expect(await screen.findByText("4,242")).toBeVisible();
  expect(visible()).toEqual(list);
  fireEvent.click(screen.getByRole("tab", { name: "Issues" }));
  await waitFor(() => expect(screen.queryByRole("searchbox", { name: "Search filters" })).toBeNull());
  fireEvent.click(screen.getByRole("tab", { name: "Overview" }));
  expect(field()).toHaveValue("dup");
  expect(visible()).toEqual(list);
});

// spec: UI-149
it("Strg/Cmd+F focuses the field only with the focus in the sidebar; Esc clears it and returns to the tree", async () => {
  await mount();
  const find = { key: "f", code: "KeyF", ctrlKey: true, metaKey: false };
  const mac = { ...find, ctrlKey: false, metaKey: true };
  const press = (target: Element) => { fireEvent.keyDown(target, find); fireEvent.keyDown(target, mac); };
  press(document.body);
  expect(field()).not.toHaveFocus();
  const entry = screen.getByRole("button", { name: "Duplicate" });
  fireEvent.click(entry);
  entry.focus();
  press(entry);
  expect(field()).toHaveFocus();
  type("near");
  // The dispatcher of the shortcuts listens on the document in the capture phase; it must not see this Esc.
  const seen: string[] = [];
  const spy = (e: KeyboardEvent) => { seen.push(e.key); };
  document.addEventListener("keydown", spy, true);
  fireEvent.keyDown(field(), { key: "Escape" });
  document.removeEventListener("keydown", spy, true);
  expect(seen).toEqual([]);
  expect(field()).toHaveValue("");
  expect(screen.getByRole("button", { name: "Duplicate" })).toHaveFocus();
});

// spec: UI-149
// spec: UI-121
it("highlights by the case rules of the language and maps matches back to the original text", () => {
  expect(matchParts("Near Duplicates", "dup", "en")).toEqual([{ text: "Near ", match: false }, { text: "Dup", match: true }, { text: "licates", match: false }]);
  expect(matchParts("İstanbul", "istanbul", "tr")).toEqual([{ text: "İstanbul", match: true }]);
  expect(matchParts("aXaX", "x", "en").filter(p => p.match)).toHaveLength(2);
  expect(matchParts("İx", "x", "en")).toEqual([{ text: "İ", match: false }, { text: "x", match: true }]);
  expect(matchParts("<head>", " ", "en")).toEqual([{ text: "<head>", match: false }]);
});

// spec: UI-149 (Nachtrag 22.12.2026)
it("another crawl: the search text stays and applies to the new crawl with its counts", async () => {
  await mount();
  type("dup");
  answer = overview();
  answer.tabs = answer.tabs.filter(t => t.tab !== "Content");
  answer.tabs.find(t => t.tab === "Page Titles")!.filters.find(f => f.id === "Duplicate")!.count = 77;
  act(() => useSession.getState().applyTick({ ...tick, notices: [], seq: 300, countsVersion: 300, issuesVersion: 300, sidebarVersion: 300, crawl: { ...tick.crawl, crawlId: "0198f3a0-7b5e-7cc2-9d11-5f2a2f0c1a99" } } as unknown as Tick));
  expect(await screen.findByText("77")).toBeVisible();
  expect(field()).toHaveValue("dup");
  expect(visible()).toEqual(["Page Titles", "Page Titles/Duplicate"]);
  expect(marks()).toEqual(["Dup"]);
});

// spec: UI-149
it("a change of the UI language renames mounted rows and keeps the search", async () => {
  await mount();
  type("dup");
  await act(() => setLanguage("de"));
  expect(field()).toHaveValue("dup");
  expect(screen.getByRole("button", { name: "Duplikat" })).toBeVisible();
  expect(marks()).toEqual(["Dup", "Dup"]);
  type("");
  expect(marks()).toEqual([]);
  expect(screen.getByRole("button", { name: "Beinahe-Duplikate" })).toBeVisible();
});

// spec: UI-149
it("reserves the height of a block from its rows, second lines and collapsed state", () => {
  const heights = { header: 34, titles: 27, row: 30, line: 18 };
  expect(blockHeight({ rows: 10, twoLine: 2, collapsed: false }, heights)).toBe(34 + 27 + 300 + 36);
  expect(blockHeight({ rows: 10, twoLine: 2, collapsed: true }, heights)).toBe(34);
});
