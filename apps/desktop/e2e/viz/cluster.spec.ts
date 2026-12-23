// Cluster-Diagramm (INTEG-186, INTEG-189, UI-101) gegen den Test-Kern: Zeichnen, Kontextmenü, Legende, Exporte, Tastatur, axe in
// Deutsch und Englisch, hell und dunkel. Mit OS_E02_SHOTS=<ordner> legt der Lauf Bildschirmfotos ab.
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import { FakeVizCore } from "../../src/features/viz/fixtures/fakeCore";
import { canvasBox, labelFor, readDownload } from "./support";
import { startVizBridge, type VizBridge } from "./viz-bridge";

const SHOTS = process.env.OS_E02_SHOTS ?? null;
let bridge: VizBridge;
let core: FakeVizCore;

async function open(page: Page): Promise<void> {
  const { snapshotId } = (await core.invoke("viz.open", { kind: "contentCluster" })) as { snapshotId: string };
  const q = new URLSearchParams({ bridge: bridge.url, label: labelFor(snapshotId), snapshotId, kind: "contentCluster" });
  await page.goto(`/viz.html?${q.toString()}`);
  await page.waitForFunction(() => (window.__osVizCluster?.points ?? 0) > 0);
}

async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

async function axe(page: Page, scope?: string) {
  const builder = new AxeBuilder({ page });
  const found = await (scope ? builder.include(scope) : builder).analyze();
  expect(found.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

async function shot(page: Page, name: string, browser: string) {
  if (!SHOTS || browser !== "chromium") return;
  mkdirSync(SHOTS, { recursive: true });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(SHOTS, `${name}.png`) });
}

test.beforeEach(async () => {
  core = new FakeVizCore();
  core.clusterPoints = 800;
  bridge = await startVizBridge(core);
});
test.afterEach(async () => bridge.stop());

// spec: INTEG-186
// spec: UI-101
test("Rechtsklick auf einen Punkt zeigt dessen Links; Legende blendet Cluster samt Links aus", async ({ page }) => {
  await open(page);
  const point = await page.evaluate(() => {
    const v = window.__osVizCluster!;
    const id = v.result!.urlIds[v.result!.cluster.indexOf(3)]!;
    return { id, at: v.screenOf(id)! };
  });
  const box = await canvasBox(page);
  await page.mouse.click(box.x + point.at[0], box.y + point.at[1], { button: "right" });
  await page.getByRole("menuitem", { name: "Show Inlinks", exact: true }).click();
  await expect.poll(() => page.evaluate(() => window.__osVizCluster!.links)).toBe(4);
  await page.getByRole("button", { name: /^Cluster 3/ }).click();
  await expect.poll(() => page.evaluate(() => window.__osVizCluster!.links)).toBe(0);
  await expect(page.getByRole("button", { name: /^Cluster 3/ })).toHaveAttribute("aria-pressed", "false");
});

// spec: INTEG-186
test("SVG und PNG zeigen nur sichtbare Cluster, die CSV alle Punkte", async ({ page }) => {
  await open(page);
  const save = async (name: string) => {
    const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name, exact: true }).click()]);
    return { file: download.suggestedFilename(), data: await readDownload(download) };
  };
  const before = await save("PNG 1×");
  await page.getByRole("button", { name: /^Cluster 1/ }).click();
  const svg = await save("SVG");
  expect(svg.file).toBe("content-clusters.svg");
  const counts = await page.evaluate((text) => {
    const doc = new DOMParser().parseFromString(text, "image/svg+xml");
    return { broken: doc.querySelectorAll("parsererror").length, entries: [...doc.querySelectorAll(".entry")].map((e) => e.textContent), points: doc.querySelectorAll(".point").length };
  }, svg.data.toString("utf8"));
  expect(counts).toEqual({ broken: 0, entries: ["Cluster 2: 240", "Cluster 3: 160", "Cluster 4: 40", "Outliers: 40"], points: 480 });
  const png = await save("PNG 1×");
  expect(png.data.subarray(1, 4).toString()).toBe("PNG");
  expect(png.data.equals(before.data)).toBe(false);
  const csv = await save("CSV");
  expect([csv.file, csv.data.toString("utf8").trim().split("\r\n").length]).toEqual(["content-clusters.csv", 802]);
});

// spec: INTEG-186
// spec: UI-126
for (const scheme of ["light", "dark"] as const) {
  test(`Tastatur und Zugänglichkeit (${scheme})`, async ({ page, browserName }) => {
    await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
    await open(page);
    await language(page, "de");
    await shot(page, `cluster-${scheme}-de`, browserName);
    await page.getByRole("img", { name: /Content-Cluster mit 800 Seiten/ }).focus();
    await page.keyboard.press("PageDown");
    await expect(page.getByTestId("cluster-point")).toContainText("Cluster 1");
    await page.keyboard.press("Shift+F10");
    await page.getByRole("menuitem", { name: "Inlinks zeigen", exact: true }).press("Enter");
    await expect(page.getByTestId("cluster-links")).toHaveText("Inlinks zeigen: 4. Eine weitere Seite ist nicht im Diagramm.");
    await shot(page, `cluster-links-${scheme}-de`, browserName);
    await axe(page);
    await page.getByRole("button", { name: "Einstellungen …" }).click();
    await page.getByLabel("Clusterverfahren").selectOption("hdbscan");
    await axe(page, "[role=dialog]");
    await shot(page, `cluster-einstellungen-${scheme}-de`, browserName);
    await page.keyboard.press("Escape");
    await page.getByLabel("Farbschema").selectOption("colorblind");
    await page.getByRole("button", { name: "Links ausblenden" }).click();
    await shot(page, `cluster-farbfehlsichtig-${scheme}-de`, browserName);
    await language(page, "en");
    await axe(page);
    await shot(page, `cluster-${scheme}-en`, browserName);
  });
}
