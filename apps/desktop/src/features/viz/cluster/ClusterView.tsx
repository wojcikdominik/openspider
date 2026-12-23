// Content-Cluster-Diagramm im Visualisierungsfenster (INTEG-186, INTEG-188, INTEG-189, UI-101): Seiten nach Ähnlichkeit ihrer
// Texte angeordnet, gefärbt nach Gruppe. Gerechnet wird im Kern (`viz.cluster`); hier stehen Bedienung und Darstellung.
import { ChevronDown, ChevronUp, Settings } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { getFormatters, useT } from "../../../i18n";
import { eventBus } from "../../../ipc/events";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import { op } from "../../../ipc/op";
import { viz } from "../../../ipc/viz";
import { Banner, Button, ContextMenu, EmptyState, IconButton, ProgressBar, SearchField, type MenuEntry } from "../../../ui/primitives";
import { setKey, setLabel, type EmbeddingSet } from "../../ai/semantic/api";
import { errorText } from "../../ai/semantic/state";
import { saveBlob, svgBlob, useRenderStyle } from "../exporters";
import { GraphCanvas, type GraphCanvasHandle } from "../GraphCanvas";
import { sceneBounds, type SceneOverlay } from "../model/scene";
import { current as currentMatch, EMPTY_SEARCH, step as stepSearch, type SearchState } from "../model/search";
import { centerOn, fitBounds, toScreen } from "../model/viewport";
import { Section, SelectField } from "../Sidebar";
import { clusterScene, lookOf, neighbourPoint, NOISE, searchPoints, toggleCluster, type ClusterColor, type ClusterInfo, type ClusterLinks, type ClusterNotice, type ClusterOptions, type ClusterPalette, type ClusterResult, type LinkMode, type Look } from "./model";
import { clusterPainter, shapePath } from "./render";
import { SettingsDialog } from "./SettingsDialog";

const NOTHING: ReadonlySet<number> = new Set();

/** Testzugang (nur Entwicklungs-/E2E-Build). */
export interface ClusterDebug {
  points: number;
  visible: number;
  clusters: { id: number; count: number }[];
  links: number;
  svg(): string;
  screenOf(id: number): [number, number] | null;
  result: ClusterResult | null;
}
declare global {
  interface Window {
    __osVizCluster?: ClusterDebug;
  }
}

function Mark({ look }: { look: Look }) {
  const paint = look.hollow ? { fill: "none", stroke: look.color, strokeWidth: 1.4 } : { fill: look.color };
  const path = shapePath(look.shape, 5);
  return <svg width="16" height="16" viewBox="-8 -8 16 16" aria-hidden>{path ? <path d={path} {...paint} /> : <circle r={5} {...paint} />}</svg>;
}

export function ClusterView({ snapshotId, generation }: { snapshotId: string; generation: number }) {
  const t = useT();
  const fmt = getFormatters();
  const style = useRenderStyle(1);
  const [info, setInfo] = useState<ClusterInfo | null>(null);
  const [options, setOptions] = useState<ClusterOptions | null>(null);
  const [set, setSet] = useState<EmbeddingSet | null>(null);
  const [result, setResult] = useState<ClusterResult | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [cancelled, setCancelled] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [settings, setSettings] = useState(false);
  const [hidden, setHidden] = useState<ReadonlySet<number>>(NOTHING);
  const [palette, setPalette] = useState<ClusterPalette>("standard");
  const [colorBy, setColorBy] = useState<ClusterColor>("cluster");
  const [search, setSearch] = useState<SearchState>(EMPTY_SEARCH);
  const [point, setPoint] = useState<number | null>(null);
  const [menuTarget, setMenuTarget] = useState<number | null>(null);
  const [links, setLinks] = useState<ClusterLinks | null>(null);
  const canvas = useRef<GraphCanvasHandle>(null);
  const run = useRef(0);
  const opId = useRef<string | null>(null);

  // Stand der Operationen aus den Ticks: Eine kurze Rechnung kann fertig sein, bevor ihre Kennung hier ankommt.
  const ops = useRef(new Map<string, OpStatus>());
  const waiting = useRef(new Map<string, (status: OpStatus) => void>());
  useEffect(() => eventBus.on("tick", (tick) => {
    for (const status of tick.ops) {
      ops.current.set(status.opId, status);
      waiting.current.get(status.opId)?.(status);
    }
  }), []);

  const stop = useCallback(() => {
    run.current++;
    if (opId.current) void op.cancel({ opId: opId.current }).catch(() => undefined);
    opId.current = null;
    setProgress(null);
  }, []);
  useEffect(() => stop, [stop]);

  const compute = useCallback(async (next: ClusterOptions, from: EmbeddingSet | null) => {
    stop();
    const mine = run.current;
    const live = () => run.current === mine;
    setProgress(0); setError(null); setCancelled(false);
    try {
      const handle = await viz.cluster({ snapshotId, options: next, ...(from ? { set: from } : {}) } as unknown as JsonValue);
      if (!live()) return void op.cancel({ opId: handle.opId }).catch(() => undefined);
      opId.current = handle.opId;
      const status = await new Promise<OpStatus>((resolve) => {
        const take = (s: OpStatus) => {
          if (s.state !== "running") return resolve(s);
          if (live()) setProgress(s.done);
        };
        waiting.current.set(handle.opId, take);
        const known = ops.current.get(handle.opId);
        if (known) take(known);
      });
      waiting.current.delete(handle.opId);
      ops.current.delete(handle.opId);
      if (!live()) return;
      opId.current = null;
      if (status.state !== "done") {
        if (status.error) setError(errorText(status.error));
        return;
      }
      const found = (await viz.clusterResult({ snapshotId })) as unknown as ClusterResult | null;
      if (!live() || !found) return;
      setResult(found);
      setHidden(NOTHING); setLinks(null); setPoint(null); setMenuTarget(null);
      canvas.current?.resetView();
    } catch (e) {
      if (live()) setError(errorText(e));
    } finally {
      if (live()) setProgress(null);
    }
  }, [snapshotId, stop]);

  // Öffnen und „Aktualisieren“ (UI-090): Angaben der Datei neu lesen und mit den bisherigen Einstellungen rechnen.
  const chosen = useRef<{ options: ClusterOptions | null; set: EmbeddingSet | null }>({ options: null, set: null });
  chosen.current = { options, set };
  useEffect(() => {
    const abort = new AbortController();
    viz.clusterInfo({ snapshotId }, abort.signal).then((raw) => {
      if (abort.signal.aborted) return;
      const next = raw as unknown as ClusterInfo;
      setInfo(next);
      if (next.missing) return;
      const own = chosen.current.set && next.sets.find((s) => setKey(s) === setKey(chosen.current.set!));
      const from = own ?? next.sets.find((s) => s.selected) ?? null;
      const segment = chosen.current.options?.segment ?? null;
      const base = chosen.current.options ?? next.defaults;
      const start = { ...base, segment: next.segments.some((s) => s.index === segment) ? segment : null };
      setOptions(start); setSet(from);
      void compute(start, from);
    }).catch((e: unknown) => { if (!abort.signal.aborted) setError(errorText(e)); });
    return () => abort.abort();
  }, [compute, generation, snapshotId]);

  const apply = (next: ClusterOptions, from = set) => { setOptions(next); setSet(from); void compute(next, from); };

  // ---- Darstellung -------------------------------------------------------------------------------------------------
  const scene = useMemo(() => result && clusterScene(result, { hidden, palette, colorBy, dark: style.dark, muted: style.badgeFill }), [colorBy, hidden, palette, result, style.badgeFill, style.dark]);
  const name = useCallback((id: number) => (id === NOISE ? t("cluster-noise") : t("cluster-name", { id })), [t]);
  const legend = useMemo(() => (result?.clusters ?? []).map((c) => ({ ...c, look: lookOf(c.id, palette, style.dark, style.badgeFill), text: name(c.id) })), [name, palette, result, style.badgeFill, style.dark]);
  const basis = result ? t(`cluster-clustering-${result.options.clustering}`) : "";
  const painter = useMemo(() => {
    const rows = colorBy === "segment"
      ? [...(result?.segments ?? []).map((s) => ({ look: { color: s.color, shape: "circle", hollow: false } as Look, text: s.name })), { look: { color: style.badgeFill, shape: "circle", hollow: false } as Look, text: t("viz-legend-no-segment") }]
      : [];
    const clusters = legend.filter((c) => !hidden.has(c.id)).map((c) => ({ look: colorBy === "segment" ? { ...c.look, color: style.text } : c.look, text: `${c.text}: ${fmt.integer(c.count)}` }));
    return clusterPainter([...rows, ...clusters], basis);
  }, [basis, colorBy, fmt, hidden, legend, result, style.badgeFill, style.text, t]);
  const hit = currentMatch(search);
  const active = point !== null && scene?.index.has(point) ? point : hit;
  const highlights = useMemo(() => new Set(search.matches), [search.matches]);
  const overlay = useMemo((): SceneOverlay | null => {
    if (!links || !scene) return null;
    const center = scene.index.get(links.urlId);
    if (center === undefined) return null;
    const others = links.urlIds.filter((id) => scene.index.has(id));
    const outgoing = links.mode === "outlinks";
    return {
      edges: others.map((id) => (outgoing ? [center, scene.index.get(id)!, "outlink"] : [scene.index.get(id)!, center, "inlink"])),
      connected: new Set([links.urlId, ...others]),
    };
  }, [links, scene]);
  const at = useMemo(() => new Map((result?.urlIds ?? []).map((id, i) => [id, i])), [result]);
  useEffect(() => setSearch((s) => (s.query ? searchPoints(scene, s.query) : s)), [scene]);

  /** Rückt einen Punkt in die Mitte; `onlyHidden` = nur, wenn er außerhalb des Ausschnitts liegt. */
  const reveal = useCallback((id: number | null, onlyHidden = false) => {
    const i = id === null ? undefined : scene?.index.get(id);
    const view = canvas.current;
    if (i === undefined || !scene || !view) return;
    const { width, height } = view.size();
    const { x, y } = scene.nodes[i]!;
    const [sx, sy] = toScreen(view.getTransform(), x, y);
    if (onlyHidden && sx > 0 && sy > 0 && sx < width && sy < height) return;
    view.setTransform(centerOn(view.getTransform(), x, y, width, height));
  }, [scene]);
  useEffect(() => { if (hit !== null) { setPoint(null); reveal(hit); } }, [hit]); // eslint-disable-line react-hooks/exhaustive-deps

  const step = (dir: 1 | -1) => {
    if (!result) return;
    const next = neighbourPoint(result, hidden, active, dir);
    setPoint(next); setMenuTarget(next);
    reveal(next, true);
  };
  const describe = (id: number | null): string => {
    const i = id === null ? undefined : at.get(id);
    return i === undefined || !result ? "" : t("cluster-point", { address: result.addresses[i]!, cluster: name(result.cluster[i]!) });
  };

  const tooltip = (id: number) => {
    const i = at.get(id);
    if (i === undefined || !result) return null;
    const p = result.pages[i]!;
    const value = (v: number | string | null, digits = 0) => (v === null ? "–" : typeof v === "string" ? v : digits ? fmt.decimal(v, digits) : fmt.integer(v));
    const rows: [string, string][] = [
      ["Address", result.addresses[i]!],
      ["Title 1", value(p.title)],
      ["Cluster", name(result.cluster[i]!)],
      ["Status Code", p.statusCode === null ? "–" : String(p.statusCode)],
      ["Indexability", value(p.indexability)],
      ["Crawl Depth", value(p.crawlDepth)],
      ["Unique Inlinks", value(p.uniqueInlinks)],
      ["Link Score", value(p.linkScore, 2)],
    ];
    if (p.segment !== null) rows.push(["Segment", result.segments.find((s) => s.index === p.segment)?.name ?? "–"]);
    return <dl className="os-viz-tip">{rows.map(([label, text]) => <div key={label} className="os-viz-tip-row"><dt>{label}</dt><dd>{text}</dd></div>)}</dl>;
  };

  const showLinks = (urlId: number, mode: LinkMode) => {
    void viz.clusterLinks({ snapshotId, urlId, mode }).then((raw) => setLinks({ urlId, mode, ...(raw as unknown as { urlIds: number[]; total: number }) })).catch((e: unknown) => setError(errorText(e)));
  };
  const fit: MenuEntry = { id: "cluster-fit", label: t("viz-menu-reset-view"), onAction: () => canvas.current?.resetView() };
  const target = menuTarget !== null && scene?.index.has(menuTarget) ? menuTarget : null;
  const entries: MenuEntry[] = target === null ? [fit] : [
    { id: "cluster-show-in-table", label: t("viz-menu-show-in-table"), onAction: () => void viz.focusInMain({ urlId: target }).catch((e: unknown) => setError(errorText(e))) },
    ...(["inlinks", "outlinks", "inlinksWithinCluster"] as const).map((mode, i) => ({ id: `cluster-${mode}`, label: t(`cluster-links-${mode}`), separatorBefore: i === 0, onAction: () => showLinks(target, mode) })),
    { id: "cluster-links-reset", label: t("cluster-links-reset"), isDisabled: !links, onAction: () => setLinks(null) },
    { ...fit, separatorBefore: true },
  ];

  const toggle = (id: number, only: boolean) => setHidden((h) => toggleCluster(h, legend.map((c) => c.id), id, only));
  const legendKey = (e: KeyboardEvent, id: number) => {
    if (e.altKey && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); toggle(id, true); }
  };
  const notice = (n: ClusterNotice): string => t(`cluster-notice-${n.code}`, n.code === "sampled" ? { shown: fmt.integer(n.shown), total: fmt.integer(n.total) } : n.code === "noClusters" ? {} : { from: n.from, to: n.to });

  const file = (suffix: string) => `content-clusters${suffix}`;
  const exportPng = async (factor: 1 | 2) => {
    const blob = await canvas.current?.png(factor);
    if (blob) saveBlob(file(factor === 2 ? "@2x.png" : ".png"), blob);
  };
  const exportCsv = () => void viz.clusterCsv({ snapshotId }).then((csv) => saveBlob(file(".csv"), new Blob([csv], { type: "text/csv;charset=utf-8" }))).catch((e: unknown) => setError(errorText(e)));

  useEffect(() => {
    if (!import.meta.env.DEV && import.meta.env.VITE_E2E !== "1") return;
    window.__osVizCluster = {
      points: result?.urlIds.length ?? 0,
      visible: scene?.nodes.length ?? 0,
      clusters: result?.clusters ?? [],
      links: overlay?.edges.length ?? 0,
      svg: () => canvas.current?.svg() ?? "",
      screenOf: (id) => {
        const i = scene?.index.get(id);
        const tr = canvas.current?.getTransform();
        return i === undefined || !scene || !tr ? null : [scene.nodes[i]!.x * tr.k + tr.x, scene.nodes[i]!.y * tr.k + tr.y];
      },
      result,
    };
  });

  if (info?.missing) {
    const off = info.missing !== "embeddings.vectors";
    return <EmptyState state={off ? { code: "FEATURE_DISABLED", arg: info.missing } : { code: "API_NOT_CONNECTED", arg: "embeddings" }}><p className="os-hint">{t(off ? "cluster-missing-setting" : "cluster-missing-vectors")}</p></EmptyState>;
  }
  const busy = progress !== null;
  const ready = !!scene && scene.nodes.length > 0;
  const linkText = !links ? t("cluster-links-none")
    : links.mode === "inlinksWithinCluster" && links.total === 0 ? t("cluster-links-none-within")
    : t("cluster-links-shown", { mode: t(`cluster-links-${links.mode}`), shown: overlay?.edges.length ?? 0 });
  const outside = links ? links.total - links.urlIds.length : 0;

  return (
    <div className="os-viz-body">
      <aside className="os-viz-sidebar" aria-label={t("viz-sidebar-label")}>
        <Section title={t("viz-section-search")}>
          <div className="os-viz-search" onKeyDown={(e) => { if (e.key === "Enter" && e.shiftKey) { e.preventDefault(); setSearch((s) => stepSearch(s, -1)); } }}>
            <SearchField label={t("viz-search-label")} value={search.query} onChange={(q) => setSearch(searchPoints(scene, q))} onSubmit={() => setSearch((s) => stepSearch(s, 1))} clearLabel={t("viz-search-clear")} placeholder={t("viz-search-placeholder")} />
            <IconButton label={t("viz-search-prev")} icon={<ChevronUp size={14} />} isDisabled={!search.matches.length} onPress={() => setSearch((s) => stepSearch(s, -1))} />
            <IconButton label={t("viz-search-next")} icon={<ChevronDown size={14} />} isDisabled={!search.matches.length} onPress={() => setSearch((s) => stepSearch(s, 1))} />
          </div>
          <p className="os-viz-search-count" aria-live="polite" data-testid="viz-search-count">
            {search.matches.length ? t("viz-search-count", { index: search.index + 1, total: search.matches.length }) : search.query ? t("viz-search-none") : ""}
          </p>
        </Section>
        {info && options && (
          <Section title={t("cluster-section-data")}>
            {info.sets.length > 0 && <SelectField label={t("semantic-set")} value={set ? setKey(set) : ""} onChange={(v) => { const next = info.sets.find((s) => setKey(s) === v); if (next) apply(options, next); }} options={[...(set ? [] : [{ value: "", label: t("semantic-set-none") }]), ...info.sets.map((s) => ({ value: setKey(s), label: setLabel(s, t) }))]} />}
            {info.segments.length > 0 && <SelectField label={t("cluster-segment")} value={options.segment === null ? "" : String(options.segment)} onChange={(v) => apply({ ...options, segment: v === "" ? null : Number(v) })} options={[{ value: "", label: t("cluster-segment-all") }, ...info.segments.map((s) => ({ value: String(s.index), label: s.name }))]} />}
            <Button onPress={() => setSettings(true)}><Settings size={14} aria-hidden /> {t("cluster-settings-open")}</Button>
          </Section>
        )}
        <Section title={t("viz-section-legend")}>
          {result && <p className="os-viz-hint" data-testid="cluster-basis">{basis}{result.options.clustering === "hdbscan" ? `. ${t("cluster-hdbscan-hint")}` : ""}</p>}
          <ul className="os-viz-cluster-legend" aria-label={t("viz-section-legend")}>
            {legend.map((c) => (
              <li key={c.id}>
                <button type="button" aria-pressed={!hidden.has(c.id)} onClick={(e) => toggle(c.id, e.altKey)} onKeyDown={(e) => legendKey(e, c.id)}>
                  <Mark look={colorBy === "segment" ? { ...c.look, color: style.text } : c.look} />
                  <span>{c.text}</span>
                  <span className="os-viz-cluster-count">{fmt.integer(c.count)}</span>
                </button>
              </li>
            ))}
          </ul>
          {legend.length > 0 && <p className="os-viz-hint">{t("cluster-legend-hint")}</p>}
          {colorBy === "segment" && result && (
            <ul className="os-viz-legend" aria-label={t("viz-color-segment")}>
              {result.segments.map((s) => <li key={s.index} className="os-viz-legend-item"><Mark look={{ color: s.color, shape: "circle", hollow: false }} /><span>{s.name}</span></li>)}
              <li className="os-viz-legend-item"><Mark look={{ color: style.badgeFill, shape: "circle", hollow: false }} /><span>{t("viz-legend-no-segment")}</span></li>
            </ul>
          )}
          <SelectField label={t("viz-color-mode")} value={colorBy} onChange={(v) => setColorBy(v as ClusterColor)} options={[{ value: "cluster", label: t("cluster-color-cluster") }, { value: "segment", label: t("viz-color-segment"), disabled: !result?.segments.length }]} />
          <SelectField label={t("viz-palette")} value={palette} onChange={(v) => setPalette(v as ClusterPalette)} options={[{ value: "standard", label: t("viz-palette-standard") }, { value: "colorblind", label: t("viz-palette-colorblind") }]} />
        </Section>
        <Section title={t("cluster-section-links")}>
          <p className="os-viz-hint" role="status" data-testid="cluster-links">{linkText}{outside > 0 ? `. ${t("cluster-links-outside", { count: outside })}` : ""}</p>
          <Button onPress={() => setLinks(null)} isDisabled={!links}>{t("cluster-links-reset")}</Button>
        </Section>
        <Section title={t("viz-section-export")}>
          <div className="os-viz-row os-viz-wrap">
            <Button isDisabled={!ready || busy} onPress={() => { const svg = canvas.current?.svg(); if (svg) saveBlob(file(".svg"), svgBlob(svg)); }}>{t("viz-export-svg")}</Button>
            <Button isDisabled={!ready || busy} onPress={() => void exportPng(1)}>{t("viz-export-png", { factor: 1 })}</Button>
            <Button isDisabled={!ready || busy} onPress={() => void exportPng(2)}>{t("viz-export-png", { factor: 2 })}</Button>
            <Button isDisabled={!result || busy} onPress={exportCsv}>CSV</Button>
          </div>
          <p className="os-viz-hint">{t("cluster-export-hint")}</p>
        </Section>
      </aside>
      <main className="os-viz-main" aria-label={t("viz-kind-contentCluster")} aria-busy={busy}>
        <div className="os-viz-cluster-bar">
          {busy ? (
            <>
              <ProgressBar label={t("cluster-running")} value={progress} />
              <span>{t("cluster-progress", { percent: Math.round(progress ?? 0) })}</span>
              <Button onPress={() => { stop(); setCancelled(true); }}>{t("cluster-cancel")}</Button>
            </>
          ) : (
            <>
              {cancelled && <><span role="status">{t("cluster-cancelled")}</span>{options && <Button onPress={() => apply(options)}>{t("cluster-again")}</Button>}</>}
              {result && <span className="os-viz-count" data-testid="cluster-count">{t("cluster-count", { count: result.urlIds.length })}</span>}
            </>
          )}
        </div>
        {error && <Banner kind="error" onDismiss={() => setError(null)} dismissLabel={t("ui-dialog-close")}>{error}</Banner>}
        {!busy && result?.notices.map((n) => <Banner key={n.code} kind="info">{notice(n)}</Banner>)}
        {result && result.urlIds.length === 0 && !busy && <EmptyState state={{ code: "NO_MATCH" }}><p className="os-hint">{t("cluster-empty")}</p></EmptyState>}
        {result && result.urlIds.length > 0 && scene && (
          <ContextMenu entries={entries} label={t("cluster-menu")} className="os-viz-stage-host">
            <GraphCanvas
              ref={canvas}
              scene={scene}
              painter={painter}
              version={0}
              style={style}
              labelsAt={() => false}
              highlights={highlights}
              current={active}
              overlay={overlay}
              draggable={false}
              label={t("cluster-canvas", { count: result.urlIds.length })}
              initialTransform={(w, h) => fitBounds(sceneBounds(scene), w, h)}
              onNodeClick={setPoint}
              onContextTarget={(id) => { setMenuTarget(id); if (id !== null) setPoint(id); }}
              onKeyTarget={() => setMenuTarget(active)}
              onStepPoint={step}
              tooltip={tooltip}
            />
          </ContextMenu>
        )}
        <p className="os-viz-cluster-point" aria-live="polite" data-testid="cluster-point">{describe(active)}</p>
      </main>
      {settings && info && options && <SettingsDialog info={info} options={options} onClose={() => setSettings(false)} onApply={(next) => { setSettings(false); apply(next); }} />}
    </div>
  );
}
