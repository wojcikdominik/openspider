// CRAWL-130 (Nachtrag 28.12.2026): Sind alle Abrufe fertig, sagt die Anzeige nach 1 s „Crawl wird abgeschlossen“; „Pause“ und
// „Stopp“ sind gesperrt. Die Sekunde läuft in simulierter Zeit.
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { Statusbar } from "./Statusbar";
import { Header } from "../header/Header";
import { setupHeader, tick } from "../header/fixtures/setup";
import { registerEndBarrier, useSession } from "../../state/session";
import { setLanguage } from "../../i18n";
import { runAction } from "../../ui/actions";

let core: ReturnType<typeof setupHeader>;
let seq = 0;
beforeEach(async () => {
  core = setupHeader(); seq = 0;
  core.handlers.set("crawl.stop", () => undefined);
  useSession.setState({ finishingShown: false });
  await setLanguage("de");
  vi.useFakeTimers();
});
afterEach(() => { cleanup(); vi.useRealTimers(); });

const publish = (patch: Partial<NonNullable<typeof tick.crawl>> = {}) =>
  act(() => { useSession.getState().applyTick({ ...tick, seq: ++seq, crawl: { ...tick.crawl!, ...patch } }); });
const pass = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });
const bar = () => screen.getByTestId("crawl-phase");
const card = () => within(screen.getByRole("region", { name: /Crawl-Fortschritt|Crawl progress/ }));
const show = () => render(<><Header /><Statusbar /></>);

// spec: CRAWL-130
// spec: UI-013
it("sagt erst nach 1 s „Crawl wird abgeschlossen“, in Statusleiste und Statuskarte, ohne Restzeit", async () => {
  show(); publish(); pass(250);
  expect(bar()).toHaveTextContent(/^Läuft$/);
  expect(screen.getByTestId("crawl-status")).toHaveTextContent("Restzeit: 0:20");

  publish({ finishing: true });
  pass(999);
  expect(bar()).toHaveTextContent(/^Läuft$/);
  expect(card().getByText("Läuft")).toBeVisible();
  // Weitere Ticks derselben Phase beginnen die Sekunde nicht neu; gezeichnet wird höchstens alle 250 ms (UI-013).
  publish({ finishing: true, elapsedS: 31 });
  pass(251);
  expect(bar()).toHaveTextContent(/^Crawl wird abgeschlossen$/);
  expect(card().getByText("Crawl wird abgeschlossen")).toBeVisible();
  expect(card().getByText("Restzeit: –")).toBeVisible();
  expect(within(screen.getByTestId("crawl-status")).getByText("Restzeit: –")).toBeVisible();

  await act(() => setLanguage("en"));
  expect(bar()).toHaveTextContent(/^Finishing crawl$/);
  publish({ phase: "completed", endReason: "queue_empty" }); pass(250);
  expect(bar()).toHaveTextContent(/^Completed$/);
});

// spec: CRAWL-130
it("flackert bei kleinen Crawls nicht und zählt für jeden Crawl neu", () => {
  show(); publish({ finishing: true }); pass(900);
  publish({ phase: "completed", endReason: "queue_empty" }); pass(250);
  expect(bar()).toHaveTextContent(/^Fertig$/);
  pass(2000);
  expect(bar()).toHaveTextContent(/^Fertig$/);

  publish({ crawlId: "zweiter", finishing: true }); pass(900);
  publish({ crawlId: "dritter", finishing: true }); pass(900);
  expect(bar()).toHaveTextContent(/^Läuft$/);
  pass(350);
  expect(bar()).toHaveTextContent(/^Crawl wird abgeschlossen$/);
});

// spec: CRAWL-130
// spec: UI-018
it("behält den Text, bis der zurückgehaltene Endzustand erscheint", async () => {
  let release!: () => void;
  const off = registerEndBarrier(() => new Promise<void>((resolve) => { release = resolve; }));
  show(); publish({ finishing: true }); pass(1250);
  publish({ phase: "completed", endReason: "limit_reached" });
  await act(async () => { await vi.advanceTimersByTimeAsync(300); });
  expect(bar()).toHaveTextContent(/^Crawl wird abgeschlossen$/);
  await act(async () => { release(); await vi.advanceTimersByTimeAsync(300); });
  expect(bar()).toHaveTextContent("Fertig (Grenze erreicht)");
  expect(useSession.getState().finishingShown).toBe(false);
  off();
});

// spec: CRAWL-130
// spec: UI-003
it("sperrt „Pausieren“ und „Stoppen“ in dieser Phase und nennt am Knopf den Grund", () => {
  show(); publish();
  const pause = screen.getByRole("button", { name: "Pausieren" });
  const stop = screen.getByRole("button", { name: "Stoppen" });
  expect(pause).toBeEnabled();
  expect(stop).toBeEnabled();
  expect(pause.closest("[title]")).toBeNull();

  // Erst zusammen mit dem Text, damit die Knöpfe bei kleinen Crawls nicht flackern.
  publish({ finishing: true }); pass(999);
  expect(pause).toBeEnabled();
  expect(stop).toBeEnabled();
  pass(1);
  for (const button of [pause, stop]) {
    expect(button).toBeDisabled();
    expect(button.closest("[title]")).toHaveAttribute("title", expect.stringContaining("nichts mehr anzuhalten"));
    expect(button).toHaveAccessibleDescription(/nichts mehr anzuhalten/);
    fireEvent.click(button);
  }
  act(() => { runAction("crawl.pause"); });
  expect(core.calls.filter((c) => c.cmd === "crawl.pause" || c.cmd === "crawl.stop")).toHaveLength(0);
});
