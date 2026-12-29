// CRAWL-148: verworfene Sitemap-Angaben stehen je Eintrag in der Statusleiste, nicht in einem Dialog.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import { Statusbar } from "./Statusbar";
import { Notifications } from "../notifications/Notifications";
import { setupHeader, tick } from "../header/fixtures/setup";
import { useSession } from "../../state/session";
import { setLanguage } from "../../i18n";
import type { Notice } from "../../ipc/gen/Notice";

beforeEach(async () => { setupHeader(); await setLanguage("de"); vi.useFakeTimers(); });
afterEach(() => { cleanup(); vi.useRealTimers(); });

const rejected = (entry: string, relative: boolean): Notice => ({ level: "warning", code: "crawl-sitemap-rejected", args: { entry, relative } });
const texts = () => screen.queryAllByTestId("status-sitemap-rejected").map(e => e.textContent);

// spec: CRAWL-148
// spec: UI-013
it("nennt jeden verworfenen Eintrag bis zum nächsten Crawl", () => {
  render(<><Statusbar /><Notifications /></>);
  const send = (step: number, notices: Notice[], crawlId = tick.crawl!.crawlId) => act(() => {
    useSession.getState().applyTick({ ...tick, seq: tick.seq + step, crawl: { ...tick.crawl!, crawlId }, notices });
    vi.advanceTimersByTime(1000);
  });
  send(1, [rejected("/sitemap.xml", true), rejected("ftp://site.test/x.xml", false)]);
  const both = ["relative Sitemap-Angabe ohne Start-URL: /sitemap.xml", "ungültige Sitemap-Angabe: ftp://site.test/x.xml"];
  expect(texts()).toEqual(both);
  expect(screen.queryByRole("dialog")).toBeNull();
  send(2, []);
  expect(texts()).toEqual(both);
  send(3, [], "ein-anderer-crawl");
  expect(texts()).toEqual([]);
});
