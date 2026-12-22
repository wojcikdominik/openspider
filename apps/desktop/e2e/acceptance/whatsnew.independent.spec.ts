// Unabhängige Abnahme „Neuigkeiten nach einem Update“ (Testagent; Grundlage allein die Spec OUT-257 mit UI-126). Bericht, Tests
// und Fixtures des Bauers nicht gelesen.
// acceptance: independent
//
// Hauptfenster gegen die protokollgleiche Node-Bridge mit Mock-Kern. `app.info` meldet wie der Kern den ersten Start einer
// neueren Version, solange sie nicht als gestartet gespeichert ist. Notes sind die ausgelieferten `docs/release/notes/*.md`.
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import tickFixture from "../../src/ipc/__fixtures__/Tick.json" with { type: "json" };
import type { Tick } from "../../src/ipc/gen/Tick";
import { startFakeBridge, type FakeBridge } from "../support/fake-bridge";

let bridge: FakeBridge;
let foreign: string[];

test.beforeEach(async ({ page }) => {
  bridge = await startFakeBridge();
  bridge.core.settings.general.language = "en";
  bridge.core.handlers.set("update.status", () => "idle");
  foreign = [];
  page.on("request", request => {
    const url = new URL(request.url());
    if (/^(https?|wss?):$/.test(url.protocol) && !["localhost", "127.0.0.1"].includes(url.hostname)) foreign.push(request.url());
  });
});
test.afterEach(async () => { await bridge.stop(); });

/** Kern: laufende Version und Ergebnis des Starts (vorige Version, `null` = unbekannt, `undefined` = keine Ankündigung). */
function core(version: string, previous?: string | null, wait?: Promise<void>) {
  bridge.core.handlers.set("app.info", async () => {
    await wait;
    return {
      version, build: "test", platform: "macos", arch: "aarch64",
      paths: { settings: "/s", crawls: "/c", logs: "/l", cache: "/k", exports: "/e" },
      ...(previous !== undefined && bridge.core.settings.updates.lastStartedVersion !== version ? { whatsNew: { previous } } : {}),
    };
  });
}
async function open(page: Page) {
  await page.goto(`/?bridge=${encodeURIComponent(bridge.url)}`);
  await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true", { timeout: 30_000 });
}
/** Hilfe → „Neuigkeiten“: Menüeintrag prüfen und seine Aktion auslösen (das Menü selbst ist nativ). */
async function openFromMenu(page: Page, label: string) {
  const item = () => page.evaluate(() => {
    const found = window.__osMenu?.model.menus.find(m => m.id === "help")?.items.find(i => i.action === "help.whatsNew");
    return found ? { label: found.label, enabled: found.enabled } : null;
  });
  await expect.poll(item).toEqual({ label, enabled: true });
  await page.evaluate(async () => {
    const { runAction } = await import(/* @vite-ignore */ String("/src/ui/actions.ts"));
    runAction("help.whatsNew", { source: "menu" });
  });
}
const news = (page: Page) => page.getByRole("dialog", { name: /^(New|Neu) in OpenSpider / });
const versions = (page: Page) => news(page).getByRole("heading", { level: 3 });

// spec: OUT-257
// acceptance: independent
test("beta to beta: once after the update, not after OK and a restart", async ({ page }) => {
  core("1.0.0-beta.4", "1.0.0-beta.3");
  await open(page);
  await expect(page.getByRole("dialog", { name: "New in OpenSpider 1.0.0-beta.4", exact: true })).toBeVisible();
  await expect(versions(page)).toHaveText(["OpenSpider 1.0.0-beta.4"]);
  await news(page).getByRole("button", { name: "OK", exact: true }).click();
  await expect(news(page)).toHaveCount(0);
  await expect.poll(() => bridge.core.settings.updates.lastStartedVersion).toBe("1.0.0-beta.4");
  bridge.core.calls.length = 0;
  await open(page);
  await expect.poll(() => bridge.core.calls.some(c => c.cmd === "app.info")).toBe(true);
  await page.waitForTimeout(1_000);
  await expect(news(page)).toHaveCount(0);
});

for (const [from, to, shown] of [
  ["1.0.0-beta.2", "1.0.0-beta.4", ["1.0.0-beta.4", "1.0.0-beta.3"]],
  ["1.0.0-beta.4", "1.0.0", ["1.0.0", "1.0.0-rc.1"]],
  // 1.0.2 hat keine Notes
  ["1.0.0-rc.1", "1.0.4", ["1.0.4", "1.0.3", "1.0.1", "1.0.0"]],
] as const) {
  // spec: OUT-257
  // acceptance: independent
  test(`skipped versions ${from} → ${to}: newest first, scrollable to the last one`, async ({ page }) => {
    await page.setViewportSize({ width: 1024, height: 640 });
    core(to, from);
    await open(page);
    await expect(versions(page)).toHaveText(shown.map(v => `OpenSpider ${v}`));
    // Der Inhalt ist länger als das Fenster: OK bleibt sichtbar, die letzte Version ist durch Scrollen erreichbar.
    const ok = news(page).getByRole("button", { name: "OK", exact: true });
    await expect(ok).toBeInViewport({ ratio: 1 });
    await versions(page).last().scrollIntoViewIfNeeded();
    await expect(versions(page).last()).toBeInViewport();
    await expect(ok).toBeInViewport({ ratio: 1 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true);
  });
}

const EN = "clear messages when the start URL cannot be";
const DE = "klare Meldungen bei nicht erreichbare";
for (const [lang, own, other, title] of [["de", DE, EN, "Neu in"], ["en", EN, DE, "New in"], ["es", EN, DE, "New in"], ["fr", EN, DE, "New in"], ["it", EN, DE, "New in"]] as const) {
  // spec: OUT-257
  // acceptance: independent
  test(`language ${lang}: ${own === DE ? "German" : "English"} part`, async ({ page }) => {
    bridge.core.settings.general.language = lang as typeof bridge.core.settings.general.language;
    core("1.0.0-beta.4", "1.0.0-beta.3");
    await open(page);
    await expect(page.getByRole("dialog", { name: `${title} OpenSpider 1.0.0-beta.4`, exact: true })).toBeVisible();
    await expect(news(page)).toContainText(own);
    await expect(news(page)).not.toContainText(other);
    await expect(news(page)).not.toContainText("<!--");
  });
}

for (const [lang, label, title] of [["de", "Neuigkeiten", "Neu in OpenSpider 1.1.1"], ["en", "What’s new", "New in OpenSpider 1.1.1"]] as const) {
  // spec: OUT-257
  // spec: UI-126
  // acceptance: independent
  test(`${lang}: the Help menu opens the current notes without an update, keyboard only, and focus returns`, async ({ page }) => {
    await page.setViewportSize({ width: 1024, height: 640 });
    bridge.core.settings.general.language = lang;
    core("1.1.1");
    await open(page);
    await page.waitForTimeout(500);
    await expect(news(page)).toHaveCount(0);
    // Ausgangspunkt des Fokus: ein Bedienelement des Hauptfensters.
    const trigger = page.getByRole("complementary").getByRole("tab").first();
    for (const close of ["Escape", "Enter"] as const) {
      await trigger.focus();
      await expect(trigger).toBeFocused();
      await openFromMenu(page, label);
      const dialog = page.getByRole("dialog", { name: title, exact: true });
      await expect(dialog).toBeVisible();
      await expect(versions(page)).toHaveText(["OpenSpider 1.1.1"]);
      const inside = () => dialog.evaluate(el => el.contains(document.activeElement));
      await expect.poll(inside).toBe(true);
      // Tab bleibt im Dialog; ein Halt ist der scrollbare Inhalt, ein Halt OK.
      const notes = dialog.getByRole("heading", { level: 3 });
      const before = (await notes.boundingBox())!.y;
      let scrolled = false;
      for (let i = 0; i < 6 && !scrolled; i++) {
        await page.keyboard.press("Tab");
        expect(await inside()).toBe(true);
        await page.keyboard.press("PageDown");
        await page.waitForTimeout(200);
        scrolled = (await notes.boundingBox())!.y < before;
      }
      expect(scrolled, "Inhalt lässt sich per Tastatur scrollen").toBe(true);
      if (close === "Enter") {
        const ok = dialog.getByRole("button", { name: "OK", exact: true });
        for (let i = 0; i < 40 && !(await ok.evaluate(el => el === document.activeElement)); i++) await page.keyboard.press("Tab");
        await expect(ok).toBeFocused();
      }
      await page.keyboard.press(close);
      await expect(dialog).toHaveCount(0);
      await expect(trigger).toBeFocused();
    }
  });
}

for (const colorScheme of ["light", "dark"] as const) {
  // spec: OUT-257
  // spec: UI-126
  // acceptance: independent
  test(`after an update Esc closes the dialog; axe finds nothing critical or serious (${colorScheme})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    core("1.1.1", "1.0.4");
    await open(page);
    await expect(news(page)).toBeVisible();
    await expect.poll(() => news(page).evaluate(el => el.contains(document.activeElement))).toBe(true);
    const axe = await new AxeBuilder({ page }).include('[role="dialog"]').analyze();
    expect(axe.violations.filter(v => v.impact === "critical" || v.impact === "serious")).toEqual([]);
    await expect(news(page).getByRole("checkbox")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(news(page)).toHaveCount(0);
    // Auch Esc zählt als gezeigt.
    await expect.poll(() => bridge.core.settings.updates.lastStartedVersion).toBe("1.1.1");
  });
}

// spec: OUT-257
// acceptance: independent
test("the news wait behind an open warning and appear after it is closed", async ({ page }) => {
  let release = () => {};
  core("1.1.1", "1.1.0", new Promise<void>(resolve => { release = resolve; }));
  await page.goto(`/?bridge=${encodeURIComponent(bridge.url)}`);
  // Hinweis „wenig Speicherplatz“ aus der Tick-Fixture als modaler Dialog, bevor der Kern antwortet.
  const warning = page.getByRole("dialog").or(page.getByRole("alertdialog"));
  let seq = tickFixture.seq;
  await expect(async () => {
    bridge.core.emit("main", { kind: "tick", tick: { ...tickFixture, seq: ++seq } as unknown as Tick });
    await expect(warning.first()).toBeVisible({ timeout: 5_000 });
  }).toPass({ timeout: 30_000 });
  release();
  await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true", { timeout: 30_000 });
  await page.waitForTimeout(1_000);
  await expect(news(page)).toHaveCount(0);
  await expect(async () => {
    if (await news(page).count() === 0) await page.keyboard.press("Escape");
    await expect(news(page)).toBeVisible({ timeout: 5_000 });
  }).toPass({ timeout: 30_000 });
  await expect(versions(page)).toHaveText(["OpenSpider 1.1.1"]);
});

// spec: OUT-257
// acceptance: independent
test("showing the news touches no network and starts no update check", async ({ page }) => {
  // Alles außerhalb des eigenen Rechners ist gesperrt.
  await page.route(url => !["localhost", "127.0.0.1"].includes(url.hostname), route => route.abort());
  core("1.1.1", "1.0.4");
  await open(page);
  await expect(versions(page)).toHaveText(["OpenSpider 1.1.1", "OpenSpider 1.1.0"]);
  await news(page).getByRole("button", { name: "OK", exact: true }).click();
  await openFromMenu(page, "What’s new");
  await expect(versions(page)).toHaveText(["OpenSpider 1.1.1"]);
  expect(foreign).toEqual([]);
  expect(bridge.core.calls.filter(c => ["update.check", "update.download", "update.install"].includes(c.cmd))).toEqual([]);
});
