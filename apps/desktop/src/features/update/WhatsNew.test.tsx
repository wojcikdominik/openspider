// OUT-257: dialog „Neu in OpenSpider“ against the mock core, with the fixture notes of tests/fixtures/out-whatsnew/notes.
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { MockCore } from "../../ipc/transport/mock";
import { runAction } from "../../ui/actions";
import * as feedback from "../help/feedback";
import { embedded } from "./releaseNotes";
import { WhatsNewHost } from "./WhatsNew";

const fixtures = import.meta.glob<string>("../../../../../tests/fixtures/out-whatsnew/notes/*.md", { query: "?raw", import: "default", eager: true });
const original = embedded.loaders;
let core: MockCore;

/** Core as after an update: `whatsNew` until the version is stored, like `os_app::update::whatsnew`. */
function start(version: string, previous?: string | null) {
  core.handlers.set("app.info", () => {
    const stored = (core.settings.updates as { lastStartedVersion?: string }).lastStartedVersion;
    return { version, build: "test", platform: "macos", arch: "aarch64", paths: {}, ...(previous !== undefined && stored !== version ? { whatsNew: { previous } } : {}) };
  });
}
const stored = () => core.calls.filter(c => c.cmd === "settings.set").map(c => c.args);
const settle = () => act(() => new Promise(resolve => setTimeout(resolve, 20)));
const LANGUAGES: [lang: string, title: string | null, text: string][] = [
  ["de", "Neu in OpenSpider 1.0.0-beta.4", "Ausführlicher"], ["en", "New in OpenSpider 1.0.0-beta.4", "Detailed"],
  ["es", null, "Detailed"], ["fr", null, "Detailed"], ["it", null, "Detailed"],
];
const Page = ({ ready = true, dialog = false }: { ready?: boolean; dialog?: boolean }) => <>
  <span data-shell-ready={ready ? "true" : "false"} />{dialog && <div role="dialog" aria-label="Recovery" />}<WhatsNewHost />
</>;

beforeEach(async () => {
  embedded.loaders = new Map(Object.entries(fixtures).map(([path, text]) => [path.slice(path.lastIndexOf("/") + 1, -3), async () => text]));
  core = new MockCore();
  setClient(createClient(core.transport()));
  await setLanguage("en");
});
afterEach(() => { cleanup(); setClient(null); embedded.loaders = original; vi.restoreAllMocks(); });

// spec: OUT-257
it("beta.3 → beta.4: shows the notes of beta.4 once and stores the version; the next start shows nothing", async () => {
  start("1.0.0-beta.4", "1.0.0-beta.3");
  const first = render(<Page />);
  const dialog = await screen.findByRole("dialog", { name: "New in OpenSpider 1.0.0-beta.4" });
  expect(within(dialog).getAllByRole("heading", { level: 3 }).map(h => h.textContent)).toEqual(["OpenSpider 1.0.0-beta.4"]);
  expect(dialog).toHaveTextContent("Summary of 1.0.0-beta.4.");
  await waitFor(() => expect(stored()).toEqual([{ patch: { updates: { lastStartedVersion: "1.0.0-beta.4" } } }]));
  fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  first.unmount();
  render(<Page />);
  await settle();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(stored()).toHaveLength(1);
});

// spec: OUT-257
it("beta.2 → beta.4: notes of both skipped versions, newest first, each with its version heading", async () => {
  start("1.0.0-beta.4", "1.0.0-beta.2");
  render(<Page />);
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getAllByRole("heading", { level: 3 }).map(h => h.textContent)).toEqual(["OpenSpider 1.0.0-beta.4", "OpenSpider 1.0.0-beta.3"]);
});

// spec: OUT-257
it.each(LANGUAGES)("UI language %s shows the matching part, unknown previous version only the current notes", async (lang, title, text) => {
  await setLanguage(lang);
  start("1.0.0-beta.4", null);
  render(<Page />);
  const dialog = await screen.findByRole("dialog", title ? { name: title } : {});
  expect(within(dialog).getAllByRole("heading", { level: 3 })).toHaveLength(1);
  expect(within(dialog).getByText(text).tagName).toBe("STRONG");
  expect(dialog).not.toHaveTextContent(lang === "de" ? "Detailed" : "Ausführlicher");
  expect(dialog).not.toHaveTextContent(/Short point|Kurzer Punkt/);
});

// spec: OUT-257
it("no announcement (first installation, same or older version): no dialog, nothing stored", async () => {
  start("1.0.0-beta.4");
  render(<Page />);
  await settle();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(stored()).toEqual([]);
});

// spec: OUT-257
it("without embedded notes for the current version: no dialog, a log entry, and the version is stored", async () => {
  start("1.0.7", "1.0.0-beta.3");
  render(<Page />);
  await waitFor(() => expect(stored()).toEqual([{ patch: { updates: { lastStartedVersion: "1.0.7" } } }]));
  expect(core.calls.find(c => c.cmd === "diag.logFrontend")?.args).toMatchObject({ level: "info", message: expect.stringContaining("1.0.7") });
  expect(screen.queryByRole("dialog")).toBeNull();
});

// spec: OUT-257
it("waits for the shell and for an open dialog; the version counts as shown only then", async () => {
  start("1.0.0-beta.4", "1.0.0-beta.3");
  const view = render(<Page ready={false} />);
  await settle();
  expect(screen.queryByRole("dialog")).toBeNull();
  view.rerender(<Page dialog />);
  await settle();
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(stored()).toEqual([]);
  view.rerender(<Page />);
  expect(await screen.findByRole("dialog", { name: "New in OpenSpider 1.0.0-beta.4" })).toBeVisible();
  await waitFor(() => expect(stored()).toHaveLength(1));
});

// spec: OUT-257
it("Help → What's new shows the current notes at any time and stores nothing; without notes it says so", async () => {
  start("1.0.0-beta.4");
  render(<Page />);
  act(() => { runAction("help.whatsNew", { source: "menu" }); });
  const dialog = await screen.findByRole("dialog", { name: "New in OpenSpider 1.0.0-beta.4" });
  expect(within(dialog).getAllByRole("heading", { level: 3 })).toHaveLength(1);
  fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  start("0.1.0");
  act(() => { runAction("help.whatsNew", { source: "menu" }); });
  expect(await screen.findByRole("dialog")).toHaveTextContent("No notes are available for this release.");
  expect(stored()).toEqual([]);
});

// spec: OUT-257
it("shows HTML as text, opens links in the default browser and announces once under StrictMode", async () => {
  const browser = vi.spyOn(feedback, "openInBrowser").mockResolvedValue();
  start("1.0.0-beta.4", null);
  render(<StrictMode><Page /></StrictMode>);
  const dialog = await screen.findByRole("dialog");
  expect(dialog.querySelector("script")).toBeNull();
  expect(dialog).toHaveTextContent("<script>window.__pwned = 1</script>");
  fireEvent.click(within(dialog).getByRole("link", { name: "manual" }));
  expect(browser).toHaveBeenCalledWith("https://openspider.de/en/manual/");
  await waitFor(() => expect(stored()).toHaveLength(1));
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
});
