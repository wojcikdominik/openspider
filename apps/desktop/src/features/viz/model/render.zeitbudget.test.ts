// Zeitbudget-Spur (fix-budget-lane, Entscheidung des Nutzers vom 30.11.2026): Diese Datei misst eine Wanduhr-Dauer gegen eine feste
// Grenze und läuft deshalb nicht in `npm run test`, sondern seriell in `npm run test:zeitbudget` (vitest.zeitbudget.config.ts).
// Der Test stand bisher unverändert in render.test.ts.
import { describe, expect, it } from "vitest";
import { genUiLarge, selectGraph } from "../fixtures/synthetic";
import { DEFAULT_STYLE, toSvg, type RenderState } from "./render";
import { buildScene, sceneBounds } from "./scene";
import { VizTree } from "./tree";
import { layoutTree, TREE_LAYOUT_DEFAULTS } from "./treeLayout";
import type { EncodeOptions } from "./encoding";

const FORCE: EncodeOptions = { layout: "force", colorMode: "indexability", palette: "standard", sizeByMetric: false, minRadius: 3, maxRadius: 30, r0: 14, f: 0.8 };
const TREE: EncodeOptions = { ...FORCE, layout: "tree" };

function state(k = 1, showLabels = false, width = 1200, height = 800): RenderState {
  return { t: { k, x: width / 2, y: height / 2 }, width, height, showLabels, highlights: new Set(), current: null, hovered: null };
}

describe("SVG-Export", () => {
  // spec: UI-146
  it("SVG-Export von 10 000 Knoten ≤ 5 s und ≤ 20 MB (gen-ui-large)", () => {
    const tree = VizTree.from(selectGraph(genUiLarge(), { budget: 10_000, expandDepth: 3, metric: "crawl_depth" }));
    const pos = layoutTree(tree, TREE_LAYOUT_DEFAULTS);
    const scene = buildScene(tree, pos, TREE, "path");
    const started = performance.now();
    const b = sceneBounds(scene);
    const k = 0.05;
    const view = { ...state(k, false, Math.ceil((b.maxX - b.minX) * k) + 200, Math.ceil((b.maxY - b.minY) * k) + 200), t: { k, x: 100 - b.minX * k, y: 100 - b.minY * k } };
    const svg = toSvg(scene, view, DEFAULT_STYLE);
    expect(performance.now() - started).toBeLessThan(5_000);
    expect(new Blob([svg]).size).toBeLessThan(20 * 1024 * 1024);
    expect((svg.match(/class="node/g) ?? []).length).toBe(10_000);
  });
});
