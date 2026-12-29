// CRAWL-149: Statusleiste, Zustand und Banner bei nicht antwortenden Hosts.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Statusbar } from "../statusbar/Statusbar";
import { setupHeader, tick } from "../header/fixtures/setup";
import { useSession } from "../../state/session";
import { setLanguage } from "../../i18n";
import { crawl } from "../../ipc/crawl";
import type { CrawlStatus } from "../../ipc/gen/CrawlStatus";
import type { PausedHostDto } from "../../ipc/gen/PausedHostDto";
import { HostPauseBar } from ".";

const DOWN: PausedHostDto = { host: "down.site.test", sinceS: 65, nextCheckS: 30, checking: false, waiting: 9 };
let step = 0;

beforeEach(async () => { setupHeader(); await setLanguage("de"); vi.useFakeTimers(); });
afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); });

function show(patch: Partial<CrawlStatus>) {
  act(() => {
    useSession.getState().applyTick({ ...tick, seq: tick.seq + ++step, crawl: { ...tick.crawl!, phase: "running", endReason: null, ...patch }, notices: [] });
    vi.advanceTimersByTime(1000);
  });
}
const status = () => screen.queryByTestId("status-host-paused");

// spec: CRAWL-149
// spec: UI-013
it("nennt Host, Dauer und nächste Prüfung und verschwindet nach der Pause", () => {
  render(<Statusbar />);
  show({ pausedHosts: [DOWN] });
  expect(status()).toHaveTextContent("Host pausiert: down.site.test antwortet nicht (seit 01:05, nächste Prüfung in 30 s)");
  expect(screen.getByTestId("crawl-phase")).toHaveTextContent("Läuft");
  show({ pausedHosts: [{ ...DOWN, nextCheckS: null }] });
  expect(status()).toHaveTextContent("keine automatische Prüfung");
  show({ pausedHosts: null });
  expect(status()).toBeNull();
});

// spec: CRAWL-149
it("zählt mehrere Hosts, nennt sie im Hinweis und zeigt die Crawl-Pause als Zustand", () => {
  render(<Statusbar />);
  show({ pausedHosts: [DOWN, { ...DOWN, host: "zwei.test" }], waitingForHosts: true });
  expect(status()).toHaveTextContent("2 Hosts pausiert");
  expect(status()).toHaveAccessibleDescription(/down\.site\.test.*zwei\.test/);
  expect(screen.getByTestId("crawl-phase")).toHaveTextContent("Pausiert – keine Antwort");
});

// spec: CRAWL-149
it("bietet bei einem Host drei Schaltflächen", () => {
  const send = vi.spyOn(crawl, "hostAction").mockResolvedValue(undefined);
  render(<HostPauseBar />);
  expect(screen.queryByTestId("host-pause-bar")).toBeNull();
  show({ pausedHosts: [DOWN] });
  expect(screen.getByTestId("host-pause-bar")).toHaveTextContent("9 URLs warten");
  for (const name of ["Jetzt prüfen", "Fortsetzen", "Host aufgeben"]) fireEvent.click(screen.getByRole("button", { name }));
  expect(send.mock.calls.map(([a]) => a)).toEqual(["check", "resume", "giveUp"].map((action) => ({ host: "down.site.test", action })));
});

// spec: CRAWL-149
it("führt bei mehreren Hosts jeden im Menü", async () => {
  const send = vi.spyOn(crawl, "hostAction").mockResolvedValue(undefined);
  render(<HostPauseBar />);
  show({ pausedHosts: [DOWN, { ...DOWN, host: "zwei.test" }] });
  fireEvent.click(screen.getByRole("button", { name: "Pausierte Hosts" }));
  expect(screen.getAllByRole("menuitem")).toHaveLength(6);
  fireEvent.click(screen.getByRole("menuitem", { name: "Host aufgeben: zwei.test" }));
  expect(send).toHaveBeenCalledWith({ host: "zwei.test", action: "giveUp" });
});
