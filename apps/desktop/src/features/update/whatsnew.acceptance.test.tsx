// Unabhängige Abnahme „Neuigkeiten nach einem Update“ (Testagent; Grundlage allein die Spec OUT-257 mit UI-126). Bericht,
// Tests und Fixtures des Bauers nicht gelesen.
// acceptance: independent
//
// Oberfläche mit Mock-Kern: `app.info` meldet wie der Kern den ersten Start einer neueren Version, solange die laufende
// Version nicht als gestartet gespeichert ist. Notes: `tests/fixtures/out-whatsnew-acceptance/notes/<Version>.md`.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Providers } from "../../app/Providers";
import { resolveLanguage, setLanguage, useLanguageStore } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { MockCore } from "../../ipc/transport/mock";
import { runAction } from "../../ui/actions";
import { embedded } from "./releaseNotes";
import { WhatsNewHost } from "./WhatsNew";

const files = import.meta.glob<string>("../../../../../tests/fixtures/out-whatsnew-acceptance/notes/*.md", { query: "?raw", import: "default", eager: true });
const fixtures = new Map(Object.entries(files).map(([path, text]): [string, () => Promise<string>] =>
  [path.slice(path.lastIndexOf("/") + 1, -".md".length), () => Promise.resolve(text)]));
const shipped = embedded.loaders;

let core: MockCore;
let running: string;
/** Ergebnis des Kerns beim Start: vorige Version, `null` = unbekannt, `undefined` = keine Ankündigung. */
let previous: string | null | undefined;

const storedVersion = () => core.settings.updates.lastStartedVersion ?? null;
const calls = (cmd: string) => core.calls.filter(c => c.cmd === cmd);
const dialog = () => screen.findByRole("dialog");
const headings = (el: HTMLElement) => within(el).getAllByRole("heading", { level: 3 }).map(h => h.textContent ?? "");

function mount() {
  return render(<Providers><button type="button">Trigger</button><div data-shell-ready="true" /><WhatsNewHost /></Providers>);
}
/** Lässt eine mögliche Ankündigung laufen und stellt fest, dass kein Dialog kommt. */
async function expectNoDialog() {
  await waitFor(() => expect(calls("app.info").length).toBeGreaterThan(0));
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 100)); });
  expect(screen.queryByRole("dialog")).toBeNull();
}

beforeEach(async () => {
  embedded.loaders = fixtures;
  core = new MockCore();
  running = "1.0.0-beta.4";
  previous = undefined;
  core.handlers.set("app.info", () => ({
    version: running, build: "test", platform: "macos", arch: "aarch64",
    paths: { settings: "/s", crawls: "/c", logs: "/l", cache: "/k", exports: "/e" },
    ...(previous !== undefined && storedVersion() !== running ? { whatsNew: { previous } } : {}),
  }));
  setClient(createClient(core.transport("main")));
  await setLanguage("en");
});
afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  setClient(null);
  embedded.loaders = shipped;
  await setLanguage("en");
});

// spec: OUT-257
// acceptance: independent
it("the fixture has notes for every version these tests expect", () => {
  expect([...fixtures.keys()].sort()).toEqual(["1.0.0", "1.0.0-beta.10", "1.0.0-beta.2", "1.0.0-beta.3", "1.0.0-beta.4", "1.0.1", "1.1.0-beta.1"].sort());
});

// spec: OUT-257
// acceptance: independent
it("beta.3 → beta.4 shows the notes of beta.4 once; after OK and a restart there is no dialog", async () => {
  previous = "1.0.0-beta.3";
  const first = mount();
  const shown = await dialog();
  expect(shown).toHaveAccessibleName("New in OpenSpider 1.0.0-beta.4");
  expect(headings(shown)).toEqual([expect.stringContaining("1.0.0-beta.4")]);
  expect(shown).toHaveTextContent("Summary EN 1.0.0-beta.4.");
  expect(shown).not.toHaveTextContent("EN 1.0.0-beta.3");
  fireEvent.click(within(shown).getByRole("button", { name: "OK" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await waitFor(() => expect(storedVersion()).toBe("1.0.0-beta.4"));
  first.unmount();
  core.calls.length = 0;
  mount();
  await expectNoDialog();
});

// spec: OUT-257
// acceptance: independent
it.each([
  ["1.0.0-beta.2", "1.0.0-beta.4", ["1.0.0-beta.4", "1.0.0-beta.3"]],
  // beta.10 ist neuer als beta.2 bis beta.4 (Zahl, nicht Text)
  ["1.0.0-beta.2", "1.0.0-beta.10", ["1.0.0-beta.10", "1.0.0-beta.4", "1.0.0-beta.3"]],
  ["1.0.0-beta.4", "1.0.0", ["1.0.0", "1.0.0-beta.10"]],
  ["1.0.0-beta.10", "1.0.1", ["1.0.1", "1.0.0"]],
  ["1.0.0", "1.1.0-beta.1", ["1.1.0-beta.1", "1.0.1"]],
  // zuletzt gestartete Version ohne eigene Notes (1.0.0-beta.7): nur die neueren
  ["1.0.0-beta.7", "1.0.0", ["1.0.0", "1.0.0-beta.10"]],
])("skipped versions %s → %s: every version in between, newest first, each with its heading", async (from, to, versions) => {
  previous = from;
  running = to;
  mount();
  const shown = await dialog();
  expect(shown).toHaveAccessibleName(`New in OpenSpider ${to}`);
  expect(headings(shown)).toEqual(versions.map(v => `OpenSpider ${v}`));
  const text = shown.textContent!;
  const at = versions.map(v => text.indexOf(`Summary EN ${v}.`));
  expect(at.every(i => i >= 0)).toBe(true);
  expect(at).toEqual([...at].sort((a, b) => a - b));
});

// spec: OUT-257
// acceptance: independent
it("without a stored version the dialog shows the notes of the current version only", async () => {
  previous = null;
  mount();
  expect(headings(await dialog())).toEqual(["OpenSpider 1.0.0-beta.4"]);
});

// spec: OUT-257
// acceptance: independent
it("without an announcement of the core (first installation, same or older version) there is no dialog", async () => {
  mount();
  await expectNoDialog();
});

// spec: OUT-257
// acceptance: independent
it("missing notes for the current version: no dialog although older notes exist, a log entry, and the version counts as started", async () => {
  previous = "1.0.0-beta.2";
  running = "1.0.0-beta.5";
  mount();
  await waitFor(() => expect(calls("diag.logFrontend").some(c => JSON.stringify(c.args).includes("1.0.0-beta.5"))).toBe(true));
  await expectNoDialog();
  await waitFor(() => expect(storedVersion()).toBe("1.0.0-beta.5"));
});

// spec: OUT-257
// acceptance: independent
it.each([["de", "DE", "EN"], ["en", "EN", "DE"], ["es", "EN", "DE"], ["fr", "EN", "DE"], ["it", "EN", "DE"]])("interface language %s shows the %s part only", async (lang, own, other) => {
  previous = "1.0.0-beta.2";
  await setLanguage(resolveLanguage(lang));
  // Auch wenn es für die Sprache (noch) keine Übersetzung der Oberfläche gibt, gilt die Regel für ihren Code.
  act(() => useLanguageStore.setState({ lang }));
  mount();
  const shown = await dialog();
  for (const version of ["1.0.0-beta.4", "1.0.0-beta.3"]) {
    expect(shown).toHaveTextContent(`${own === "DE" ? "Zusammenfassung" : "Summary"} ${own} ${version}.`);
    expect(shown).not.toHaveTextContent(`${other} ${version}`);
  }
  // Die Trennzeile und die Marken des kurzen Abschnitts sind kein Inhalt.
  expect(shown).not.toHaveTextContent("### Deutsch");
  expect(shown).not.toHaveTextContent("update -->");
  expect(shown).toHaveAccessibleName(lang === "de" ? "Neu in OpenSpider 1.0.0-beta.4" : "New in OpenSpider 1.0.0-beta.4");
});

// spec: OUT-257
// acceptance: independent
it("renders lists and emphasis, never runs embedded HTML, and opens links in the default browser", async () => {
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  previous = "1.0.0-beta.3";
  mount();
  const shown = await dialog();
  const items = within(shown).getAllByRole("listitem").map(li => li.textContent);
  expect(items).toContain("First point EN 1.0.0-beta.4 with bold EN 1.0.0-beta.4");
  expect(within(shown).getByText("bold EN 1.0.0-beta.4").tagName).toBe("STRONG");
  expect(shown.querySelector("script, img, iframe, [onerror]")).toBeNull();
  expect((window as unknown as Record<string, unknown>).__whatsNewHtml).toBeUndefined();
  const link = within(shown).getByRole("link", { name: "Link EN 1.0.0-beta.4" });
  // `false` = Standardaktion verhindert: Die App selbst navigiert nicht.
  expect(fireEvent.click(link)).toBe(false);
  await waitFor(() => expect(open).toHaveBeenCalledTimes(1));
  expect(open.mock.calls[0]![0]).toBe("https://example.com/notes?v=beta4");
});

// spec: OUT-257
// acceptance: independent
it("Hilfe → „Neuigkeiten“ shows the current notes at any time, also without an update, again and again", async () => {
  mount();
  await expectNoDialog();
  for (let i = 0; i < 2; i++) {
    act(() => { runAction("help.whatsNew", { source: "menu" }); });
    const shown = await dialog();
    expect(shown).toHaveAccessibleName("New in OpenSpider 1.0.0-beta.4");
    expect(headings(shown)).toEqual(["OpenSpider 1.0.0-beta.4"]);
    fireEvent.click(within(shown).getByRole("button", { name: "OK" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  }
});

// spec: OUT-257
// acceptance: independent
it("Hilfe → „Neuigkeiten“ after an update over several versions shows only the notes of the current version", async () => {
  previous = "1.0.0-beta.2";
  mount();
  const news = await dialog();
  expect(headings(news)).toHaveLength(2);
  fireEvent.click(within(news).getByRole("button", { name: "OK" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  act(() => { runAction("help.whatsNew", { source: "menu" }); });
  expect(headings(await dialog())).toEqual(["OpenSpider 1.0.0-beta.4"]);
});

// spec: OUT-257
// acceptance: independent
it("has OK as its only way to confirm and no „do not show again“ switch", async () => {
  previous = "1.0.0-beta.3";
  mount();
  const shown = await dialog();
  expect(within(shown).getAllByRole("button").map(b => b.textContent)).toEqual(["OK"]);
  expect(within(shown).queryByRole("checkbox")).toBeNull();
  expect(within(shown).queryByRole("switch")).toBeNull();
});

// spec: OUT-257
// acceptance: independent
it("appears only after the app is ready", async () => {
  previous = "1.0.0-beta.3";
  const shell = (ready: boolean) => <Providers><div data-shell-ready={ready} /><WhatsNewHost /></Providers>;
  const view = render(shell(false));
  await expectNoDialog();
  expect(storedVersion()).toBeNull();
  view.rerender(shell(true));
  expect(await dialog()).toHaveAccessibleName("New in OpenSpider 1.0.0-beta.4");
});

// spec: OUT-257
// acceptance: independent
it.each(["dialog", "alertdialog"])("waits behind an open %s that asks for a decision and appears afterwards", async role => {
  previous = "1.0.0-beta.3";
  const tree = (open: boolean) => <Providers><div data-shell-ready="true" />{open && <div role={role} aria-label="Recover crawl?" />}<WhatsNewHost /></Providers>;
  const view = render(tree(true));
  await waitFor(() => expect(calls("app.info").length).toBeGreaterThan(0));
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 100)); });
  expect(screen.queryByRole("dialog", { name: /New in OpenSpider/ })).toBeNull();
  view.rerender(tree(false));
  expect(await screen.findByRole("dialog", { name: "New in OpenSpider 1.0.0-beta.4" })).toBeInTheDocument();
});

// spec: OUT-257
// acceptance: independent
it("shows the news without any network access and without an update check", async () => {
  const request = vi.spyOn(globalThis, "fetch").mockRejectedValue(new Error("blocked network"));
  const xhr = vi.spyOn(XMLHttpRequest.prototype, "open").mockImplementation(() => { throw new Error("blocked network"); });
  previous = "1.0.0-beta.2";
  mount();
  expect(await dialog()).toHaveTextContent("Summary EN 1.0.0-beta.3.");
  expect(request).not.toHaveBeenCalled();
  expect(xhr).not.toHaveBeenCalled();
  expect(core.calls.filter(c => c.cmd.startsWith("update."))).toEqual([]);
});

// spec: OUT-257
// acceptance: independent
it("the shipped notes are embedded for the released versions, each with an English and a complete German part", async () => {
  expect(shipped.size).toBeGreaterThan(5);
  for (const version of ["1.0.0-beta.4", "1.0.0", "1.1.0", "1.1.1"]) {
    const text = await shipped.get(version)!();
    expect(text, version).toMatch(/^### Deutsch$/m);
  }
});
