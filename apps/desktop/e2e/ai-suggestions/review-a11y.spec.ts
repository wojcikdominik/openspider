// M4-N01 C10 (08 AI-076, Nachtrag 28.11.2026, K4-39): Der Prüfbereich der Vorschläge ist ein tab-eigener Bereich der
// Tabellenregion (`registerTabPanel`), keine eigene React-Wurzel am Dokument; axe ohne critical/serious im Prüfbereich, auch im
// Zustand „Bearbeiten“, Deutsch und Englisch. Gegen die echte Bridge; Fixture
// tests/fixtures/ai/v01-acceptance/e2e/v01-states.ospider (je Test als Kopie geöffnet). Kein KI-Anbieter, kein Request.
// spec: AI-076 [M4]
import { copyFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, test } from "../fixtures/app";

test.use({ freshState: true });

const FIXTURE = resolve(import.meta.dirname, "..", "..", "..", "..", "tests", "fixtures", "ai", "v01-acceptance", "e2e", "v01-states.ospider");
const TAB = "AI Suggestions";
// URL-ID der Zeile „gültig, offen“ der Fixture (tests/fixtures/ai/v01-acceptance/states.rs).
const VALID_OPEN = 1;
const REGION_CSS = "aside.os-ai-sugg";

async function invoke<T = unknown>(page: Page, cmd: string, args?: unknown): Promise<T> {
  return page.evaluate(async ({ cmd, args }) => {
    const path = "/src/ipc/client.ts";
    const { client } = await import(/* @vite-ignore */ path);
    return client.invoke(cmd, args);
  }, { cmd, args }) as Promise<T>;
}

async function openFixture(page: Page, app: { open(page: Page, target: "main"): Promise<void>; mode: string }) {
  expect(app.mode, "läuft gegen die Bridge").toBe("bridge");
  await app.open(page, "main");
  await expect(page.locator("[data-shell-ready]")).toHaveAttribute("data-shell-ready", "true");
  const dir = mkdtempSync(join(tmpdir(), "n01-c10-"));
  const copy = join(dir, "v01-states.ospider");
  copyFileSync(FIXTURE, copy);
  await invoke(page, "crawl.open", { kind: "path", path: copy });
  await expect(page.getByTestId("crawl-phase")).toHaveText(/Completed|Abgeschlossen|Fertig/, { timeout: 20_000 });
  await invoke(page, "settings.set", { patch: { aiApp: { previewEnabled: true } } });
}

async function selectTab(page: Page, label: string) {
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

async function select(page: Page, urlId: number) {
  const set = () => page.evaluate(async ({ urlId, topTab }) => {
    const path = "/src/features/detail/frame/selection.ts";
    const { setDetailSelection, useDetailSelection } = await import(/* @vite-ignore */ path);
    const current = useDetailSelection.getState().selection as { urlIds: number[]; focus?: number };
    if (current.focus !== urlId) setDetailSelection({ urlIds: [urlId], focus: urlId, topTab });
  }, { urlId, topTab: TAB });
  const shown = page.locator(`${REGION_CSS} .os-ai-sugg-body[data-url-id="${urlId}"]`);
  await expect.poll(async () => {
    await set();
    return (await shown.count()) > 0;
  }, { timeout: 15_000, intervals: [250, 500, 1000] }).toBe(true);
}

async function axeSerious(page: Page) {
  const result = await new AxeBuilder({ page }).include(REGION_CSS).analyze();
  return result.violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
}

async function checkRegion(page: Page, names: { tab: string; region: RegExp; edit: string; field: string }) {
  await selectTab(page, names.tab);
  await select(page, VALID_OPEN);
  const region = page.getByRole("complementary", { name: names.region });
  await expect(region).toBeVisible();
  // Im Baum der Tabellenregion neben der Tabelle, keine eigene Wurzel am Dokument.
  await expect(page.locator(`.u10-grid-host[data-tab-panel="${TAB}"] > ${REGION_CSS}`)).toHaveCount(1);
  await expect(page.locator("body > [data-ai-suggestions-host]")).toHaveCount(0);
  expect(await axeSerious(page)).toEqual([]);
  await region.getByRole("button", { name: names.edit, exact: true }).click();
  await expect(region.getByRole("textbox", { name: names.field })).toBeVisible();
  expect(await axeSerious(page)).toEqual([]);
}

test.describe("Englisch", () => {
  // spec: AI-076 [M4]
  test("Prüfbereich in der Tabellenregion, axe ohne critical/serious, auch beim Bearbeiten", async ({ page, app }) => {
    await openFixture(page, app);
    await checkRegion(page, { tab: TAB, region: /^Review AI suggestions$/, edit: "Edit", field: "Edited text" });
  });
});

test.describe("Deutsch", () => {
  test.use({ locale: "de-DE" });

  // spec: AI-076 [M4]
  test("Prüfbereich in der Tabellenregion, axe ohne critical/serious, auch beim Bearbeiten", async ({ page, app }) => {
    await openFixture(page, app);
    await checkRegion(page, { tab: "KI-Vorschläge", region: /^KI-Vorschläge prüfen$/, edit: "Bearbeiten", field: "Bearbeiteter Text" });
  });
});
