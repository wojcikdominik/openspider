// CRAWL-146, Nachtrag 11.12.2026 (Fix-Paket 1.1.1): Anzeige der Drosselung in der Statusleiste statt eines Dialogs.
// Die Meldungen kommen aus der Fixture `crawl146-throttle.json` (so, wie os-app sie in den Tick legt), der laufende Crawl
// aus `tick-running.json`.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Statusbar, throttledHosts } from "./Statusbar";
import { Notifications } from "../notifications/Notifications";
import { setupHeader, tick } from "../header/fixtures/setup";
import { useSession } from "../../state/session";
import { setLanguage } from "../../i18n";
import type { Notice } from "../../ipc/gen/Notice";
import fixture from "./fixtures/crawl146-throttle.json";

const n = fixture as unknown as Record<"throttledSite" | "clearedSite" | "throttledShop" | "clearedShop" | "crawlDelay", Notice>;

beforeEach(async () => { setupHeader(); await setLanguage("en"); vi.useFakeTimers(); });
afterEach(() => { cleanup(); vi.useRealTimers(); });

let seq = 0;
/** Ein Tick des laufenden Crawls mit den Meldungen; danach ist die Statusleiste neu gezeichnet. */
function send(notices: Notice[], phase: "running" | "paused" = "running") {
  act(() => {
    useSession.getState().applyTick({ ...tick, seq: ++seq, crawl: { ...tick.crawl!, phase }, notices: notices.map(x => structuredClone(x)) });
    vi.advanceTimersByTime(1000);
  });
}
function mount() {
  seq = tick.seq;
  return render(<><Statusbar /><Notifications /></>);
}
const hint = () => screen.queryByTestId("status-throttled");
/** Beschreibung des Hinweises für Hilfstechnik (aria-describedby). */
function description(): string {
  const ids = hint()!.getAttribute("aria-describedby") ?? "";
  return ids.split(/\s+/).map(id => document.getElementById(id)?.textContent ?? "").join(" ");
}
const sentence = /The servers? rejected requests or asked for a pause \(status code 429 or 503\), so OpenSpider waits between requests to (this host|these hosts) and speeds up again by itself as soon as the hosts? respond/;

// spec: CRAWL-146
// spec: CRAWL-097
// spec: UI-013
it("429 ohne Retry-After: „Throttled“ in der Statusleiste, Tooltip mit Host und erklärendem Satz, kein Dialog", () => {
  mount();
  send([n.throttledSite]);
  expect(hint()).toBeVisible();
  expect(hint()).toHaveTextContent("Throttled");
  expect(description()).toMatch(sentence);
  expect(description()).toContain("site.test");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(/crawl-throttled|network-throttled/)).toBeNull();
  // Die Meldung ist verarbeitet; sie wartet nicht als Dialog in der Warteschlange.
  expect(useSession.getState().notices).toEqual([]);
});

// spec: CRAWL-146
// spec: UI-013
it("der Tooltip ist per Tastatur erreichbar: Fokus öffnet ihn mit Host und Satz", () => {
  mount();
  send([n.throttledSite]);
  act(() => {
    fireEvent.keyDown(document.body, { key: "Tab" });
    hint()!.focus();
    vi.advanceTimersByTime(500);
  });
  expect(hint()).toHaveFocus();
  const tip = screen.getByRole("tooltip");
  expect(tip).toHaveTextContent(sentence);
  expect(tip).toHaveTextContent("Affected host: site.test");
});

// spec: CRAWL-146
it("Ende der Drosselung: crawl-throttle-cleared lässt den Hinweis verschwinden", () => {
  mount();
  send([n.throttledSite]);
  expect(hint()).toBeVisible();
  send([n.clearedSite]);
  expect(hint()).toBeNull();
  expect(screen.queryByText("Throttled")).toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
});

// spec: CRAWL-146
it("zwei gedrosselte Hosts: der Tooltip nennt beide; endet einer, bleibt der Hinweis für den anderen", () => {
  mount();
  send([n.throttledSite, n.throttledShop]);
  expect(description()).toContain("Affected hosts: shop.site.test, site.test");
  expect(description()).toMatch(/these hosts/);
  send([n.clearedSite]);
  expect(hint()).toBeVisible();
  expect(description()).toContain("Affected host: shop.site.test");
  expect(description()).not.toMatch(/(^|[^.\w])site\.test/);
  send([n.clearedShop]);
  expect(hint()).toBeNull();
});

// spec: CRAWL-146
// spec: UI-121
it("Deutsch: „Gedrosselt“ mit Host und erklärendem Satz", async () => {
  await act(async () => { await setLanguage("de"); });
  mount();
  send([n.throttledSite]);
  expect(hint()).toHaveTextContent("Gedrosselt");
  expect(description()).toContain("Der Server hat Anfragen abgewiesen oder um Wartezeit gebeten (Statuscode 429 oder 503); OpenSpider wartet deshalb zwischen den Anfragen an diesen Host und wird von selbst wieder schneller, sobald der Host normal antwortet.");
  expect(description()).toContain("Betroffener Host: site.test");
});

// spec: CRAWL-145
// spec: CRAWL-146
it("der Hinweis zum Crawl-delay bleibt unverändert neben der Drosselung", () => {
  mount();
  send([n.crawlDelay, n.throttledShop]);
  const delay = screen.getByText(/^Crawl-delay 2(?:\.0+)? s in robots\.txt – not applied/);
  expect(delay).toHaveAttribute("title", "site.test");
  expect(delay).not.toHaveAttribute("aria-describedby");
  expect(description()).not.toContain("Crawl-delay");
  expect(hint()).toBeVisible();
});

// spec: CRAWL-146
// spec: CRAWL-129
it("Pause beendet die Drosselung der Hosts; die Speicher-Drosselung bleibt", () => {
  mount();
  send([n.throttledSite, { level: "info", code: "memory-throttled", args: {} }]);
  expect(hint()).toBeVisible();
  send([], "paused");
  expect(hint()).toBeNull();
  expect(screen.getByText("Throttled")).toBeVisible();
  expect(useSession.getState().throttled).toEqual({ memory: true });
});

// spec: CRAWL-146
it("die Speicher-Drosselung zählt nicht als Host", () => {
  expect(throttledHosts({ memory: true, "site.test": true, "a.site.test": true })).toEqual(["a.site.test", "site.test"]);
});
