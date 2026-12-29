// acceptance: independent
// Unabhängige Abnahme CRAWL-148: Die Statusleiste nennt je verworfenem Sitemap-Eintrag „relative Sitemap-Angabe ohne
// Start-URL: <Eintrag>“; Einträge mit fremdem Schema und unlesbare Zeilen werden ebenso genannt. Meldungen kommen über den Tick.
import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { setLanguage } from "../../i18n";
import { createEventBus } from "../../ipc/events";
import type { Notice } from "../../ipc/gen/Notice";
import { attachSession, useSession } from "../../state/session";
import { setupHeader, tick } from "../header/fixtures/setup";
import { Notifications } from "../notifications/Notifications";
import { Statusbar } from "./Statusbar";

let seq = 0;
beforeEach(async () => { setupHeader(); useSession.setState({ rejectedSitemaps: [] }); seq = tick.seq - 1; await setLanguage("de"); vi.useFakeTimers(); });
afterEach(() => { cleanup(); vi.useRealTimers(); });

const rejected = (entry: string, relative: boolean): Notice => ({ level: "warning", code: "crawl-sitemap-rejected", args: { entry, relative } });
function send(notices: Notice[]) {
  act(() => {
    useSession.getState().applyTick({ ...tick, seq: ++seq, notices });
    vi.advanceTimersByTime(1000);
  });
}
function mount() {
  attachSession(createEventBus());
  render(<><Notifications /><Statusbar /></>);
  send([]);
}
const bar = () => screen.getByTestId("crawl-status").textContent ?? "";

// spec: CRAWL-148
it("nennt jeden relativen Eintrag mit dem Wortlaut der Spec, ohne Dialog, auch in späteren Ticks", () => {
  mount();
  expect(bar()).not.toContain("Sitemap-Angabe");
  send([rejected("/sitemap.xml", true), rejected("sitemaps/news.xml", true)]);
  send([]);
  for (const entry of ["/sitemap.xml", "sitemaps/news.xml"]) expect(bar()).toContain(`relative Sitemap-Angabe ohne Start-URL: ${entry}`);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByRole("alertdialog")).toBeNull();
});

// spec: CRAWL-148
it("nennt auch Einträge mit fremdem Schema und unlesbare Zeilen", () => {
  mount();
  send([rejected("ftp://site.test/s.xml", false), rejected("http://[kaputt", false)]);
  for (const entry of ["ftp://site.test/s.xml", "http://[kaputt"]) expect(bar()).toContain(entry);
});

// spec: CRAWL-148
it("nimmt die Hinweise eines Crawls nicht in den nächsten mit", () => {
  mount();
  send([rejected("/sitemap.xml", true)]);
  expect(bar()).toContain("/sitemap.xml");
  act(() => {
    useSession.getState().applyTick({ ...tick, seq: ++seq, notices: [], crawl: { ...tick.crawl!, crawlId: "naechster-crawl" } });
    vi.advanceTimersByTime(1000);
  });
  expect(bar()).not.toContain("/sitemap.xml");
});

// spec: CRAWL-148
it("zeigt den Hinweis auf Englisch ohne deutsche Reste", async () => {
  await act(async () => { await setLanguage("en"); });
  mount();
  send([rejected("/sitemap.xml", true)]);
  expect(bar()).toMatch(/relative sitemap/i);
  expect(bar()).toContain("/sitemap.xml");
  expect(bar()).not.toMatch(/Angabe/);
});
