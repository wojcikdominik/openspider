// Cluster-Diagramm (INTEG-186, INTEG-189, UI-101): Datenform der Commands `viz.cluster*`, Einstellungen und die Szene daraus.
import type { EmbeddingSet } from "../../ai/semantic/api";
import type { Scene, SceneNode } from "../model/scene";
import type { SearchState } from "../model/search";

export type Projection = "umap" | "tsne";
export type PresetId = "local" | "balanced" | "global" | "custom";
export type Clustering = "kmeans" | "hdbscan";
export interface ProjectionParams { nNeighbors: number; minDist: number; perplexity: number }
export interface ClusterOptions {
  sampleSize: number;
  projection: Projection;
  preset: PresetId;
  custom: ProjectionParams;
  clustering: Clustering;
  /** `null` = nach der Zahl der Seiten. */
  k: number | null;
  minClusterSize: number;
  seed: number;
  segment: number | null;
}
export interface SegmentRow { index: number; name: string; color: string }
export type Range = [number, number];
export interface ClusterInfo {
  missing: string | null;
  sets: EmbeddingSet[];
  segments: SegmentRow[];
  defaults: ClusterOptions;
  presets: Record<Exclude<PresetId, "custom">, ProjectionParams>;
  limits: { sampleSize: Range; k: Range; minClusterSize: Range; nNeighbors: Range; minDist: Range; perplexity: Range };
}
export interface PageRow { title: string | null; statusCode: number | null; indexability: string | null; crawlDepth: number | null; uniqueInlinks: number | null; linkScore: number | null; segment: number | null }
export type ClusterNotice =
  | { code: "sampled"; shown: number; total: number }
  | { code: "perplexityLimited" | "neighborsLimited" | "clustersLimited"; from: number; to: number }
  | { code: "noClusters" };
export interface ClusterResult {
  set: EmbeddingSet;
  options: ClusterOptions;
  params: ProjectionParams;
  k: number | null;
  notices: ClusterNotice[];
  clusters: { id: number; count: number }[];
  segments: SegmentRow[];
  urlIds: number[];
  addresses: string[];
  x: number[];
  y: number[];
  cluster: number[];
  pages: PageRow[];
}
export type LinkMode = "inlinks" | "outlinks" | "inlinksWithinCluster";
export interface ClusterLinks { urlId: number; mode: LinkMode; urlIds: number[]; total: number }

export const NOISE = -1;

/** Wirksame Parameter; Voreinstellungen haben Vorrang vor den freien Werten. */
export function paramsOf(options: ClusterOptions, info: ClusterInfo): ProjectionParams {
  return options.preset === "custom" ? options.custom : info.presets[options.preset];
}

/** Ein von Hand geänderter Parameter macht aus der Voreinstellung „Benutzerdefiniert“ (INTEG-189). */
export function withParam(options: ClusterOptions, info: ClusterInfo, patch: Partial<ProjectionParams>): ClusterOptions {
  return { ...options, preset: "custom", custom: { ...paramsOf(options, info), ...patch } };
}

export type Shape = "circle" | "square" | "triangle" | "diamond" | "triangleDown" | "plus";
const SHAPES: readonly Shape[] = ["circle", "square", "triangle", "diamond", "triangleDown", "plus"];
export type ClusterPalette = "standard" | "colorblind";
export type ClusterColor = "cluster" | "segment";
export interface Look { color: string; shape: Shape; hollow: boolean }

// Farben in fester Reihenfolge, je Hintergrund eigene Stufen. Farbe und Form laufen getrennt weiter: Kein Paar kommt vor der 25.
// Gruppe zweimal vor. Das Schema für Farbfehlsichtige hat nur drei Farben, die sich paarweise für jede Form der
// Farbfehlsichtigkeit unterscheiden; dort trägt die Form den Rest.
const COLORS: Record<ClusterPalette, Record<"light" | "dark", readonly string[]>> = {
  standard: {
    light: ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"],
    dark: ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"],
  },
  colorblind: {
    light: ["#257de0", "#f47230", "#00b894"],
    dark: ["#338ced", "#e76624", "#00a888"],
  },
};

/** Aussehen einer Gruppe (ab 1); Ausreißer sind hohle graue Kreise. */
export function lookOf(cluster: number, palette: ClusterPalette, dark: boolean, muted: string): Look {
  if (cluster < 1) return { color: muted, shape: "circle", hollow: true };
  const colors = COLORS[palette][dark ? "dark" : "light"];
  const i = cluster - 1;
  const shape = palette === "colorblind" ? Math.floor(i / colors.length) : i;
  return { color: colors[i % colors.length]!, shape: SHAPES[shape % SHAPES.length]!, hollow: false };
}

/** Halbmesser eines Punkts in Bildschirm-px. */
export const POINT_PX = 4;
/** Breite der Anordnung in Weltkoordinaten. */
const WORLD = 1_000;

export interface ClusterScene extends Scene {
  looks: Look[];
  /** Mitte je sichtbarer Gruppe für die Nummer auf der Fläche. */
  labels: { cluster: number; x: number; y: number }[];
}

export interface SceneOptions { hidden: ReadonlySet<number>; palette: ClusterPalette; colorBy: ClusterColor; dark: boolean; muted: string }

const median = (values: number[]): number => values.sort((a, b) => a - b)[Math.floor(values.length / 2)] ?? 0;

/** Sichtbare Punkte. Lage und Aussehen eines Punkts hängen nicht davon ab, welche Gruppen ausgeblendet sind. */
export function clusterScene(result: ClusterResult, o: SceneOptions): ClusterScene {
  let [minX, maxX, minY, maxY] = [Infinity, -Infinity, Infinity, -Infinity];
  for (let i = 0; i < result.x.length; i++) {
    minX = Math.min(minX, result.x[i]!); maxX = Math.max(maxX, result.x[i]!);
    minY = Math.min(minY, result.y[i]!); maxY = Math.max(maxY, result.y[i]!);
  }
  const scale = WORLD / Math.max(maxX - minX, maxY - minY, 1e-9);
  const looks = new Map<number, Look>();
  for (const c of result.clusters) looks.set(c.id, lookOf(c.id, o.palette, o.dark, o.muted));
  const segments = new Map(result.segments.map((s) => [s.index, s.color]));
  const nodes: SceneNode[] = [];
  const index = new Map<number, number>();
  const shown: Look[] = [];
  const members = new Map<number, [number[], number[]]>();
  for (let i = 0; i < result.urlIds.length; i++) {
    const cluster = result.cluster[i]!;
    if (o.hidden.has(cluster)) continue;
    const look = looks.get(cluster)!;
    const color = o.colorBy === "segment" ? segments.get(result.pages[i]?.segment ?? -1) ?? o.muted : look.color;
    // Bildschirmkoordinaten wachsen nach unten, die der Datei nach oben.
    const [x, y] = [(result.x[i]! - minX) * scale, (maxY - result.y[i]!) * scale];
    index.set(result.urlIds[i]!, nodes.length);
    nodes.push({ id: result.urlIds[i]!, x, y, r: POINT_PX, fill: color, stroke: null, dashed: false, hollow: look.hollow, capped: false, badge: 0, label: result.addresses[i]! });
    shown.push(look);
    if (cluster !== NOISE) {
      const m = members.get(cluster) ?? [[], []];
      m[0].push(x); m[1].push(y);
      members.set(cluster, m);
    }
  }
  const labels = [...members].map(([cluster, [xs, ys]]) => ({ cluster, x: median(xs), y: median(ys) })).sort((a, b) => a.cluster - b.cluster);
  return { nodes, index, edges: [], stats: { maxMetric: 0, minColor: 0, maxColor: 0 }, looks: shown, labels };
}

/** Suche über die sichtbaren Punkte (UI-090); ausgeblendete Gruppen zählen nicht. */
export function searchPoints(scene: Scene | null, query: string): SearchState {
  const q = query.trim().toLowerCase();
  const matches = q && scene ? scene.nodes.filter((n) => n.label.toLowerCase().includes(q)).map((n) => n.id) : [];
  return { query, matches, index: matches.length ? 0 : -1 };
}

/** Nächster Punkt für die Tastatur: der Reihe nach durch die Gruppen, innerhalb nach Adresse. */
export function neighbourPoint(result: ClusterResult, hidden: ReadonlySet<number>, current: number | null, dir: 1 | -1): number | null {
  const rank = new Map(result.clusters.map((c, i) => [c.id, i]));
  const order = result.urlIds.map((_, i) => i).filter((i) => !hidden.has(result.cluster[i]!)).sort((a, b) => rank.get(result.cluster[a]!)! - rank.get(result.cluster[b]!)! || a - b);
  if (!order.length) return null;
  const at = current === null ? -1 : order.findIndex((i) => result.urlIds[i] === current);
  const next = at < 0 ? (dir > 0 ? 0 : order.length - 1) : (at + dir + order.length) % order.length;
  return result.urlIds[order[next]!]!;
}

/** Klick auf einen Legendeneintrag; `only` (Alt-Klick) lässt nur diesen übrig bzw. zeigt wieder alle. */
export function toggleCluster(hidden: ReadonlySet<number>, all: readonly number[], id: number, only: boolean): ReadonlySet<number> {
  if (only) {
    const others = all.filter((c) => c !== id);
    const alone = !hidden.has(id) && others.every((c) => hidden.has(c));
    return new Set(alone ? [] : others);
  }
  const next = new Set(hidden);
  if (!next.delete(id)) next.add(id);
  return next;
}
