// Unabhängige Abnahme „Suche in der Overview“ (Testagent; Grundlage allein die Spec UI-149 mit UI-018, UI-060, UI-061, UI-062
// und UI-102). Bericht, Tests und Fixtures des Bauers nicht gelesen.
// acceptance: independent
//
// Seitenleiste mit Mock-Kern; Übersicht aus `tests/fixtures/ui/fx-overview-search-acceptance/overview.json`.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import fixture from "../../../../../../tests/fixtures/ui/fx-overview-search-acceptance/overview.json";
import { Providers } from "../../../app/Providers";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import tick from "../../../ipc/__fixtures__/Tick.json";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { OverviewDto } from "../../../ipc/gen/OverviewDto";
import type { TabInfo } from "../../../ipc/gen/TabInfo";
import type { Tick } from "../../../ipc/gen/Tick";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { SidebarFrame } from "../frame/SidebarFrame";
import { useSidebarNavigation } from "../frame/state";
import { useOverviewSelection } from "./selection";

let core: MockCore;
let answer: OverviewDto;
beforeEach(async () => {
  core = new MockCore();
  answer = structuredClone(fixture) as unknown as OverviewDto;
  core.handlers.set("sidebar.overview", () => structuredClone(answer));
  core.handlers.set("sidebar.issues", () => []);
  core.handlers.set("analysis.status", () => ({ running: false, steps: [] }));
  setClient(createClient(core.transport()));
  useSession.setState({ seq: -1, crawl: { ...tick.crawl, phase: "completed" } as unknown as CrawlStatus, analysis: null, countsVersion: 1, issuesVersion: 1, sidebarVersion: 1, ops: {}, notices: [] });
  useSidebarNavigation.setState({ scope: {}, target: null });
  useOverviewSelection.setState({ crawl: null, entry: null });
  const catalog = fixture.tabs.map((t, i) => ({ id: t.tab, defaultOrder: i, filters: [] }) as unknown as TabInfo);
  useTabs.setState({ catalog, order: catalog.map(t => t.id), hidden: [], active: "Internal", queries: {}, loaded: true, view: "tabs", groupActive: {} });
  await setLanguage("en");
});
afterEach(async () => {
  // Der Suchbegriff bleibt innerhalb einer Sitzung erhalten; je Test beginnt eine neue.
  const field = screen.queryByRole("searchbox", { name: /^(Search filters|Filter suchen)$/ });
  if (field) fireEvent.change(field, { target: { value: "" } });
  cleanup();
  setClient(null);
  await setLanguage("en");
});

const box = () => screen.getByRole<HTMLInputElement>("searchbox", { name: /^(Search filters|Filter suchen)$/ });
const search = (value: string) => fireEvent.change(box(), { target: { value } });
async function mount(lang: "en" | "de" = "en") {
  await setLanguage(lang);
  render(<Providers><SidebarFrame /></Providers>);
  await screen.findByRole("table", { name: lang === "de" ? "Seitentitel" : "Page Titles" });
}

/** Sichtbare Zeilen je Block des Baums (ohne Diagrammbereich): Name der Tabelle → Namen der Zeilen (ohne Kopfzeile). */
function tree(): Record<string, string[]> {
  const chart = screen.queryByRole("region", { name: "Chart of the selected entry" });
  return Object.fromEntries(within(screen.getByRole("tabpanel")).queryAllByRole("table").filter(table => !chart?.contains(table)).map(table => [
    table.getAttribute("aria-label") ?? table.querySelector("caption")?.textContent ?? "",
    within(table).queryAllByRole("rowheader").map(h => (h.querySelector("button") ?? h).textContent ?? ""),
  ]));
}
const row = (table: string, name: string) => {
  const found = within(screen.getByRole("table", { name: table })).getAllByRole("rowheader").find(h => (h.querySelector("button") ?? h).textContent === name);
  if (!found) throw new Error(`${table}: ${name} ist nicht sichtbar`);
  return found.closest("tr")!;
};
const values = (table: string, name: string) => within(row(table, name)).getAllByRole("cell").map(c => c.textContent);
const name = (table: string, filter: string) => row(table, filter).querySelector("button")!;
/** Hervorgehobene Textteile. */
const marks = (el: Element) => [...el.querySelectorAll("mark")].map(m => m.textContent);

const DUP = { "Page Titles": ["Duplicate"], Content: ["Exact Duplicates", "Near Duplicates"], PageSpeed: ["Duplicated JavaScript"] };
const HREFLANG = { Hreflang: ["All", "Contains Hreflang", "Missing Return Links"] };
const ROBOTS = { Summary: ["Total Internal Blocked by robots.txt", "Total External Blocked by robots.txt"], "Response Codes": ["Blocked by Robots.txt"] };

// spec: UI-149
// acceptance: independent
it("the Overview has a search field above the tree with placeholder and clear button", async () => {
  await mount();
  expect(box()).toHaveAttribute("placeholder", "Search filters");
  const summary = screen.getByRole("table", { name: "Summary" });
  expect(box().compareDocumentPosition(summary) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  const full = tree();
  expect(Object.keys(full)).toEqual(["Summary", ...fixture.tabs.map(t => t.tab)]);
  search("dup");
  expect(tree()).toEqual(DUP);
  fireEvent.click(screen.getByRole("button", { name: "Empty the search field" }));
  expect(box()).toHaveValue("");
  expect(tree()).toEqual(full);
});

// spec: UI-149
// acceptance: independent
it.each([
  ["dup", DUP], ["DUP", DUP], ["DuP", DUP], ["  dup\t", DUP],
  ["hreflang", HREFLANG], ["HREFLANG", HREFLANG],
  ["robots.TXT", ROBOTS],
  // Kopfzeilen „Page Titles“ und „PageSpeed“ mit allen Filtern, dazu nur die Filterzeile „Low Content Pages“.
  ["page", { "Page Titles": ["All", "Missing", "Duplicate", "Over 60 Characters", "Outside <head>"], Content: ["Low Content Pages"], PageSpeed: ["All", "Duplicated JavaScript", "Optimize DOM Size"] }],
  // Leerraum innerhalb des Begriffs zählt.
  ["over 60", { "Page Titles": ["Over 60 Characters"] }],
])("English: „%s“ finds rows of filters, tab headers and Summary", async (text, expected) => {
  await mount();
  search(text);
  expect(tree()).toEqual(expected);
});

// spec: UI-149
// acceptance: independent
it.each([
  // angezeigter deutscher Name
  ["Duplikat", { Seitentitel: ["Duplikat"], Inhalt: ["Exakte Duplikate", "Beinahe-Duplikate"] }],
  ["seitentitel", { Seitentitel: ["Alle", "Fehlt", "Duplikat", "Über 60 Zeichen", "Außerhalb von <head>"] }],
  ["extern", { Übersicht: ["Externe durch robots.txt gesperrte URLs", "Externe URLs insgesamt"] }],
  // kanonischer englischer Name in deutscher Oberfläche: Filter, Tab-Kopfzeile, Summary-Zeile
  ["duplicate", { Seitentitel: ["Duplikat"], Inhalt: ["Exakte Duplikate", "Beinahe-Duplikate"], PageSpeed: ["Doppeltes JavaScript"] }],
  ["Page Titles", { Seitentitel: ["Alle", "Fehlt", "Duplikat", "Über 60 Zeichen", "Außerhalb von <head>"] }],
  ["total urls encountered", { Übersicht: ["Gefundene URLs insgesamt"] }],
  // Umlaute und ß in beiden Schreibweisen
  ["über 60", { Seitentitel: ["Über 60 Zeichen"] }],
  ["ÜBER 60", { Seitentitel: ["Über 60 Zeichen"] }],
  ["GRÖß", { PageSpeed: ["DOM-Größe optimieren"] }],
  ["rückverweise", { Hreflang: ["Rückverweise fehlen"] }],
  ["AUßERHALB", { Seitentitel: ["Außerhalb von <head>"] }],
])("German interface: „%s“ matches the shown and the canonical name", async (text, expected) => {
  await mount("de");
  const summary = Object.keys(tree())[0]!;
  search(text);
  const { Übersicht, ...rest } = expected as Record<string, string[]>;
  expect(tree()).toEqual({ ...(Übersicht ? { [summary]: Übersicht } : {}), ...rest });
});

// spec: UI-149
// acceptance: independent
it.each([
  ["(4XX)", { "Response Codes": ["Client Error (4XX)"] }],
  ["<head>", { "Page Titles": ["Outside <head>"] }],
  ["(", { "Response Codes": ["Client Error (4XX)", "Server Error (5XX)"] }],
  ["robots.txt", ROBOTS],
  // Sonderzeichen sind Text, keine Muster.
  ["robots?txt", {}], [".*", {}], ["[a-z]", {}], ["\\d", {}], ["dup|missing", {}], ["*", {}], ["%", {}], ["&lt;", {}],
])("special characters are plain text: „%s“", async (text, expected) => {
  await mount();
  search(text);
  expect(tree()).toEqual(expected);
  if (Object.keys(expected).length === 0) expect(screen.getByText("No filters found")).toBeVisible();
});

// spec: UI-149
// acceptance: independent
it("only blanks are no search: the whole tree stays", async () => {
  await mount();
  const full = tree();
  search("   ");
  expect(tree()).toEqual(full);
  expect(screen.queryByText("No filters found")).toBeNull();
});

// spec: UI-149
// acceptance: independent
it.each([["en", "No filters found", "Clear search"], ["de", "Keine Filter gefunden", "Suche löschen"]] as const)("%s: no match shows the hint and a button that clears the search", async (lang, hint, clear) => {
  await mount(lang);
  const full = tree();
  search("xyz");
  expect(tree()).toEqual({});
  expect(screen.getByText(hint)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: clear }));
  expect(box()).toHaveValue("");
  expect(tree()).toEqual(full);
  expect(screen.queryByText(hint)).toBeNull();
});

// spec: UI-149
// acceptance: independent
it("highlights the match in filter, tab and Summary names and nowhere else", async () => {
  await mount();
  expect(marks(document.body)).toEqual([]);
  search("DUP");
  expect(marks(row("Page Titles", "Duplicate"))).toEqual(["Dup"]);
  expect(marks(row("Content", "Exact Duplicates"))).toEqual(["Dup"]);
  // Der zugängliche Name der Zeile bleibt der ganze Name.
  expect(within(screen.getByRole("table", { name: "Page Titles" })).getByRole("button", { name: "Duplicate" })).toBeInTheDocument();
  search("robots");
  expect(marks(row("Summary", "Total Internal Blocked by robots.txt"))).toEqual(["robots"]);
  search("hreflang");
  expect(marks(screen.getByRole("button", { name: "Hreflang" }))).toEqual(["Hreflang"]);
  expect(marks(row("Hreflang", "Contains Hreflang"))).toEqual(["Hreflang"]);
  expect(marks(row("Hreflang", "All"))).toEqual([]);
});

// spec: UI-149
// acceptance: independent
it("counts and percentages do not change, and searching asks the core for nothing", async () => {
  await mount();
  const before = { dup: values("Page Titles", "Duplicate"), low: values("Content", "Low Content Pages"), robots: values("Summary", "Total Internal Blocked by robots.txt"), near: values("Content", "Near Duplicates") };
  expect(before.dup).toEqual(["2", "8.0 %"]);
  const calls = core.calls.length;
  search("dup");
  expect(values("Page Titles", "Duplicate")).toEqual(before.dup);
  expect(values("Content", "Near Duplicates")).toEqual(before.near);
  search("low content");
  expect(values("Content", "Low Content Pages")).toEqual(before.low);
  search("robots");
  expect(values("Summary", "Total Internal Blocked by robots.txt")).toEqual(before.robots);
  search("xyz");
  search("");
  expect(core.calls.slice(calls).filter(c => /^(sidebar|catalog|view)\./.test(c.cmd))).toEqual([]);
});

// spec: UI-149
// spec: UI-061
// acceptance: independent
it("opens collapsed blocks for the duration of the search and restores the former state afterwards", async () => {
  await mount();
  const toggle = (label: string) => fireEvent.click(screen.getByRole("button", { name: label }));
  toggle("Collapse Page Titles");
  toggle("Collapse Hreflang");
  await waitFor(() => expect(Object.keys(tree())).toEqual(["Summary", "Internal", "Response Codes", "Content", "PageSpeed"]));
  search("dup");
  expect(tree()).toEqual(DUP);
  // Kopfzeile getroffen, Block vorher zugeklappt: alle Filter sind sichtbar.
  search("hreflang");
  expect(tree()).toEqual(HREFLANG);
  search("");
  expect(Object.keys(tree())).toEqual(["Summary", "Internal", "Response Codes", "Content", "PageSpeed"]);
  expect(screen.getByRole("button", { name: "Expand Page Titles" })).toHaveAttribute("aria-expanded", "false");
  toggle("Expand Page Titles");
  toggle("Expand Hreflang");
  await waitFor(() => expect(Object.keys(tree())).toHaveLength(7));
});

// spec: UI-149
// spec: UI-102
// acceptance: independent
it("a selection hidden by the search is kept with its chart and is back after clearing", async () => {
  await mount();
  fireEvent.click(name("Page Titles", "Missing"));
  expect(name("Page Titles", "Missing")).toHaveAttribute("aria-current", "true");
  const chart = screen.getByRole("region", { name: "Chart of the selected entry" });
  const before = chart.textContent;
  expect(before).toContain("Page Titles");
  search("hreflang");
  expect(tree()).toEqual(HREFLANG);
  expect(document.querySelector('[data-ovc-entry][aria-current="true"]')).toBeNull();
  expect(screen.getByRole("region", { name: "Chart of the selected entry" })).toHaveTextContent(before!, { normalizeWhitespace: false });
  search("");
  expect(name("Page Titles", "Missing")).toHaveAttribute("aria-current", "true");
});

// spec: UI-149
// spec: UI-060
// spec: UI-102
// acceptance: independent
it("a click on a filtered row selects it, navigates and shows its chart as usual", async () => {
  await mount();
  search("dup");
  fireEvent.click(name("Content", "Exact Duplicates"));
  expect(useSidebarNavigation.getState().target?.spec).toMatchObject({ tab: "Content", filter: "Exact Duplicates" });
  expect(name("Content", "Exact Duplicates")).toHaveAttribute("aria-current", "true");
  expect(screen.getByRole("region", { name: "Chart of the selected entry" })).toHaveTextContent("Content");
  // Die Suche bleibt stehen.
  expect(box()).toHaveValue("dup");
  expect(tree()).toEqual(DUP);
});

// spec: UI-149
// acceptance: independent
it("arrow down and up walk the visible rows only", async () => {
  await mount();
  search("dup");
  const press = (key: string) => { fireEvent.keyDown(document.activeElement!, { key }); return document.activeElement!.textContent; };
  act(() => screen.getByRole("button", { name: "Page Titles" }).focus());
  const down = ["Duplicate", "Content", "Exact Duplicates", "Near Duplicates", "PageSpeed", "Duplicated JavaScript"];
  expect(down.map(() => press("ArrowDown"))).toEqual(down);
  // Am Ende bleibt der Fokus auf der letzten sichtbaren Zeile.
  expect(press("ArrowDown")).toBe("Duplicated JavaScript");
  expect(["PageSpeed", "Near Duplicates", "Exact Duplicates", "Content", "Duplicate", "Page Titles"].map(() => press("ArrowUp"))).toEqual(["PageSpeed", "Near Duplicates", "Exact Duplicates", "Content", "Duplicate", "Page Titles"]);
});

// spec: UI-149
// acceptance: independent
it("Esc clears the field and returns the focus to the tree, also without a match", async () => {
  await mount();
  const full = tree();
  for (const text of ["dup", "xyz"]) {
    act(() => box().focus());
    search(text);
    fireEvent.keyDown(box(), { key: "Escape", code: "Escape" });
    await waitFor(() => expect(box()).toHaveValue(""));
    expect(tree()).toEqual(full);
    const active = document.activeElement!;
    expect(active).not.toBe(box());
    expect(active.closest("table, section"), text).not.toBeNull();
    expect(screen.getByRole("tabpanel")).toContainElement(active as HTMLElement);
  }
});

// spec: UI-149
// acceptance: independent
it("the search text survives a change of the sidebar tab", async () => {
  await mount();
  search("dup");
  fireEvent.click(screen.getByRole("tab", { name: "Issues" }));
  await waitFor(() => expect(screen.queryByRole("table", { name: "Page Titles" })).toBeNull());
  fireEvent.click(screen.getByRole("tab", { name: "Overview" }));
  await screen.findByRole("table", { name: "Page Titles" });
  expect(box()).toHaveValue("dup");
  expect(tree()).toEqual(DUP);
});

// spec: UI-149
// spec: UI-018
// acceptance: independent
it("live updates during a crawl refresh the numbers while text, focus and the list of matches stay", async () => {
  useSession.setState({ crawl: tick.crawl as unknown as CrawlStatus });
  await mount();
  act(() => box().focus());
  search("dup");
  for (const [seq, count] of [[100, 7], [101, 0], [102, 1234]] as const) {
    answer = structuredClone(answer);
    const duplicate = answer.tabs.find(t => t.tab === "Page Titles")!.filters.find(f => f.id === "Duplicate")!;
    duplicate.count = count;
    duplicate.pct = 12.5;
    act(() => useSession.getState().applyTick({ ...tick, notices: [], seq, countsVersion: seq, issuesVersion: seq, sidebarVersion: seq } as unknown as Tick));
    await waitFor(() => expect(values("Page Titles", "Duplicate")).toEqual([count === 1234 ? "1,234" : String(count), "12.5 %"]));
    expect(tree()).toEqual(DUP);
    expect(box()).toHaveValue("dup");
    expect(box()).toHaveFocus();
  }
  search("");
  expect(Object.keys(tree())).toHaveLength(7);
});

// spec: UI-149
// spec: UI-102
// acceptance: independent
it("another crawl: field and tree agree, the numbers are those of the new crawl and the selection is dropped", async () => {
  await mount();
  fireEvent.click(name("Page Titles", "Duplicate"));
  search("dup");
  answer = structuredClone(answer);
  answer.tabs = answer.tabs.filter(t => t.tab !== "PageSpeed");
  answer.tabs.find(t => t.tab === "Page Titles")!.filters.find(f => f.id === "Duplicate")!.count = 9;
  act(() => useSession.getState().applyTick({ ...tick, notices: [], seq: 200, countsVersion: 200, issuesVersion: 200, sidebarVersion: 200, crawl: { ...tick.crawl, crawlId: "0198f3a0-7b5e-7cc2-9d11-5f2a2f0c1a12", phase: "completed" } } as unknown as Tick));
  await waitFor(() => expect(values("Page Titles", "Duplicate")[0]).toBe("9"));
  // Ob der Suchbegriff den Wechsel übersteht, legt die Spec nicht fest; Feld und Baum müssen aber zusammenpassen.
  if (box().value === "") expect(Object.keys(tree())).toEqual(["Summary", ...answer.tabs.map(t => t.tab)]);
  else expect(tree()).toEqual({ "Page Titles": DUP["Page Titles"], Content: DUP.Content });
  expect(name("Page Titles", "Duplicate")).not.toHaveAttribute("aria-current");
});
