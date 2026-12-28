// Unabhängige Abnahme UI-151, Issues-Tab: Auswahl „Anzeigen“, Kennzeichen „aus“ und „angepasst“ mit Tooltip, Kontextmenü mit
// „Issue anpassen…“, „Issue abschalten“ und (Klarstellung vom 29.12.2026) „Issue einschalten“.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { Providers } from "../../../app/Providers";
import { setLanguage } from "../../../i18n";
import { createClient, setClient } from "../../../ipc/client";
import type { IssueCatalogEntry } from "../../../ipc/gen/IssueCatalogEntry";
import type { IssueRow } from "../../../ipc/gen/IssueRow";
import type { IssuesArgs } from "../../../ipc/gen/IssuesArgs";
import { MockCore } from "../../../ipc/transport/mock";
import { useSession } from "../../../state/session";
import { ConfigHost } from "../../config/frame/ConfigHost";
import { closeConfig } from "../../config/frame/store";
import { installConfigCore, withConfig, type FakeConfigCore } from "../../config/frame/testing";
import { Issues } from "./Issues";

type Override = { id: string; enabled?: boolean; type?: string; priority?: string };
const COUNTS: Record<string, number> = { "page-titles-duplicate": 2, "images-missing-alt-text": 1, "images-missing-title-attribute": 1, "h1-missing": 0 };
const entry = (id: string, tab: string, filter: string, type: IssueCatalogEntry["type"], priority: IssueCatalogEntry["priority"], enabled = true): IssueCatalogEntry => ({ id, tab, filter, labelTemplate: filter, type, priority, enabled });
const CATALOG = [
  entry("page-titles-duplicate", "Page Titles", "Duplicate", "opportunity", "medium"),
  entry("images-missing-alt-text", "Images", "Missing Alt Text", "issue", "low"),
  entry("images-missing-title-attribute", "Images", "Missing Title Attribute", "opportunity", "low", false),
  entry("h1-missing", "H1", "Missing", "issue", "medium"),
];
const TWINS = "Page Titles: Duplicate";
const ALT = "Images: Missing Alt Text";
const IMAGE_TITLE = "Images: Missing Title Attribute";

let core: MockCore;
let fake: FakeConfigCore;
/** Der Kern nach UI-151 im Kleinen: wirksame Einstufung, „gefunden“ ab einer URL, „alle“, „abgeschaltet“. */
function answer(args: IssuesArgs): IssueRow[] {
  const list = ((fake.config.issues as Record<string, unknown>).overrides ?? []) as Override[];
  return CATALOG.flatMap((e): IssueRow[] => {
    const o = list.find((x) => x.id === e.id);
    const enabled = o?.enabled ?? e.enabled;
    const type = (o?.type?.toLowerCase() ?? e.type) as IssueRow["type"];
    const priority = (o?.priority?.toLowerCase() ?? e.priority) as IssueRow["priority"];
    const count = COUNTS[e.id]!;
    const show = args.show ?? "found";
    if (show === "found" ? !enabled || count === 0 : show === "disabled" && enabled) return [];
    if ((args.type && args.type !== type) || (args.priority && args.priority !== priority)) return [];
    const customised = type !== e.type || priority !== e.priority || (enabled && !e.enabled);
    return [{ id: `${e.tab}/${e.filter}`, tab: e.tab, filter: e.filter, type, priority, count, pct: count, segmentShares: [], ...(!enabled && { disabled: true }), ...(customised && { standard: { issueType: e.type, priority: e.priority } }) }];
  });
}

async function show(overrides: Override[], lang: "de" | "en" = "en") {
  core = new MockCore();
  fake = installConfigCore(core, withConfig(overrides.length ? { "issues.overrides": overrides } : {}));
  core.handlers.set("sidebar.issues", (args) => answer(args as IssuesArgs));
  core.handlers.set("config.issueCatalog", () => structuredClone(CATALOG));
  core.handlers.set("catalog.tabs", () => []);
  setClient(createClient(core.transport("main")));
  await setLanguage(lang);
  render(<Providers><Issues needsAnalysis={false} /><ConfigHost /></Providers>);
  await waitFor(() => expect(lines().length).toBeGreaterThan(0));
}
beforeEach(() => useSession.setState({ seq: -1, crawl: { crawlId: "c-ui151", phase: "completed", owner: { kind: "app", live: true, controllable: true } } as never, issuesVersion: 1, sidebarVersion: 1, ops: {} }));
afterEach(() => {
  act(() => closeConfig());
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null });
});

/** Namen der Zeilen in ihrer Reihenfolge. */
const lines = () => screen.queryAllByRole("rowheader").map((h) => within(h).getAllByRole("button")[0]!.textContent);
const line = (name: string) => screen.getAllByRole("rowheader").find((h) => within(h).queryByRole("button", { name }))!.closest("tr")!;
const select = (name: string, value: string) => {
  const box = screen.getByRole("combobox", { name }) as HTMLSelectElement;
  fireEvent.change(box, { target: { value: [...box.options].find((o) => o.textContent === value)!.value } });
};
const stored = () => (fake.config.issues as Record<string, unknown>).overrides;
async function menu(name: string) {
  fireEvent.contextMenu(within(line(name)).getByRole("button", { name }));
  return screen.findByRole("menu");
}

// spec: UI-151
// spec: UI-062
// acceptance: independent
it("„Anzeigen“ switches between found, all and disabled and works together with the other filters", async () => {
  await show([{ id: "page-titles-duplicate", enabled: false }], "de");
  const box = screen.getByRole("combobox", { name: "Anzeigen" }) as HTMLSelectElement;
  expect([...box.options].map((o) => o.textContent)).toEqual(["Im Crawl gefunden", "Alle", "Abgeschaltet"]);
  expect(box.selectedOptions[0]).toHaveTextContent("Im Crawl gefunden");
  expect(lines()).toHaveLength(1);

  select("Anzeigen", "Alle");
  await waitFor(() => expect(lines()).toHaveLength(4));
  expect(screen.getAllByRole("rowheader").map((h) => h.closest("tr")!.cells[3]!.textContent)).toContain("0");
  select("Anzeigen", "Abgeschaltet");
  await waitFor(() => expect(lines()).toHaveLength(2));
  const twins = screen.getAllByRole("rowheader")[0]!.closest("tr")!;
  expect(twins.cells[3]).toHaveTextContent(/^2$/);
  expect(within(twins).getByText("aus", { exact: true })).toBeVisible();

  select("Priorität", "Niedrig");
  await waitFor(() => expect(lines()).toHaveLength(1));
  select("Priorität", "Alle");
  await waitFor(() => expect(lines()).toHaveLength(2));
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "Missing Title Attribute" } });
  await waitFor(() => expect(lines()).toHaveLength(1));
});

// spec: UI-151
// spec: UI-062
// acceptance: independent
it("a changed issue is sorted by its new rating and names its default in the tooltip", async () => {
  await show([{ id: "images-missing-alt-text", type: "Warning", priority: "High" }, { id: "images-missing-title-attribute", enabled: true }]);
  expect(lines()).toEqual([ALT, TWINS, IMAGE_TITLE]);
  const mark = within(line(ALT)).getByText("customised", { exact: true });
  expect(mark.closest("[title]")).toHaveAttribute("title", "Default: Issue/Low");
  expect(line(ALT).cells[1]).toHaveTextContent("Warning");
  expect(line(ALT).cells[2]).toHaveTextContent("High");
  // Eingeschaltet, obwohl ab Werk aus: auch das ist eine Anpassung; ein unverändertes Issue trägt kein Kennzeichen.
  expect(within(line(IMAGE_TITLE)).getByText("customised", { exact: true })).toBeVisible();
  expect(within(line(TWINS)).queryByText("customised", { exact: true })).toBeNull();
  expect(screen.queryByText("off", { exact: true })).toBeNull();
});

// spec: UI-151
// acceptance: independent
it("„Issue abschalten“ in the context menu turns the issue off and the row disappears", async () => {
  await show([{ id: "images-missing-alt-text", priority: "High" }]);
  fireEvent.click(within(await menu(TWINS)).getByRole("menuitem", { name: "Turn off issue" }));
  await waitFor(() => expect(lines()).toEqual([ALT]));
  expect(stored()).toEqual([{ id: "images-missing-alt-text", priority: "High" }, { id: "page-titles-duplicate", enabled: false }]);
});

// spec: UI-151
// acceptance: independent
it("„Issue anpassen…“ opens the page on that entry", async () => {
  await show([]);
  fireEvent.click(within(await menu(ALT)).getByRole("menuitem", { name: /^Customise issue/ }));
  const dialog = await screen.findByRole("dialog", { name: "Crawl configuration" });
  const header = await within(dialog).findByRole("rowheader", { name: ALT });
  await waitFor(() => expect(header.closest("tr")).toContainElement(document.activeElement as HTMLElement));
});

for (const [name, overrides, after] of [
  ["Seitentitel", [{ id: "page-titles-duplicate", enabled: false }], undefined],
  ["Bilder", [], [{ id: "images-missing-title-attribute", enabled: true }]],
] as const) {
  // spec: UI-151
  // acceptance: independent
  // Klarstellung: Bei einer abgeschalteten Zeile steht statt „Issue abschalten“ der Eintrag „Issue einschalten“ – für ein vom Nutzer
  // und für ein ab Werk abgeschaltetes Issue.
  it(`a disabled row offers „Issue einschalten“ instead (${name})`, async () => {
    await show([...overrides], "de");
    select("Anzeigen", "Abgeschaltet");
    const id = overrides.length ? "Page Titles/Duplicate" : "Images/Missing Title Attribute";
    const count = overrides.length ? "2" : "1";
    await waitFor(() => expect(screen.getAllByText("aus", { exact: true }).length).toBeGreaterThan(0));
    const target = screen.getAllByRole("rowheader").map((h) => h.closest("tr")!).find((r) => r.cells[3]!.textContent === count)!;
    fireEvent.contextMenu(within(target).getAllByRole("button")[0]!);
    const items = within(await screen.findByRole("menu"));
    expect(items.queryByRole("menuitem", { name: /abschalten$/ }), id).toBeNull();
    fireEvent.click(items.getByRole("menuitem", { name: /einschalten$/ }));
    await waitFor(() => expect(core.calls.some((c) => c.cmd === "config.set")).toBe(true));
    expect(stored()).toEqual(after);
  });
}
