// Zeichnen des Cluster-Diagramms (INTEG-186) auf Canvas und als SVG 1.1. Punkte haben auf jeder Zoomstufe dieselbe Größe; die
// Gruppe steht in Farbe, Form und Nummer. Die Ausgabedateien enthalten zusätzlich die Legende der sichtbaren Gruppen.
import type { ScenePainter } from "../GraphCanvas";
import { cssToHex, DEFAULT_STYLE, escapeXml, inView, paintBackground, placeLabels, plaque, type RenderState, type RenderStyle } from "../model/render";
import type { Scene, SceneNode } from "../model/scene";
import { toScreen } from "../model/viewport";
import { POINT_PX, type ClusterScene, type Look, type Shape } from "./model";

export interface LegendRow { look: Look; text: string }

/** Eckpunkte um (0, 0) mit Halbmesser 1; Kreise haben keine. Flächen sind ungefähr gleich groß. */
const CORNERS: Record<Exclude<Shape, "circle">, readonly [number, number][]> = {
  square: [[-0.9, -0.9], [0.9, -0.9], [0.9, 0.9], [-0.9, 0.9]],
  triangle: [[0, -1.25], [1.15, 0.85], [-1.15, 0.85]],
  diamond: [[0, -1.3], [1.3, 0], [0, 1.3], [-1.3, 0]],
  triangleDown: [[0, 1.25], [1.15, -0.85], [-1.15, -0.85]],
  plus: [[-0.45, -1.2], [0.45, -1.2], [0.45, -0.45], [1.2, -0.45], [1.2, 0.45], [0.45, 0.45], [0.45, 1.2], [-0.45, 1.2], [-0.45, 0.45], [-1.2, 0.45], [-1.2, -0.45], [-0.45, -0.45]],
};

const num = (v: number) => String(Math.round(v * 100) / 100);

/** SVG-Element einer Form. */
export function shapeSvg(shape: Shape, x: number, y: number, r: number, attrs: string): string {
  if (shape === "circle") return `<circle cx="${num(x)}" cy="${num(y)}" r="${num(r)}" ${attrs}/>`;
  return `<path d="M${CORNERS[shape].map(([cx, cy]) => `${num(x + cx * r)} ${num(y + cy * r)}`).join("L")}Z" ${attrs}/>`;
}

/** Pfad einer Form für die Legende der Oberfläche. */
export function shapePath(shape: Shape, r: number): string | null {
  return shape === "circle" ? null : `M${CORNERS[shape].map(([x, y]) => `${num(x * r)} ${num(y * r)}`).join("L")}Z`;
}

function trace(ctx: CanvasRenderingContext2D, shape: Shape, x: number, y: number, r: number): void {
  if (shape === "circle") {
    ctx.moveTo(x + r, y);
    ctx.arc(x, y, r, 0, Math.PI * 2);
    return;
  }
  CORNERS[shape].forEach(([cx, cy], i) => (i ? ctx.lineTo(x + cx * r, y + cy * r) : ctx.moveTo(x + cx * r, y + cy * r)));
  ctx.closePath();
}

const LEGEND_ROW = 18;
const LEGEND_MAX = 30;
/** Geschätzte Breite bei 11 px; die Oberfläche misst keine Texte (UI-038). */
const legendWidth = (text: string) => text.length * 6.4;

export function clusterPainter(legend: readonly LegendRow[], title: string): ScenePainter {
  const rows = legend.slice(0, LEGEND_MAX);
  const caption = legend.length > rows.length ? `${title} (+${legend.length - rows.length})` : title;
  const box = (width: (text: string) => number) => ({ x: 12, y: 12, w: Math.max(width(caption), ...rows.map((r) => width(r.text) + 18)) + 16, h: (rows.length + 1) * LEGEND_ROW + 10 });
  const dimmed = (s: RenderState, n: SceneNode) => !!s.overlay && !s.overlay.connected.has(n.id);
  /** Reihenfolge: Ausreißer unten, verbundene Punkte oben. */
  const visible = (base: Scene, s: RenderState) => {
    const scene = base as ClusterScene;
    const list = inView(scene, s).map((n) => ({ n, look: scene.looks[scene.index.get(n.id)!]!, at: toScreen(s.t, n.x, n.y) }));
    const order = (e: (typeof list)[number]) => (dimmed(s, e.n) ? 0 : e.look.hollow ? 1 : 2);
    return list.sort((a, b) => order(a) - order(b));
  };
  const lines = (scene: Scene, s: RenderState) =>
    (s.overlay?.edges ?? []).map(([a, b, kind]) => {
      const [from, to] = [scene.nodes[a]!, scene.nodes[b]!];
      return { kind, from: toScreen(s.t, from.x, from.y), to: toScreen(s.t, to.x, to.y) };
    });
  const numbers = (scene: Scene, s: RenderState) =>
    (scene as ClusterScene).labels.map((l) => {
      const [x, y] = toScreen(s.t, l.x, l.y);
      const text = String(l.cluster);
      const w = text.length * 7 + 8;
      return { text, x: x - w / 2, y: y - 8, w, h: 16 };
    });

  return {
    draw(ctx, scene, s, style, dpr, file) {
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      paintBackground(ctx, s.width, s.height, style);
      const points = visible(scene, s);
      const ring = points.length <= 5_000;
      const paint = (list: typeof points) => {
        // Gleiche Farbe, Form und Füllung in einem Pfad: 50.000 Punkte bleiben flüssig.
        const groups = new Map<string, typeof points>();
        for (const p of list) {
          const key = `${dimmed(s, p.n) ? style.dim : p.n.fill}|${p.look.shape}|${p.look.hollow}`;
          const same = groups.get(key);
          if (same) same.push(p);
          else groups.set(key, [p]);
        }
        for (const [key, same] of groups) {
          const [color, shape, hollow] = key.split("|") as [string, Shape, string];
          ctx.beginPath();
          for (const p of same) trace(ctx, shape, p.at[0], p.at[1], hollow === "true" ? POINT_PX - 1 : POINT_PX);
          if (hollow === "true") {
            ctx.lineWidth = 1.2;
            ctx.strokeStyle = color;
            ctx.stroke();
            continue;
          }
          ctx.fillStyle = color;
          ctx.fill();
          if (ring) {
            ctx.lineWidth = 1;
            ctx.strokeStyle = style.background;
            ctx.stroke();
          }
        }
      };
      // Links liegen über den ausgegrauten Punkten und unter den verbundenen.
      paint(points.filter((p) => dimmed(s, p.n)));
      const links = lines(scene, s);
      for (const kind of ["inlink", "outlink"] as const) {
        ctx.beginPath();
        for (const l of links) if (l.kind === kind) { ctx.moveTo(...l.from); ctx.lineTo(...l.to); }
        ctx.setLineDash(kind === "outlink" ? [6, 3] : []);
        ctx.strokeStyle = kind === "inlink" ? style.inlink : style.outlink;
        ctx.globalAlpha = links.length > 60 ? 0.4 : 0.85;
        ctx.lineWidth = 1.4;
        ctx.stroke();
      }
      ctx.setLineDash([]);
      ctx.globalAlpha = 1;
      paint(points.filter((p) => !dimmed(s, p.n)));
      for (const p of points) {
        const hit = s.highlights.has(p.n.id) || p.n.id === s.current;
        if (!hit && p.n.id !== s.hovered) continue;
        ctx.beginPath();
        ctx.arc(p.at[0], p.at[1], POINT_PX + (p.n.id === s.current ? 5 : 3), 0, Math.PI * 2);
        ctx.lineWidth = p.n.id === s.current ? 3 : 2;
        ctx.strokeStyle = hit ? style.accent : style.text;
        ctx.stroke();
      }
      ctx.font = `600 11px ${style.fontFamily}`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      const labels = numbers(scene, s);
      for (const i of placeLabels(labels)) {
        const l = labels[i]!;
        plaque(ctx, l, 4, style.plaque, style.plaqueBorder, 1);
        ctx.fillStyle = style.text;
        ctx.fillText(l.text, l.x + l.w / 2, l.y + 8);
      }
      if (file && rows.length) {
        ctx.textAlign = "left";
        ctx.font = `11px ${style.fontFamily}`;
        const b = box(legendWidth);
        plaque(ctx, b, 4, style.plaque, style.plaqueBorder, 1);
        ctx.fillStyle = style.text;
        ctx.fillText(caption, b.x + 8, b.y + 5 + LEGEND_ROW / 2);
        rows.forEach((r, i) => {
          const y = b.y + 5 + LEGEND_ROW * (i + 1.5);
          ctx.beginPath();
          trace(ctx, r.look.shape, b.x + 13, y, POINT_PX);
          ctx.fillStyle = r.look.color;
          ctx.strokeStyle = r.look.color;
          if (r.look.hollow) ctx.stroke();
          else ctx.fill();
          ctx.fillStyle = style.text;
          ctx.fillText(r.text, b.x + 26, y);
        });
      }
      ctx.setTransform(1, 0, 0, 1, 0, 0);
    },

    svg(scene, s, style: RenderStyle) {
      const hex = (color: string, fallback: string) => cssToHex(color, fallback);
      const [w, h] = [Math.round(s.width), Math.round(s.height)];
      const text = hex(style.text, DEFAULT_STYLE.text);
      const font = `font-family="${escapeXml(style.fontFamily)}" font-size="11" fill="${text}"`;
      const out = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        `<svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">`,
        `<rect x="0" y="0" width="${w}" height="${h}" fill="${hex(style.background, DEFAULT_STYLE.background)}"/>`,
      ];
      const points = visible(scene, s);
      const paint = (look: Look, color: string) => (look.hollow ? `fill="none" stroke="${color}" stroke-width="1.2"` : `fill="${color}"`);
      const add = (faded: boolean) => {
        for (const p of points) {
          if (dimmed(s, p.n) !== faded) continue;
          const color = hex(dimmed(s, p.n) ? style.dim : p.n.fill, DEFAULT_STYLE.dim);
          out.push(shapeSvg(p.look.shape, p.at[0], p.at[1], p.look.hollow ? POINT_PX - 1 : POINT_PX, `class="point" ${paint(p.look, color)}`));
        }
      };
      add(true);
      for (const l of lines(scene, s)) {
        const color = l.kind === "inlink" ? hex(style.inlink, DEFAULT_STYLE.inlink) : hex(style.outlink, DEFAULT_STYLE.outlink);
        const dash = l.kind === "outlink" ? ' stroke-dasharray="6 3"' : "";
        out.push(`<line class="${l.kind}" x1="${num(l.from[0])}" y1="${num(l.from[1])}" x2="${num(l.to[0])}" y2="${num(l.to[1])}" stroke="${color}" stroke-width="1.4"${dash}/>`);
      }
      add(false);
      const frame = `fill="${hex(style.plaque, DEFAULT_STYLE.plaque)}" stroke="${hex(style.plaqueBorder, DEFAULT_STYLE.plaqueBorder)}"`;
      const labels = numbers(scene, s);
      for (const i of placeLabels(labels)) {
        const l = labels[i]!;
        out.push(`<rect x="${num(l.x)}" y="${num(l.y)}" width="${l.w}" height="${l.h}" rx="4" ${frame}/>`, `<text class="number" x="${num(l.x + l.w / 2)}" y="${num(l.y + 12)}" text-anchor="middle" ${font}>${l.text}</text>`);
      }
      if (rows.length) {
        const b = box(legendWidth);
        out.push(`<g class="legend"><rect x="${b.x}" y="${b.y}" width="${num(b.w)}" height="${b.h}" rx="4" ${frame}/>`, `<text x="${b.x + 8}" y="${b.y + 18}" ${font}>${escapeXml(caption)}</text>`);
        rows.forEach((r, i) => {
          const y = b.y + 5 + LEGEND_ROW * (i + 1.5);
          out.push(shapeSvg(r.look.shape, b.x + 13, y, POINT_PX, paint(r.look, r.look.color)), `<text class="entry" x="${b.x + 26}" y="${num(y + 4)}" ${font}>${escapeXml(r.text)}</text>`);
        });
        out.push("</g>");
      }
      out.push("</svg>");
      return out.join("\n");
    },
  };
}
