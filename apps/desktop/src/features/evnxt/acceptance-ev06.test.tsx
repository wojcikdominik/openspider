// Unabhängige Abnahme EV-06, Oberfläche (jsdom): Konto, Einwilligung, Sendedialog, Fortschritt, Stand in der Crawl-Verwaltung,
// „Cloud Crawl“ beim Start und Aufgaben (12-evnxt.md CLOUD-001 bis CLOUD-003, CLOUD-010, CLOUD-012, CLOUD-013, CLOUD-015,
// CLOUD-017, CLOUD-018).
// acceptance: independent
// Erwartete Texte stehen hier so, wie die Spec sie nennt; wo sie keinen Wortlaut festlegt, wird nur der Sinn geprüft. Der Kern ist
// ein eigener Ersatz auf Ebene der Befehle; Aussehen, echte Tastatur und der echte Kern: e2e/acceptance/ev06-cloud-crawl.spec.ts.
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { IpcError } from "../../ipc/errors";
import { eventBus } from "../../ipc/events";
import type { CmdError } from "../../ipc/gen/CmdError";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { EvnxtSendDto } from "../../ipc/gen/EvnxtSendDto";
import type { EvnxtSendPreview } from "../../ipc/gen/EvnxtSendPreview";
import type { EvnxtStatus } from "../../ipc/gen/EvnxtStatus";
import type { EvnxtUploadDto } from "../../ipc/gen/EvnxtUploadDto";
import type { EvnxtWebsiteDto } from "../../ipc/gen/EvnxtWebsiteDto";
import type { TaskDef } from "../../ipc/gen/TaskDef";
import type { Tick } from "../../ipc/gen/Tick";
import type { MockCore } from "../../ipc/transport/mock";
import { useSession } from "../../state/session";
import { allMenuContributions } from "../../ui/menu/registry";
import { CrawlsHost } from "../crawls/CrawlsHost";
import { managementFixture } from "../crawls/fixtures/core";
import { useCrawlsDialog } from "../crawls/model";
import { Header } from "../header/Header";
import { useHeader } from "../header/model";
import { TaskEditor } from "../tasks/TaskEditor";
import { newTask } from "../tasks/model";
import { EvnxtAccountPanel, EvnxtHost, EvnxtStatusItem } from ".";
import { resetEvnxt } from "./store";

type Lang = "de" | "en";
const KEY = "evx-test-9d2f7c4b1a";
const KINDS = ["pages", "canonicals", "sitemaps", "robotsFiles", "pageSource", "responseHeaders", "configuration", "crawlFacts"] as const;

const website = (id: string, domain: string, more: Partial<EvnxtWebsiteDto> = {}): EvnxtWebsiteDto => ({
  id, domain, name: `Website ${domain}`, uploadsAllowed: true, quota: { used: 3, limit: 100, unit: "uploads_per_month", renewsAt: "2027-01-01T12:00:00Z" }, ...more,
});
const account = { id: "17", name: "Muster GmbH", scopes: ["crawl:read", "crawl:write"], canSend: true };
const error = (code: string, args: Record<string, unknown> = {}): CmdError => ({ code: "Io", messageKey: `err-evnxt-${code.replaceAll("_", "-")}`, args: { code, ...args } as CmdError["args"], retryable: false });

/** Kern-Ersatz: hält Verbindung, Einwilligung, Verlauf und Vorgänge; jeder Befehl steht in `core.calls`. */
let fixture: ReturnType<typeof managementFixture>;
let core: MockCore;
let status: EvnxtStatus;
let granted: boolean;
let ownTasks: string[];
let preview: EvnxtSendPreview;
let uploads: EvnxtUploadDto[];
let sends: EvnxtSendDto[];
let version = 0;
let CRAWL = "";

const connected = (more: Partial<EvnxtStatus> = {}): EvnxtStatus => ({ state: "connected", account, websites: [website("35", "example.org")], error: null, sessionOnly: false, ...more });
const calls = (cmd: string) => core.calls.filter((c) => c.cmd === cmd);
const sending = (more: Partial<EvnxtSendDto> = {}): EvnxtSendDto => ({
  crawlId: CRAWL, websiteId: "35", state: "running", phase: "preflight", doneBytes: 0, totalBytes: null, halted: null, waiting: false, question: [], error: null, ...more,
});
const upload = (more: Partial<EvnxtUploadDto> = {}): EvnxtUploadDto => ({
  crawlId: CRAWL, standing: "transferred", accountName: "Muster GmbH", ownAccount: true, websiteId: "35", websiteDomain: "example.org", sentAt: "2026-12-22T10:00:00Z",
  updatedAt: "2026-12-22T10:00:00Z", reason: null, message: null, detail: null, canResume: false, canDiscard: false, hasReport: false, hasPreviousReport: false, pending: null, ...more,
});

/** Meldet dem Fenster einen neuen Stand wie der Kern: über das Tick-Ereignis. */
async function tick(more: Partial<Tick> = {}) {
  await act(async () => {
    eventBus.emit({ kind: "tick", tick: { seq: ++version, at: "2026-12-22T12:00:00Z", views: [], countsVersion: 0, issuesVersion: 0, sidebarVersion: 0, ops: [], notices: [], evnxt: { version, sends }, ...more } as Tick });
  });
}
const session = (phase: CrawlStatus["phase"], crawlId: string, mode: CrawlStatus["mode"] = "spider") => ({
  crawlId, phase, mode, endReason: null, crawled: 5, queued: 0, discovered: 5, percent: 100, rate: 0, avgRate: 0, avgResponseTime: 0, elapsedS: 1, pausedS: 0, etaS: null, activeThreads: 0,
  memoryStage: "normal", fileBytes: 1, owner: { kind: "app", live: true, controllable: true }, startUrl: "https://example.org/",
}) as unknown as CrawlStatus;

beforeEach(async () => {
  fixture = managementFixture();
  core = fixture.core;
  const rows = structuredClone(fixture.rows()).slice(0, 1);
  rows[0]!.crawl = { ...rows[0]!.crawl, phase: "completed", mode: "spider" };
  rows[0]!.locked = false;
  rows[0]!.canResume = false;
  fixture.setRows(rows);
  CRAWL = rows[0]!.crawl.crawlId;
  status = { state: "disconnected", account: null, websites: null, error: null, sessionOnly: false };
  granted = true;
  ownTasks = [];
  uploads = [];
  sends = [];
  preview = {
    crawlId: CRAWL, name: "Alpha", startUrl: "https://example.org/", finalUrl: null, startedAt: "2026-12-22T08:00:00Z", endedAt: "2026-12-22T09:00:00Z", urls: 1234, urlsCrawled: 1234, incomplete: false,
    sensitiveUrls: 0, estimatedBytes: 5_000_000, notSendable: null, offersRestart: false, confirmations: [], account, maxBytes: 2_000_000_000,
    websites: [{ website: website("35", "example.org"), quotaBlocked: false }], preselected: "35", consentGranted: true, accountError: null,
  };
  const on = (cmd: string, f: (a: never) => unknown) => core.handlers.set(cmd, f as never);
  on("evnxt.status", () => structuredClone(status));
  on("evnxt.refresh", () => structuredClone(status));
  on("evnxt.consentStatus", () => ({ accountId: status.account?.id ?? null, contentVersion: 1, granted, dataKinds: [...KINDS], ownConsentTasks: ownTasks }));
  on("evnxt.consentGrant", () => { granted = true; });
  on("evnxt.consentWithdraw", () => { granted = false; });
  on("evnxt.connect", () => (status = connected()));
  on("evnxt.disconnect", () => { status = { state: "disconnected", account: null, websites: null, error: null, sessionOnly: false }; });
  on("evnxt.prepare", () => ({ ...structuredClone(preview), consentGranted: granted }));
  on("evnxt.send", (a: { websiteId: string }) => { const s = sending({ websiteId: a.websiteId }); sends = [s]; return s; });
  on("evnxt.sends", () => sends);
  on("evnxt.uploads", () => uploads);
  on("evnxt.cloudCrawlPreview", () => ({ changes: [{ path: "extraction.store_html", from: false, to: true }, { path: "http.retries_5xx", from: 0, to: 2 }], robotsNotRespected: false, startUrl: "https://example.org/alt", scope: "domain" }));
  for (const cmd of ["evnxt.resume", "evnxt.cancel", "evnxt.retryNow", "evnxt.answer", "evnxt.openReport", "evnxt.openService"]) on(cmd, () => (cmd === "evnxt.resume" ? sending() : undefined));
  on("evnxt.discard", () => ({ alreadyTransferred: false }));
  on("crawl.start", () => ({ crawlId: "neu", file: "/x.ospider" }));
  on("crawl.validateStartUrl", (a: { input: string }) => ({ normalized: a.input, warnings: [] }));
  on("config.get", () => ({ schemaVersion: 1, config: { speed: { threads: 5 } } }));
  setClient(createClient(core.transport("main")));
  localStorage.clear();
  resetEvnxt();
  useSession.setState({ crawl: null, ops: {}, seq: 0 });
  useHeader.setState({ mode: "spider", url: "https://example.org/", scope: "domain" });
  useCrawlsDialog.setState({ open: false });
  await setLanguage("de");
});
afterEach(() => { cleanup(); setClient(null); useCrawlsDialog.setState({ open: false }); resetEvnxt(); });

const visibleText = () => document.body.textContent ?? "";
const evnxtMenu = () => JSON.stringify(allMenuContributions().filter((c) => JSON.stringify(c).includes("evnxt")));

/** Crawl-Verwaltung mit gewähltem Crawl; `Senden` über die Aktion, wie ein Nutzer. */
async function manage(lang: Lang = "de") {
  await setLanguage(lang);
  useCrawlsDialog.setState({ open: true });
  render(<><EvnxtHost /><CrawlsHost desktop={fixture.desktop} /></>);
  const table = await screen.findByRole("table");
  await waitFor(() => expect(within(table).getAllByRole("checkbox").length).toBeGreaterThan(1));
  await act(async () => { fireEvent.click(within(table).getAllByRole("checkbox")[1]!); });
}
const ACTION = { de: "An die Cloud senden…", en: "Send to the cloud…" };
const SEND = { de: "Senden", en: "Send" };
async function openDialog(lang: Lang = "de") {
  await manage(lang);
  await act(async () => { fireEvent.click(await screen.findByRole("button", { name: ACTION[lang] })); });
  await waitFor(() => expect(calls("evnxt.prepare").length).toBeGreaterThan(0));
  return sendDialog();
}
/** Der zuletzt geöffnete Dialog. */
async function sendDialog() {
  let found: HTMLElement | undefined;
  await waitFor(() => {
    found = screen.getAllByRole("dialog").at(-1);
    expect(found?.textContent).toMatch(/evnxt/);
    expect(found?.querySelector("[aria-busy=true]")).toBeNull();
  });
  return found!;
}
const button = (box: HTMLElement, name: string | RegExp) => within(box).getByRole("button", { name });
const press = async (el: HTMLElement) => act(async () => { fireEvent.click(el); });

describe("ohne Konto (CLOUD-002)", () => {
  // spec: CLOUD-002
  // acceptance: independent
  it.each(["de", "en"] as const)("nichts zu evnxt außer dem Eintrag unter „API-Zugriff“, nach dem Verbinden alles ohne Neustart (%s)", async (lang) => {
    await setLanguage(lang);
    useCrawlsDialog.setState({ open: true });
    const task = { ...newTask(), crawl: { source: { kind: "spider", url: "https://example.org/" }, profile: null, authProfile: null, overrides: null } } as TaskDef;
    render(<><Header /><EvnxtHost /><EvnxtStatusItem /><CrawlsHost desktop={fixture.desktop} /><TaskEditorHost task={task} /></>);
    await screen.findByRole("table", { hidden: true });
    await waitFor(() => expect(calls("evnxt.status").length).toBeGreaterThan(0));
    await openLocalFiles();
    expect(visibleText()).not.toMatch(/evnxt|cloud/i);
    expect(evnxtMenu()).toBe("[]");
    for (const cmd of ["evnxt.refresh", "evnxt.prepare", "evnxt.uploads"]) expect(calls(cmd)).toEqual([]);

    status = connected();
    await tick();
    await waitFor(() => expect(visibleText()).toContain("Cloud Crawl"));
    expect(visibleText()).toContain(ACTION[lang]);
    expect(screen.getByRole("columnheader", { name: "Cloud", hidden: true })).toBeTruthy();
    expect(evnxtMenu()).toContain("evnxt");
    expect(screen.getByTestId("evnxt-task")).toBeTruthy();

    status = { state: "disconnected", account: null, websites: null, error: null, sessionOnly: false };
    await tick();
    await waitFor(() => expect(visibleText()).not.toMatch(/evnxt|cloud/i));
  });
});

function TaskEditorHost({ task }: { task: TaskDef }) {
  return <TaskEditor {...({ initial: task, task, onClose: () => undefined, onSaved: () => undefined, onCancel: () => undefined } as unknown as Parameters<typeof TaskEditor>[0])} />;
}
async function openLocalFiles() {
  for (const name of [/^(Exporte|Exports)$/, /^(Lokale Dateien|Local files)$/]) {
    const tab = await screen.findByRole("tab", { name, hidden: true });
    await act(async () => { fireEvent.mouseDown(tab); fireEvent.click(tab); });
  }
}

describe("Konto (CLOUD-001, CLOUD-003)", () => {
  // spec: CLOUD-001
  // acceptance: independent
  it.each([["de", "unter dem Workspace, nicht unter deinem Namen"], ["en", "under the workspace, not under your name"]] as const)(
    "der Schlüssel verschwindet beim Verbinden aus dem Fenster (%s)", async (lang, note) => {
      await setLanguage(lang);
      const { container } = render(<EvnxtAccountPanel />);
      expect(container.textContent).toContain(note);
      const field = container.querySelector<HTMLInputElement>("input[type=password]")!;
      expect(field).toBeTruthy();
      await act(async () => { fireEvent.change(field, { target: { value: KEY } }); });
      await press(within(container).getByRole("button", { name: /^(Verbinden|Connect)$/ }));
      await waitFor(() => expect(container.textContent).toContain("Muster GmbH"));
      expect(calls("evnxt.connect")).toHaveLength(1);
      expect(calls("evnxt.connect")[0]!.args).toMatchObject({ key: KEY, remember: true });
      expect(document.documentElement.outerHTML).not.toContain(KEY);
      for (const input of document.querySelectorAll("input")) expect(input.value).not.toContain(KEY);
      expect(JSON.stringify({ ...localStorage, ui: core.uiState, settings: core.settings })).not.toContain(KEY);
      expect(JSON.stringify(core.calls.filter((c) => c.cmd !== "evnxt.connect"))).not.toContain(KEY);
      // Rechte des Schlüssels sind zu sehen, nicht als rohe Kennung.
      expect(container.textContent).not.toContain("crawl:write");
    });

  // spec: CLOUD-001
  // acceptance: independent
  it("Fehler nennt Code und Meldung; Zeitüberschreitung nennt 30 s", async () => {
    status = { state: "error", account: null, websites: null, sessionOnly: false, error: { ...error("unauthenticated", { status: 401, message: "Invalid key" }), code: "Permission" } };
    const { unmount } = render(<EvnxtAccountPanel />);
    await waitFor(() => expect(screen.getByTestId("integ-status-evnxt").textContent).toMatch(/^Fehler: 401 .+/));
    unmount();
    resetEvnxt();
    status = { ...status, error: { ...error("timeout", { seconds: 30 }), code: "Timeout" } };
    render(<EvnxtAccountPanel />);
    await waitFor(() => expect(screen.getByTestId("integ-status-evnxt").textContent).toContain("Zeitüberschreitung nach 30 s"));
  });

  // spec: CLOUD-003
  // acceptance: independent
  it.each([
    ["de", /3.*100.*Uploads pro Monat/, "Kontingent: keine Angabe", "Für diese Website in evnxt nicht freigeschaltet"],
    ["en", /3.*100.*uploads per month/, "Quota: ", "evnxt"],
  ] as const)("Kontingent je Website, wie der Dienst es meldet (%s)", async (lang, full, none, locked) => {
    await setLanguage(lang);
    status = connected({ websites: [
      website("1", "a.test"),
      website("2", "b.test", { quota: null }),
      website("3", "c.test", { quota: { used: 1, limit: 10, unit: "pages_per_week", renewsAt: null } }),
      website("4", "d.test", { uploadsAllowed: false }),
      website("5", "e.test", { name: null }),
    ] });
    render(<EvnxtAccountPanel />);
    const items = await waitFor(() => { const li = within(screen.getByTestId("evnxt-websites")).getAllByRole("listitem"); expect(li).toHaveLength(5); return li.map((e) => e.textContent ?? ""); });
    expect(items[0]).toMatch(full);
    expect(items[0]).toMatch(/2027/);
    expect(items[1]).toContain(none);
    expect(items[1]).not.toMatch(/\b0\b/);
    expect(items[2]).toContain("pages_per_week");
    expect(items[2]).not.toMatch(/20\d\d|Invalid|null/);
    expect(items[3]).toContain(locked);
    expect(items[4]).toContain("e.test");
    expect(items[4]).not.toContain("null");
  });

  // spec: CLOUD-015
  // spec: CLOUD-017
  // acceptance: independent
  it("Zurücknehmen warnt vor Aufgaben mit eigener Einwilligung und nimmt sonst sofort zurück", async () => {
    status = connected();
    ownTasks = ["Nachtlauf Kunde A"];
    const { unmount } = render(<EvnxtAccountPanel />);
    await press(await screen.findByRole("button", { name: "Einwilligung zurücknehmen" }));
    const box = await screen.findByRole("dialog");
    expect(box.textContent).toContain("Nachtlauf Kunde A");
    expect(calls("evnxt.consentWithdraw")).toEqual([]);
    await press(button(box, "Einwilligung zurücknehmen"));
    await waitFor(() => expect(calls("evnxt.consentWithdraw")).toHaveLength(1));
    unmount();
    resetEvnxt();
    ownTasks = [];
    granted = true;
    render(<EvnxtAccountPanel />);
    await press(await screen.findByRole("button", { name: "Einwilligung zurücknehmen" }));
    await waitFor(() => expect(calls("evnxt.consentWithdraw")).toHaveLength(2));
  });
});

describe("Einwilligung (CLOUD-017)", () => {
  // spec: CLOUD-017
  // acceptance: independent
  it.each([
    ["de", [/Quelltext/, /Links/, /Antwort-Header/, /Konfiguration/, /Sitemaps/, /robots\.txt/, /Canonical/, /Seitendaten/, /personenbezogen/, /urheberrechtlich/, /Kontingent/, /letzten zwei/, /in evnxt löschen/], "Zustimmen und weiter", "Abbrechen"],
    ["en", [/[Ss]ource code|HTML/, /[Ll]inks/, /[Rr]esponse headers/, /[Cc]onfiguration/, /[Ss]itemaps/, /robots\.txt/, /[Cc]anonical/, /[Pp]age data/, /personal/, /copyright/, /[Qq]uota/, /last two/, /delete/], null, "Cancel"],
  ] as const)("ohne Zustimmung geht nichts hinaus, die Übersicht ist vollständig (%s)", async (lang, words, agree, cancel) => {
    status = connected();
    granted = false;
    let box = await openDialog(lang);
    for (const kind of KINDS) expect(box.querySelector(`[data-kind="${kind}"]`)?.textContent, kind).toBeTruthy();
    // Keine Datenart steht nur mit ihrer Kennung da.
    for (const kind of KINDS) expect(box.querySelector(`[data-kind="${kind}"]`)?.textContent).not.toBe(kind);
    for (const word of [...words, /evnxt/, /Anthropic/, /OpenAI/, /Hetzner/, /Cookies/i]) expect(box.textContent).toMatch(word);
    // Betreiber laut dessen Angaben: mindestens der Verweis auf die Datenschutzseite.
    expect(box.textContent).toContain("evnxt.de/datenschutz");
    expect(within(box).queryByRole("button", { name: SEND[lang] })).toBeNull();
    await press(button(box, cancel));
    await waitFor(() => expect(screen.getAllByRole("dialog")).toHaveLength(1));
    expect(calls("evnxt.consentGrant")).toEqual([]);
    expect(calls("evnxt.send")).toEqual([]);

    await press(await screen.findByRole("button", { name: ACTION[lang] }));
    box = await sendDialog();
    await waitFor(() => expect(box.querySelector("[data-kind]")).toBeTruthy());
    const yes = agree ? button(box, agree) : within(box).getAllByRole("button").filter((b) => b.textContent !== cancel).at(-1)!;
    await press(yes);
    await waitFor(() => expect(calls("evnxt.consentGrant")).toHaveLength(1));
    expect(calls("evnxt.consentGrant")[0]!.args).toEqual({ accountId: "17", contentVersion: 1 });
    // Zustimmen sendet noch nicht.
    await waitFor(async () => expect(button(await sendDialog(), SEND[lang])).toBeEnabled());
    expect(calls("evnxt.send")).toEqual([]);
  });

  // spec: CLOUD-017
  // spec: CLOUD-011
  // acceptance: independent
  // Nachtrag 28.12.2026: Die Linktabelle geht nicht mehr mit; die Links stecken im Quelltext, und das sagt dessen Punkt.
  it.each(["de", "en"] as const)("die Übersicht nennt keine eigene Datenart „Links“, der Quelltext nennt sie (%s)", async (lang) => {
    status = connected();
    granted = false;
    const box = await openDialog(lang);
    await waitFor(() => expect(box.querySelectorAll("[data-kind]")).toHaveLength(KINDS.length));
    expect(box.querySelector('[data-kind="links"]')).toBeNull();
    const source = box.querySelector('[data-kind="pageSource"]')?.textContent ?? "";
    expect(source).toMatch(lang === "de" ? /Quelltext/ : /source code|HTML/i);
    expect(source).toMatch(lang === "de" ? /Links/ : /links/i);
  });
});

describe("Sendedialog (CLOUD-010)", () => {
  // spec: CLOUD-010
  // spec: CLOUD-018
  // acceptance: independent
  it.each([["de", "Empfänger: evnxt, Konto Muster GmbH"], ["en", "Recipient: evnxt, account Muster GmbH"]] as const)("nennt Empfänger, Crawl, Größe, Kontingent; gesendet wird erst auf Klick (%s)", async (lang, recipient) => {
    status = connected();
    const box = await openDialog(lang);
    const text = box.textContent ?? "";
    expect(text).toContain(recipient);
    for (const part of ["Alpha", "https://example.org/", "example.org"]) expect(text).toContain(part);
    expect(text).toMatch(/1[.,]234/);
    expect(text).toMatch(lang === "de" ? /ca\. \d/ : /approx|about|ca\./i);
    expect(text).toMatch(lang === "de" ? /Upload zählt auf das Kontingent/ : /counts/);
    expect(text).toMatch(lang === "de" ? /letzten zwei Dateien/ : /last two/);
    // Kein Wort zur Domain-Bestätigung und keine Seitengrenze des Pakets.
    expect(text).not.toMatch(/bestätigte Domain|Domain-Bestätigung|verified|verification|Paket|plan limit/i);
    expect(calls("evnxt.send")).toEqual([]);
    await press(button(box, SEND[lang]));
    await waitFor(() => expect(calls("evnxt.send")).toHaveLength(1));
    expect(calls("evnxt.send")[0]!.args).toEqual({ crawlId: CRAWL, accountId: "17", websiteId: "35", confirmed: [] });
  });

  const reasons: [string, Partial<EvnxtSendPreview>, RegExp, RegExp][] = [
    ["listMode", { notSendable: "listMode" }, /Liste/, /list/i],
    ["noStartUrl", { notSendable: "noStartUrl" }, /Start-URL/, /start URL/i],
    ["running", { notSendable: "running" }, /läuft/, /running/i],
    ["paused", { notSendable: "paused" }, /pausiert/, /paused/i],
    ["incomplete", { notSendable: "incomplete" }, /unterbrochen/, /interrupted/i],
    ["failed", { notSendable: "failed" }, /Fehler/, /error|failed/i],
    ["occupied", { notSendable: "occupied" }, /gerade benutzt|belegt/, /in use|busy/i],
    ["sourceNotStored", { notSendable: "sourceNotStored", offersRestart: true }, /Dieser Crawl enthält keinen Quelltext der Seiten\. Für die Auswertung in der Cloud wird er gebraucht und lässt sich nur beim Crawlen speichern\./, /source|HTML/i],
    ["noHtmlPages", { notSendable: "noHtmlPages" }, /keine HTML-Seite/, /HTML page/i],
    ["headersNotStored", { notSendable: "headersNotStored", offersRestart: true }, /Antwort-Header/, /response headers/i],
    ["kein Recht", { account: { ...account, canSend: false } }, /Der Schlüssel erlaubt kein Senden/, /key does not allow|not allow/i],
    ["keine Website", { websites: [], preselected: null }, /keine (passende )?Website/, /no (matching )?website/i],
    ["gesperrt", { websites: [{ website: website("35", "example.org", { uploadsAllowed: false }), quotaBlocked: false }] }, /Für diese Website in evnxt nicht freigeschaltet/, /not enabled for this website/i],
    ["Kontingent", { websites: [{ website: website("35", "example.org", { quota: { used: 100, limit: 100, unit: "uploads_per_month", renewsAt: "2027-01-01T12:00:00Z" } }), quotaBlocked: true }] }, /Kontingent verbraucht.*2027/s, /[Qq]uota.*2027/s],
    ["Konto fehlt", { account: null, websites: [], accountError: { code: "Io", messageKey: "err-evnxt-connection-failed", args: { code: "connection_failed" }, retryable: true } }, /Keine Verbindung zu evnxt/, /connection/i],
    ["Anmeldung", { confirmations: ["login"] }, /Anmeldung/, /log(ged)?[ -]?in|login|sign|authent/i],
    ["private Adresse", { confirmations: ["privateAddress"] }, /private oder lokale Adresse/, /private or local/i],
  ];
  // spec: CLOUD-010
  // spec: CLOUD-018
  // acceptance: independent
  it.each(reasons.flatMap(([name, change, de, en]) => [["de", name, change, de], ["en", name, change, en]] as const))("[%s] gesperrt: %s, mit verständlichem Grund", async (lang, _name, change, text) => {
    status = connected();
    preview = { ...preview, ...change };
    const box = await openDialog(lang);
    expect(button(box, SEND[lang])).toBeDisabled();
    expect(box.textContent).toMatch(text);
    // Nie eine rohe Kennung oder ein fehlender Text.
    expect(box.textContent).not.toMatch(/evnxt-[a-z]+-|err-|undefined|null|_/);
    expect(calls("evnxt.send")).toEqual([]);
    const restart = within(box).queryByRole("button", { name: lang === "de" ? "Als Cloud Crawl neu starten…" : /^Restart as Cloud Crawl…$/i });
    expect(!!restart).toBe(change.offersRestart === true);
  });

  // spec: CLOUD-010
  // acceptance: independent
  it("jede Bestätigung ist einzeln nötig und geht mit; keine ist vorab gesetzt", async () => {
    status = connected();
    preview = { ...preview, confirmations: ["login", "privateAddress", "siteCookies", "ownHeaders"] };
    const box = await openDialog();
    const boxes = within(box).getAllByRole("checkbox");
    expect(boxes).toHaveLength(4);
    for (const c of boxes) {
      expect(c).not.toBeChecked();
      expect(button(box, "Senden")).toBeDisabled();
      await press(c);
    }
    expect(button(box, "Senden")).toBeEnabled();
    await press(boxes[2]!);
    expect(button(box, "Senden")).toBeDisabled();
    await press(boxes[2]!);
    await press(button(box, "Senden"));
    await waitFor(() => expect(calls("evnxt.send")).toHaveLength(1));
    expect([...(calls("evnxt.send")[0]!.args as { confirmed: string[] }).confirmed].sort()).toEqual(["login", "ownHeaders", "privateAddress", "siteCookies"]);
  });

  // spec: CLOUD-010
  // spec: CLOUD-003
  // acceptance: independent
  it("die Website mit der längsten Domain ist vorausgewählt; gesperrte sind sichtbar, aber nicht wählbar", async () => {
    status = connected();
    preview = { ...preview, preselected: "36", websites: [
      { website: website("36", "shop.example.org"), quotaBlocked: false },
      { website: website("35", "example.org", { quota: null }), quotaBlocked: false },
      { website: website("39", "org", { uploadsAllowed: false }), quotaBlocked: false },
    ] };
    const box = await openDialog();
    const radio = (name: RegExp) => within(box).getByRole("radio", { name });
    expect(radio(/shop\.example\.org/)).toBeChecked();
    const locked = within(box).getAllByRole("radio")[2]!;
    expect(locked).toBeDisabled();
    expect(box.textContent).toContain("Für diese Website in evnxt nicht freigeschaltet");
    await press(radio(/^Website example\.org/));
    expect(box.textContent).toContain("Kontingent: keine Angabe");
    await press(button(box, "Senden"));
    await waitFor(() => expect(calls("evnxt.send")[0]!.args).toMatchObject({ websiteId: "35" }));
  });

  // spec: CLOUD-010
  // acceptance: independent
  it("Hinweise ohne Sperre: unvollständig, sensible Adressen mit Anzahl, wahrscheinlich zu groß", async () => {
    status = connected();
    preview = { ...preview, incomplete: true, sensitiveUrls: 7, maxBytes: 1_000_000 };
    const box = await openDialog();
    expect(box.textContent).toMatch(/unvollständig.*erfassten Teil/s);
    expect(box.textContent).toMatch(/7 Adressen/);
    expect(box.textContent).toMatch(/zu groß/);
    expect(button(box, "Senden")).toBeEnabled();
    expect(within(box).queryAllByRole("checkbox")).toEqual([]);
  });

  // spec: CLOUD-010
  // acceptance: independent
  it("keine passende Website: Weg zu evnxt und „Erneut prüfen“ findet die neue", async () => {
    status = connected();
    preview = { ...preview, websites: [], preselected: null };
    const box = await openDialog();
    await press(button(box, /evnxt im Browser/));
    expect(calls("evnxt.openService")).toHaveLength(1);
    preview = { ...preview, websites: [{ website: website("50", "example.org"), quotaBlocked: false }], preselected: "50" };
    await press(button(box, "Erneut prüfen"));
    await waitFor(() => expect(button(box, "Senden")).toBeEnabled());
  });

  // spec: CLOUD-010
  // acceptance: independent
  it.each([
    ["running", "spider", /läuft/], ["paused", "spider", /pausiert/], ["incomplete", "spider", /unterbrochen/], ["failed", "spider", /Fehler/], ["completed", "list", /Liste/],
  ] as const)("Aktion bei „%s“ (%s) deaktiviert mit Grund", async (phase, mode, text) => {
    status = connected();
    const rows = structuredClone(fixture.rows());
    rows[0]!.crawl = { ...rows[0]!.crawl, phase, mode };
    fixture.setRows(rows);
    await manage();
    expect(await screen.findByRole("button", { name: ACTION.de })).toBeDisabled();
    expect(screen.getByTestId("evnxt-panel").textContent).toMatch(text);
  });

  // spec: CLOUD-001
  // acceptance: independent
  it("Schlüssel ohne Senderecht: Aktion sichtbar, deaktiviert, mit Grund", async () => {
    status = connected({ account: { ...account, canSend: false, scopes: ["crawl:read"] } });
    await manage();
    expect(await screen.findByRole("button", { name: ACTION.de })).toBeDisabled();
    expect(screen.getByTestId("evnxt-panel").textContent).toContain("Der Schlüssel erlaubt kein Senden");
  });
});

describe("Fortschritt (CLOUD-012)", () => {
  async function progress(s: Partial<EvnxtSendDto>, lang: Lang = "de") {
    status = connected();
    await openDialog(lang);
    await press(button(await sendDialog(), SEND[lang]));
    sends = [sending(s)];
    await tick();
    return waitFor(() => { const d = screen.getAllByRole("dialog").at(-1)!; expect(d.querySelector("ol")).toBeTruthy(); return d; });
  }

  // spec: CLOUD-012
  // acceptance: independent
  it("nennt die sechs Phasen, wie die Spec sie festlegt", async () => {
    const box = await progress({ phase: "transfer", doneBytes: 1_000_000, totalBytes: 4_000_000 });
    const steps = [...box.querySelectorAll("ol > li")].map((li) => li.textContent ?? "");
    expect(steps).toHaveLength(6);
    ["Prüfen", "Kopieren", "Prüfsumme", "Anmelden", "Übertragen", "Abschließen"].forEach((name, i) => expect(steps[i]).toContain(name));
  });

  // spec: CLOUD-012
  // acceptance: independent
  it("zeigt Bytes, die laufende Phase im Bedienbaum und lässt sich in den Hintergrund legen", async () => {
    const box = await progress({ phase: "transfer", doneBytes: 1_000_000, totalBytes: 4_000_000 });
    expect(within(box).getAllByRole("progressbar")[0]).toHaveAttribute("aria-valuenow", "25");
    expect(box.textContent).toMatch(/1.*MB.*4.*MB|1\.000.*4\.000|977.*3,8/);
    expect(box.querySelectorAll('[aria-current="step"]')).toHaveLength(1);
    await press(button(box, "Im Hintergrund weiter"));
    expect(calls("evnxt.cancel")).toEqual([]);
    cleanup();
    render(<EvnxtStatusItem />);
    expect(screen.getByRole("button").textContent).toMatch(/evnxt.*25/);
  });

  // spec: CLOUD-012
  // acceptance: independent
  it.each([
    ["connection", "2026-12-22T12:01:00Z", "Jetzt fortsetzen", "evnxt.retryNow"],
    ["throttled", "2026-12-22T14:00:00Z", "Jetzt fortsetzen", "evnxt.retryNow"],
    ["serviceError", "2026-12-22T12:01:00Z", "Jetzt fortsetzen", "evnxt.retryNow"],
  ] as const)("angehalten (%s): nicht „fehlgeschlagen“, mit „Jetzt fortsetzen“ und „Verwerfen“", async (reason, until, go, cmd) => {
    const box = await progress({ phase: "transfer", doneBytes: 1, totalBytes: 2, halted: { reason, until } });
    expect(box.textContent).toMatch(/[Aa]ngehalten/);
    expect(box.textContent).not.toMatch(/fehlgeschlagen/i);
    await press(button(box, go));
    expect(calls(cmd)).toHaveLength(1);
    await press(button(box, "Verwerfen"));
    await waitFor(() => expect(calls("evnxt.discard")[0]!.args).toEqual({ crawlId: CRAWL, websiteId: "35" }));
  });

  // spec: CLOUD-012
  // acceptance: independent
  it("widerrufener Schlüssel: Grund und Weg zum neuen Schlüssel desselben Kontos", async () => {
    const box = await progress({ state: "halted", phase: "transfer", halted: { reason: "keyInvalid", until: null }, error: error("key_revoked", { status: 401 }) });
    expect(box.textContent).toMatch(/Schlüssel/);
    expect(box.textContent).toMatch(/dasselbe Konto/);
    expect(button(box, "Senden fortsetzen")).toBeEnabled();
  });

  // spec: CLOUD-010
  // spec: CLOUD-011
  // acceptance: independent
  it("Rückfrage zu Cookies und eigenen Headern nennt Fundstelle und Anzahl, nie den Wert", async () => {
    const box = await progress({ phase: "copy", question: [{ kind: "siteCookie", label: null, table: "page_html", column: "html", count: 12 }, { kind: "ownHeader", label: "X-Env", table: "page_html", column: "html", count: 3 }] });
    expect(box.textContent).toMatch(/12/);
    expect(box.textContent).toMatch(/page_html/);
    expect(box.textContent).toMatch(/X-Env/);
    await press(button(box, "Nicht senden"));
    expect(calls("evnxt.answer")[0]!.args).toEqual({ crawlId: CRAWL, send: false });
    await press(button(box, "Trotzdem senden"));
    expect(calls("evnxt.answer")[1]!.args).toEqual({ crawlId: CRAWL, send: true });
  });

  // spec: CLOUD-013
  // acceptance: independent
  it.each([
    ["de", "Die Auswertung läuft bei evnxt. Bei großen Crawls kann sie mehrere Stunden dauern; du kannst OpenSpider in der Zwischenzeit schließen."],
    ["en", "evnxt is processing the crawl. Large crawls can take several hours; you can close OpenSpider in the meantime."],
  ] as const)("nach dem Senden steht der Satz zur langen Auswertung da (%s)", async (lang, sentence) => {
    uploads = [upload()];
    const box = await progress({ state: "sent", phase: "complete" }, lang);
    expect(box.textContent).toContain(sentence);
  });
});

describe("Texte zu Fehlern (Abschnitt F)", () => {
  const known = ["unauthenticated", "key_revoked", "insufficient_scope", "quota_exhausted", "rate_limit_exceeded", "validation_failed", "not_available", "invalid_state", "temporarily_unavailable",
    "not_found", "too_large", "already_exists", "unsupported_file", "source_not_stored", "crawl_not_finished", "domain_mismatch", "idempotency_mismatch", "part_checksum_mismatch", "parts_missing", "checksum_mismatch"];
  // Ein Test je Code: Alle zwanzig Dialoge in einem Test brauchten auf dem Intel-Runner über 30 s (25.12.2026).
  describe.each(["de", "en"] as const)("jeder Code hat einen eigenen Text, die Meldung des Dienstes steht nicht im Vordergrund (%s)", (lang) => {
    const texts = new Map<string, string>();
    // spec: CLOUD-010
    // spec: CLOUD-012
    // acceptance: independent
    it.each(known)("%s", async (code) => {
      status = connected();
      core.handlers.set("evnxt.send", () => { throw new IpcError(error(code, { message: "SERVICE TEXT", status: 422 })); });
      const box = await openDialog(lang);
      await press(button(box, SEND[lang]));
      const alert = await waitFor(() => { const p = box.querySelector("p.os-evnxt-text"); expect(box.textContent).toMatch(/./); expect(calls("evnxt.prepare").length).toBeGreaterThan(1); return p; });
      await waitFor(() => expect(within(box).queryAllByRole("alert").length + box.querySelectorAll("[data-kind=error], .os-banner").length).toBeGreaterThan(0));
      expect(alert).toBeTruthy();
      const text = alert!.textContent!;
      expect(text, code).not.toMatch(/SERVICE TEXT|err-|_/);
      texts.set(code, text);
    });

    // spec: CLOUD-010
    // spec: CLOUD-012
    // acceptance: independent
    it("alle Texte sind verschieden und nennen den Grund", () => {
      expect([...texts.keys()]).toEqual(known);
      expect(new Set(texts.values()).size).toBe(known.length);
      if (lang === "de") {
        expect(texts.get("not_available")).toContain("Für diese Website in evnxt nicht freigeschaltet");
        expect(texts.get("validation_failed")).toContain("Die Angaben wurden nicht angenommen");
        expect(texts.get("unsupported_file")).toContain("evnxt kann diese Datei noch nicht lesen");
        expect(texts.get("quota_exhausted")).toContain("Kontingent verbraucht");
      }
    });
  });

  // spec: CLOUD-013
  // acceptance: independent
  it("Gründe eines gescheiterten Uploads: eigener Text je Grund, unbekannter mit der Meldung als reinem Text", async () => {
    status = connected();
    const seen = new Set<string>();
    for (const reason of ["source_not_stored", "domain_mismatch", "crawl_not_finished", "unsupported_file", "too_large", "checksum_mismatch", "no_pages", "website_not_public", "processing_failed"]) {
      uploads = [upload({ standing: "failed", reason, message: "SERVICE TEXT" })];
      await manage();
      const text = await waitFor(() => { const p = screen.getByTestId("evnxt-panel"); expect(p.textContent).toMatch(/Fehlgeschlagen/i); return p.textContent!; });
      expect(text, reason).not.toMatch(/SERVICE TEXT|_/);
      expect(seen.has(text), reason).toBe(false);
      seen.add(text);
      cleanup();
      resetEvnxt();
    }
    uploads = [upload({ standing: "failed", reason: "quantum", message: "<img src=x onerror=alert(1)> flux" })];
    await manage();
    await waitFor(() => expect(screen.getByTestId("evnxt-panel").textContent).toContain("<img src=x onerror=alert(1)> flux"));
    expect(document.querySelector("img[src=x]")).toBeNull();
  });
});

describe("Stand in der Crawl-Verwaltung (CLOUD-013)", () => {
  // spec: CLOUD-013
  // spec: CLOUD-015
  // acceptance: independent
  it.each([
    ["pending", /Senden ausstehend/i], ["transferring", /wird übertragen/i], ["halted", /angehalten/i], ["transferred", /Übertragen, wartet auf Auswertung/], ["processing", /wird verarbeitet/i],
    ["ready", /bereit/i], ["failed", /fehlgeschlagen/i], ["aborted", /abgebrochen/i], ["expired", /verfallen/i], ["gone", /nicht mehr in evnxt/i],
  ] as const)("%s", async (standing, text) => {
    status = connected();
    uploads = [upload({ standing, ...(standing === "pending" ? { pending: { requestedAt: "2026-12-22T10:00:00Z", errorCode: "quota_exhausted" } } : {}) })];
    await manage();
    const panel = await waitFor(() => { const p = screen.getByTestId("evnxt-panel"); expect(p.textContent).toMatch(text); return p; });
    expect(panel.textContent).toMatch(/example\.org/);
    expect(screen.getByRole("table").textContent).toMatch(text);
    if (standing === "pending") {
      expect(panel.textContent).toContain("Kontingent verbraucht");
      expect(within(panel).getByRole("button", { name: /^Erneut senden/ })).toBeEnabled();
    }
    if (standing === "gone") expect(panel.querySelector("[role=alert]")).toBeNull();
  });

  // spec: CLOUD-013
  // acceptance: independent
  it("derselbe Crawl an zwei Websites: zwei Einträge mit eigenem Stand und eigenem Verweis", async () => {
    status = connected();
    uploads = [upload({ standing: "ready", hasReport: true }), upload({ websiteId: "36", websiteDomain: "shop.example.org", standing: "failed", reason: "no_pages", hasPreviousReport: true })];
    await manage();
    const rows = await waitFor(() => { const li = within(screen.getByTestId("evnxt-panel")).getAllByRole("listitem"); expect(li).toHaveLength(2); return li; });
    expect(rows[0]!.textContent).toMatch(/example\.org.*Bereit/s);
    await press(within(rows[0]!).getByRole("button", { name: "In evnxt öffnen" }));
    expect(calls("evnxt.openReport")[0]!.args).toMatchObject({ crawlId: CRAWL, websiteId: "35" });
    expect(within(rows[1]!).queryByRole("button", { name: "In evnxt öffnen" })).toBeNull();
    // Scheitert die neue Fassung, bleibt die vorige Auswertung erreichbar.
    await press(within(rows[1]!).getAllByRole("button")[0]!);
    expect(calls("evnxt.openReport")[1]!.args).toMatchObject({ websiteId: "36", previous: true });
  });

  // spec: CLOUD-012
  // acceptance: independent
  it("nach einem Neustart: „Senden fortsetzen“ und „Verwerfen“; bei fremdem Konto nur „Verwerfen“", async () => {
    status = connected();
    uploads = [upload({ standing: "halted", canResume: true, canDiscard: true })];
    await manage();
    await press(await screen.findByRole("button", { name: "Senden fortsetzen" }));
    expect(calls("evnxt.resume")[0]!.args).toEqual({ crawlId: CRAWL, websiteId: "35" });
    cleanup();
    resetEvnxt();
    uploads = [upload({ standing: "halted", ownAccount: false, accountName: "Altes Konto", canDiscard: true })];
    await manage();
    const panel = await waitFor(() => { const p = screen.getByTestId("evnxt-panel"); expect(p.textContent).toContain("Altes Konto"); return p; });
    expect(within(panel).queryByRole("button", { name: "Senden fortsetzen" })).toBeNull();
    expect(within(panel).getByRole("button", { name: "Verwerfen" })).toBeEnabled();
  });

  // spec: CLOUD-013
  // acceptance: independent
  it("der Löschdialog sagt, dass der Upload in evnxt bestehen bleibt", async () => {
    status = connected();
    uploads = [upload({ standing: "ready" })];
    await manage();
    await press(screen.getAllByRole("button", { name: "Löschen" })[0]!);
    await waitFor(() => expect(screen.getAllByRole("dialog").at(-1)!.textContent).toMatch(/evnxt.*bestehen/));
  });
});

describe("Cloud Crawl beim Start (CLOUD-018)", () => {
  const GO = /^(Crawl starten|Start crawl)$/;
  async function start(lang: Lang = "de", choose = true) {
    await setLanguage(lang);
    status = connected();
    render(<><Header /><EvnxtHost /></>);
    const box = await screen.findByRole("checkbox", { name: "Cloud Crawl" });
    expect(box, "Standard: aus").not.toBeChecked();
    if (choose) await press(box);
    const go = screen.getAllByRole("button", { name: /^Start$|^Starten$/ })[0]!;
    await act(async () => { fireEvent.submit(go.closest("form")!); });
  }

  // spec: CLOUD-018
  // acceptance: independent
  it.each([
    ["de", "Der Crawl läuft auf diesem Rechner; er muss bis zum Ende eingeschaltet bleiben.", "Die Crawl-Datei wird größer."],
    ["en", "The crawl runs on this computer; keep it switched on until the crawl is finished.", "The crawl file will be larger."],
  ] as const)("Startdialog: Sätze der Spec, Abweichungen, keine Ortswahl; gestartet wird erst auf Klick (%s)", async (lang, here, larger) => {
    await start(lang);
    const box = await screen.findByRole("dialog");
    await waitFor(() => expect(box.querySelectorAll("[data-setting]")).toHaveLength(2));
    expect(box.textContent).toContain(here);
    expect(box.textContent).toContain(larger);
    expect(box.textContent).not.toMatch(/In der Cloud|In the cloud|Auf diesem Rechner \/|extraction\.|retries/);
    expect(within(box).queryAllByRole("radio")).toEqual([]);
    expect(calls("crawl.start")).toEqual([]);
    await press(within(box).getByRole("button", { name: GO }));
    await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
    expect(calls("crawl.start")[0]!.args).toMatchObject({ source: { kind: "spider", url: "https://example.org/" }, scope: "domain", cloudCrawl: true });
    expect(calls("evnxt.send")).toEqual([]);
    // Die Wahl gilt für diesen einen Crawl; Einstellungen und Profile bleiben unberührt.
    expect(core.calls.filter((c) => /^(config\.set|profile\.|settings\.set)/.test(c.cmd))).toEqual([]);
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "Cloud Crawl" })).not.toBeChecked());
  });

  // spec: CLOUD-018
  // acceptance: independent
  it("ohne die Wahl startet der Crawl wie bisher", async () => {
    await start("de", false);
    await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
    expect((calls("crawl.start")[0]!.args as { cloudCrawl?: boolean }).cloudCrawl ?? false).toBe(false);
    expect(calls("evnxt.cloudCrawlPreview")).toEqual([]);
  });

  // spec: CLOUD-018
  // spec: UI-003
  // acceptance: independent
  it("warnt vor dem Ersetzen eines offenen Crawls und vor nicht beachteter robots.txt", async () => {
    core.handlers.set("evnxt.cloudCrawlPreview", () => ({ changes: [], robotsNotRespected: true, startUrl: null, scope: "domain" }));
    useSession.setState({ crawl: session("completed", "alt") });
    await start();
    const box = await screen.findByRole("dialog");
    await waitFor(() => expect(box.textContent).toMatch(/robots\.txt/));
    expect(box.textContent).toMatch(/Ansicht|ersetz|geschlossen/i);
    expect(calls("crawl.start")).toEqual([]);
    await press(within(box).getByRole("button", { name: "Abbrechen" }));
    expect(calls("crawl.start")).toEqual([]);
    expect(calls("crawl.clear")).toEqual([]);
  });

  // spec: CLOUD-018
  // acceptance: independent
  it("die Auswahl gibt es nur im Modus Spider", async () => {
    status = connected();
    render(<><Header /><EvnxtHost /></>);
    await screen.findByRole("checkbox", { name: "Cloud Crawl" });
    for (const mode of ["list", "apis"] as const) {
      await act(async () => { useHeader.setState({ mode }); });
      expect(screen.queryByRole("checkbox", { name: "Cloud Crawl" })).toBeNull();
    }
  });

  // spec: CLOUD-018
  // acceptance: independent
  it("nach dem Ende bietet die App das Senden an und sendet nie von selbst", async () => {
    await start();
    const box = await screen.findByRole("dialog");
    await waitFor(() => expect(within(box).getByRole("button", { name: GO })).toBeEnabled());
    await press(within(box).getByRole("button", { name: GO }));
    await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
    await act(async () => { useSession.setState({ crawl: session("running", "neu") }); });
    expect(screen.queryByRole("button", { name: ACTION.de })).toBeNull();
    await act(async () => { useSession.setState({ crawl: session("completed", "neu") }); });
    const offer = await screen.findByRole("button", { name: ACTION.de });
    expect(calls("evnxt.send")).toEqual([]);
    await press(offer);
    await waitFor(() => expect(calls("evnxt.prepare")[0]!.args).toEqual({ crawlId: "neu" }));
    expect(calls("evnxt.send")).toEqual([]);
  });

  // spec: CLOUD-018
  // acceptance: independent
  it("„Als Cloud Crawl neu starten…“ öffnet den Startdialog mit dem alten Crawl", async () => {
    status = connected();
    preview = { ...preview, notSendable: "sourceNotStored", offersRestart: true };
    render(<Header />);
    const box = await openDialog();
    await press(button(box, "Als Cloud Crawl neu starten…"));
    await waitFor(() => expect(calls("evnxt.cloudCrawlPreview")[0]!.args).toEqual({ configFromCrawl: CRAWL }));
    const dialog = await waitFor(() => { const d = screen.getAllByRole("dialog").at(-1)!; expect(d.textContent).toContain("https://example.org/alt"); return d; });
    expect(calls("crawl.start")).toEqual([]);
    await press(within(dialog).getByRole("button", { name: GO }));
    await waitFor(() => expect(calls("crawl.start")).toHaveLength(1));
    expect(calls("crawl.start")[0]!.args).toMatchObject({ source: { kind: "spider", url: "https://example.org/alt" }, cloudCrawl: true, configFromCrawl: CRAWL });
  });

  // spec: CLOUD-018
  // acceptance: independent
  it("der Name ist überall „Cloud Crawl“, ohne Bindestrich", () => {
    const files = import.meta.glob<string>("/src/**/i18n/*.ftl", { query: "?raw", import: "default", eager: true });
    const wrong = Object.entries(files).flatMap(([path, text]) => text.split("\n").filter((l) => /=/.test(l) && !l.startsWith("#") && (/cloud-crawls?\b/i.test(l.slice(l.indexOf("="))) || /[Cc]loud crawl/.test(l.slice(l.indexOf("="))))).map((l) => `${path}: ${l}`));
    expect(wrong).toEqual([]);
  });
});

describe("Aufgaben (CLOUD-015)", () => {
  const task = (more: Partial<TaskDef> = {}, url = "https://example.org/") => ({
    ...newTask(), id: "t1", name: "Nacht", crawl: { source: { kind: "spider", url }, profile: null, authProfile: null, overrides: null }, ...more,
  }) as TaskDef;
  async function open(def: TaskDef, lang: Lang = "de") {
    await setLanguage(lang);
    status = status.account ? status : connected();
    render(<><EvnxtHost /><TaskEditorHost task={def} /></>);
    await openLocalFiles();
    return screen.findByTestId("evnxt-task");
  }

  // spec: CLOUD-015
  // spec: CLOUD-017
  // acceptance: independent
  it("Senden ist aus; eingeschaltet nennt der Abschnitt Empfänger, passende Website und fehlende Einwilligung", async () => {
    status = connected({ websites: [website("35", "example.org"), website("36", "shop.example.org"), website("39", "zu.test", { uploadsAllowed: false })] });
    granted = false;
    const box = await open(task({}, "https://www.shop.example.org/start"));
    const on = within(box).getAllByRole("checkbox")[0]!;
    expect(on).not.toBeChecked();
    await press(on);
    expect(box.textContent).toContain("Empfänger: evnxt, Konto Muster GmbH");
    expect(within(box).getByRole("combobox")).toHaveValue("36");
    expect(within(box).getByRole("option", { name: /zu\.test/ })).toBeDisabled();
    expect(box.textContent).toMatch(/noch nicht zugestimmt/);
    expect(within(box).getAllByRole("checkbox")[1], "Bestätigung nie vorab gesetzt").not.toBeChecked();
    await press(within(box).getByRole("button", { name: /zustimmen/i }));
    const flow = await waitFor(() => { const d = screen.getAllByRole("dialog").at(-1)!; expect(d.querySelectorAll("[data-kind]")).toHaveLength(KINDS.length); return d; });
    await press(button(flow, "Zustimmen"));
    await waitFor(() => expect(calls("evnxt.consentGrant")).toHaveLength(1));
  });

  // spec: CLOUD-015
  // acceptance: independent
  it.each(["de", "en"] as const)("passt die Start-URL nicht zur Website, verspricht der Dialog kein Senden über eine Weiterleitung (%s)", async (lang) => {
    // Nachtrag 22.12.2026, Punkt 1: Vor einem neuen Crawl zählt nur der Host der Start-URL; sonst endet der Aufruf mit 2,
    // „auch wenn die Start-URL dorthin weiterleiten würde“. Eine Aufgabe ist immer ein neuer Crawl.
    const box = await open(task({ evnxt: { website: "35", acceptPublishWarning: false } }, "https://andere.test/"), lang);
    await waitFor(() => expect(box.textContent).toMatch(/example\.org/));
    expect(box.textContent, "der Hinweis steht da").toMatch(lang === "de" ? /passt nicht/ : /does not match|doesn.t match/);
    expect(box.textContent).not.toMatch(/weiterleitet|redirects?/);
  });

  // spec: CLOUD-015
  // acceptance: independent
  it("eine Aufgabe mit Liste kann nicht senden und sagt warum", async () => {
    const def = task();
    def.crawl.source = { kind: "list", path: "/liste.txt" };
    const box = await open(def);
    expect(within(box).getAllByRole("checkbox")[0]).toBeDisabled();
    expect(box.textContent).toMatch(/Liste/);
  });
});
