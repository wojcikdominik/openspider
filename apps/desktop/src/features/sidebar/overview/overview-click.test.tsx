// Fix-Paket 1.1.1, Nachträge 11.12.2026 (Tester-Rückmeldung): ganze Zeile als Klickziel und Summary-Zeilen in Overview
// (UI-060), Kennzeichnung nur bei Treffern (UI-061). Fixture: Overview-Antwort von fx-ui-basic (e2e/sidebar/sidebar-dto.json).
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { Providers } from "../../../app/Providers";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { OverviewDto } from "../../../ipc/gen/OverviewDto";
import type { Tick } from "../../../ipc/gen/Tick";
import tick from "../../../ipc/__fixtures__/Tick.json";
import fixture from "../../../../e2e/sidebar/sidebar-dto.json";
import { SidebarFrame } from "../frame/SidebarFrame";
import { useSidebarNavigation } from "../frame/state";
import { useOverviewSelection } from "./selection";
import { useTabs } from "../../../state/tabs";
import type { TabInfo } from "../../../ipc/gen/TabInfo";

let core: MockCore;
let answer: OverviewDto;
beforeEach(async () => {
  core = new MockCore();
  answer = structuredClone(fixture.overview as unknown as OverviewDto);
  core.handlers.set("sidebar.overview", () => structuredClone(answer));
  core.handlers.set("sidebar.issues", () => fixture.issues);
  core.handlers.set("analysis.status", () => fixture.analysis);
  core.handlers.set("analysis.start", () => ({ opId: "analyze-1", labelKey: "analysis", cancellable: true }));
  setClient(createClient(core.transport()));
  useSession.setState({ seq: -1, crawl: tick.crawl as CrawlStatus, analysis: null, countsVersion: 1, issuesVersion: 1, sidebarVersion: 1, ops: {} });
  useSidebarNavigation.setState({ scope: {}, target: null });
  useOverviewSelection.setState({ crawl: null, entry: null });
  // Tab catalog of the fixture's tabs (the main view, UI-004); the tabs view is open unless a test opens „Übersicht“.
  const catalog = ["Internal", "External", "Page Titles", "Content"].map((id, i) => ({ id, defaultOrder: i, filters: [] }) as unknown as TabInfo);
  useTabs.setState({ catalog, order: catalog.map(t => t.id), hidden: [], active: "Internal", queries: {}, loaded: true, view: "tabs", groupActive: {} });
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); });

const mount = () => render(<Providers><SidebarFrame /></Providers>);
const target = () => useSidebarNavigation.getState().target?.spec;
const newVersion = (seq: number) => act(() => useSession.getState().applyTick({ ...tick, seq, countsVersion: seq, issuesVersion: seq, sidebarVersion: seq } as unknown as Tick));
const filterRow = (table: string, name: RegExp) => within(screen.getByRole("table", { name: table })).getByRole("row", { name });

// spec: UI-060 (Nachtrag 11.12.2026: ganze Zeile als Klickziel)
// spec: UI-102
it("a click on the count or the share of a filter row sets tab and filter like the name and selects the row; the name stays its one button", async () => {
  mount();
  await screen.findByRole("table", { name: "Page Titles" });
  const row = filterRow("Page Titles", /Duplicate/);
  expect(within(row).getAllByRole("button")).toHaveLength(1);
  const [count, share] = within(row).getAllByRole("cell");
  fireEvent.click(count!);
  expect(target()).toMatchObject({ tab: "Page Titles", filter: "Duplicate" });
  expect(useOverviewSelection.getState().entry).toEqual({ kind: "filter", tab: "Page Titles", filter: "Duplicate" });
  expect(within(row).getByRole("button", { name: "Duplicate" })).toHaveAttribute("aria-current", "true");
  const first = useSidebarNavigation.getState().target!.revision;
  // The share column, on another row.
  const indexable = filterRow("Internal", /^Indexable/);
  fireEvent.click(within(indexable).getAllByRole("cell")[1]!);
  expect(target()).toMatchObject({ tab: "Internal", filter: "Indexable" });
  expect(useSidebarNavigation.getState().target!.revision).toBe(first + 1);
  expect(useOverviewSelection.getState().entry).toEqual({ kind: "filter", tab: "Internal", filter: "Indexable" });
  // A click on the share of the first row again: one navigation per click, same as the name.
  fireEvent.click(share!);
  expect(target()).toMatchObject({ tab: "Page Titles", filter: "Duplicate" });
  expect(useSidebarNavigation.getState().target!.revision).toBe(first + 2);
});

// spec: UI-060 (Nachtrag 11.12.2026: Kennzeichen mit eigener Aktion behalten ihre Aktion)
it("a status control with its own action („Crawl analysis required“) keeps that action and does not navigate", async () => {
  mount();
  await screen.findByRole("table", { name: "Content" });
  const row = filterRow("Content", /Near Duplicates/);
  fireEvent.click(within(row).getByRole("button", { name: "Crawl analysis required" }));
  await waitFor(() => expect(core.calls.some(c => c.cmd === "analysis.start")).toBe(true));
  expect(useSidebarNavigation.getState().target).toBeNull();
  // The rest of the same row still navigates.
  fireEvent.click(within(row).getAllByRole("cell")[0]!);
  expect(target()).toMatchObject({ tab: "Content", filter: "Near Duplicates" });
});

// spec: UI-060 (Nachtrag 11.12.2026: Summary-Zeilen)
// spec: UI-061
it("Total Internal URLs and Total External URLs navigate to Internal/External with filter All; the other Summary rows do not", async () => {
  mount();
  const summary = await screen.findByRole("table", { name: "Summary" });
  const row = (name: string) => within(summary).getByRole("row", { name: new RegExp(`^${name}`) });
  // Only these two rows have a button (their name); arrow-key entries of the tree stay as they were (UI-102).
  expect(within(summary).getAllByRole("button").map(b => b.textContent)).toEqual(["Summary", "Total Internal URLs", "Total External URLs"]);
  expect(within(row("Total Internal URLs")).getByRole("button", { name: "Total Internal URLs" })).not.toHaveAttribute("data-ovc-entry");
  fireEvent.click(within(row("Total Internal URLs")).getAllByRole("cell")[0]!);
  expect(target()).toMatchObject({ tab: "Internal", filter: "All" });
  fireEvent.click(within(row("Total External URLs")).getByRole("button", { name: "Total External URLs" }));
  expect(target()).toMatchObject({ tab: "External", filter: "All" });
  const revision = useSidebarNavigation.getState().target!.revision;
  fireEvent.click(within(row("Total URLs Crawled")).getAllByRole("cell")[0]!);
  fireEvent.click(within(row("Total URLs Crawled")).getByRole("rowheader"));
  expect(useSidebarNavigation.getState().target!.revision).toBe(revision);
  expect(target()).toMatchObject({ tab: "External", filter: "All" });
});

// spec: UI-060 (Ergänzung 11.12.2026: Summary-Zeilen und Auswahl)
// spec: UI-102
it("a Summary click navigates only: the selection in the Overview tree stays as it was", async () => {
  mount();
  const summary = await screen.findByRole("table", { name: "Summary" });
  fireEvent.click(within(filterRow("Page Titles", /Duplicate/)).getByRole("button", { name: "Duplicate" }));
  const selected = { kind: "filter", tab: "Page Titles", filter: "Duplicate" };
  expect(useOverviewSelection.getState().entry).toEqual(selected);
  fireEvent.click(within(within(summary).getByRole("row", { name: /^Total Internal URLs/ })).getAllByRole("cell")[0]!);
  expect(target()).toMatchObject({ tab: "Internal", filter: "All" });
  fireEvent.click(within(summary).getByRole("button", { name: "Total External URLs" }));
  expect(target()).toMatchObject({ tab: "External", filter: "All" });
  expect(useOverviewSelection.getState().entry).toEqual(selected);
  expect(within(filterRow("Page Titles", /Duplicate/)).getByRole("button", { name: "Duplicate" })).toHaveAttribute("aria-current", "true");
  // Without a prior selection a Summary click selects nothing either.
  useOverviewSelection.setState({ entry: null });
  fireEvent.click(within(summary).getByRole("button", { name: "Total Internal URLs" }));
  expect(useOverviewSelection.getState().entry).toBeNull();
});

// spec: UI-060 (Ergänzung 11.12.2026: Klick bei offener Ansicht „Übersicht“)
it("with „Übersicht“ open, a click on a counting Overview row or a Summary row shows the tabs at once with its tab and filter", async () => {
  act(() => useTabs.getState().showOverview());
  mount();
  await screen.findByRole("table", { name: "Page Titles" });
  fireEvent.click(within(filterRow("Page Titles", /Duplicate/)).getAllByRole("cell")[0]!);
  expect(useTabs.getState()).toMatchObject({ view: "tabs", active: "Page Titles", queries: { "Page Titles": { filter: "Duplicate" } } });
  expect(target()).toMatchObject({ tab: "Page Titles", filter: "Duplicate" });
  act(() => useTabs.getState().showOverview());
  fireEvent.click(within(screen.getByRole("table", { name: "Summary" })).getByRole("button", { name: "Total External URLs" }));
  expect(useTabs.getState()).toMatchObject({ view: "tabs", active: "External", queries: { External: { filter: "All" } } });
  // In the tabs view a click leaves the switch to the mounted table (the store does not select by itself).
  fireEvent.click(within(filterRow("Content", /^All/)).getAllByRole("cell")[0]!);
  expect(useTabs.getState().active).toBe("External");
  expect(target()).toMatchObject({ tab: "Content", filter: "All" });
});

// spec: UI-060 (Ergänzung 11.12.2026: Segmentwahl wechselt die Ansicht nicht von sich aus)
it("a segment choice with „Übersicht“ open changes the scope only: no view change, no waiting target", async () => {
  mount();
  await screen.findByRole("table", { name: "Page Titles" });
  fireEvent.click(within(filterRow("Page Titles", /Duplicate/)).getAllByRole("cell")[0]!);
  const applied = useSidebarNavigation.getState().target;
  act(() => useTabs.getState().showOverview());
  act(() => useSidebarNavigation.getState().setScope({ segment: { kind: "segment", name: "Blog" } }));
  expect(useTabs.getState().view).toBe("overview");
  expect(useSidebarNavigation.getState().target).toBe(applied);
  expect(useSidebarNavigation.getState().scope).toEqual({ segment: { kind: "segment", name: "Blog" } });
});

// spec: UI-061 (Nachtrag 11.12.2026: Kennzeichnung nur bei Treffern)
// spec: UI-018
it("an issue filter shows type symbol, type and priority only with at least one URL, and gains them with the next update", async () => {
  const duplicate = () => answer.tabs.find(t => t.tab === "Page Titles")!.filters.find(f => f.id === "Duplicate")!;
  duplicate().count = 0; duplicate().pct = 0;
  // „–“ with an issue classification (pending analysis): no mark either.
  const near = answer.tabs.find(t => t.tab === "Content")!.filters.find(f => f.id === "Near Duplicates")!;
  near.issue = { issueType: "warning", priority: "high" };
  mount();
  await screen.findByRole("table", { name: "Page Titles" });
  const marks = (table: string, name: RegExp) => filterRow(table, name).querySelectorAll(".os-sidebar-badge, svg");
  expect(filterRow("Page Titles", /Duplicate/)).toHaveTextContent("0");
  expect(marks("Page Titles", /Duplicate/)).toHaveLength(0);
  expect(within(filterRow("Page Titles", /Duplicate/)).queryByText(/Opportunity|Medium/)).toBeNull();
  expect(marks("Content", /Near Duplicates/)).toHaveLength(0);
  expect(within(filterRow("Content", /Near Duplicates/)).queryByText(/Warning|High/)).toBeNull();
  // The count rises from 0 to 2 during the crawl: the mark appears with the next update.
  answer = structuredClone(answer);
  duplicate().count = 2; duplicate().pct = 8;
  newVersion(10);
  await waitFor(() => expect(within(filterRow("Page Titles", /Duplicate/)).getByText("Opportunity · Medium")).toBeVisible());
  expect(filterRow("Page Titles", /Duplicate/).querySelector(".os-sidebar-badge svg")).not.toBeNull();
});
