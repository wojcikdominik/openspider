// Seite „Issues“ und Issues-Tab mit angepassten Issues (UI-151) gegen den Mock-Kern.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Providers } from "../../../../app/Providers";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { CrawlStatus } from "../../../../ipc/gen/CrawlStatus";
import type { IssueCatalogEntry } from "../../../../ipc/gen/IssueCatalogEntry";
import type { IssueRow } from "../../../../ipc/gen/IssueRow";
import type { IssuesArgs } from "../../../../ipc/gen/IssuesArgs";
import tick from "../../../../ipc/__fixtures__/Tick.json";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { Issues } from "../../../sidebar/issues/Issues";
import { useSidebarNavigation } from "../../../sidebar/frame/state";
import { ConfigHost } from "../../frame/ConfigHost";
import { getPath, isLiveField, setPath } from "../../frame/model";
import { closeConfig, openConfig } from "../../frame/store";
import { installConfigCore, type FakeConfigCore } from "../../frame/testing";
import { change, deviates, effective, reset, type IssueOverride } from "./model";

const entry = (id: string, tab: string, filter: string, extra: Partial<IssueCatalogEntry> = {}): IssueCatalogEntry =>
  ({ id, tab, filter, labelTemplate: filter, type: "issue", priority: "low", enabled: true, ...extra });
const DUPLICATE = entry("page-titles-duplicate", "Page Titles", "Duplicate", { type: "opportunity", priority: "medium" });
const ALT = entry("images-missing-alt-text", "Images", "Missing Alt Text");
const OFF = entry("images-missing-title-attribute", "Images", "Missing Title Attribute", { type: "opportunity", enabled: false });
const CATALOG = [DUPLICATE, ALT, OFF];

let core: MockCore;
let fake: FakeConfigCore;
const overrides = () => getPath(fake.config, "issues.overrides") as IssueOverride[] | undefined;
beforeEach(async () => {
  core = new MockCore();
  fake = installConfigCore(core);
  core.handlers.set("config.issueCatalog", () => CATALOG);
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
  useSession.setState({ crawl: null, ops: {}, analysis: null });
});
afterEach(() => { act(() => closeConfig()); cleanup(); setClient(null); });

describe("Regeln der Anpassung", () => {
  // spec: UI-151
  it("schreibt nur Abweichungen und lässt die leere Liste weg", () => {
    let list = change(ALT, undefined, { priority: "high", type: "issue" });
    expect(list).toEqual([{ id: ALT.id, priority: "High" }]);
    expect(effective(ALT, list)).toEqual({ enabled: true, type: "issue", priority: "high" });
    list = change(DUPLICATE, list, { enabled: false });
    expect(list).toHaveLength(2);
    expect(deviates(DUPLICATE, list)).toBe(true);
    list = change(ALT, list, { priority: "low" });
    expect(list).toEqual([{ id: DUPLICATE.id, enabled: false }]);
    expect(reset(list, DUPLICATE.id)).toBeUndefined();
    expect(change(OFF, undefined, { enabled: true })).toEqual([{ id: OFF.id, enabled: true }]);
  });

  // spec: UI-151, CRAWL-126
  it("ist während eines Crawls änderbar", () => {
    expect(isLiveField("issues.overrides")).toBe(true);
  });
});

describe("Seite „Issues“", () => {
  const open = async (anchor: string) => {
    render(<ConfigHost />);
    act(() => openConfig({ anchor }));
    return screen.findByRole("table", { name: "Issues" });
  };
  const ok = () => fireEvent.click(screen.getByRole("button", { name: "OK" }));

  // spec: UI-151
  it("ändert Typ, Priorität und Schalter und setzt einzeln oder ganz zurück", async () => {
    const table = await open("issues.overrides");
    expect(within(table).getAllByRole("row")).toHaveLength(4);
    fireEvent.change(within(table).getByLabelText("Priority of “Images: Missing Alt Text”"), { target: { value: "high" } });
    fireEvent.click(within(table).getByRole("switch", { name: "Show “Page Titles: Duplicate”" }));
    expect(within(table).getByRole("switch", { name: "Show “Images: Missing Title Attribute”" })).not.toBeChecked();
    expect(within(table).getAllByRole("button", { name: /^Reset “/ })).toHaveLength(2);
    fireEvent.click(within(table).getByRole("button", { name: "Reset “Page Titles: Duplicate”" }));
    expect(within(table).getByRole("switch", { name: "Show “Page Titles: Duplicate”" })).toBeChecked();
    ok();
    await waitFor(() => expect(overrides()).toEqual([{ id: ALT.id, priority: "High" }]));
  });

  // spec: UI-151
  it("„Alle zurücksetzen“ entfernt den Abschnitt aus der Konfiguration", async () => {
    fake.config = setPath(fake.config, "issues.overrides", [{ id: ALT.id, priority: "High" }]);
    await open("issues.overrides");
    fireEvent.click(screen.getByRole("button", { name: "Reset all" }));
    ok();
    await waitFor(() => expect(fake.setCalls).toHaveLength(1));
    expect(JSON.stringify(fake.setCalls[0])).not.toContain("overrides");
  });

  // spec: UI-151
  it("sucht im Namen und springt zum Issue des Kontextmenüs", async () => {
    const table = await open("issues.overrides.Images/Missing Alt Text");
    await waitFor(() => expect(within(table).getByLabelText("Type of “Images: Missing Alt Text”")).toHaveFocus());
    fireEvent.change(screen.getByRole("searchbox", { name: "Search issues" }), { target: { value: "duplicate" } });
    expect(within(table).getAllByRole("row")).toHaveLength(2);
  });
});

describe("Issues-Tab", () => {
  const row = (e: IssueCatalogEntry, extra: Partial<IssueRow> = {}): IssueRow =>
    ({ id: `${e.tab}/${e.labelTemplate}`, tab: e.tab, filter: e.labelTemplate, type: e.type, priority: e.priority, count: 2, pct: 8, segmentShares: [], ...extra });
  const rows = (show: IssuesArgs["show"]): IssueRow[] => {
    const off = !!overrides()?.some((o) => o.id === DUPLICATE.id && o.enabled === false);
    const all = [
      row(DUPLICATE, off ? { disabled: true } : {}),
      row(ALT, { priority: "high", standard: { issueType: "issue", priority: "low" } }),
      row(OFF, { count: 0, disabled: !overrides()?.some((o) => o.id === OFF.id && o.enabled) }),
    ];
    return all.filter((r) => (show === "all" ? true : show === "disabled" ? r.disabled : !r.disabled));
  };
  const mount = async () => {
    core.handlers.set("sidebar.issues", (args) => rows((args as IssuesArgs).show));
    core.handlers.set("catalog.tabs", () => []);
    useSession.setState({ crawl: tick.crawl as CrawlStatus, countsVersion: 1, issuesVersion: 1, sidebarVersion: 1 });
    useSidebarNavigation.setState({ scope: {}, target: null });
    render(<Providers><Issues needsAnalysis={false} /></Providers>);
    await screen.findByRole("button", { name: "Page Titles: Duplicate" });
  };
  const show = (value: string) => fireEvent.change(screen.getByLabelText("Show"), { target: { value } });

  // spec: UI-151, UI-062
  it("zeigt gefundene, alle oder abgeschaltete Issues mit ihren Kennzeichen", async () => {
    await mount();
    expect(core.calls.filter((c) => c.cmd === "sidebar.issues").at(-1)?.args).not.toHaveProperty("show");
    expect(screen.getByText("customised")).toHaveAttribute("title", "Default: Issue/Low");
    expect(screen.queryByRole("button", { name: "Images: Missing Title Attribute" })).toBeNull();
    show("all");
    const zero = (await screen.findByRole("button", { name: "Images: Missing Title Attribute" })).closest("tr")!;
    expect(zero).toHaveClass("os-sidebar-off");
    expect(within(zero).getByText("off")).toBeInTheDocument();
    show("disabled");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Page Titles: Duplicate" })).toBeNull());
  });

  // spec: UI-151, UI-110
  it("schaltet ein abgeschaltetes Issue über das Kontextmenü wieder ein", async () => {
    fake.config = setPath(fake.config, "issues.overrides", [{ id: ALT.id, priority: "High" }]);
    await mount();
    const choose = async (issue: string, item: string) => {
      fireEvent.contextMenu(await screen.findByRole("button", { name: issue }));
      fireEvent.click(await screen.findByRole("menuitem", { name: item }));
    };
    await choose("Page Titles: Duplicate", "Turn off issue");
    await waitFor(() => expect(overrides()).toHaveLength(2));
    show("disabled");
    // Katalogeintrag: Der Eintrag in der Liste entfällt, andere Anpassungen bleiben.
    await choose("Page Titles: Duplicate", "Turn on issue");
    await waitFor(() => expect(overrides()).toEqual([{ id: ALT.id, priority: "High" }]));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Page Titles: Duplicate" })).toBeNull());
    // Ab Werk abgeschaltet: Das Einschalten steht als Abweichung in der Liste.
    fireEvent.contextMenu(screen.getByRole("button", { name: "Images: Missing Title Attribute" }));
    expect(await screen.findByRole("menuitem", { name: "Turn on issue" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Turn off issue" })).toBeNull();
    fireEvent.click(screen.getByRole("menuitem", { name: "Turn on issue" }));
    await waitFor(() => expect(overrides()).toEqual([{ id: ALT.id, priority: "High" }, { id: OFF.id, enabled: true }]));
  });

  // spec: UI-151, UI-110
  it("schaltet ein Issue über das Kontextmenü ab und öffnet seine Einstellung", async () => {
    await mount();
    fireEvent.contextMenu(screen.getByRole("button", { name: "Page Titles: Duplicate" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Turn off issue" }));
    await waitFor(() => expect(overrides()).toEqual([{ id: DUPLICATE.id, enabled: false }]));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Page Titles: Duplicate" })).toBeNull());

    render(<ConfigHost />);
    fireEvent.contextMenu(screen.getByRole("button", { name: "Images: Missing Alt Text" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: "Customise issue…" }));
    expect(await screen.findByRole("table", { name: "Issues" })).toBeInTheDocument();
  });
});
