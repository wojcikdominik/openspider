import { afterEach, beforeEach, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Header } from "./Header";
import { useHeader, normalizeInput, rememberUrl, startUrlDiffers } from "./model";
import { setupHeader, tick } from "./fixtures/setup";
import { useSession } from "../../state/session";
import { setClient } from "../../ipc/client";
import { eventBus } from "../../ipc/events";
import { setLanguage } from "../../i18n";
import { runAction } from "../../ui/actions";
import { installShortcutDispatcher } from "../../ui/dispatcher";
import { useComparison } from "../compare/model";
import { session as compareSession } from "../compare/fixtures/out-compare/core";

let core: ReturnType<typeof setupHeader>;
beforeEach(async () => { core = setupHeader(); await setLanguage("en"); });
afterEach(() => { cleanup(); setClient(null); useComparison.setState({ session: null }); });
const start = () => screen.getByRole("button", { name: "Start" });
const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);
const enterUrl = (value: string) => fireEvent.change(screen.getByLabelText("Start URL"), { target: { value } });

// spec: UI-003
it("validates fixture inputs, normalizes HTTPS, and submits Enter through the core validator", async () => {
  render(<Header />);
  expect(start()).toBeDisabled();
  for (const value of ["javascript:alert(1)", "ht tp://x", "https://ex ample.test", "ftp://site.test", "htp:/x"]) {
    enterUrl(value); expect(start()).toBeDisabled();
    expect(screen.getByText("Enter a valid HTTP or HTTPS address.")).toBeVisible();
  }
  enterUrl("  127.0.0.1:8123/sub/  ");
  fireEvent.submit(start().closest("form")!);
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.validateStartUrl")[0]?.args).toEqual({ input: "https://127.0.0.1:8123/sub/" });
  expect(calls("crawl.start")[0]?.args).toEqual({ source: { kind: "spider", url: "https://127.0.0.1:8123/sub/" }, scope: "domain" });
  expect(normalizeInput("site.test/a b")).toBe("https://site.test/a%20b");
});

// spec: CRAWL-001 [M2]
it("keeps the newest 20 unique suggestions across remounts, preserving other UI state", async () => {
  core.uiState.state = { table: { width: 99 }, header: { history: ["https://old.test/", "https://old.test/"] } };
  const view = render(<Header />);
  await waitFor(() => expect(document.querySelectorAll("datalist option")).toHaveLength(1));
  enterUrl("site.test"); fireEvent.click(start());
  await waitFor(() => expect(calls("uistate.save")).toHaveLength(1));
  expect(core.uiState.state).toMatchObject({ table: { width: 99 }, header: { history: ["https://site.test/", "https://old.test/"] } });
  view.unmount(); render(<Header />);
  await waitFor(() => expect([...document.querySelectorAll("datalist option")].map((n) => n.getAttribute("value"))).toEqual(["https://site.test/", "https://old.test/"]));
  const many = Array.from({ length: 25 }, (_, n) => `https://site.test/${n}`);
  expect(rememberUrl(many, many[4]!)).toEqual([many[4], ...many.filter((u) => u !== many[4])].slice(0, 20));
});

// spec: CRAWL-001 [M2]
it("requires pause before starting another crawl and mirrors state only from ticks", async () => {
  useSession.getState().applyTick(tick);
  render(<Header />); enterUrl("next.test");
  // K2-63/K2-77: one primary control changes from Start to Pause.
  expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Pause" }));
  await waitFor(() => expect(calls("crawl.pause")).toHaveLength(1));
  expect(useSession.getState().crawl?.phase).toBe("running");
  act(() => useSession.getState().applyTick({ ...tick, seq: 2, crawl: { ...tick.crawl!, phase: "paused" } }));
  expect(await screen.findByRole("button", { name: "Resume" })).toBeEnabled();
  expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  await waitFor(() => expect(calls("crawl.clear")).toHaveLength(1));
  expect(screen.queryByRole("dialog")).toBeNull();
});

// spec: UI-003
it("resumes an interrupted or restored paused crawl without requiring a URL", async () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, phase: "incomplete" } });
  render(<Header />);
  // K2-63/K2-77: interrupted crawl offers Resume as its primary action.
  expect(screen.queryByRole("button", { name: "Start" })).toBeNull();
  act(() => { runAction("crawl.pause"); });
  await waitFor(() => expect(calls("crawl.resume")).toHaveLength(1));
});

// spec: UI-003
it("asks before recrawling completed data and serializes fast repeated Start actions", async () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, phase: "completed" } });
  render(<Header />); enterUrl("next.test");
  fireEvent.click(start()); fireEvent.click(start());
  expect(await screen.findByRole("dialog")).toBeVisible();
  expect(calls("crawl.start")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.validateStartUrl")).toHaveLength(1);
});

// spec: UI-003
// spec: UI-113
it("starts on Enter in the URL field itself, not during an IME composition or with a modifier (B4-ENTER)", async () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, phase: "completed" } });
  render(<Header />); enterUrl("next.test");
  const field = screen.getByLabelText("Start URL");
  // fireEvent returns false when the handler called preventDefault.
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13, isComposing: true })).toBe(true);
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 229 })).toBe(true);
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13, shiftKey: true })).toBe(true);
  expect(fireEvent.keyDown(field, { key: "Escape", keyCode: 27 })).toBe(true);
  // Without suggestions the arrow keys do not hold Enter back.
  expect(fireEvent.keyDown(field, { key: "ArrowDown", keyCode: 40 })).toBe(true);
  await act(async () => { await Promise.resolve(); });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(calls("crawl.validateStartUrl")).toHaveLength(0);
  // Handled (and the default prevented, so no engine submits the form a second time); completed data asks first.
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
  expect(await screen.findByRole("dialog")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.start")[0]?.args).toEqual({ source: { kind: "spider", url: "https://next.test/" }, scope: "domain" });
});

// spec: UI-003
// spec: UI-113
it("leaves Enter to the suggestion list after the arrow keys and starts with the next Enter (B4-ENTER)", async () => {
  core.uiState.state = { header: { history: ["https://old.test/"] } };
  render(<Header />);
  await waitFor(() => expect(document.querySelectorAll("datalist option")).toHaveLength(1));
  enterUrl("old");
  const field = screen.getByLabelText("Start URL");
  expect(fireEvent.keyDown(field, { key: "ArrowDown", keyCode: 40 })).toBe(true);
  // This Enter adopts the highlighted suggestion (native behaviour), it does not start.
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(true);
  enterUrl("https://old.test/");
  await act(async () => { await Promise.resolve(); });
  expect(calls("crawl.validateStartUrl")).toHaveLength(0);
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.start")[0]?.args).toEqual({ source: { kind: "spider", url: "https://old.test/" }, scope: "domain" });
  // Arrow keys, then Enter without choosing: the following Enter starts again (no endless swallowing).
  expect(fireEvent.keyDown(field, { key: "ArrowUp", keyCode: 38 })).toBe(true);
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(true);
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
});

// spec: UI-113
// spec: UI-003
it("resumes a paused crawl on Enter in the URL field and on Mod+Enter while the start URL is unchanged", async () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, phase: "paused", startUrl: "https://site.test/blog/" } });
  render(<Header />);
  const field = screen.getByLabelText("Start URL");
  expect(field).toHaveValue("https://site.test/blog/");
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
  await waitFor(() => expect(calls("crawl.resume")).toHaveLength(1));
  // Mod+Enter (action crawl.start); the same address typed differently still counts as unchanged.
  enterUrl("site.test/blog/");
  act(() => { runAction("crawl.start"); });
  await waitFor(() => expect(calls("crawl.resume")).toHaveLength(2));
  // An interrupted crawl without a known start URL resumes as well; the field does not matter then.
  act(() => useSession.getState().applyTick({ ...tick, seq: tick.seq + 1, crawl: { ...tick.crawl!, phase: "incomplete", startUrl: null } }));
  enterUrl("other.test");
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
  await waitFor(() => expect(calls("crawl.resume")).toHaveLength(3));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(calls("crawl.start")).toHaveLength(0);
  expect(calls("crawl.validateStartUrl")).toHaveLength(0);
});

// spec: UI-113
// spec: UI-003
it("starts a new crawl after confirmation when the URL of a paused crawl was changed", async () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, phase: "paused", startUrl: "https://site.test/" } });
  render(<Header />);
  const field = screen.getByLabelText("Start URL");
  enterUrl("next.test");
  expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
  expect(await screen.findByRole("dialog")).toBeVisible();
  expect(calls("crawl.start")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Replace" }));
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.start")[0]?.args).toEqual({ source: { kind: "spider", url: "https://next.test/" }, scope: "domain" });
  expect(calls("crawl.resume")).toHaveLength(0);
});

// spec: UI-003
// spec: UI-113
it("after the arrow keys, Escape or another key releases the suggestions: the next Enter starts (B4-ENTER)", async () => {
  // The real dispatcher takes Escape in a text field in the capture phase (search.clear) and stops it there.
  const off = installShortcutDispatcher({ platform: "win", onAction: () => true });
  try {
    core.uiState.state = { header: { history: ["https://old.test/"] } };
    render(<Header />);
    await waitFor(() => expect(document.querySelectorAll("datalist option")).toHaveLength(1));
    enterUrl("next.test");
    const field = screen.getByLabelText("Start URL");
    fireEvent.keyDown(field, { key: "ArrowDown", keyCode: 40 });
    expect(fireEvent.keyDown(field, { key: "Escape", keyCode: 27 })).toBe(false);
    fireEvent.keyUp(field, { key: "Escape", keyCode: 27 });
    expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
    await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
    // Arrow, then a cursor key (no input event): the next Enter is not held back either.
    fireEvent.keyDown(field, { key: "ArrowUp", keyCode: 38 });
    fireEvent.keyDown(field, { key: "End", keyCode: 35 });
    expect(fireEvent.keyDown(field, { key: "Enter", keyCode: 13 })).toBe(false);
  } finally { off(); }
});

// spec: CRAWL-009 [M2]
it("warns about a missing slash only for folder paths without a filename", () => {
  render(<Header />); enterUrl("https://site.test/blog");
  fireEvent.change(screen.getByLabelText("Scope"), { target: { value: "folder" } });
  expect(screen.getByText(/Without a trailing slash/)).toBeVisible();
  enterUrl("https://site.test/blog/index.html"); expect(screen.queryByText(/Without a trailing slash/)).toBeNull();
  enterUrl("https://site.test/blog/"); expect(screen.queryByText(/Without a trailing slash/)).toBeNull();
});

// spec: CRAWL-026 [M2]
it("confirms a mode change, clears only the view, and retains configuration", async () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, phase: "paused" } });
  render(<Header />);
  fireEvent.change(screen.getByLabelText("Mode"), { target: { value: "list" } });
  fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(useHeader.getState().mode).toBe("spider");
  fireEvent.change(screen.getByLabelText("Mode"), { target: { value: "list" } });
  fireEvent.click(await screen.findByRole("button", { name: "Replace" }));
  await waitFor(() => expect(useHeader.getState().mode).toBe("list"));
  expect(calls("crawl.clear")).toHaveLength(1);
  expect(calls("config.set")).toHaveLength(0);
  expect(screen.queryByLabelText("Scope")).toBeNull();
});

// spec: CRAWL-112 [M2]
it("warns for configured concurrency from 20 threads, including live changes", async () => {
  render(<Header />);
  expect(screen.queryByText(/20 or more threads/)).toBeNull();
  core.handlers.set("config.get", () => ({ config: { speed: { threads: 20 } } }));
  act(() => eventBus.emit({ kind: "settingsChanged", keys: ["speed.threads"] }));
  expect(await screen.findByText(/20 or more threads/)).toBeVisible();
});

// spec: UI-003
it("imports a complete URL list without truncating to the core preview sample", async () => {
  render(<Header />);
  fireEvent.change(screen.getByLabelText("Mode"), { target: { value: "list" } });
  const items = [...Array.from({ length: 40 }, (_, i) => `https://site.test/${i}`), "https://site.test/0"];
  fireEvent.change(screen.getByLabelText("Paste URLs (one per line)"), { target: { value: items.join("\n") } });
  fireEvent.click(start());
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.start")[0]?.args).toMatchObject({ source: { kind: "list", items } });
});

// spec: UI-003
it("disables control commands for a foreign live crawl", () => {
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, owner: { ...tick.crawl!.owner, controllable: false } } });
  render(<Header />); enterUrl("next.test");
  expect(screen.queryByRole("button", { name: "Start" })).toBeNull(); expect(screen.getByRole("button", { name: "Pause" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Clear" })).toBeDisabled();
  act(() => { runAction("crawl.pause"); runAction("crawl.new"); });
  expect(calls("crawl.pause")).toHaveLength(0); expect(calls("crawl.clear")).toHaveLength(0);
});

// spec: UI-003
it("passes sitemap URLs to the existing engine list planner without fetching in the UI", async () => {
  render(<Header />);
  fireEvent.change(screen.getByLabelText("Mode"), { target: { value: "list" } });
  fireEvent.change(screen.getByLabelText("Source"), { target: { value: "sitemap" } });
  expect(start()).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Sitemap URL"), { target: { value: "site.test/sitemap.xml.gz" } });
  fireEvent.click(start());
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  expect(calls("crawl.start")[0]?.args).toMatchObject({ source: { kind: "list", items: ["https://site.test/sitemap.xml.gz"] } });
  expect(calls("crawl.parseList")).toHaveLength(0);
});

// spec: UI-003
it("shows the start URL of a reopened crawl and leaves typed text alone until another crawl opens (B3-UI)", async () => {
  render(<Header />);
  const field = screen.getByLabelText("Start URL") as HTMLInputElement;
  expect(field.value).toBe("");
  // A saved crawl is opened (no engine in this process): the status of the crawl file carries its start URL.
  const opened = { ...tick, seq: 1, crawl: { ...tick.crawl!, crawlId: "saved-1", phase: "completed" as const, startUrl: "https://saved.test/blog/" } };
  act(() => useSession.getState().applyTick(opened));
  await waitFor(() => expect(field.value).toBe("https://saved.test/blog/"));
  enterUrl("other.test");
  act(() => useSession.getState().applyTick({ ...opened, seq: 2, crawl: { ...opened.crawl, crawled: opened.crawl.crawled + 1 } }));
  expect(field.value).toBe("other.test");
  act(() => useSession.getState().applyTick({ ...opened, seq: 3, crawl: { ...opened.crawl, crawlId: "saved-2", startUrl: "https://second.test/" } }));
  await waitFor(() => expect(field.value).toBe("https://second.test/"));
  // List crawls have no start URL; the field keeps its value.
  act(() => useSession.getState().applyTick({ ...opened, seq: 4, crawl: { ...opened.crawl, crawlId: "list-1", mode: "list" as const, startUrl: null } }));
  expect(useHeader.getState().url).toBe("https://second.test/");
});

// spec: UI-003
it("keeps a typed URL after clearing a reopened crawl, even if the cleared status still names a start URL (B3-UI)", async () => {
  render(<Header />);
  const field = screen.getByLabelText("Start URL") as HTMLInputElement;
  const opened = { ...tick, seq: 1, crawl: { ...tick.crawl!, crawlId: "saved-1", phase: "completed" as const, startUrl: "https://a.test/" } };
  act(() => useSession.getState().applyTick(opened));
  await waitFor(() => expect(field.value).toBe("https://a.test/"));
  enterUrl("b.test");
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  await waitFor(() => expect(calls("crawl.clear")).toHaveLength(1));
  // The cleared view: empty crawl id, idle; an older core still sent the start URL here.
  act(() => useSession.getState().applyTick({ ...opened, seq: 2, crawl: { ...opened.crawl, crawlId: "", phase: "idle" as const } }));
  act(() => useSession.getState().applyTick({ ...opened, seq: 3, crawl: { ...opened.crawl, crawlId: "", phase: "idle" as const, startUrl: null } }));
  expect(field.value).toBe("b.test");
});

// spec: UI-013
// spec: OUT-140
// B4-CMPUI: during a comparison the header mode reads „Vergleich“; choosing another mode closes the comparison first.
it("shows the comparison mode while a comparison is open and closes it for another mode", async () => {
  core.handlers.set("compare.close", () => null);
  await setLanguage("de");
  render(<Header />);
  act(() => { useComparison.setState({ session: compareSession }); });
  const mode = screen.getByLabelText("Modus") as HTMLSelectElement;
  expect(mode.value).toBe("compare");
  expect(mode.selectedOptions[0]).toHaveTextContent("Vergleich");
  fireEvent.change(mode, { target: { value: "list" } });
  await waitFor(() => expect(calls("compare.close")).toHaveLength(1));
  await waitFor(() => expect(useComparison.getState().session).toBeNull());
  expect(useHeader.getState().mode).toBe("list");
  expect(mode.value).toBe("list");
  await setLanguage("en");
});

// spec: UI-013
// spec: CRAWL-026 [M2]
// B4-CMPUI2 (A1): with crawl results beside the comparison, leaving the comparison for another mode still asks before the
// view is replaced; it never ends in „List mode with Spider results“.
it("confirms the replacement when leaving a comparison for another mode while results are loaded", async () => {
  core.handlers.set("compare.close", () => null);
  useSession.getState().applyTick({ ...tick, crawl: { ...tick.crawl!, phase: "paused" } });
  render(<Header />);
  act(() => { useComparison.setState({ session: compareSession }); });
  const mode = screen.getByLabelText("Mode") as HTMLSelectElement;
  fireEvent.change(mode, { target: { value: "list" } });
  await waitFor(() => expect(useComparison.getState().session).toBeNull());
  fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(useHeader.getState().mode).toBe("spider");
  expect(calls("crawl.clear")).toHaveLength(0);
  fireEvent.change(mode, { target: { value: "list" } });
  fireEvent.click(await screen.findByRole("button", { name: "Replace" }));
  await waitFor(() => expect(useHeader.getState().mode).toBe("list"));
  expect(calls("crawl.clear")).toHaveLength(1);
});

// spec: UI-003
// spec: UI-113
it("Enter after a finished crawl asks again although saving the suggestion list is still pending", async () => {
  // RC1-ENTER: the start of a short crawl kept the command lock until the start URL was written to the suggestion list;
  // that UI-state write can outlast the crawl, and Enter (and Start) in that window did nothing.
  let releaseSave: () => void = () => undefined;
  core.handlers.set("uistate.save", () => new Promise<void>((resolve) => { releaseSave = resolve; }));
  useSession.getState().applyTick({ ...tick, seq: 1, crawl: { ...tick.crawl!, phase: "completed" } });
  render(<Header />); enterUrl("next.test");
  const field = screen.getByLabelText("Start URL");
  fireEvent.keyDown(field, { key: "Enter", code: "Enter", keyCode: 13 });
  fireEvent.click(await screen.findByRole("button", { name: "Replace" }));
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
  await waitFor(() => expect(calls("uistate.save")).toHaveLength(1));
  // The new crawl finishes while the suggestion list is still being saved.
  act(() => useSession.getState().applyTick({ ...tick, seq: 2, crawl: { ...tick.crawl!, phase: "running" } }));
  act(() => useSession.getState().applyTick({ ...tick, seq: 3, crawl: { ...tick.crawl!, phase: "completed" } }));
  fireEvent.keyDown(field, { key: "Enter", code: "Enter", keyCode: 13 });
  expect(await screen.findByRole("dialog")).toBeVisible();
  releaseSave();
});

// spec: CRAWL-001
it("starts without the credentials of the address and reports that once", async () => {
  const removed = () => useSession.getState().notices.filter((n) => n.code === "start-credentials-removed");
  render(<Header />);
  enterUrl("https://name:secret@site.test/a@b"); fireEvent.click(start());
  await waitFor(() => expect(calls("uistate.save")).toHaveLength(1));
  expect(calls("crawl.start")[0]?.args).toEqual({ source: { kind: "spider", url: "https://site.test/a@b" }, scope: "domain" });
  expect(screen.getByLabelText("Start URL")).toHaveValue("https://site.test/a@b");
  // Only the check in the core sees the address as entered; it alone reports the credentials.
  expect(calls("crawl.validateStartUrl")[0]?.args).toEqual({ input: "https://name:secret@site.test/a@b" });
  expect(JSON.stringify([core.calls.filter((c) => c.cmd !== "crawl.validateStartUrl"), core.uiState.state])).not.toContain("secret");
  expect(removed()).toEqual([{ level: "warning", code: "start-credentials-removed", args: {} }]);
  fireEvent.click(start());
  await waitFor(() => expect(calls("crawl.start")).toHaveLength(2));
  expect(removed()).toHaveLength(1);
  expect(startUrlDiffers("https://site.test/", "https://name:secret@site.test/")).toBe(false);
});

// spec: CRAWL-001
it("starts a sitemap of the list mode without the credentials of its address", async () => {
  useHeader.setState({ mode: "list" });
  render(<Header />);
  fireEvent.change(screen.getByLabelText("Source"), { target: { value: "sitemap" } });
  fireEvent.change(screen.getByLabelText("Sitemap URL"), { target: { value: "https://name:secret@site.test/s.xml" } });
  fireEvent.click(start());
  await waitFor(() => expect(useSession.getState().notices.map((n) => n.code)).toEqual(["start-credentials-removed"]));
  expect(calls("crawl.start")[0]?.args).toMatchObject({ source: { kind: "list", items: ["https://site.test/s.xml"] } });
  expect(screen.getByLabelText("Sitemap URL")).toHaveValue("https://site.test/s.xml");
});

// spec: CRAWL-001
it("takes the notice about credentials only from the answer of the core", async () => {
  core.handlers.set("crawl.validateStartUrl", () => ({ normalized: "https://site.test/", credentialsRemoved: true }));
  render(<Header />);
  enterUrl("https://site.test/"); fireEvent.click(start());
  await waitFor(() => expect(useSession.getState().notices.map((n) => n.code)).toEqual(["start-credentials-removed"]));
});
