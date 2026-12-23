// Cluster-Diagramm für Tests ohne Kern: vier Gruppen und Ausreißer an festen Stellen, Antworten wie `viz.cluster*`.
import type { ClusterInfo, ClusterOptions, ClusterResult, LinkMode, PageRow } from "../cluster/model";

export const CLUSTER_DEFAULTS: ClusterOptions = { sampleSize: 5_000, projection: "umap", preset: "balanced", custom: { nNeighbors: 15, minDist: 0.1, perplexity: 30 }, clustering: "kmeans", k: null, minClusterSize: 15, seed: 1, segment: null };
const set = (provider: string, model: string, dimensions: number, selected: boolean, vectors = 0) => ({ promptId: "system:page-embedding", promptVersion: "1", provider, model, dimensions, vectors, selected });
const SEGMENTS = [{ index: 0, name: "Blog", color: "#3366cc" }, { index: 1, name: "Shop", color: "#b3541e" }];

export function clusterInfo(points: number): ClusterInfo {
  return {
    missing: null,
    sets: [set("openai", "text-embedding-3-small", 1536, true, points), set("ollama", "nomic-embed-text", 768, false, points)],
    segments: SEGMENTS,
    defaults: CLUSTER_DEFAULTS,
    presets: { local: { nNeighbors: 5, minDist: 0, perplexity: 5 }, balanced: { nNeighbors: 15, minDist: 0.1, perplexity: 30 }, global: { nNeighbors: 50, minDist: 0.5, perplexity: 50 } },
    limits: { sampleSize: [100, 50_000], k: [1, 100], minClusterSize: [2, 1_000], nNeighbors: [2, 200], minDist: [0, 0.99], perplexity: [2, 100] },
  };
}

const CENTERS = [[0, 0], [9, 1], [2, 8], [10, 9]] as const;
const TOPICS = ["laufschuhe", "training", "ernaehrung", "wettkampf"] as const;

/** `n` Punkte: Gruppen 1 bis 4 im Verhältnis 4:3:2:1, jeder zwanzigste Punkt ist ein Ausreißer. */
export function clusterResult(n: number, options: ClusterOptions, model = "text-embedding-3-small"): ClusterResult {
  let state = options.seed + (options.projection === "tsne" ? 77 : 0);
  const random = () => ((state = (state * 1_103_515_245 + 12_345) % 2 ** 31) / 2 ** 31);
  const rows: { address: string; x: number; y: number; cluster: number; page: PageRow }[] = [];
  for (let i = 0; i < n; i++) {
    const noise = i % 20 === 19;
    const c = [0, 0, 0, 0, 1, 1, 1, 2, 2, 3][i % 10]!;
    const [cx, cy] = CENTERS[c]!;
    const angle = random() * Math.PI * 2;
    const radius = (random() + random()) * 1.1;
    const segment = i % 3 === 2 ? null : i % 3;
    if (options.segment !== null && segment !== options.segment) continue;
    rows.push({
      address: `https://shop.test/${segment === 0 ? "blog" : TOPICS[c]}/${TOPICS[c]}-${String(i).padStart(5, "0")}`,
      x: noise ? random() * 14 - 2 : cx + Math.cos(angle) * radius,
      y: noise ? random() * 14 - 2 : cy + Math.sin(angle) * radius,
      cluster: noise ? -1 : c + 1,
      page: { title: `${TOPICS[c]} ${i}`, statusCode: 200, indexability: "Indexable", crawlDepth: 1 + (i % 4), uniqueInlinks: i % 17, linkScore: 1 + (i % 90), segment },
    });
  }
  rows.sort((a, b) => (a.address < b.address ? -1 : 1));
  const counts = new Map<number, number>();
  for (const r of rows) counts.set(r.cluster, (counts.get(r.cluster) ?? 0) + 1);
  return {
    set: set("openai", model, 1536, true, n),
    options,
    params: options.custom,
    k: options.clustering === "kmeans" ? 4 : null,
    notices: [],
    clusters: [1, 2, 3, 4, -1].filter((id) => counts.has(id)).map((id) => ({ id, count: counts.get(id)! })),
    segments: SEGMENTS,
    urlIds: rows.map((_, i) => i + 1),
    addresses: rows.map((r) => r.address),
    x: rows.map((r) => r.x),
    y: rows.map((r) => r.y),
    cluster: rows.map((r) => r.cluster),
    pages: rows.map((r) => r.page),
  };
}

/** Links des ersten Punkts jeder Gruppe wie in der Spec: vier eingehende (zwei aus der eigenen Gruppe), drei ausgehende, eine Seite fehlt im Diagramm. */
export function clusterLinks(result: ClusterResult, urlId: number, mode: LinkMode): { urlIds: number[]; total: number } {
  const own = result.cluster[urlId - 1];
  const others = result.urlIds.filter((id) => id !== urlId);
  const same = others.filter((id) => result.cluster[id - 1] === own && own !== -1).slice(0, 2);
  const rest = others.filter((id) => result.cluster[id - 1] !== own).slice(0, 2);
  if (mode === "inlinksWithinCluster") return { urlIds: same, total: same.length };
  return mode === "inlinks" ? { urlIds: [...same, ...rest], total: 5 } : { urlIds: [...same, rest[0]!], total: 3 };
}
