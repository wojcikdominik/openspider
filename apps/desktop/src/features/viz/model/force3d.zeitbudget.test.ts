// Zeitbudget-Spur (fix-budget-lane, Entscheidung des Nutzers vom 30.11.2026): Diese Datei misst eine Wanduhr-Dauer gegen eine feste
// Grenze und läuft deshalb nicht in `npm run test`, sondern seriell in `npm run test:zeitbudget` (vitest.zeitbudget.config.ts).
// Der Test stand bisher unverändert in force3d.test.ts.
import { describe, expect, it } from "vitest";
import { genUiLarge, selectGraph } from "../fixtures/synthetic";
import { depthRadius } from "./encoding";
import type { ForceInput } from "./force";
import { ForceSim3D } from "./force3d";
import { VizTree } from "./tree";

function input(tree: VizTree, seed = 1): ForceInput {
  const ids = tree.visible();
  const at = new Map(ids.map((id, i) => [id, i]));
  const parent = new Int32Array(ids.map((id) => at.get(tree.get(id)!.parent ?? Number.NaN) ?? -1));
  const radius = new Float64Array(ids.map((id) => depthRadius(tree.get(id)!.level)));
  return { parent, radius, params: { repulsion: 60, springLength: 30, seed, allowOverlap: true }, dims: 3 };
}
const large = (n: number) => VizTree.from(selectGraph(genUiLarge([1, 40, n - 41]), { budget: 100_000, expandDepth: 1_000_000, metric: "crawl_depth" }));

describe("3D-Layout (Octree-Barnes-Hut)", () => {
  // Testannahme: 2 000 ms je Schritt stehen nicht in der Spec („Großzügige Grenze“).
  // spec: UI-098
  // spec: UI-146 [M3]
  it("10 000 Knoten: ein Schritt bleibt im Richtwert (Leistungsmessung 100 000 Knoten siehe Bericht v02)", () => {
    const sim = new ForceSim3D(input(large(10_000)));
    const start = performance.now();
    sim.step();
    sim.step();
    const perStep = (performance.now() - start) / 2;
    expect(sim.n).toBe(10_000);
    expect(Array.from(sim.pos.subarray(0, 30)).every(Number.isFinite)).toBe(true);
    // Großzügige Grenze (CI-Rauschen); der Wert erscheint im Testprotokoll.
    console.info(`3D-Layout 10 000 Knoten: ${perStep.toFixed(1)} ms/Schritt`);
    expect(perStep).toBeLessThan(2_000);
  });
});
