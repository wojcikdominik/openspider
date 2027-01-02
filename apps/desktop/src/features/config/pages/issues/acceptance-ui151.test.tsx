// Unabhängige Abnahme UI-151, Seite „Konfiguration › Issues“: alle Katalogeinträge mit Standard und wirksamer Einstufung, Ändern,
// Abschalten, „Zurücksetzen“, „Alle zurücksetzen“, Suche und Bedienung während eines laufenden Crawls.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { setLanguage } from "../../../../i18n";
import { createClient, setClient } from "../../../../ipc/client";
import type { CrawlStatus } from "../../../../ipc/gen/CrawlStatus";
import type { IssueCatalogEntry } from "../../../../ipc/gen/IssueCatalogEntry";
import { MockCore } from "../../../../ipc/transport/mock";
import { useSession } from "../../../../state/session";
import { ConfigHost } from "../../frame/ConfigHost";
import { closeConfig, openConfig } from "../../frame/store";
import { installConfigCore, withConfig, type FakeConfigCore } from "../../frame/testing";

const entry = (id: string, tab: string, filter: string, type: IssueCatalogEntry["type"], priority: IssueCatalogEntry["priority"], enabled = true): IssueCatalogEntry => ({ id, tab, filter, labelTemplate: filter, type, priority, enabled });
/** Ausschnitt des Katalogs mit den Werten aus UI-064 und ONPAGE-182. */
const CATALOG = [
  entry("page-titles-duplicate", "Page Titles", "Duplicate", "opportunity", "medium"),
  entry("images-missing-alt-text", "Images", "Missing Alt Text", "issue", "low"),
  entry("images-missing-title-attribute", "Images", "Missing Title Attribute", "opportunity", "low", false),
];
const TWINS = "Page Titles: Duplicate";
const ALT = "Images: Missing Alt Text";
const IMAGE_TITLE = "Images: Missing Title Attribute";

let fake: FakeConfigCore;
async function open(overrides?: unknown[], running = false) {
  const core = new MockCore();
  fake = installConfigCore(core, withConfig(overrides ? { "issues.overrides": overrides } : {}));
  if (running) fake.mode = "running";
  core.handlers.set("config.issueCatalog", () => structuredClone(CATALOG));
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
  useSession.setState({
    crawl: running ? ({ crawlId: "c1", phase: "running", mode: "spider", crawled: 1, queued: 1, discovered: 2, percent: 0, rate: 0, avgRate: 0, elapsedS: 1, pausedS: 0, activeThreads: 1, owner: { kind: "app", live: true, controllable: true } } as unknown as CrawlStatus) : null,
  });
  render(<ConfigHost />);
  act(() => openConfig({ anchor: "issues.overrides" }));
  const dialog = await screen.findByRole("dialog", { name: "Crawl configuration" });
  await within(dialog).findByRole("row", { name: new RegExp(TWINS) });
  return dialog;
}
afterEach(() => {
  act(() => closeConfig());
  cleanup();
  setClient(null);
  useSession.setState({ crawl: null });
});

const row = (dialog: HTMLElement, name: string) => within(dialog).getByRole("rowheader", { name }).closest("tr")!;
const pick = (dialog: HTMLElement, name: string, which: "Type" | "Priority") => within(row(dialog, name)).getByRole("combobox", { name: new RegExp(`^${which}`) }) as HTMLSelectElement;
const toggle = (dialog: HTMLElement, name: string) => within(row(dialog, name)).getByRole("switch") as HTMLInputElement;
const resetOf = (dialog: HTMLElement, name: string) => within(row(dialog, name)).queryByRole("button", { name: /^Reset/ });
const chosen = (select: HTMLSelectElement) => select.selectedOptions[0]?.textContent;
const choose = (select: HTMLSelectElement, label: string) => fireEvent.change(select, { target: { value: [...select.options].find((o) => o.textContent === label)!.value } });
const save = async (dialog: HTMLElement) => {
  fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
  await waitFor(() => expect(fake.setCalls).toHaveLength(1));
  return fake.config.issues as Record<string, unknown>;
};

// spec: UI-151
// spec: ONPAGE-182
// acceptance: independent
it("lists every catalogue entry with its default and its effective rating, and the search narrows the list", async () => {
  const dialog = await open([{ id: "images-missing-alt-text", type: "Warning", priority: "High" }]);
  for (const name of [TWINS, ALT, IMAGE_TITLE]) expect(row(dialog, name)).toBeVisible();
  // Der Standard bleibt neben der eigenen Einstufung lesbar.
  expect(row(dialog, ALT).cells[1]).toHaveTextContent(/Issue.*Low/);
  expect([chosen(pick(dialog, ALT, "Type")), chosen(pick(dialog, ALT, "Priority"))]).toEqual(["Warning", "High"]);
  expect([chosen(pick(dialog, TWINS, "Type")), chosen(pick(dialog, TWINS, "Priority"))]).toEqual(["Opportunity", "Medium"]);
  expect([...pick(dialog, TWINS, "Type").options].map((o) => o.textContent)).toEqual(["Issue", "Warning", "Opportunity"]);
  expect([...pick(dialog, TWINS, "Priority").options].map((o) => o.textContent)).toEqual(["High", "Medium", "Low"]);
  expect(toggle(dialog, TWINS)).toBeChecked();
  expect(toggle(dialog, IMAGE_TITLE)).not.toBeChecked();
  // „Zurücksetzen“ gibt es nur, wo etwas abweicht.
  expect(resetOf(dialog, ALT)).not.toBeNull();
  expect(resetOf(dialog, IMAGE_TITLE)).toBeNull();

  fireEvent.change(within(dialog).getByRole("searchbox", { name: "Search issues" }), { target: { value: "alt text" } });
  await waitFor(() => expect(within(dialog).queryByRole("rowheader", { name: TWINS })).toBeNull());
  expect(row(dialog, ALT)).toBeVisible();
});

// spec: UI-151
// acceptance: independent
it("stores only what differs from the catalogue", async () => {
  const dialog = await open();
  choose(pick(dialog, ALT, "Priority"), "High");
  fireEvent.click(toggle(dialog, TWINS));
  fireEvent.click(toggle(dialog, IMAGE_TITLE));
  // Hin und zurück ist keine Abweichung.
  choose(pick(dialog, TWINS, "Type"), "Warning");
  choose(pick(dialog, TWINS, "Type"), "Opportunity");
  const issues = await save(dialog);
  const list = issues.overrides as { id: string }[];
  expect([...list].sort((a, b) => a.id.localeCompare(b.id))).toEqual([
    { id: "images-missing-alt-text", priority: "High" },
    { id: "images-missing-title-attribute", enabled: true },
    { id: "page-titles-duplicate", enabled: false },
  ]);
});

// spec: UI-151
// acceptance: independent
it("„Zurücksetzen“ removes one entry, „Alle zurücksetzen“ removes the whole list", async () => {
  const both = [{ id: "page-titles-duplicate", enabled: false }, { id: "images-missing-alt-text", type: "Warning" }];
  let dialog = await open(both);
  fireEvent.click(resetOf(dialog, TWINS)!);
  expect(toggle(dialog, TWINS)).toBeChecked();
  expect(resetOf(dialog, TWINS)).toBeNull();
  expect((await save(dialog)).overrides).toEqual([both[1]]);
  act(() => closeConfig());
  cleanup();

  dialog = await open(both);
  fireEvent.click(within(dialog).getByRole("button", { name: "Reset all" }));
  expect(toggle(dialog, TWINS)).toBeChecked();
  expect(chosen(pick(dialog, ALT, "Type"))).toBe("Issue");
  // Kriterium 4: ohne Abweichung fehlt der Abschnitt in dem, was beim Kern ankommt.
  expect(JSON.parse(JSON.stringify(await save(dialog)))).not.toHaveProperty("overrides");
});

// spec: UI-151
// spec: CRAWL-126
// acceptance: independent
it("stays editable while a crawl is running", async () => {
  const dialog = await open(undefined, true);
  expect(toggle(dialog, TWINS)).toBeEnabled();
  expect(pick(dialog, ALT, "Type")).toBeEnabled();
  fireEvent.click(toggle(dialog, TWINS));
  expect((await save(dialog)).overrides).toEqual([{ id: "page-titles-duplicate", enabled: false }]);
  expect(fake.pauseCalls).toBe(0);
});
