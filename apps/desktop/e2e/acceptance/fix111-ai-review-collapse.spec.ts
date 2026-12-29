// acceptance: independent
// Unabhängige Abnahme Fix 1.1.1, Befund A4-19 – 08 AI-076, Nachtrag 09.12.2026 „eingeklappter Prüfbereich gibt die Breite frei“:
// (1) Fensterbreite 1 440 px, Tab „AI Suggestions“: nach „Einklappen“ höchstens 48 px breit, die Tabelle mindestens 300 px breiter
//     als ausgeklappt; „Ausklappen“ stellt die vorherige Breite her (± 2 px).
// (2) Eingeklappt genau ein fokussierbares Element im Prüfbereich (Schaltfläche „Ausklappen“/„Expand“, `aria-expanded = false`);
//     Überschrift, „Vorschläge erzeugen …“, Hinweise und Inhalt weder sichtbar noch per Tastatur erreichbar; axe ohne
//     critical/serious, Deutsch und Englisch. „Vorschläge erzeugen …“ bleibt über das Kontextmenü der Tabelle erreichbar.
// (3) Einklappen, App neu starten, Tab „AI Suggestions“ öffnen → eingeklappt (Zustand je Installation).
// Gegen die echte Bridge (eigener Prozess mit eigenem Home, für den Neustart zweimal auf demselben Home gestartet); Fixture
// tests/fixtures/ai/v01-acceptance/e2e/v01-states.ospider (als Kopie). Kein KI-Anbieter, kein Request.
import { spawn, type ChildProcess } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { bridgeBinary, bridgeAvailable } from "../support/bridge";

const FIXTURE = resolve(import.meta.dirname, "..", "..", "..", "..", "tests", "fixtures", "ai", "v01-acceptance", "e2e", "v01-states.ospider");
const TAB = "AI Suggestions";
const REGION_CSS = "aside.os-ai-sugg";
const FOCUSABLE = "a[href], button, input, select, textarea, summary, iframe, [tabindex], [contenteditable=''], [contenteditable='true']";

interface Bridge { url: string; stop(): Promise<void> }

/** Startet `os-app-bridge` mit dem Home `home` (bleibt nach dem Beenden erhalten). */
async function bridgeOn(home: string): Promise<Bridge> {
  expect(bridgeAvailable(), "compiled os-app-bridge required").toBe(true);
  const child: ChildProcess = spawn(bridgeBinary(), ["--home", home], { stdio: ["ignore", "pipe", "pipe"] });
  child.stderr?.on("data", (d: Buffer) => process.stderr.write(d));
  const line = await new Promise<string | null>((done) => {
    let buf = "";
    const timer = setTimeout(() => done(null), 30_000);
    child.stdout?.on("data", (d: Buffer) => {
      buf += d.toString();
      const nl = buf.indexOf("\n");
      if (nl >= 0) { clearTimeout(timer); done(buf.slice(0, nl)); }
    });
    child.on("exit", () => { clearTimeout(timer); done(null); });
  });
  const info = line ? (JSON.parse(line) as { port: number; token: string }) : null;
  if (!info) child.kill();
  expect(info, "Bridge meldet Port und Token").not.toBeNull();
  return {
    url: `ws://127.0.0.1:${info!.port}/?token=${info!.token}`,
    async stop() {
      if (child.exitCode !== null || child.signalCode !== null) return;
      const exited = new Promise((r) => child.once("exit", r));
      child.kill();
      await exited;
    },
  };
}

async function invoke<T = unknown>(page: Page, cmd: string, args?: unknown): Promise<T> {
  return page.evaluate(async ({ cmd, args }) => {
    const path = "/src/ipc/client.ts";
    const { client } = await import(/* @vite-ignore */ path);
    return client.invoke(cmd, args);
  }, { cmd, args }) as Promise<T>;
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

/** Öffnet die App gegen die Bridge, die Fixture-Datei und schaltet „KI“ ein. */
async function openApp(page: Page, bridge: Bridge, file: string) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`/?bridge=${encodeURIComponent(bridge.url)}`);
  await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true", { timeout: 30_000 });
  await invoke(page, "crawl.open", { kind: "path", path: file });
  await invoke(page, "settings.set", { patch: { aiApp: { previewEnabled: true } } });
  await expect(page.getByTestId("crawl-phase")).toHaveText(/Completed|Abgeschlossen|Fertig/, { timeout: 20_000 });
}

async function selectTab(page: Page, label = TAB) {
  const tab = page.getByRole("tablist", { name: /^(Data tabs|Daten-Tabs)$/ }).getByRole("tab", { name: label, exact: true });
  await expect.poll(async () => {
    if (await tab.count()) return true;
    const group = await page.evaluate(async (name) => {
      const path = "/src/state/tabs.ts";
      const { groupOf } = await import(/* @vite-ignore */ path);
      return groupOf(name) as string;
    }, TAB);
    await page.locator(`.u34-nav [data-group="${group}"] .u34-nav-button`).click();
    return (await tab.count()) > 0;
  }, { timeout: 15_000 }).toBe(true);
  await tab.click();
  await expect(tab).toHaveAttribute("aria-selected", "true");
}

/** Kontrolliertes Beenden der Oberfläche: wartende UI-Zustände schreiben (wie der Beenden-Pfad der App), dann Seite verlassen. */
async function quit(page: Page) {
  await page.evaluate(async () => {
    const path = "/src/state/layout.ts";
    const { useLayout } = await import(/* @vite-ignore */ path);
    await useLayout.getState().flush();
  });
  await page.goto("about:blank");
}

const regionOf = (page: Page, name: RegExp = /^(Review AI suggestions|KI-Vorschläge prüfen)$/) => page.getByRole("complementary", { name });
const gridOf = (page: Page) => page.locator(`.u10-grid-host[data-tab-panel="${TAB}"] [role="grid"]`);

async function width(l: Locator): Promise<number> {
  const b = await l.boundingBox();
  expect(b, "Element hat eine Fläche").not.toBeNull();
  return b!.width;
}

/** Fokussierbare, nicht deaktivierte, dargestellte Elemente im Prüfbereich (Beschriftung je Element). */
async function focusables(region: Locator): Promise<string[]> {
  return region.evaluate((root, sel) => [...root.querySelectorAll<HTMLElement>(sel)]
    .filter((el) => el.tabIndex >= 0 && !(el as HTMLButtonElement).disabled && !el.closest("[inert]") && el.getClientRects().length > 0
      && getComputedStyle(el).visibility !== "hidden")
    .map((el) => el.getAttribute("aria-label") ?? el.textContent ?? el.tagName), FOCUSABLE);
}

async function axeSerious(page: Page): Promise<string[]> {
  const result = await new AxeBuilder({ page }).include(REGION_CSS).analyze();
  return result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
}

/** Eingeklappt: nur „Expand“/„Ausklappen“; nichts anderes sichtbar oder per Tastatur erreichbar. */
async function checkCollapsed(page: Page, names: { region: RegExp; expand: string; heading: RegExp; start: RegExp }) {
  const region = regionOf(page, names.region);
  await expect(region).toBeVisible();
  const expand = region.getByRole("button", { name: names.expand, exact: true });
  await expect(expand).toBeVisible();
  await expect(expand).toHaveAttribute("aria-expanded", "false");
  expect(await focusables(region), "genau ein fokussierbares Element").toEqual([names.expand]);
  await expect(region.getByRole("heading", { name: names.heading })).toHaveCount(0);
  await expect(region.getByRole("button", { name: names.start })).toHaveCount(0);
  await expect(page.getByRole("button", { name: names.start })).toHaveCount(0);
  // Kein sichtbarer Text außer dem Symbol (Hinweise, Inhalt).
  expect((await region.innerText()).trim(), "kein sichtbarer Text im eingeklappten Bereich").toBe("");
  // Tastatur: von „Ausklappen“ aus führt Tab und Umschalt+Tab aus dem Bereich hinaus.
  await expand.focus();
  await page.keyboard.press("Tab");
  expect(await region.evaluate((el) => el.contains(document.activeElement)), "Tab verlässt den Bereich").toBe(false);
  await expand.focus();
  await page.keyboard.press("Shift+Tab");
  expect(await region.evaluate((el) => el.contains(document.activeElement)), "Umschalt+Tab verlässt den Bereich").toBe(false);
  expect(await axeSerious(page), "axe critical/serious").toEqual([]);
}

const EN = { region: /^Review AI suggestions$/, expand: "Expand", collapse: "Collapse", heading: /^Review suggestions$/, start: /^Generate suggestions/ };
const DE = { region: /^KI-Vorschläge prüfen$/, expand: "Ausklappen", collapse: "Einklappen", heading: /^Vorschläge prüfen$/, start: /^Vorschläge erzeugen/ };

let home: string;
let dir: string;
let file: string;
let bridge: Bridge | null = null;

test.beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), "os-fix111-home-"));
  dir = mkdtempSync(join(tmpdir(), "os-fix111-crawl-"));
  file = join(dir, "v01-states.ospider");
  copyFileSync(FIXTURE, file);
});

test.afterEach(async ({ page }) => {
  await page.goto("about:blank");
  await bridge?.stop();
  bridge = null;
  rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

// spec: AI-076 [M4]
// Kriterium 1 (Breiten bei 1 440 px) und Kriterium 2 (eingeklappt nur „Ausklappen“, axe de/en); dazu „Vorschläge erzeugen …“
// über das Kontextmenü der Tabelle bei eingeklapptem Bereich.
test("Einklappen gibt die Breite frei; eingeklappt nur „Ausklappen“; Vorschläge erzeugen über das Kontextmenü", async ({ page }) => {
  test.setTimeout(120_000);
  bridge = await bridgeOn(home);
  await openApp(page, bridge, file);
  await selectTab(page);
  const region = regionOf(page);
  const grid = gridOf(page);
  await expect(region).toBeVisible();
  await expect(grid).toBeVisible();
  const collapse = region.getByRole("button", { name: EN.collapse, exact: true });
  await expect(collapse).toHaveAttribute("aria-expanded", "true");
  const open = { region: await width(region), grid: await width(grid) };

  await collapse.click();
  await expect(region.getByRole("button", { name: EN.expand, exact: true })).toBeVisible();
  const closed = { region: await width(region), grid: await width(grid) };
  expect(closed.region, "eingeklappt höchstens 48 px").toBeLessThanOrEqual(48);
  expect(closed.grid - open.grid, "Tabelle mindestens 300 px breiter").toBeGreaterThanOrEqual(300);

  await checkCollapsed(page, EN);
  await language(page, "de");
  await checkCollapsed(page, DE);
  await language(page, "en");

  // „Vorschläge erzeugen …“ bleibt über das Kontextmenü der Tabelle erreichbar.
  await grid.click({ position: { x: 160, y: 46 } });
  await page.keyboard.press("Shift+F10");
  const entry = page.getByRole("menuitem", { name: "AI → Generate suggestions for selected URLs…", exact: true });
  await expect(entry).toBeEnabled();
  await entry.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Generate suggestions" });
  await expect(dialog).toBeVisible({ timeout: 15_000 });
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(region.getByRole("button", { name: EN.expand, exact: true }), "bleibt eingeklappt").toBeVisible();

  // „Ausklappen“ stellt die vorherige Breite her (± 2 px).
  await region.getByRole("button", { name: EN.expand, exact: true }).click();
  await expect(region.getByRole("button", { name: EN.collapse, exact: true })).toBeVisible();
  await expect(region.getByRole("button", { name: EN.collapse, exact: true })).toHaveAttribute("aria-expanded", "true");
  const again = { region: await width(region), grid: await width(grid) };
  expect(Math.abs(again.region - open.region), `Breite des Bereichs ${again.region} statt ${open.region}`).toBeLessThanOrEqual(2);
  expect(Math.abs(again.grid - open.grid), `Breite der Tabelle ${again.grid} statt ${open.grid}`).toBeLessThanOrEqual(2);
  await expect(region.getByRole("heading", { name: EN.heading })).toBeVisible();
});

// spec: AI-076 [M4]
// Kriterium 3: Einklappen, App neu starten (UI neu laden und Kernprozess neu starten, dasselbe Home), Tab „AI Suggestions“
// öffnen → eingeklappt. Gegenprobe: Ausklappen, Neustart → ausgeklappt.
test("eingeklappter Zustand gilt nach einem Neustart der App", async ({ page }) => {
  test.setTimeout(180_000);
  bridge = await bridgeOn(home);
  await openApp(page, bridge, file);
  await selectTab(page);
  await regionOf(page).getByRole("button", { name: EN.collapse, exact: true }).click();
  await expect(regionOf(page).getByRole("button", { name: EN.expand, exact: true })).toBeVisible();
  await quit(page);
  await bridge.stop();

  bridge = await bridgeOn(home);
  await openApp(page, bridge, file);
  await selectTab(page);
  const region = regionOf(page);
  await expect(region.getByRole("button", { name: EN.expand, exact: true }), "nach dem Neustart eingeklappt").toBeVisible();
  await expect(region.getByRole("button", { name: EN.expand, exact: true })).toHaveAttribute("aria-expanded", "false");
  expect(await width(region)).toBeLessThanOrEqual(48);

  // Gegenprobe: ausgeklappt gilt nach einem Neustart ebenso.
  await region.getByRole("button", { name: EN.expand, exact: true }).click();
  await expect(region.getByRole("button", { name: EN.collapse, exact: true })).toBeVisible();
  await quit(page);
  await bridge.stop();
  bridge = await bridgeOn(home);
  await openApp(page, bridge, file);
  await selectTab(page);
  await expect(regionOf(page).getByRole("button", { name: EN.collapse, exact: true }), "nach dem Neustart ausgeklappt").toBeVisible();
});
