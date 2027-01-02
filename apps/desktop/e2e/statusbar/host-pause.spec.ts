// Host-Pause bei Nichtantwort (CRAWL-149): Statusleiste und Banner über der Tabelle gegen den Vertrags-Transport. Erkennung
// und Prüfabrufe prüft `crates/os-engine/tests/host_pause.rs` in simulierter Zeit.
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import tick from "../../src/features/header/fixtures/tick-running.json" with { type: "json" };

const DOWN = { host: "down.site.test", sinceS: 65, nextCheckS: 30, checking: false, waiting: 9 };

// spec: CRAWL-149
// spec: UI-013
test("shows a paused host and sends the chosen action", async ({ page }) => {
  await page.goto("/?transport=mock");
  await expect(page.getByLabel("Start URL")).toBeVisible();
  let seq = tick.seq;
  const show = (hosts: unknown[] | null, waiting: boolean) => page.evaluate((next) => {
    const core = window.__osMock!;
    core.handlers.set("crawl.hostAction", () => undefined);
    core.emit("main", { kind: "tick", tick: next } as never);
  }, { ...tick, seq: ++seq, crawl: { ...tick.crawl, pausedHosts: hosts, waitingForHosts: waiting } });
  const status = page.getByTestId("status-host-paused");
  const bar = page.getByTestId("host-pause-bar");

  await show([DOWN], false);
  await expect(status).toHaveText("Host paused: down.site.test is not responding (for 01:05, next check in 30 s)");
  await expect(bar).toContainText("9 URLs are waiting.");
  const { violations } = await new AxeBuilder({ page }).include("[data-testid=host-pause-bar]").analyze();
  expect(violations).toEqual([]);
  await bar.getByRole("button", { name: "Check Now" }).click();

  await show([DOWN, { ...DOWN, host: "two.test" }], true);
  await expect(status).toHaveText("2 hosts paused");
  await expect(page.getByTestId("crawl-phase")).toHaveText("Paused – no response");
  await status.hover();
  await expect(page.getByRole("tooltip")).toContainText("two.test");
  await bar.getByRole("button", { name: "Paused hosts" }).click();
  await page.getByRole("menuitem", { name: "Give up on host: two.test" }).click();
  const calls = await page.evaluate(() => window.__osMock!.calls.filter((c) => c.cmd === "crawl.hostAction").map((c) => c.args));
  expect(calls).toEqual([{ host: DOWN.host, action: "check" }, { host: "two.test", action: "giveUp" }]);

  await show(null, false);
  await expect(bar).toHaveCount(0);
  await expect(status).toHaveCount(0);
});
