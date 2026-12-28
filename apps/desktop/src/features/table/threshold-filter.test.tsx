// Paket filter-anzeige: Befunde nennen ihren Filter als Vorlage (`Over {meta_description.max_chars} Characters`), der Katalog führt
// die aufgelöste Kennung (`Over 155 Characters`). Nach dem Klick müssen Schnellfilter und Auswahlfeld den Filter zeigen.
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Providers } from "../../app/Providers";
import { setLanguage } from "../../i18n";
import { catalog } from "../../ipc/catalog";
import { createClient, setClient } from "../../ipc/client";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { FilterInfo } from "../../ipc/gen/FilterInfo";
import type { IssueRow } from "../../ipc/gen/IssueRow";
import type { TabInfo } from "../../ipc/gen/TabInfo";
import tick from "../../ipc/__fixtures__/Tick.json";
import sidebar from "../../../e2e/sidebar/sidebar-dto.json";
import { useSession } from "../../state/session";
import { flushUiState } from "../../state/uistate";
import { useTabs } from "../../state/tabs";
import { Issues } from "../sidebar/issues/Issues";
import { useSidebarNavigation } from "../sidebar/frame/state";
import { UpperTable } from "./UpperTable";
import { fixtureTabs, tableFixture } from "./fixtures/core";
import contract from "./fixtures/u10-contract.json";

vi.mock("../../grid/DataGrid", async original => ({ ...await original<typeof import("../../grid/DataGrid")>(), DataGrid: () => <div data-testid="grid" /> }));

const TAB = "Meta Description";
const TEMPLATE = "Over {meta_description.max_chars} Characters";
const all = fixtureTabs[0]!.filters[0]!;
const filter = (id: string, labelTemplate = id, count = 2): FilterInfo => ({ ...all, id, labelTemplate, count });
const tabWith = (id: string, filters: FilterInfo[]): TabInfo => ({ ...fixtureTabs[0]!, id, filters: [filter("All", "All", 18), ...filters] });
const metaTab = (max: number) => tabWith(TAB, [filter("Missing", "Missing", 0), filter("Duplicate", "Duplicate", 0), filter(`Over ${max} Characters`, TEMPLATE)]);
const issue = { ...sidebar.issues[0]!, id: `${TAB}/${TEMPLATE}`, tab: TAB, filter: TEMPLATE, count: 2, segmentShares: [] } as unknown as IssueRow;

beforeEach(async () => {
  const fx = tableFixture(); const { core } = fx;
  fx.replaceRows(contract.rows.slice(0, 2)); // the active filter shows the total of its view (UI-018)
  const tabs = [...fixtureTabs.filter(t => t.id !== TAB), metaTab(155)];
  core.handlers.set("catalog.tabs", () => tabs);
  core.handlers.set("catalog.filterCounts", () => ({ version: 1, filters: tabs.flatMap(t => t.filters.map(f => ({ tab: t.id, filter: f }))) }));
  core.handlers.set("config.get", () => ({ schemaVersion: 2, generator: "fixture", config: { meta_description: { max_chars: 155 } } }));
  core.handlers.set("sidebar.issues", () => [issue]);
  core.handlers.set("sidebar.overview", () => sidebar.overview);
  setClient(createClient(core.transport()));
  useSession.setState({ crawl: tick.crawl as CrawlStatus, ops: {} });
  useSidebarNavigation.setState({ scope: {}, target: null });
  useTabs.setState({ catalog: tabs, order: tabs.map(t => t.id), hidden: [], active: "Internal", queries: {}, loaded: true, view: "tabs", groupActive: {}, focusId: undefined, focusRequest: 0, error: null });
  await setLanguage("de");
});
afterEach(async () => { await flushUiState(); cleanup(); setClient(null); vi.restoreAllMocks(); await setLanguage("en"); });

async function expectFilterShown() {
  const chips = await screen.findByRole("group", { name: "Schnellfilter" });
  await waitFor(() => expect(within(chips).getByRole("button", { name: /^Über 155 Zeichen/ })).toHaveAttribute("aria-pressed", "true"));
  expect(within(chips).getAllByRole("button", { pressed: true })).toHaveLength(1);
  expect(screen.getByRole("combobox", { name: "Filter" })).toHaveValue("Über 155 Zeichen (2)");
}

// spec: UI-006
// spec: UI-062
it("a click on an issue with a threshold marks the filter chip and fills the filter box", async () => {
  render(<Providers><UpperTable /><Issues needsAnalysis={false} /></Providers>);
  fireEvent.click(await screen.findByRole("button", { name: "Meta-Beschreibung: Über 155 Zeichen" }));
  await expectFilterShown();
});

// spec: UI-006
// spec: UI-004 [P1]
it("a click in „Top-Probleme“ marks the threshold filter as well", async () => {
  useTabs.setState({ view: "overview" });
  render(<Providers><UpperTable /></Providers>);
  const row = await screen.findByRole("button", { name: /^Meta-Beschreibung: Über 155 Zeichen/ });
  expect(screen.queryByRole("combobox", { name: "Filter" })).toBeNull();
  fireEvent.click(row);
  await expectFilterShown();
});

// spec: UI-006
// spec: UI-064
it.each([
  ["Page Titles", "Below {title.min_chars} Characters", "Below 30 Characters"],
  ["Page Titles", "Over {title.max_px} Pixels", "Over 561 Pixels"],
  ["URL", "Over {url.max_chars} Characters", "Over 115 Characters"],
  ["Images", "Over {image.max_kb} KB", "Over 100 KB"],
  ["Images", "Alt Text Over {image.alt_max_chars} Characters", "Alt Text Over 100 Characters"],
  ["Validation", "HTML Document Over {validation.html_doc_max_bytes}MB", "HTML Document Over 2MB"],
])("%s: the template %s selects the catalog filter %s", (tab, template, id) => {
  useTabs.setState({ catalog: [tabWith(tab, [filter(id, template)])] });
  useTabs.getState().select(tab, template);
  expect(useTabs.getState().queries[tab]!.filter).toBe(id);
  // The resolved id (Overview, chart, dropdown) and a name the catalog does not know stay as they are.
  useTabs.getState().select(tab, id);
  expect(useTabs.getState().queries[tab]!.filter).toBe(id);
  useTabs.getState().select(tab, "Unknown");
  expect(useTabs.getState().queries[tab]!.filter).toBe("Unknown");
});

// spec: UI-006
it("keeps the chosen threshold filter when the next catalog resolves another threshold", async () => {
  useTabs.getState().select(TAB, TEMPLATE);
  vi.spyOn(catalog, "tabs").mockResolvedValue([...fixtureTabs, metaTab(160)]);
  await useTabs.getState().load();
  expect(useTabs.getState().queries[TAB]!.filter).toBe("Over 160 Characters");
});
