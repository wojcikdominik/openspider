import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { setLanguage } from "../../i18n";
import tickFixture from "../../ipc/__fixtures__/Tick.json";
import { createClient, setClient } from "../../ipc/client";
import { IpcError } from "../../ipc/errors";
import type { AnalysisStatus } from "../../ipc/gen/AnalysisStatus";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { ErrorRecheckArgs } from "../../ipc/gen/ErrorRecheckArgs";
import type { ErrorRecheckResult } from "../../ipc/gen/ErrorRecheckResult";
import type { OpStatus } from "../../ipc/gen/OpStatus";
import { MockCore } from "../../ipc/transport/mock";
import { useSession } from "../../state/session";
import { runAction } from "../../ui/actions";
import { allMenuContributions } from "../../ui/menu/registry";
import { RecheckBar, RecheckHost, useRecheck } from "./index";

const CRAWL = "0198f3a0-7b5e-7cc2-9d11-5f2a2f0c1a11";
const crawlStatus = (over: Partial<CrawlStatus> = {}): CrawlStatus => ({ ...(tickFixture.crawl as CrawlStatus), crawlId: CRAWL, phase: "completed", ...over });
const result = (over: Partial<ErrorRecheckResult> = {}): ErrorRecheckResult => ({ checked: 6, fixed: 1, unlinked: 2, failing: 3, incompleteLinks: 0, unchecked: 0, cancelled: false, ...over });

let core: MockCore;
let counts = { clientErrors: 3, serverErrors: 2, noResponse: 1 };

const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd).map((c) => c.args);
const op = (over: Partial<OpStatus>) => act(() => useSession.setState({ ops: { "op-7": { opId: "op-7", labelKey: "op-error-recheck", done: 0, total: 1234, state: "running", ...over } } }));
const entry = () => allMenuContributions().flatMap((c) => c.items).find((i) => i.id === "crawl.errorRecheck")!;
const urls = () => screen.getByTestId("recheck-urls");
async function open() {
  act(() => { runAction("crawl.errorRecheck", { source: "menu" }); });
  return screen.findByRole("dialog", { name: "Recheck errors" });
}
async function start(linking?: string) {
  const dialog = await open();
  if (linking) {
    fireEvent.click(within(dialog).getByRole("button", { name: /Linking pages per error/ }));
    fireEvent.click(await screen.findByRole("option", { name: linking }));
  }
  const button = within(dialog).getByRole("button", { name: "Start check" });
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
}

beforeEach(async () => {
  counts = { clientErrors: 3, serverErrors: 2, noResponse: 1 };
  core = new MockCore();
  // Je Fehlerseite eine verlinkende Seite, außer bei „keine“.
  core.handlers.set("crawl.errorRecheckPreview", (args) => {
    const a = args as ErrorRecheckArgs;
    const pages = (["clientErrors", "serverErrors", "noResponse"] as const).reduce((n, k) => n + (a[k] ? counts[k] : 0), 0);
    return { ...counts, urls: a.linkingPages === "none" ? pages : pages * 2 };
  });
  core.handlers.set("crawl.errorRecheck", () => ({ opId: "op-7" }));
  core.handlers.set("op.cancel", () => undefined);
  setClient(createClient(core.transport("main")));
  useRecheck.setState({ dialog: null, operation: null, stale: false });
  useSession.setState({ crawl: crawlStatus(), ops: {}, notices: [], analysis: null });
  await setLanguage("en");
  render(<><RecheckHost /><RecheckBar /></>);
});
afterEach(async () => { cleanup(); setClient(null); await setLanguage("en"); });

// spec: UI-114
it("öffnet mit allen Gruppen und 10 verlinkenden Seiten; die Zahl der URLs folgt der Auswahl", async () => {
  const dialog = await open();
  await waitFor(() => expect(urls()).toHaveTextContent("12 URLs will be requested."));
  for (const name of ["4xx errors (3)", "5xx errors (2)", "No response (1)"]) expect(within(dialog).getByRole("checkbox", { name })).toBeChecked();
  expect(calls("crawl.errorRecheckPreview")).toEqual([{ crawlId: CRAWL, clientErrors: true, serverErrors: true, noResponse: true, linkingPages: "ten" }]);
  fireEvent.click(within(dialog).getByRole("checkbox", { name: "4xx errors (3)" }));
  await waitFor(() => expect(urls()).toHaveTextContent("6 URLs will be requested."));
  fireEvent.click(within(dialog).getByRole("button", { name: /Linking pages per error/ }));
  const options = await screen.findAllByRole("option");
  expect(options.map((o) => o.textContent)).toEqual(["None", "10", "50", "All"]);
  fireEvent.click(options[0]!);
  await waitFor(() => expect(urls()).toHaveTextContent("3 URLs will be requested."));
  fireEvent.click(within(dialog).getByRole("button", { name: "Start check" }));
  await waitFor(() => expect(calls("crawl.errorRecheck")).toEqual([{ crawlId: CRAWL, clientErrors: false, serverErrors: true, noResponse: true, linkingPages: "none" }]));
});

// spec: UI-114
it("ohne gewählte Gruppe gibt es nichts abzurufen, der Start ist gesperrt", async () => {
  const dialog = await open();
  await waitFor(() => expect(urls()).toHaveTextContent("12 URLs"));
  for (const box of within(dialog).getAllByRole("checkbox")) fireEvent.click(box);
  await waitFor(() => expect(urls()).toHaveTextContent("0 URLs will be requested."));
  expect(within(dialog).getByRole("button", { name: "Start check" })).toBeDisabled();
});

// spec: UI-114
it("sagt bei einem Crawl ohne Fehlerseiten, dass nichts zu prüfen ist, und lässt sich nicht starten", async () => {
  counts = { clientErrors: 0, serverErrors: 0, noResponse: 0 };
  const dialog = await open();
  expect(await within(dialog).findByText("This crawl has no error pages. There is nothing to check.")).toBeInTheDocument();
  expect(within(dialog).queryByRole("checkbox")).toBeNull();
  expect(within(dialog).getByRole("button", { name: "Start check" })).toBeDisabled();
});

// spec: UI-114
it("eine ältere Vorschau überschreibt die neuere nicht", async () => {
  const answers: ((urls: number) => void)[] = [];
  core.handlers.set("crawl.errorRecheckPreview", () => new Promise((resolve) => answers.push((n) => resolve({ ...counts, urls: n }))));
  const dialog = await open();
  await waitFor(() => expect(answers).toHaveLength(1));
  fireEvent.click(within(dialog).getAllByRole("checkbox")[0]!);
  await waitFor(() => expect(answers).toHaveLength(2));
  await act(async () => { answers[1]!(5); });
  await waitFor(() => expect(urls()).toHaveTextContent("5 URLs"));
  await act(async () => { answers[0]!(99); });
  expect(urls()).toHaveTextContent("5 URLs");
});

// spec: UI-114
it("nennt den Grund, wenn der Kern ablehnt, und startet nicht", async () => {
  core.handlers.set("crawl.errorRecheckPreview", () => { throw new IpcError({ code: "InvalidInput", messageKey: "err-crawl-private-targets", args: {}, retryable: false }); });
  const dialog = await open();
  expect(await within(dialog).findByRole("alert")).toHaveTextContent("--allow-private-host");
  expect(within(dialog).getByRole("button", { name: "Start check" })).toBeDisabled();
});

// spec: UI-114
it.each([
  ["kein Crawl offen", null, {}, "recheck-blocked-no-crawl"],
  ["Crawl läuft", { phase: "running" }, {}, "recheck-blocked-running"],
  ["nur lesbar", { owner: { kind: "cli", pid: 1, live: true, controllable: false } }, {}, "recheck-blocked-read-only"],
  ["SERP-Modus", { mode: "serp" }, {}, "recheck-blocked-serp"],
  ["Erneut crawlen läuft", {}, { x: { opId: "x", labelKey: "op-recrawl", done: 0, state: "running" } }, "recheck-blocked-busy"],
] as const)("sperrt den Menüeintrag mit Grund: %s", async (_name, crawl, ops, reason) => {
  act(() => useSession.setState({ crawl: crawl && crawlStatus(crawl as Partial<CrawlStatus>), ops: ops as Record<string, OpStatus> }));
  expect(entry().enabled!(useSession.getState() as never)).toBe(false);
  expect(entry().disabledReasonKey).toBe(reason);
  act(() => { runAction("crawl.errorRecheck", { source: "menu" }); });
  expect(screen.queryByRole("dialog")).toBeNull();
});

// spec: UI-114
it("ist in einem pausierten Crawl möglich; startet der Crawl bei offenem Dialog, sperrt der Dialog mit Grund", async () => {
  act(() => useSession.setState({ crawl: crawlStatus({ phase: "paused" }) }));
  expect(entry().enabled!(useSession.getState() as never)).toBe(true);
  const dialog = await open();
  await waitFor(() => expect(within(dialog).getByRole("button", { name: "Start check" })).toBeEnabled());
  act(() => useSession.setState({ crawl: crawlStatus({ phase: "running" }) }));
  expect(within(dialog).getByText("The crawl is still running. Pause or stop it, then check.")).toBeInTheDocument();
  expect(within(dialog).getByRole("button", { name: "Start check" })).toBeDisabled();
});

// spec: UI-114
it("zeigt Fortschritt und Abbruch; währenddessen ist ein zweiter Lauf gesperrt", async () => {
  await start();
  expect(entry().enabled!(useSession.getState() as never)).toBe(false);
  expect(screen.getByRole("progressbar")).toHaveAttribute("max", "12");
  op({ done: 100 });
  expect(screen.getByRole("progressbar")).toHaveAttribute("value", "100");
  expect(screen.getByText("100 / 1,234")).toBeInTheDocument();
  expect(entry().disabledReasonKey).toBe("recheck-blocked-busy");
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(calls("op.cancel")).toEqual([{ opId: "op-7" }]));
  expect(screen.getByText("Cancelling…")).toBeInTheDocument();
});

// spec: CRAWL-131
// spec: UI-114
it("fasst zusammen: behoben, nicht mehr verlinkt, weiterhin Fehler; Hinweise nur, wenn sie zutreffen", async () => {
  await start();
  op({ state: "done", done: 1234, result: result() as never });
  const dialog = await screen.findByRole("dialog", { name: "Errors rechecked" });
  expect(within(dialog).getByText("6 error pages checked.")).toBeInTheDocument();
  expect(within(dialog).getByTestId("recheck-fixed")).toHaveTextContent("1");
  expect(within(dialog).getByTestId("recheck-unlinked")).toHaveTextContent("2");
  expect(within(dialog).getByTestId("recheck-failing")).toHaveTextContent("3");
  expect(within(dialog).queryByRole("status")).toBeNull();
  expect(screen.queryByRole("progressbar")).toBeNull();
  fireEvent.click(within(dialog).getAllByRole("button", { name: "Close" }).at(-1)!);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(entry().enabled!(useSession.getState() as never)).toBe(true);
});

// spec: CRAWL-131
// spec: UI-114
it.each([
  ["en", { incompleteLinks: 1 }, "For 1 error page, not all linking pages were checked because of the chosen limit."],
  ["de", { incompleteLinks: 2 }, "Bei 2 Fehlerseiten wurden wegen der eingestellten Höchstzahl nicht alle verlinkenden Seiten geprüft."],
  ["en", { cancelled: true, unchecked: 4 }, "Cancelled. 4 error pages were not checked and keep their old data."],
  ["de", { cancelled: true, unchecked: 0 }, "Abgebrochen. Alle Fehlerseiten sind geprüft, aber nicht alle verlinkenden Seiten."],
] as const)("nennt in der Zusammenfassung (%s) den Hinweis zu %o", async (lang, over, text) => {
  await start();
  await act(async () => { await setLanguage(lang); });
  op({ state: "done", result: result(over) as never });
  expect(await screen.findByText(text)).toBeInTheDocument();
});

// spec: CRAWL-131
// spec: UI-114
it.each([
  ["en", "Linking pages were not checked, so it is not certain whether an error is no longer linked."],
  ["de", "Verlinkende Seiten wurden nicht geprüft. Ob ein Fehler nicht mehr verlinkt ist, steht deshalb nicht fest."],
] as const)("sagt bei „keine“ (%s) in einem ruhigen Satz, was offen bleibt, sonst nicht", async (lang, text) => {
  await start("None");
  await act(async () => { await setLanguage(lang); });
  op({ state: "done", result: result() as never });
  expect(await screen.findByText(text)).toBeInTheDocument();
  expect(screen.queryByText(/Höchstzahl|chosen limit/)).toBeNull();
  fireEvent.click(within(screen.getByRole("dialog")).getAllByRole("button", { name: /Close|Schließen/ }).at(-1)!);
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  act(() => useSession.setState({ ops: {} }));
  await act(async () => { await setLanguage("en"); });
  await start();
  op({ state: "done", result: result() as never });
  expect(await screen.findByText("6 error pages checked.")).toBeInTheDocument();
  expect(screen.queryByText(text)).toBeNull();
});

// spec: UI-114
it("sagt nach einem frühen Abbruch und nach einem Fehler, was geschehen ist", async () => {
  await start();
  op({ state: "cancelled" });
  expect(await screen.findByText("Cancelled before any page was requested. Nothing was changed.")).toBeInTheDocument();
  op({ state: "failed", error: { code: "Io", messageKey: "err-io", args: {}, retryable: false } });
  expect(await screen.findByText("The check failed. Data that was already replaced stays valid.")).toBeInTheDocument();
  expect(screen.getByText("A file operation failed.")).toBeInTheDocument();
});

// spec: UI-114
it("merkt sich „Crawl-Analyse veraltet“, bis die Analyse neu gelaufen ist", async () => {
  await start();
  expect(useRecheck.getState().stale).toBe(true);
  const steps = (stale: boolean) => ({ running: false, steps: [{ step: "x", stale }] }) as unknown as AnalysisStatus;
  act(() => useSession.setState({ analysis: steps(true) }));
  expect(useRecheck.getState().stale).toBe(true);
  act(() => useSession.setState({ analysis: steps(false) }));
  expect(useRecheck.getState().stale).toBe(false);
});
