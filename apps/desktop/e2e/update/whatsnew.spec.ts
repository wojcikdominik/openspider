// OUT-257 „Neuigkeiten nach einem Update“ in the browser, with the notes embedded in the app and all foreign requests blocked.
import { test, expect, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { startFakeBridge, type FakeBridge } from "../support/fake-bridge";

let bridge: FakeBridge;
let foreign: string[];
test.beforeEach(() => { foreign = []; });
test.afterEach(async () => { await bridge?.stop(); });

const TEXT = {
  de: { title: "Neu in OpenSpider 1.1.1", part: "OpenSpider 1.1.1 behebt Probleme", other: "OpenSpider 1.1.1 fixes problems", url: "Start-URL" },
  en: { title: "New in OpenSpider 1.1.1", part: "OpenSpider 1.1.1 fixes problems", other: "OpenSpider 1.1.1 behebt Probleme", url: "Start URL" },
} as const;

/** Core of version 1.1.1; like os-app it announces until the version is stored. */
async function open(page: Page, baseURL: string, lang: "de" | "en", previous?: string | null) {
  bridge = await startFakeBridge();
  const core = bridge.core;
  core.settings.general.language = lang;
  core.handlers.set("app.info", () => ({
    version: "1.1.1", build: "e2e", platform: "macos", arch: "aarch64",
    paths: { settings: "/mock/settings.toml", crawls: "/mock/crawls", logs: "/mock/logs", cache: "/mock/cache", exports: "/mock/exports" },
    ...(previous !== undefined && core.settings.updates.lastStartedVersion !== "1.1.1" ? { whatsNew: { previous } } : {}),
  }));
  const origin = new URL(baseURL).origin;
  await page.route(/^https?:\/\//, route => {
    const url = route.request().url();
    if (new URL(url).origin === origin) return route.continue();
    foreign.push(url);
    return route.abort();
  });
  await page.goto(`/?bridge=${encodeURIComponent(bridge.url)}`);
}
const openFromMenu = async (page: Page) => {
  await expect.poll(() => page.evaluate(() => window.__osMenu?.model.menus.find(m => m.id === "help")?.items.find(i => i.action === "help.whatsNew")?.enabled)).toBe(true);
  await page.evaluate(async () => {
    // @ts-expect-error Vite source module
    const { runAction } = await import("/src/ui/actions.ts");
    runAction("help.whatsNew", { source: "menu" });
  });
};

for (const lang of ["de", "en"] as const) {
  // spec: OUT-257
  // spec: UI-126
  test(`${lang}: news once after an update, keyboard only, offline, and again from the Help menu`, async ({ page, baseURL }) => {
    const text = TEXT[lang];
    await open(page, baseURL!, lang, "1.0.4");
    const dialog = page.getByRole("dialog", { name: text.title });
    await expect(dialog).toBeVisible();
    // Skipped versions too, newest first.
    await expect(dialog.getByRole("heading", { level: 3 })).toHaveText(["OpenSpider 1.1.1", "OpenSpider 1.1.0"]);
    await expect(dialog).toContainText(text.part);
    await expect(dialog).not.toContainText(text.other);
    const ok = dialog.getByRole("button", { name: "OK", exact: true });
    await expect(ok).toBeFocused();
    const axe = await new AxeBuilder({ page }).include('[role="dialog"]').analyze();
    expect(axe.violations.filter(v => v.impact === "critical" || v.impact === "serious")).toEqual([]);

    // The notes box takes the focus and scrolls with the keyboard; the button stays in the window.
    const box = dialog.locator(".os-whatsnew-notes");
    await box.focus();
    await page.keyboard.press("End");
    await expect.poll(() => box.evaluate(el => el.scrollTop)).toBeGreaterThan(0);
    await expect(ok).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect.poll(() => bridge.core.settings.updates.lastStartedVersion).toBe("1.1.1");

    // Restart: no dialog any more.
    await page.reload();
    await expect(page.locator('[data-shell-ready="true"]')).toBeAttached();
    const opener = page.getByRole("combobox", { name: text.url, exact: true });
    await opener.focus();
    await openFromMenu(page);
    // The announcement would have listed two versions, the menu shows only the current one.
    await expect(dialog.getByRole("heading", { level: 3 })).toHaveText(["OpenSpider 1.1.1"]);
    await expect(ok).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(opener).toBeFocused();
    expect(foreign).toEqual([]);
  });
}

// spec: OUT-257
test("first installation: no dialog at the start, nothing stored by the frontend", async ({ page, baseURL }) => {
  await open(page, baseURL!, "en");
  await expect(page.locator('[data-shell-ready="true"]')).toBeAttached();
  await openFromMenu(page);
  await expect(page.getByRole("dialog")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(bridge.core.calls.filter(c => c.cmd === "settings.set" && JSON.stringify(c.args).includes("lastStartedVersion"))).toEqual([]);
});
