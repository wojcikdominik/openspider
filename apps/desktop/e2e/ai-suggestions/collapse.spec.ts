// Fix 1.1.1, Befund A4-19: eingeklappter Prüfbereich des Tabs „AI Suggestions“ gibt die Breite frei (08 AI-076, Nachtrag
// 09.12.2026). Gegen die echte Bridge mit eigenem Home-Verzeichnis (Neustart des Rust-Prozesses wie in
// `e2e/shell/persistence.spec.ts`); Fixture: Crawl-Datei `tests/fixtures/ai/suggest/e2e/suggest.ospider` (wie
// `suggestions.spec.ts`), geöffnet über `crawl.open`; kein KI-Anbieter, kein Request.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { copyFileSync } from "node:fs";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test, expect, type Locator, type Page } from "@playwright/test";
import AxeBuilder from "@axe-core/playwright";
import { bridgeBinary } from "../support/bridge";

const FIXTURE = resolve(import.meta.dirname, "../../../../tests/fixtures/ai/suggest/e2e/suggest.ospider");
const REGION = /^(Review AI suggestions|KI-Vorschläge prüfen)$/;
const FOCUSABLE = "button, [href], input, select, textarea, [tabindex]:not([tabindex='-1']), [contenteditable='true']";

/** Bridge auf `home`; anders als ein Neuladen der Seite startet das den Rust-Prozess neu (Home bleibt). */
async function start(home: string) {
  const child = spawn(bridgeBinary(), ["--home", home], { stdio: ["ignore", "pipe", "inherit"], env: { ...process.env, OPENSPIDER_SECRET_STORE: "memory" } });
  try {
    const info = await new Promise<{ port: number; token: string }>((resolveInfo, reject) => {
      let output = "";
      const timer = setTimeout(() => reject(new Error("Bridge startup timeout")), 20_000);
      child.once("error", (error) => { clearTimeout(timer); reject(error); });
      child.once("exit", () => { clearTimeout(timer); reject(new Error("Bridge exited before startup")); });
      child.stdout.on("data", (chunk: Buffer) => {
        output += chunk.toString();
        if (output.includes("\n")) {
          clearTimeout(timer);
          try { resolveInfo(JSON.parse(output.split("\n")[0]!)); } catch (e) { reject(e); }
        }
      });
    });
    return { url: `ws://127.0.0.1:${info.port}/?token=${info.token}`, async stop() {
      const exited = once(child, "exit"); child.kill(); await exited;
    } };
  } catch (e) { child.kill(); throw e; }
}

function invoke<T = unknown>(page: Page, cmd: string, args?: unknown): Promise<T> {
  return page.evaluate(async ({ cmd, args }) => {
    const p = "/src/ipc/client.ts";
    const { client } = await import(/* @vite-ignore */ p);
    return client.invoke(cmd, args);
  }, { cmd, args }) as Promise<T>;
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

/** App auf der Bridge öffnen, Crawl-Datei laden, Schalter „KI“ an, Tab „AI Suggestions“ wählen. */
async function openTab(page: Page, url: string, crawl: string) {
  await page.goto(`/?bridge=${encodeURIComponent(url)}`);
  await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
  await invoke(page, "crawl.open", { kind: "path", path: crawl });
  await invoke(page, "settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await page.locator('.u34-nav [data-group="custom"] .u34-nav-button').click();
  const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name: "AI Suggestions", exact: true });
  await tab.click();
  await expect(tab).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("complementary", { name: REGION })).toBeVisible();
}

async function width(locator: Locator): Promise<number> {
  await expect(locator).toBeVisible();
  return (await locator.boundingBox())!.width;
}

const grid = (page: Page) => page.locator(".u10-grid-host[data-tab-panel] .os-data-grid");

async function axe(page: Page) {
  const result = await new AxeBuilder({ page }).include(".os-ai-sugg").options({ resultTypes: ["violations"] }).analyze();
  return result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => ({ rule: v.id, nodes: v.nodes.map((n) => n.target) }));
}

test.describe("eingeklappter Prüfbereich (A4-19)", () => {
  let home = "";
  let crawl = "";
  let bridge: Awaited<ReturnType<typeof start>> | undefined;

  test.beforeEach(async ({ page }) => {
    home = await mkdtemp(join(tmpdir(), "os-a4-19-"));
    crawl = join(home, "suggest.ospider");
    copyFileSync(FIXTURE, crawl);
    bridge = await start(home);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openTab(page, bridge.url, crawl);
  });

  test.afterEach(async ({ page }) => {
    await page.goto("about:blank");
    await bridge?.stop();
    bridge = undefined;
    await rm(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  });

  // spec: AI-076 [M4]
  // Nachtrag 09.12.2026, Kriterium 1: Fensterbreite 1 440 px → nach „Einklappen“ ist der Prüfbereich höchstens 48 px breit,
  // die Tabelle um mindestens 300 px breiter als ausgeklappt; „Ausklappen“ stellt die vorherige Breite her (± 2 px).
  test("Einklappen gibt die Breite an die Tabelle, Ausklappen stellt sie wieder her", async ({ page }) => {
    const region = page.getByRole("complementary", { name: REGION });
    const openWidth = await width(region);
    const gridOpen = await width(grid(page));
    expect(openWidth).toBeGreaterThan(48);
    await region.getByRole("button", { name: "Collapse" }).click();
    await expect(region).toHaveAttribute("data-open", "false");
    await expect.poll(async () => width(region)).toBeLessThanOrEqual(48);
    await expect.poll(async () => width(grid(page))).toBeGreaterThanOrEqual(gridOpen + 300);
    await region.getByRole("button", { name: "Expand" }).click();
    await expect(region).toHaveAttribute("data-open", "true");
    await expect.poll(async () => Math.abs((await width(region)) - openWidth)).toBeLessThanOrEqual(2);
    await expect.poll(async () => Math.abs((await width(grid(page))) - gridOpen)).toBeLessThanOrEqual(2);
  });

  // spec: AI-076 [M4]
  // Nachtrag 09.12.2026, Kriterium 2: Eingeklappt genau ein fokussierbares Element im Prüfbereich (die Schaltfläche
  // „Ausklappen“ bzw. „Expand“, `aria-expanded = false`); axe ohne Verstöße critical/serious, Deutsch und Englisch.
  test("eingeklappt nur Ausklappen fokussierbar, axe ohne kritische Verstöße (de/en)", async ({ page }) => {
    const region = page.getByRole("complementary", { name: REGION });
    await region.getByRole("button", { name: "Collapse" }).click();
    await expect(region).toHaveAttribute("data-open", "false");
    for (const [lang, name] of [["en", "Expand"], ["de", "Ausklappen"]] as const) {
      await language(page, lang);
      const expand = region.getByRole("button", { name, exact: true });
      await expect(expand).toBeVisible();
      await expect(expand).toHaveAttribute("aria-expanded", "false");
      const focusable = await region.evaluate((el, selector) => [...el.querySelectorAll<HTMLElement>(selector)]
        .filter((e) => !(e as HTMLButtonElement).disabled && e.getClientRects().length > 0)
        .map((e) => e.getAttribute("aria-label") ?? e.textContent), FOCUSABLE);
      expect(focusable, lang).toEqual([name]);
      await expect(region.getByRole("heading")).toHaveCount(0);
      await expect(region.locator('[data-ai-suggest="start"]')).toHaveCount(0);
      expect(await axe(page), lang).toEqual([]);
    }
    // Mit der Tastatur: vom „Ausklappen“ aus verlässt Tab den Prüfbereich sofort.
    await region.getByRole("button", { name: "Ausklappen", exact: true }).focus();
    await page.keyboard.press("Tab");
    expect(await region.evaluate((el) => el.contains(document.activeElement))).toBe(false);
  });

  // spec: AI-076 [M4]
  // Nachtrag 09.12.2026, Kriterium 3: Einklappen, App neu starten (Rust-Prozess und Oberfläche), Tab „AI Suggestions“
  // öffnen → der Prüfbereich ist eingeklappt.
  test("eingeklappter Zustand gilt nach einem Neustart weiter", async ({ page }) => {
    const region = page.getByRole("complementary", { name: REGION });
    await region.getByRole("button", { name: "Collapse" }).click();
    await expect(region).toHaveAttribute("data-open", "false");
    await expect.poll(async () => {
      try { return JSON.parse(await readFile(join(home, "ui-state.json"), "utf8")).state?.aiSuggestionsReview ?? null; } catch { return null; }
    }, { timeout: 15_000 }).toEqual({ open: false });
    await page.goto("about:blank");
    await bridge!.stop();
    bridge = await start(home);
    await openTab(page, bridge.url, crawl);
    const after = page.getByRole("complementary", { name: REGION });
    await expect(after).toHaveAttribute("data-open", "false");
    await expect(after.getByRole("button", { name: "Expand" })).toHaveAttribute("aria-expanded", "false");
    expect(await width(after)).toBeLessThanOrEqual(48);
  });
});
