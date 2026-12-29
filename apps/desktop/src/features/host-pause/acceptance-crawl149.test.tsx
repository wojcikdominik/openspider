// Unabhängige Abnahme CRAWL-149, Ausgabe in der Oberfläche: Hinweis und Zustand der Statusleiste, Banner mit Schaltflächen, Menü bei
// mehreren Hosts, Crawl-Verwaltung. Quelle: 01-crawl.md, CRAWL-149 mit Klarstellungen vom 29.12.2026.
// acceptance: independent
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setLanguage } from "../../i18n";
import { createClient, setClient } from "../../ipc/client";
import { createEventBus } from "../../ipc/events";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { PausedHostDto } from "../../ipc/gen/PausedHostDto";
import type { MockCore } from "../../ipc/transport/mock";
import { attachSession, useSession } from "../../state/session";
import { CrawlsHost } from "../crawls/CrawlsHost";
import { fixtureRows, managementFixture } from "../crawls/fixtures/core";
import { useCrawlsDialog } from "../crawls/model";
import { setupHeader, tick } from "../header/fixtures/setup";
import { Statusbar } from "../statusbar/Statusbar";
import { HostPauseBar } from ".";

const plain = (text: string | null | undefined) => (text ?? "").replace(/[\u2066-\u2069]/g, "");
const host = (name: string, more: Partial<PausedHostDto> = {}): PausedHostDto => ({ host: name, sinceS: 65, nextCheckS: 30, checking: false, waiting: 21, ...more });

let core: MockCore;
let seq = 0;
beforeEach(() => {
  core = setupHeader();
  core.handlers.set("crawl.hostAction", () => undefined);
  seq = tick.seq - 1;
});
afterEach(async () => {
  cleanup();
  useSession.setState({ crawl: null });
  await setLanguage("en");
});

async function mount(language: "de" | "en") {
  await setLanguage(language);
  attachSession(createEventBus());
  render(<><Statusbar /><HostPauseBar /></>);
}
/** Ein Tick des Kerns mit diesen pausierten Hosts. */
function send(hosts: PausedHostDto[] | undefined, crawl: Partial<CrawlStatus> = {}) {
  act(() => {
    useSession.getState().applyTick({ ...tick, seq: ++seq, notices: [], crawl: { ...tick.crawl!, phase: "running", pausedHosts: hosts, ...crawl } });
    if (vi.isFakeTimers()) vi.advanceTimersByTime(1000);
  });
}
const bar = () => plain(screen.getByTestId("crawl-status").textContent);
const button = (name: string) => screen.getByRole("button", { name });
const actions = () => core.calls.filter((c) => c.cmd === "crawl.hostAction").map((c) => c.args);

describe("Statusleiste", () => {
  // Die Statusleiste erneuert sich höchstens einmal je Sekunde.
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });

  // spec: CRAWL-149
  // spec: UI-013
  // acceptance: independent
  it("nennt Host, Dauer und nächste Prüfung im Wortlaut der Spec", async () => {
    await mount("de");
    send(undefined);
    expect(bar()).not.toMatch(/pausiert/i);
    send([host("down.site.test")]);
    expect(bar()).toContain("Host pausiert: down.site.test antwortet nicht (seit 01:05, nächste Prüfung in 30 s)");
    expect(screen.getByTestId("crawl-phase").textContent).toBe("Läuft");
    send([host("down.site.test", { sinceS: 754, nextCheckS: 7 })]);
    expect(bar()).toContain("(seit 12:34, nächste Prüfung in 7 s)");
    send(undefined);
    expect(bar()).not.toMatch(/pausiert/i);
  });

  // spec: CRAWL-149
  // acceptance: independent
  it("verspricht ohne automatische Wiederaufnahme keine Prüfung", async () => {
    await mount("de");
    send([host("down.site.test", { nextCheckS: null })]);
    expect(bar()).toContain("Host pausiert: down.site.test antwortet nicht");
    expect(bar()).not.toMatch(/Prüfung in|null|NaN/);
  });

  // spec: CRAWL-149
  // acceptance: independent
  it("fasst mehrere Hosts zusammen und listet sie im Tooltip", async () => {
    await mount("de");
    send([host("eins.test"), host("zwei.test", { sinceS: 90 }), host("drei.test")]);
    const note = screen.getByText("3 Hosts pausiert");
    act(() => { fireEvent.keyDown(document.body, { key: "Tab" }); note.focus(); vi.advanceTimersByTime(2000); });
    const tooltip = screen.getByRole("tooltip");
    for (const name of ["eins.test", "zwei.test", "drei.test"]) expect(plain(tooltip.textContent)).toContain(name);
  });

  // spec: CRAWL-149
  // acceptance: independent
  it.each([["de", "Pausiert – keine Antwort"], ["en", "Paused – no response"]] as const)("zeigt die Crawl-Pause als eigenen Zustand (%s)", async (language, text) => {
    await mount(language);
    send([host("site.test")], { waitingForHosts: true });
    expect(screen.getByTestId("crawl-phase").textContent).toBe(text);
    send(undefined);
    expect(screen.getByTestId("crawl-phase").textContent).not.toBe(text);
  });
});

describe("Banner über der Tabelle", () => {
  // spec: CRAWL-149
  // acceptance: independent
  it.each([["de", ["Jetzt prüfen", "Fortsetzen", "Host aufgeben"]], ["en", ["Check Now", "Resume", "Give Up on Host"]]] as const)("bietet bei einem Host die drei Schaltflächen (%s)", async (language, names) => {
    await mount(language);
    send(undefined);
    for (const name of names) expect(screen.queryByRole("button", { name })).toBeNull();
    send([host("down.site.test")]);
    for (const name of names) fireEvent.click(button(name));
    await waitFor(() => expect(actions()).toEqual(["check", "resume", "giveUp"].map((action) => ({ host: "down.site.test", action }))));
    if (language === "en") expect(plain(document.body.textContent)).not.toMatch(/antwortet|wartet|pausiert/);
  });

  // spec: CRAWL-149
  // acceptance: independent
  it("führt bei mehreren Hosts jede Aktion je Host im Menü", async () => {
    await mount("de");
    send([host("eins.test"), host("zwei.test")]);
    expect(screen.queryByRole("button", { name: "Host aufgeben" })).toBeNull();
    const open = async () => {
      fireEvent.click(button("Pausierte Hosts"));
      return (await screen.findAllByRole("menuitem")).map((i) => ({ item: i, text: plain(i.textContent) }));
    };
    const entries = await open();
    for (const name of ["eins.test", "zwei.test"])
      for (const action of ["Jetzt prüfen", "Fortsetzen", "Host aufgeben"])
        expect(entries.filter((e) => e.text.includes(name) && e.text.includes(action))).toHaveLength(1);
    fireEvent.click(entries.find((e) => e.text.includes("zwei.test") && e.text.includes("Host aufgeben"))!.item);
    await waitFor(() => expect(actions()).toEqual([{ host: "zwei.test", action: "giveUp" }]));
  });

  // spec: CRAWL-149
  // acceptance: independent
  it("meldet eine abgelehnte Aktion", async () => {
    core.handlers.set("crawl.hostAction", () => { throw { code: "InvalidInput", messageKey: "err-crawl-not-running", args: {}, retryable: false }; });
    await mount("de");
    send([host("down.site.test")]);
    fireEvent.click(button("Host aufgeben"));
    expect(await screen.findByText("Der Crawl läuft nicht mehr.")).toBeInTheDocument();
  });
});

describe("Crawl-Verwaltung", () => {
  // spec: CRAWL-149
  // spec: OUT-286
  // acceptance: independent
  it.each([["de", "Pausiert – keine Antwort", "wartet auf Fortsetzen"], ["en", "Paused – no response", "waiting to resume"]] as const)("zeigt einen fremden Crawl, der nur auf Hosts wartet, als „keine Antwort“ (%s)", async (language, text, not) => {
    const fixture = managementFixture();
    fixture.core.handlers.set("crawls.control", () => undefined);
    setClient(createClient(fixture.core.transport("main")));
    await setLanguage(language);
    const first = fixtureRows[0]!;
    // Feldname wie im Status des eigenen Crawls (`CrawlStatus.waitingForHosts`); die Verwaltung kennt ihn noch nicht.
    const waiting: Pick<CrawlStatus, "waitingForHosts"> = { waitingForHosts: true };
    const crawl: CrawlListing["crawl"] = { ...first.crawl, ...waiting, phase: "paused", owner: { kind: "cli", pid: 4711, live: true, controllable: false, reachable: true, waiting: false } };
    fixture.setRows([{ ...first, locked: false, canResume: false, crawl }, ...fixtureRows.slice(1)]);
    useCrawlsDialog.setState({ open: true });
    render(<CrawlsHost desktop={fixture.desktop} />);
    const box = await screen.findByRole("checkbox", { name: /Alpha/ });
    const row = plain(box.closest("tr")!.textContent);
    expect(row).toContain(text);
    expect(row).not.toContain(not);
    // „Pausieren“ und „Fortsetzen“ gehen beide an den Besitzerprozess.
    fireEvent.click(box);
    for (const [name, request] of [[language === "de" ? "Pausieren" : "Pause", "pause"], [language === "de" ? "Fortsetzen" : "Resume", "resume"]] as const) {
      expect(button(name)).toBeEnabled();
      fireEvent.click(button(name));
      await waitFor(() => expect(fixture.core.calls.filter((c) => c.cmd === "crawls.control").map((c) => c.args)).toContainEqual({ id: first.crawl.crawlId, request }));
    }
    act(() => useCrawlsDialog.setState({ open: false }));
    setClient(null);
  });
});
