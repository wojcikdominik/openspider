// Unabhängige Abnahme E01/E02 im Browser (Testagent; Grundlage allein 04 INTEG-185, INTEG-186, INTEG-189; 05 UI-072, UI-090,
// UI-101, UI-126). Tests, Fixtures und Berichte des Bauers nicht gelesen; Punkte und Treffer stehen hier selbst.
// Tastatur, axe, Deutsch und Englisch, Texte der Website nie als HTML, Legende gleich Datei.
// acceptance: independent
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";
import tickFixture from "../../src/ipc/__fixtures__/Tick.json" with { type: "json" };
import type { ClusterInfo, ClusterResult } from "../../src/features/viz/cluster/model";
import { FakeVizCore } from "../../src/features/viz/fixtures/fakeCore";
import type { Tick } from "../../src/ipc/gen/Tick";
import { startFakeBridge, type FakeBridge } from "../support/fake-bridge";
import { labelFor, readDownload } from "../viz/support";
import { startVizBridge, type VizBridge } from "../viz/viz-bridge";

const EVIL = "<img src=x onerror=\"window.__e02=1\">";

async function serious(page: Page): Promise<string[]> {
  const { violations } = await new AxeBuilder({ page }).analyze();
  return violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`);
}
const untouched = (page: Page) => page.evaluate(() => (window as unknown as { __e02?: number }).__e02 === undefined);
async function language(page: Page, lang: "de" | "en") {
  await page.evaluate(async (l) => {
    const path = "/src/i18n/index.ts";
    await (await import(/* @vite-ignore */ path)).setLanguage(l);
  }, lang);
}

// ---------------------------------------------------------------------------------------------------------------------
// Diagramm

const SET = { promptId: "system:page-embedding", promptVersion: "1", provider: "openai", model: "e", dimensions: 12, vectors: 20, selected: true };
/** Vier Cluster mit 8, 5, 3 und 2 Seiten und zwei Ausreißer. */
function diagram(): ClusterResult {
  const ids = [1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 3, 3, 3, 4, 4, -1, -1];
  const center: Record<string, [number, number]> = { 1: [0, 0], 2: [10, 0], 3: [0, 10], 4: [10, 10], "-1": [5, 25] };
  return {
    set: SET,
    options: { sampleSize: 5000, projection: "umap", preset: "balanced", custom: { nNeighbors: 15, minDist: 0.1, perplexity: 30 }, clustering: "kmeans", k: 4, minClusterSize: 15, seed: 1, segment: null },
    params: { nNeighbors: 15, minDist: 0.1, perplexity: 30 },
    k: 4,
    notices: [],
    clusters: [{ id: 1, count: 8 }, { id: 2, count: 5 }, { id: 3, count: 3 }, { id: 4, count: 2 }, { id: -1, count: 2 }],
    segments: [{ index: 0, name: EVIL, color: "#3366cc" }],
    urlIds: ids.map((_, i) => i + 1),
    addresses: ids.map((_, i) => `https://e.test/${String(i).padStart(2, "0")}${i === 0 ? EVIL : ""}`),
    x: ids.map((c, i) => center[c]![0] + (i % 3)),
    y: ids.map((c, i) => center[c]![1] + (i % 4)),
    cluster: ids,
    pages: ids.map((_, i) => ({ title: i === 0 ? EVIL : `Seite ${i}`, statusCode: 200, indexability: "Indexable", crawlDepth: 1, uniqueInlinks: 1, linkScore: 5, segment: i % 2 ? null : 0 })),
  };
}
class Core extends FakeVizCore {
  last: unknown = null;
  override async invoke(cmd: string, args: unknown, window = "main"): Promise<unknown> {
    if (cmd === "viz.cluster") this.last = args;
    if (cmd === "viz.clusterResult") {
      const r = diagram();
      return { ...r, options: { ...r.options, ...(this.last as { options: object }).options } };
    }
    if (cmd === "viz.clusterLinks") {
      const mode = (args as { mode: string }).mode;
      if (mode === "inlinks") return { urlIds: [2, 3, 9, 14], total: 6 };
      return mode === "outlinks" ? { urlIds: [2, 9, 14], total: 3 } : { urlIds: [], total: 0 };
    }
    if (cmd === "viz.clusterCsv") {
      const r = diagram();
      return ["# Method=UMAP", "Address,x,y,Cluster", ...r.addresses.map((a, i) => `"${a.replaceAll('"', '""')}",${r.x[i]},${r.y[i]},${r.cluster[i]}`), ""].join("\r\n");
    }
    return super.invoke(cmd, args, window);
  }
}

test.describe("Cluster-Diagramm", () => {
  let bridge: VizBridge;
  let core: Core;
  test.beforeEach(async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    core = new Core();
    const base = core.clusterInfo();
    core.clusterInfo = (): ClusterInfo => ({ ...base, sets: [SET], segments: diagram().segments });
    bridge = await startVizBridge(core);
    const { snapshotId } = (await core.invoke("viz.open", { kind: "contentCluster", rootUrlId: null })) as { snapshotId: string };
    const q = new URLSearchParams({ bridge: bridge.url, label: labelFor(snapshotId), snapshotId, kind: "contentCluster" });
    await page.goto(`/viz.html?${q.toString()}`);
    await page.waitForFunction(() => window.__osVizCluster?.points === 20);
    await language(page, "de");
  });
  test.afterEach(async () => { await bridge.stop(); });

  const legend = (page: Page) => page.locator(".os-viz-cluster-legend button");
  const state = (page: Page) => page.evaluate(() => ({ visible: window.__osVizCluster!.visible, links: window.__osVizCluster!.links }));
  const canvas = (page: Page) => page.locator("canvas.os-viz-canvas, .os-viz-canvas").first();

  // spec: INTEG-186
  // spec: UI-101
  // acceptance: independent
  test("Legende: Zahlen wie in der Datei, Klick und Alt-Klick per Maus und Tastatur, CSV immer vollständig, SVG nur sichtbare", async ({ page }) => {
    await expect(legend(page)).toHaveCount(5);
    const counts = await legend(page).locator(".os-viz-cluster-count").allInnerTexts();
    expect(counts).toEqual(["8", "5", "3", "2", "2"]);
    await expect(legend(page).last()).toContainText("Ausreißer");
    const csv = async () => {
      const [d] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "CSV", exact: true }).click()]);
      return (await readDownload(d)).toString("utf8");
    };
    const full = await csv();
    const perCluster = full.trimEnd().split("\r\n").slice(2).map((l) => l.split(",").at(-1));
    expect(["1", "2", "3", "4", "-1"].map((c) => String(perCluster.filter((x) => x === c).length))).toEqual(counts);

    await legend(page).nth(1).click();
    expect((await state(page)).visible).toBe(15);
    await expect(legend(page).nth(1)).toHaveAttribute("aria-pressed", "false");
    expect(await csv()).toBe(full);
    const svg = await page.evaluate(() => window.__osVizCluster!.svg());
    expect(svg).not.toContain("Cluster 2");
    expect(svg).toContain("Cluster 1");
    await legend(page).nth(1).focus();
    await page.keyboard.press("Space");
    expect((await state(page)).visible).toBe(20);

    const place = await page.evaluate(() => window.__osVizCluster!.screenOf(9));
    await legend(page).nth(1).click({ modifiers: ["Alt"] });
    expect((await state(page)).visible).toBe(5);
    expect(await page.evaluate(() => window.__osVizCluster!.screenOf(9))).toEqual(place);
    await legend(page).nth(1).click({ modifiers: ["Alt"] });
    expect((await state(page)).visible).toBe(20);
    await legend(page).nth(0).focus();
    await page.keyboard.press("Alt+Enter");
    expect((await state(page)).visible).toBe(8);
  });

  // spec: INTEG-186
  // spec: UI-090
  // acceptance: independent
  test("Suche findet ausgeblendete Cluster nicht; ausgegraute Einträge bleiben in der Legende", async ({ page }) => {
    const box = page.locator(".os-viz-search input");
    await box.fill("e.test/0");
    await expect(page.getByTestId("viz-search-count")).toContainText("10");
    await legend(page).nth(0).click();
    await expect(page.getByTestId("viz-search-count")).toContainText("2");
    await expect(legend(page)).toHaveCount(5);
  });

  // spec: INTEG-186
  // spec: UI-126
  // acceptance: independent
  test("nur mit der Tastatur: Punkt wählen, Menü öffnen, Links zeigen; Hinweise zu fehlenden Seiten", async ({ page }) => {
    await canvas(page).focus();
    await page.keyboard.press("PageDown");
    await expect(page.getByTestId("cluster-point")).toContainText("https://e.test/00");
    await page.keyboard.press("Shift+F10");
    await page.getByRole("menuitem", { name: "Inlinks zeigen", exact: true }).press("Enter");
    await expect.poll(async () => (await state(page)).links).toBe(4);
    await expect(page.getByTestId("cluster-links")).toContainText("2");
    await canvas(page).focus();
    await page.keyboard.press("Shift+F10");
    await page.getByRole("menuitem", { name: "Outlinks zeigen", exact: true }).press("Enter");
    await expect.poll(async () => (await state(page)).links).toBe(3);
    await canvas(page).focus();
    await page.keyboard.press("Shift+F10");
    await page.getByRole("menuitem", { name: "Inlinks aus demselben Cluster zeigen" }).press("Enter");
    await expect(page.getByTestId("cluster-links")).toContainText("Keine Inlinks aus demselben Cluster");
  });

  // spec: INTEG-186
  // spec: INTEG-189
  // spec: UI-126
  // acceptance: independent
  test("Einstellungen: Voreinstellung und „Benutzerdefiniert“, Grundlage der Cluster in beiden Sprachen, axe", async ({ page }) => {
    const texts = { de: ["k-means (auf den Vektoren)", "Dichtebasiert, HDBSCAN (auf der Projektion)", "Andere Projektion, andere Cluster"], en: ["k-means (on vectors)", "Density-based, HDBSCAN (on projection)", ""] };
    for (const lang of ["de", "en"] as const) {
      await language(page, lang);
      await expect(page.getByTestId("cluster-basis")).toContainText(texts[lang][0]!);
      expect(await serious(page), lang).toEqual([]);
      await page.locator(".os-viz-sidebar button:has(svg.lucide-settings)").click();
      const dialog = page.getByRole("dialog");
      await expect(dialog).toBeVisible();
      for (const text of texts[lang].slice(0, 2)) await expect(dialog.locator("option", { hasText: text! })).toHaveCount(1);
      expect(await serious(page), `${lang}, Dialog`).toEqual([]);
      await page.keyboard.press("Escape");
      await expect(dialog).toBeHidden();
    }
    await language(page, "de");
    await page.getByRole("button", { name: "Einstellungen …" }).click();
    const dialog = page.getByRole("dialog");
    const preset = dialog.getByLabel("Voreinstellung");
    await expect(preset).toHaveValue("balanced");
    const neighbors = dialog.getByLabel(/n_neighbors/);
    await expect(neighbors).toHaveValue("15");
    await preset.selectOption("local");
    await expect(neighbors).toHaveValue("5");
    await neighbors.fill("7");
    await neighbors.press("Tab");
    await expect(preset).toHaveValue("custom");
    await preset.selectOption("global");
    await expect(neighbors).toHaveValue("50");
    await dialog.getByLabel("Clusterverfahren").selectOption("hdbscan");
    await expect(dialog).toContainText(texts.de[2]!);
    await dialog.getByRole("button", { name: "Neu berechnen" }).click();
    await expect.poll(() => (core.last as { options: { preset: string; clustering: string } }).options).toMatchObject({ preset: "global", clustering: "hdbscan" });
    await expect(page.getByTestId("cluster-basis")).toContainText(texts.de[1]!);
    await expect(page.getByTestId("cluster-basis")).toContainText(texts.de[2]!);
  });

  // spec: INTEG-186
  // acceptance: independent
  test("Adressen, Titel und Segmentnamen erscheinen als Text", async ({ page }) => {
    await canvas(page).focus();
    await page.keyboard.press("PageDown");
    await expect(page.getByTestId("cluster-point")).toContainText(EVIL);
    const at = await page.evaluate(() => window.__osVizCluster!.screenOf(1));
    const area = (await canvas(page).boundingBox())!;
    await page.mouse.move(area.x + at![0], area.y + at![1]);
    const tip = page.locator(".os-viz-tip");
    await expect(tip).toContainText(EVIL);
    expect(await page.locator("img[src='x']").count()).toBe(0);
    const svg = await page.evaluate(() => {
      const doc = new DOMParser().parseFromString(window.__osVizCluster!.svg(), "image/svg+xml");
      return { broken: doc.getElementsByTagName("parsererror").length, img: doc.getElementsByTagName("img").length };
    });
    expect(svg).toEqual({ broken: 0, img: 0 });
    expect(await untouched(page)).toBe(true);
  });
});

// ---------------------------------------------------------------------------------------------------------------------
// Seitenleiste

test.describe("Semantische Suche in der Seitenleiste", () => {
  let bridge: FakeBridge;
  let seq: number;
  let enabled: boolean;
  const searches: unknown[] = [];
  test.beforeEach(async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    seq = tickFixture.seq;
    enabled = true;
    searches.length = 0;
    bridge = await startFakeBridge();
    const { core } = bridge;
    (core.settings as unknown as { aiApp: object }).aiApp = { previewEnabled: true };
    core.settings.general.language = "de";
    core.handlers.set("sidebar.overview", () => ({ summary: [], tabs: [] }));
    core.handlers.set("sidebar.issues", () => []);
    core.handlers.set("analysis.status", () => ({ running: false, steps: [] }));
    core.handlers.set("catalog.tabs", () => []);
    core.handlers.set("catalog.filterCounts", () => ({ version: 1, filters: [] }));
    core.handlers.set("ai.consentStatus", () => ({ requests: [], columns: [], rows: [] }));
    core.handlers.set("ai.semanticStatus", () => ({ enabled, missing: null, sets: [SET], statuses: { Success: 20 }, similarState: "ready", relevanceState: "ready", addressChanged: false, approximateAbove: null, minScore: 0.5 }));
    core.handlers.set("ai.semanticSearch", (args) => {
      searches.push(args);
      return { hits: [{ urlId: 1, address: `https://e.test/${EVIL}`, title: EVIL, score: 0.91 }, { urlId: 2, address: "https://e.test/b", title: null, score: 0.5 }], total: 2, searched: 20, model: "openai/e", costMicroUsd: 1 };
    });
  });
  test.afterEach(async () => { await bridge.stop(); });

  function emit() {
    seq += 1;
    const crawl = { ...tickFixture.crawl, phase: "completed", queued: 0, percent: 100 };
    bridge.core.emit("main", { kind: "tick", tick: { ...tickFixture, seq, countsVersion: seq, issuesVersion: seq, sidebarVersion: seq, crawl, views: [], ops: [], notices: [] } as unknown as Tick });
  }
  const tab = (page: Page) => page.locator(".os-sidebar [role=tab]", { hasText: /Semantische Suche|Semantic Search/ });
  async function open(page: Page) {
    await page.goto(`/?bridge=${encodeURIComponent(bridge.url)}`);
    await expect(page.locator('[data-sidebar-ready="true"]')).toBeVisible({ timeout: 30_000 });
  }
  /** Wählt den Tab, auch wenn er im Überlaufmenü der Leiste liegt. */
  async function choose(page: Page) {
    await expect(async () => {
      emit();
      if (await tab(page).isVisible()) await tab(page).click();
      else {
        await page.locator(".os-sidebar-tabs button[aria-haspopup]").last().click();
        await page.getByRole("menuitemradio", { name: /Semantische Suche|Semantic Search/ }).or(page.getByRole("menuitem", { name: /Semantische Suche|Semantic Search/ })).first().click({ timeout: 4_000 });
      }
      await expect(page.locator(".os-semantic-search")).toBeVisible({ timeout: 4_000 });
    }).toPass({ timeout: 30_000 });
  }

  // spec: UI-072
  // spec: UI-126
  // acceptance: independent
  test("Suche nur mit der Tastatur, Treffer als Text, axe in beiden Sprachen", async ({ page }) => {
    await open(page);
    await choose(page);
    const panel = page.locator(".os-semantic-search");
    await panel.getByRole("textbox", { name: "Suchanfrage" }).focus();
    await page.keyboard.type("Laufschuhe");
    await page.keyboard.press("Tab");
    await expect(panel.getByRole("textbox", { name: "Mindestscore" })).toBeFocused();
    await page.keyboard.press("Enter");
    const rows = panel.locator("tbody tr");
    await expect(rows).toHaveCount(2);
    expect(searches).toHaveLength(1);
    await expect(rows.first()).toContainText(EVIL);
    expect(await panel.locator("img").count()).toBe(0);
    expect(await untouched(page)).toBe(true);
    await rows.first().getByRole("button").focus();
    await expect(rows.first().getByRole("button")).toBeFocused();
    for (const lang of ["de", "en"] as const) {
      await language(page, lang);
      const { violations } = await new AxeBuilder({ page }).include(".os-sidebar").analyze();
      expect(violations.filter((v) => v.impact === "critical" || v.impact === "serious").map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`), lang).toEqual([]);
    }
    await expect(panel.getByRole("columnheader").first()).toHaveText("Address");
  });

  // spec: UI-072
  // acceptance: independent
  test("ohne eingeschaltete Embeddings kein Tab", async ({ page }) => {
    enabled = false;
    await open(page);
    emit();
    await expect.poll(() => bridge.core.calls.some((c) => c.cmd === "ai.semanticStatus")).toBe(true);
    await expect(tab(page)).toHaveCount(0);
  });
});
