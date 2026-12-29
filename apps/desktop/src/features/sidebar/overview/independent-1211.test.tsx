// acceptance: independent
// Unabhängige Abnahme Fix-Paket 1.1.1, Spec-Nachträge vom 11.12.2026 (nur aus docs/spec abgeleitet):
// - 05 UI-060 Nachtrag „Ganze Zeile als Klickziel“, „Summary-Zeilen“, „Summary-Zeilen und Auswahl“.
// - 05 UI-061 Nachtrag „Kennzeichnung nur bei Treffern“ (Typ-Symbol, Typ- und Prioritätstext nur bei Anzahl ≥ 1; live von 0 auf ≥ 1).
// Seitenleiste (SidebarFrame, Tab Overview) gegen den Mock-Kern; die Navigation wird am gemeinsamen Navigationsvertrag der Tabelle
// beobachtet (Ziel: Tab + Filter), die Auswahl (UI-102) an `aria-current` der Schaltfläche des Eintrags.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Providers } from "../../../app/Providers";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import type { CrawlStatus } from "../../../ipc/gen/CrawlStatus";
import type { FilterInfo } from "../../../ipc/gen/FilterInfo";
import type { OverviewDto } from "../../../ipc/gen/OverviewDto";
import type { Tick } from "../../../ipc/gen/Tick";
import tick from "../../../ipc/__fixtures__/Tick.json";
import { SidebarFrame } from "../frame/SidebarFrame";
import { useSidebarNavigation } from "../frame/state";
import { useOverviewSelection } from "./selection";

type Issue = FilterInfo["issue"];
const ready = { kind: "ready" } as const;
const filter = (id: string, count: number | null, extra: Partial<FilterInfo> = {}): FilterInfo =>
  ({ id, labelTemplate: id, params: {}, count, pct: count == null ? null : (count / 25) * 100, state: ready, issue: null, ...extra });
const OPPORTUNITY: Issue = { issueType: "opportunity", priority: "medium" };
const ISSUE_HIGH: Issue = { issueType: "issue", priority: "high" };
const WARNING_LOW: Issue = { issueType: "warning", priority: "low" };

const SUMMARY = [
  { key: "Total URLs Encountered", count: 29, pct: 100 },
  { key: "Total URLs Crawled", count: 25, pct: 86.2 },
  { key: "Total Internal Blocked by robots.txt", count: 2, pct: 6.9 },
  { key: "Total External Blocked by robots.txt", count: 0, pct: 0 },
  { key: "Total URLs Displayed", count: 27, pct: 93.1 },
  { key: "Total Internal URLs", count: 25, pct: 86.2 },
  { key: "Total External URLs", count: 2, pct: 6.9 },
  { key: "Total Internal Indexable URLs", count: 23, pct: 79.3 },
  { key: "Total Internal Non-Indexable URLs", count: 1, pct: 3.4 },
];
const SUMMARY_EN = SUMMARY.map(s => s.key);
const SUMMARY_DE = [
  "Gefundene URLs insgesamt", "Gecrawlte URLs insgesamt", "Interne durch robots.txt gesperrte URLs", "Externe durch robots.txt gesperrte URLs",
  "Angezeigte URLs insgesamt", "Interne URLs insgesamt", "Externe URLs insgesamt", "Interne indexierbare URLs", "Interne nicht indexierbare URLs",
];

/** Overview-Antwort; `duplicate` ist die Anzahl des Issue-Filters `Page Titles: Duplicate`. */
function overview(duplicate: number | null = 2): OverviewDto {
  return {
    summary: SUMMARY,
    tabs: [
      { tab: "Internal", filters: [filter("All", 25), filter("HTML", 20)] },
      { tab: "Page Titles", filters: [
        filter("All", 25),
        filter("Duplicate", duplicate, { issue: OPPORTUNITY }),
        filter("Missing", 0, { issue: ISSUE_HIGH }),
        filter("Multiple", 3, { issue: ISSUE_HIGH }),
        filter("Outside <head>", null, { issue: WARNING_LOW, state: { kind: "needsRecrawl" } }),
      ] },
      { tab: "Canonicals", filters: [
        filter("All", 25),
        filter("Unlinked", null, { issue: WARNING_LOW, state: { kind: "needsCrawlAnalysis" }, analysisStep: "canonicals" }),
        filter("Missing", 5),
      ] },
    ],
  } as unknown as OverviewDto;
}

let core: MockCore;
let answer: OverviewDto;
beforeEach(async () => {
  core = new MockCore();
  answer = overview();
  core.handlers.set("sidebar.overview", () => structuredClone(answer));
  core.handlers.set("sidebar.issues", () => []);
  core.handlers.set("analysis.status", () => ({ running: false, steps: [{ step: "link_score", state: "done", stale: false }] }));
  core.handlers.set("analysis.start", () => ({ opId: "analysis-1", labelKey: "analysis", cancellable: true }));
  setClient(createClient(core.transport()));
  useSession.setState({ seq: -1, crawl: tick.crawl as CrawlStatus, analysis: null, countsVersion: 1, issuesVersion: 1, sidebarVersion: 1, ops: {} });
  useSidebarNavigation.setState({ scope: {}, target: null });
  useOverviewSelection.setState({ crawl: null, entry: null });
  useTabs.setState({ view: "tabs" });
  await setLanguage("en");
});
afterEach(async () => { cleanup(); setClient(null); await setLanguage("en"); });

const target = () => {
  const t = useSidebarNavigation.getState().target;
  return t ? { tab: t.spec.tab, filter: t.spec.filter } : null;
};
async function mount() {
  render(<Providers><SidebarFrame /></Providers>);
  await screen.findByRole("table", { name: /^(Summary|Zusammenfassung)$/ });
}
const tabTable = (tab: string) => screen.getByRole("table", { name: tab });
function filterRow(tab: string, name: string): HTMLElement {
  const button = within(tabTable(tab)).getByRole("button", { name });
  return button.closest("tr") as HTMLElement;
}
function summaryRow(name: string): HTMLElement {
  const table = screen.getByRole("table", { name: /^(Summary|Zusammenfassung)$/ });
  return within(table).getByRole("rowheader", { name }).closest("tr") as HTMLElement;
}
const cells = (row: HTMLElement) => within(row).getAllByRole("cell");
const isSelected = (button: HTMLElement) => button.getAttribute("aria-current") === "true";
const allSelected = () => [...document.querySelectorAll('[aria-current="true"]')];

describe("UI-060 Nachtrag: ganze Zeile als Klickziel", () => {
  // spec: UI-060
  it("a click on the count sets tab and filter like the name and selects the row (UI-102)", async () => {
    await mount();
    const row = filterRow("Canonicals", "Missing");
    fireEvent.click(cells(row)[0]!);
    expect(target()).toEqual({ tab: "Canonicals", filter: "Missing" });
    expect(isSelected(within(row).getByRole("button", { name: "Missing" }))).toBe(true);
  });

  // spec: UI-060
  it("a click on the share sets tab and filter like the name and selects the row", async () => {
    await mount();
    const row = filterRow("Page Titles", "Multiple");
    fireEvent.click(cells(row)[1]!);
    expect(target()).toEqual({ tab: "Page Titles", filter: "Multiple" });
    expect(isSelected(within(row).getByRole("button", { name: "Multiple" }))).toBe(true);
  });

  // spec: UI-060
  it("count click and name click give the same target and the same selection", async () => {
    await mount();
    fireEvent.click(within(filterRow("Internal", "HTML")).getByRole("button", { name: "HTML" }));
    const byName = target();
    const selectedByName = allSelected();
    act(() => { useSidebarNavigation.setState({ target: null }); useOverviewSelection.setState({ entry: null }); });
    fireEvent.click(cells(filterRow("Internal", "HTML"))[0]!);
    expect(target()).toEqual(byName);
    expect(allSelected()).toEqual(selectedByName);
  });

  // spec: UI-060
  it("every click on the count is a new navigation (a second click after a user change applies again)", async () => {
    await mount();
    const row = filterRow("Canonicals", "Missing");
    fireEvent.click(cells(row)[0]!);
    const first = useSidebarNavigation.getState().target;
    fireEvent.click(cells(row)[0]!);
    const second = useSidebarNavigation.getState().target;
    expect(second).not.toBe(first);
    expect(target()).toEqual({ tab: "Canonicals", filter: "Missing" });
  });

  // spec: UI-060
  it("keyboard and assistive technology: one button per row (the name); row and cells are no extra controls", async () => {
    await mount();
    for (const [tab, name] of [["Internal", "HTML"], ["Canonicals", "Missing"], ["Page Titles", "Duplicate"]] as const) {
      const row = filterRow(tab, name);
      expect(within(row).getAllByRole("button").map(b => b.textContent)).toEqual([name]);
      expect(row.getAttribute("role")).toBeNull();
      expect(row.tabIndex).toBeLessThan(0);
      for (const cell of cells(row)) {
        expect(cell.tabIndex).toBeLessThan(0);
        expect(cell.getAttribute("role")).toBeNull();
      }
    }
  });

  // spec: UI-060
  it("a mark with its own action keeps its action: „Crawl analysis required“ starts the crawl analysis", async () => {
    await mount();
    const row = filterRow("Canonicals", "Unlinked");
    const buttons = within(row).getAllByRole("button");
    expect(buttons[0]).toHaveTextContent("Unlinked");
    const action = within(row).getByRole("button", { name: "Crawl analysis required" });
    fireEvent.click(action);
    await waitFor(() => expect(core.calls.some(c => c.cmd === "analysis.start")).toBe(true));
  });
});

describe("UI-060 Nachtrag: Summary-Zeilen", () => {
  // spec: UI-060
  it("Total Internal URLs → Internal/All (whole row, the name is the button)", async () => {
    await mount();
    const row = summaryRow("Total Internal URLs");
    expect(within(row).getAllByRole("button").map(b => b.textContent)).toEqual(["Total Internal URLs"]);
    fireEvent.click(cells(row)[0]!);
    expect(target()).toEqual({ tab: "Internal", filter: "All" });
    act(() => useSidebarNavigation.setState({ target: null }));
    fireEvent.click(cells(row)[1]!);
    expect(target()).toEqual({ tab: "Internal", filter: "All" });
    act(() => useSidebarNavigation.setState({ target: null }));
    fireEvent.click(within(row).getByRole("button", { name: "Total Internal URLs" }));
    expect(target()).toEqual({ tab: "Internal", filter: "All" });
  });

  // spec: UI-060
  it("Total External URLs → External/All (whole row, the name is the button)", async () => {
    await mount();
    const row = summaryRow("Total External URLs");
    expect(within(row).getAllByRole("button").map(b => b.textContent)).toEqual(["Total External URLs"]);
    fireEvent.click(cells(row)[0]!);
    expect(target()).toEqual({ tab: "External", filter: "All" });
    act(() => useSidebarNavigation.setState({ target: null }));
    fireEvent.click(within(row).getByRole("button", { name: "Total External URLs" }));
    expect(target()).toEqual({ tab: "External", filter: "All" });
  });

  // spec: UI-060
  it("Total URLs Crawled and the other Summary rows stay without navigation and without a button", async () => {
    await mount();
    for (const name of SUMMARY_EN.filter(n => n !== "Total Internal URLs" && n !== "Total External URLs")) {
      const row = summaryRow(name);
      expect(within(row).queryAllByRole("button")).toHaveLength(0);
      fireEvent.click(within(row).getByRole("rowheader"));
      for (const cell of cells(row)) fireEvent.click(cell);
    }
    expect(target()).toBeNull();
  });

  // spec: UI-060
  it("German UI: Interne/Externe URLs insgesamt navigate, Gecrawlte URLs insgesamt does not", async () => {
    await setLanguage("de");
    await mount();
    fireEvent.click(cells(summaryRow(SUMMARY_DE[5]!))[0]!);
    expect(target()).toEqual({ tab: "Internal", filter: "All" });
    fireEvent.click(cells(summaryRow(SUMMARY_DE[6]!))[0]!);
    expect(target()).toEqual({ tab: "External", filter: "All" });
    act(() => useSidebarNavigation.setState({ target: null }));
    fireEvent.click(cells(summaryRow(SUMMARY_DE[1]!))[0]!);
    expect(target()).toBeNull();
    expect(within(summaryRow(SUMMARY_DE[5]!)).getByRole("button", { name: SUMMARY_DE[5] })).toBeInTheDocument();
  });
});

describe("UI-060 Nachtrag: Summary-Zeilen und Auswahl", () => {
  // spec: UI-060
  it("a Summary click navigates but leaves the selected filter row selected", async () => {
    await mount();
    const selected = within(filterRow("Canonicals", "Missing")).getByRole("button", { name: "Missing" });
    fireEvent.click(selected);
    expect(isSelected(selected)).toBe(true);
    const before = allSelected();
    fireEvent.click(cells(summaryRow("Total External URLs"))[0]!);
    expect(target()).toEqual({ tab: "External", filter: "All" });
    expect(allSelected()).toEqual(before);
    fireEvent.click(within(summaryRow("Total Internal URLs")).getByRole("button", { name: "Total Internal URLs" }));
    expect(target()).toEqual({ tab: "Internal", filter: "All" });
    expect(allSelected()).toEqual(before);
  });

  // spec: UI-060
  it("without a selection a Summary click selects nothing (neither the Summary block nor a row)", async () => {
    await mount();
    fireEvent.click(cells(summaryRow("Total Internal URLs"))[0]!);
    expect(target()).toEqual({ tab: "Internal", filter: "All" });
    expect(allSelected()).toEqual([]);
    expect(useOverviewSelection.getState().entry).toBeNull();
  });

  // spec: UI-060
  it("a selected tab block stays selected across a Summary click", async () => {
    await mount();
    const group = screen.getAllByRole("button", { name: "Page Titles" }).find(b => !b.hasAttribute("aria-expanded"))!;
    fireEvent.click(group);
    expect(isSelected(group)).toBe(true);
    fireEvent.click(cells(summaryRow("Total External URLs"))[1]!);
    expect(isSelected(group)).toBe(true);
    expect(allSelected()).toEqual([group]);
  });
});

describe("UI-061 Nachtrag: Kennzeichnung nur bei Treffern", () => {
  const TYPE_TEXT = /Issue|Warning|Opportunity|Fehler|Warnung|Verbesserung/;
  const PRIORITY_TEXT = /High|Medium|Low|Hoch|Mittel|Niedrig/;
  /** Typ-Symbol: das farbige Symbol des Issue-Typs (UI-064) in der Zeile. */
  const typeSymbols = (row: HTMLElement) => [...row.querySelectorAll("svg")].filter(svg => /--os-issue-type-/.test(svg.innerHTML));
  const nameCell = (row: HTMLElement) => within(row).getByRole("rowheader");

  // spec: UI-061
  it("an issue filter with count 0 shows neither type symbol nor type/priority text", async () => {
    await mount();
    const row = filterRow("Page Titles", "Missing");
    expect(cells(row)[0]).toHaveTextContent("0");
    expect(nameCell(row).textContent).not.toMatch(TYPE_TEXT);
    expect(nameCell(row).textContent).not.toMatch(PRIORITY_TEXT);
    expect(typeSymbols(row)).toHaveLength(0);
  });

  // spec: UI-061
  it("the same kind of filter with count ≥ 1 shows type symbol, type and priority text", async () => {
    await mount();
    const issue = filterRow("Page Titles", "Multiple");
    expect(nameCell(issue)).toHaveTextContent("Issue");
    expect(nameCell(issue)).toHaveTextContent("High");
    expect(typeSymbols(issue)).toHaveLength(1);
    const opportunity = filterRow("Page Titles", "Duplicate");
    expect(nameCell(opportunity)).toHaveTextContent("Opportunity");
    expect(nameCell(opportunity)).toHaveTextContent("Medium");
    expect(typeSymbols(opportunity)).toHaveLength(1);
  });

  // spec: UI-061
  it("with „–“ (missing prerequisite or pending analysis) there is no mark", async () => {
    await mount();
    for (const [tab, name] of [["Canonicals", "Unlinked"], ["Page Titles", "Outside <head>"]] as const) {
      const row = filterRow(tab, name);
      expect(cells(row)[0]).toHaveTextContent("–");
      expect(nameCell(row).textContent).not.toMatch(TYPE_TEXT);
      expect(nameCell(row).textContent).not.toMatch(PRIORITY_TEXT);
      expect(typeSymbols(row)).toHaveLength(0);
    }
  });

  // spec: UI-061
  it("a ready filter with count „–“ (not yet counted) has no mark", async () => {
    answer = overview(null);
    await mount();
    const row = filterRow("Page Titles", "Duplicate");
    expect(cells(row)[0]).toHaveTextContent("–");
    expect(nameCell(row).textContent).not.toMatch(TYPE_TEXT);
    expect(typeSymbols(row)).toHaveLength(0);
  });

  // spec: UI-061
  // spec: UI-018
  it("count rising from 0 to ≥ 1 during the crawl: the mark appears with the next update", async () => {
    answer = overview(0);
    await mount();
    expect(typeSymbols(filterRow("Page Titles", "Duplicate"))).toHaveLength(0);
    expect(nameCell(filterRow("Page Titles", "Duplicate")).textContent).not.toMatch(TYPE_TEXT);
    answer = overview(1);
    act(() => useSession.getState().applyTick({ ...tick, seq: 30, countsVersion: 30, issuesVersion: 30, sidebarVersion: 30 } as unknown as Tick));
    await waitFor(() => expect(cells(filterRow("Page Titles", "Duplicate"))[0]).toHaveTextContent("1"));
    const row = filterRow("Page Titles", "Duplicate");
    expect(nameCell(row)).toHaveTextContent("Opportunity");
    expect(nameCell(row)).toHaveTextContent("Medium");
    expect(typeSymbols(row)).toHaveLength(1);
  });

  // spec: UI-061
  it("count falling back to 0 with an update removes the mark again", async () => {
    await mount();
    expect(typeSymbols(filterRow("Page Titles", "Duplicate"))).toHaveLength(1);
    answer = overview(0);
    act(() => useSession.getState().applyTick({ ...tick, seq: 31, countsVersion: 31, issuesVersion: 31, sidebarVersion: 31 } as unknown as Tick));
    await waitFor(() => expect(cells(filterRow("Page Titles", "Duplicate"))[0]).toHaveTextContent("0"));
    expect(typeSymbols(filterRow("Page Titles", "Duplicate"))).toHaveLength(0);
    expect(nameCell(filterRow("Page Titles", "Duplicate")).textContent).not.toMatch(TYPE_TEXT);
  });

  // spec: UI-061
  it("German UI: Verbesserung · Mittel only at count ≥ 1", async () => {
    await setLanguage("de");
    await mount();
    const zero = filterRow("Seitentitel", "Fehlt");
    expect(nameCell(zero).textContent).not.toMatch(/Fehler|Hoch/);
    expect(typeSymbols(zero)).toHaveLength(0);
    const hit = filterRow("Seitentitel", "Duplikat");
    expect(nameCell(hit)).toHaveTextContent("Verbesserung");
    expect(nameCell(hit)).toHaveTextContent("Mittel");
    expect(typeSymbols(hit)).toHaveLength(1);
  });
});
