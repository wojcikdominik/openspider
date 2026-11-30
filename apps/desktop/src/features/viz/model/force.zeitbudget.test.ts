// Zeitbudget-Spur (fix-budget-lane, Entscheidung des Nutzers vom 30.11.2026): Diese Datei misst eine Wanduhr-Dauer gegen eine feste
// Grenze und läuft deshalb nicht in `npm run test`, sondern seriell in `npm run test:zeitbudget` (vitest.zeitbudget.config.ts).
// Der Test stand bisher unverändert in force.test.ts.
import { describe, expect, it } from "vitest";
import { genUiLarge, selectGraph } from "../fixtures/synthetic";
import type { ForceInput, ForceReply } from "./force";
import { inlineRunner } from "./forceRunner";
import { VizTree } from "./tree";
import { depthRadius } from "./encoding";

function input(tree: VizTree, seed = 1): ForceInput {
  const ids = tree.visible();
  const at = new Map(ids.map((id, i) => [id, i]));
  const parent = new Int32Array(ids.map((id) => at.get(tree.get(id)!.parent ?? Number.NaN) ?? -1));
  const radius = new Float64Array(ids.map((id) => depthRadius(tree.get(id)!.level)));
  return { parent, radius, params: { repulsion: 60, springLength: 30, seed, allowOverlap: false } };
}

describe("kraftgerichtetes Layout", () => {
  // spec: UI-146
  it("Layout läuft in Zeitscheiben (blockiert nicht) und konvergiert für 2 000 Knoten deutlich unter 10 s", async () => {
    const tree = VizTree.from(selectGraph(genUiLarge([1, 40, 1959]), { budget: 10_000, expandDepth: 9, metric: "crawl_depth" }));
    const started = performance.now();
    const done = await new Promise<ForceReply>((resolve) => {
      const runner = inlineRunner((r) => r.type === "done" && resolve(r));
      runner.start(input(tree));
    });
    expect(done.type).toBe("done");
    expect(performance.now() - started).toBeLessThan(10_000);
  }, 20_000);
});
