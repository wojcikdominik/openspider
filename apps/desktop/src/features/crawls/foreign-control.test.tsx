// Pausieren und Fortsetzen von Crawls, die ein anderer Prozess führt: Verwaltung, Kopfleiste, Aufgabenliste (OUT-286).
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { CrawlOwner } from "../../ipc/gen/CrawlOwner";
import type { TaskDef } from "../../ipc/gen/TaskDef";
import type { TaskRunRow } from "../../ipc/gen/TaskRunRow";
import { useSession } from "../../state/session";
import { Header } from "../header/Header";
import { setupHeader, tick } from "../header/fixtures/setup";
import { TaskEditor } from "../tasks/TaskEditor";
import { TaskManager } from "../tasks/TasksHost";
import { taskFixture } from "../tasks/fixtures/core";
import schedule from "../tasks/fixtures/out-schedule.json";
import { useTaskOperations } from "../tasks/model";
import { CrawlsHost } from "./CrawlsHost";
import { fixtureRows, managementFixture } from "./fixtures/core";
import { foreignControl, permissions, useCrawlsDialog } from "./model";

const UNREACHABLE = "Owner process not reachable – control not possible";
const cli: CrawlOwner = { kind: "cli", pid: 4711, live: true, controllable: false, reachable: true };
const led = (phase: "running" | "paused", owner: Partial<CrawlOwner> = {}): CrawlListing => {
  const row = structuredClone(fixtureRows[0]!);
  return { ...row, locked: false, canResume: false, crawl: { ...row.crawl, phase, owner: { ...cli, ...(phase === "paused" ? { waiting: true } : {}), ...owner } } };
};
const plain = (el: HTMLElement) => el.textContent?.replace(/[\u2066-\u2069]/g, "") ?? "";
const button = (name: string) => screen.getByRole("button", { name });

beforeEach(async () => { useSession.setState({ crawl: null, ops: {} }); await setLanguage("en"); });
afterEach(() => { cleanup(); setClient(null); useCrawlsDialog.setState({ open: false }); useTaskOperations.setState({ handles: {} }); });

async function manage(row: CrawlListing) {
  const fixture = managementFixture();
  fixture.setRows([row]);
  fixture.core.handlers.set("crawls.control", (args) => {
    fixture.setRows([led((args as { request: string }).request === "pause" ? "paused" : "running")]);
  });
  setClient(createClient(fixture.core.transport("main")));
  useCrawlsDialog.setState({ open: true });
  render(<CrawlsHost desktop={fixture.desktop} />);
  fireEvent.click(await screen.findByRole("checkbox", { name: "Select: Alpha" }));
  return { fixture, controls: () => fixture.core.calls.filter((c) => c.cmd === "crawls.control").map((c) => c.args) };
}

// spec: OUT-286
it("pauses and resumes a crawl of another process from the management and names the waiting owner", async () => {
  const { fixture, controls } = await manage(led("running"));
  const id = fixtureRows[0]!.crawl.crawlId;
  expect(button("Resume")).toBeDisabled();
  fireEvent.click(button("Pause"));
  await waitFor(() => expect(plain(screen.getByRole("table", { name: "Saved crawls" }))).toContain("Paused – waiting to resume (cli, PID 4711)"));
  await waitFor(() => expect(button("Resume")).toBeEnabled());
  expect(button("Pause")).toBeDisabled();
  fireEvent.click(button("Resume"));
  await waitFor(() => expect(controls()).toEqual([{ id, request: "pause" }, { id, request: "resume" }]));
  await waitFor(() => expect(button("Pause")).toBeEnabled());
  // The app does not take the crawl over.
  expect(fixture.core.calls.some((c) => c.cmd === "crawl.open" || c.cmd === "crawl.resume")).toBe(false);
});

// spec: CRAWL-149
// spec: OUT-286
it("a foreign crawl that only waits for hosts says so and can be paused or resumed", async () => {
  const row = led("paused", { waiting: null });
  const waiting = { ...row, crawl: { ...row.crawl, waitingForHosts: true } };
  const { controls } = await manage(waiting);
  const id = fixtureRows[0]!.crawl.crawlId;
  const table = () => plain(screen.getByRole("table", { name: "Saved crawls" }));
  expect(table()).toContain("Paused – no response");
  expect(table()).not.toContain("waiting to resume");
  expect(button("Resume")).toBeEnabled();
  fireEvent.click(button("Pause"));
  // The requested pause is an ordinary one.
  await waitFor(() => expect(table()).toContain("Paused – waiting to resume (cli, PID 4711)"));
  expect(button("Pause")).toBeDisabled();
  await waitFor(() => expect(button("Resume")).toBeEnabled());
  fireEvent.click(button("Resume"));
  await waitFor(() => expect(controls()).toEqual([{ id, request: "pause" }, { id, request: "resume" }]));
  // A crawl of this app in the same state is protected as well.
  const own = { ...waiting, crawl: { ...waiting.crawl, owner: { ...waiting.crawl.owner, controllable: true, reachable: null } } };
  expect(permissions([own])).toMatchObject({ rename: false, delete: false, move: false });
  expect(foreignControl(own)).toBeNull();
});

// spec: OUT-286
it("an unreachable owner leaves the buttons disabled with a tooltip and gets no request", async () => {
  for (const [row, name] of [[led("running", { reachable: null }), "Pause"], [led("paused", { reachable: null }), "Resume"]] as const) {
    const { controls } = await manage(row);
    expect(button(name)).toBeDisabled();
    expect(button(name).parentElement).toHaveAttribute("title", UNREACHABLE);
    fireEvent.click(button(name));
    expect(controls()).toEqual([]);
    cleanup();
  }
});

// spec: OUT-286
it("reports a missing answer of the owner process", async () => {
  const { fixture } = await manage(led("running"));
  fixture.core.handlers.set("crawls.control", () => { throw { code: "Timeout", messageKey: "err-crawl-owner-no-answer", args: {}, retryable: true }; });
  fireEvent.click(button("Pause"));
  expect(await screen.findByText("No answer from the owner process")).toBeVisible();
});

// spec: OUT-286
it("after the owner has ended, the crawl is an ordinary paused crawl that the app resumes itself", async () => {
  const row = led("paused", { live: false, controllable: true, reachable: null, waiting: null });
  const { fixture, controls } = await manage({ ...row, canResume: true });
  expect(plain(screen.getByRole("table", { name: "Saved crawls" }))).not.toContain("waiting to resume");
  fireEvent.click(button("Resume"));
  await waitFor(() => expect(fixture.core.calls.some((c) => c.cmd === "crawl.resume")).toBe(true));
  expect(controls()).toEqual([]);
});

// spec: OUT-286
it("a waiting crawl is protected like a running one", () => {
  const allowed = permissions([led("paused")]);
  expect(allowed).toMatchObject({ rename: false, delete: false, move: false, export: false, duplicate: false, lock: false });
  expect(foreignControl(fixtureRows.find((r) => r.crawl.phase === "running"))).toBeNull();
});

// spec: OUT-286
// spec: UI-003
it("the header controls an opened foreign crawl only through its owner", async () => {
  const core = setupHeader();
  core.handlers.set("crawls.control", () => undefined);
  let seq = 0;
  const show = (phase: "running" | "paused", owner: Partial<CrawlOwner>) =>
    act(() => useSession.getState().applyTick({ ...tick, seq: ++seq, crawl: { ...tick.crawl!, phase, owner: { ...cli, ...owner } } }));
  show("running", {});
  render(<Header />);
  const id = tick.crawl!.crawlId;
  fireEvent.click(button("Pause"));
  const controls = () => core.calls.filter((c) => c.cmd === "crawls.control").map((c) => c.args);
  await waitFor(() => expect(controls()).toEqual([{ id, request: "pause" }]));
  show("paused", { waiting: true });
  await waitFor(() => expect(button("Resume")).toBeEnabled());
  // Stop and clear stay with the owner.
  expect(button("Stop")).toBeDisabled();
  expect(button("Clear")).toBeDisabled();
  fireEvent.click(button("Resume"));
  await waitFor(() => expect(controls()).toEqual([{ id, request: "pause" }, { id, request: "resume" }]));
  expect(core.calls.some((c) => ["crawl.pause", "crawl.resume", "crawl.stop"].includes(c.cmd))).toBe(false);
  show("running", { reachable: null });
  await waitFor(() => expect(button("Pause")).toBeDisabled());
  expect(button("Pause").parentElement).toHaveAttribute("title", UNREACHABLE);
});

// spec: OUT-286
// spec: OUT-160
it("the task list offers pause, resume and abort for a running scheduled run", async () => {
  const fx = taskFixture();
  const run = structuredClone(schedule.runningRun) as TaskRunRow;
  let row = led("running");
  row.crawl.crawlId = run.crawlId!;
  fx.control.lastRun = run;
  fx.core.handlers.set("crawls.list", () => [row]);
  fx.core.handlers.set("crawls.control", (args) => {
    const pause = (args as { request: string }).request === "pause";
    row = led(pause ? "paused" : "running");
    row.crawl.crawlId = run.crawlId!;
    fx.control.lastRun = { ...run, state: pause ? "paused" : "running" };
  });
  setClient(createClient(fx.core.transport("main")));
  render(<TaskManager onClose={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "Pause run" }));
  const resume = await screen.findByRole("button", { name: "Resume run" }, { timeout: 4000 });
  expect(within(screen.getByRole("table")).getByText("Paused")).toBeVisible();
  expect(button("Abort run")).toBeEnabled();
  await waitFor(() => expect(resume).toBeEnabled());
  fireEvent.click(resume);
  await screen.findByRole("button", { name: "Pause run" }, { timeout: 4000 });
  expect(fx.core.calls.filter((c) => c.cmd === "crawls.control").map((c) => c.args)).toEqual([{ id: run.crawlId, request: "pause" }, { id: run.crawlId, request: "resume" }]);
});

// spec: OUT-286
// spec: OUT-161 [P1]
it("a task ends paused runs after 24 hours unless it says otherwise", async () => {
  const fx = taskFixture();
  setClient(createClient(fx.core.transport("main")));
  const saved = vi.fn();
  render(<TaskEditor initial={structuredClone(schedule.task) as TaskDef} onClose={vi.fn()} onSaved={saved} />);
  const field = screen.getByRole("spinbutton", { name: "End paused runs after (h)" });
  expect(field).toHaveValue(24);
  fireEvent.change(field, { target: { value: "0" } });
  fireEvent.click(button("Save"));
  await waitFor(() => expect(saved).toHaveBeenCalledOnce());
  expect(fx.definitions()[0]!.execution.maxPauseH).toBe(0);
});
