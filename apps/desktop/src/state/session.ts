// Sitzungszustand (Gerüst): vom Kern gespiegelt, ausschließlich durch Tick-Ereignisse geschrieben (M2-ui-concept 2.2).
// Komponenten lesen mit Selektoren; spätere Pakete (U03 Kopf-/Statusleiste, U12 Seitenleiste) erweitern die Selektoren.
import { create } from "zustand";
import type { EventBus } from "../ipc/events";
import type { AnalysisStatus } from "../ipc/gen/AnalysisStatus";
import type { CrawlStatus } from "../ipc/gen/CrawlStatus";
import type { McpStatus } from "../ipc/gen/McpStatus";
import type { Notice } from "../ipc/gen/Notice";
import type { OpStatus } from "../ipc/gen/OpStatus";
import type { Tick } from "../ipc/gen/Tick";
import type { ViewChanged } from "../ipc/gen/ViewChanged";

export interface SessionState {
  /** Laufende Nummer des letzten angewendeten Ticks (ältere werden verworfen). */
  seq: number;
  /** Active per-host pacing notices, retained when a dialog is dismissed. */
  throttled: Record<string, boolean>;
  crawlDelays: Record<string, { seconds: number; effectiveSeconds: number; applied: boolean }>;
  /** CRAWL-148: entries of „Crawl these sitemaps“ this crawl could not use. */
  rejectedSitemaps: { entry: string; relative: boolean }[];
  openingCrawl: boolean;
  openError: Notice | null;
  crawl: CrawlStatus | null;
  /** CRAWL-130: the core has reported `finishing` for at least 1 s; only then the status text changes (small crawls do not flicker). */
  finishingShown: boolean;
  analysis: AnalysisStatus | null;
  analysisStarting: boolean;
  analysisResult: "done" | "cancelled" | "failed" | null;
  mcp: McpStatus | null;
  countsVersion: number;
  issuesVersion: number;
  sidebarVersion: number;
  /** Zuletzt gemeldete Version je View (Datenquellen laden bei Wechsel nach). */
  views: Record<string, ViewChanged>;
  ops: Record<string, OpStatus>;
  /** Neue Meldungen des letzten Ticks (Startfehler, Plattenplatz, Crawl-Ende …); Verbraucher quittieren sie. */
  notices: Notice[];
  applyTick(tick: Tick): void;
  clearNotices(): void;
  pushNotice(notice: Notice): void;
  dismissNotice(notice: Notice): void;
}

/**
 * UI-018 (B4-LAGFIX2): „Completed“ appears only when the shown counts are exact. Views that show shared counts
 * (Overview, Issues) register a refresh here; the end status of a running crawl is applied once they have reloaded
 * (at most `END_GATE_MS`). Footer and chip already come with the end status (same tick as the final rows).
 */
const endBarriers = new Set<() => Promise<unknown>>();
const END_GATE_MS = 3000;
let heldEnd: CrawlStatus | null = null;
/**
 * RC1-FLAKES (UI-018, UI-013): the analysis status that arrives while the end status is held. The status bar names the
 * running analysis instead of the crawl phase; applied early it showed a finished crawl ("Analysis running") with the
 * counts of the last running tick, which then changed once the end status was released. Both apply together.
 */
let heldAnalysis: AnalysisStatus | null = null;
/**
 * UI-018 (fix/overview-end-latency): notices that arrive while the end status is held (the end tick carries
 * „analysis-completed“ of the automatic crawl analysis). Their analysis result belongs to the held end and applies with
 * it; applied early it was a status-bar change of its own, and the end status then waited for the next paint slot
 * (at most four paints/s, UI-013), up to 250 ms. The notices themselves reach their other consumers at once.
 */
let heldNotices: Notice[] = [];
/** Each held end gets its own release; a release of an earlier end (another crawl) must not apply a later one. */
let endRelease = 0;
export function registerEndBarrier(refresh: () => Promise<unknown>): () => void {
  endBarriers.add(refresh);
  return () => { endBarriers.delete(refresh); };
}
async function releaseEnd(apply: (crawl: CrawlStatus, analysis: AnalysisStatus | null, notices: Notice[]) => void) {
  const release = ++endRelease;
  await Promise.race([Promise.allSettled([...endBarriers].map(refresh => refresh())), new Promise(resolve => setTimeout(resolve, END_GATE_MS))]);
  // Shared-count views publish their answer in the next task (query notifications); the status follows after them.
  await new Promise(resolve => setTimeout(resolve, 0));
  if (release !== endRelease) return;
  const crawl = heldEnd;
  const analysis = heldAnalysis;
  const notices = heldNotices;
  heldEnd = null; heldAnalysis = null; heldNotices = [];
  if (crawl) apply(crawl, analysis, notices);
}

/** CRAWL-130 (addendum 28.12.2026): all fetches are done, only the end of the crawl is still being written. */
export const isFinishing = (crawl: CrawlStatus | null): boolean => crawl?.phase === "running" && crawl.finishing === true;
/** The status text says „Finishing crawl“; Pause and Stop are locked together with it. */
export const finishingShown = (s: Pick<SessionState, "crawl" | "finishingShown">): boolean => s.finishingShown && isFinishing(s.crawl);
const FINISHING_TEXT_MS = 1000;
let finishingTimer: ReturnType<typeof setTimeout> | undefined;

export const useSession = create<SessionState>((set, get) => ({
  seq: -1,
  throttled: {},
  crawlDelays: {},
  rejectedSitemaps: [],
  openingCrawl: false,
  openError: null,
  crawl: null,
  finishingShown: false,
  analysis: null,
  analysisResult: null,
  analysisStarting: false,
  mcp: null,
  countsVersion: 0,
  issuesVersion: 0,
  sidebarVersion: 0,
  views: {},
  ops: {},
  notices: [],
  applyTick(tick) {
    if (tick.seq <= get().seq) return;
    const current = get().crawl;
    if (tick.crawl && current?.crawlId === tick.crawl.crawlId && (heldEnd || current.phase === "running" && tick.crawl.phase === "completed" && endBarriers.size > 0)) {
      const start = !heldEnd;
      heldEnd = tick.crawl;
      heldAnalysis = tick.analysis ?? heldAnalysis;
      tick = { ...tick, crawl: null, analysis: null };
      if (start) queueMicrotask(() => void releaseEnd((crawl, analysis, notices) => {
        if (get().crawl?.crawlId === crawl.crawlId) set(s => ({ crawl, finishingShown: false, throttled: Object.keys(s.throttled).length ? {} : s.throttled,
          ...(analysis ? { analysis, analysisStarting: false } : {}), analysisResult: reduceAnalysisResult(s.analysisResult, notices) }));
      }));
    } else if (tick.crawl) { heldEnd = null; heldAnalysis = null; heldNotices = []; }
    else if (heldEnd && tick.analysis) { heldAnalysis = tick.analysis; tick = { ...tick, analysis: null }; }
    const finishes = isFinishing(tick.crawl ?? null);
    const finishingContinues = finishes && isFinishing(current) && current?.crawlId === tick.crawl?.crawlId;
    if (tick.crawl && !finishingContinues) {
      clearTimeout(finishingTimer);
      if (finishes) finishingTimer = setTimeout(() => { if (isFinishing(get().crawl)) set({ finishingShown: true }); }, FINISHING_TEXT_MS);
    }
    const holdResult = heldEnd !== null;
    if (holdResult) heldNotices = [...heldNotices, ...tick.notices];
    set((s) => {
      let views = s.views;
      for (const v of tick.views) {
        const old = views[v.viewId];
        if (old?.version === v.version && old.total === v.total) continue;
        if (views === s.views) views = { ...views };
        views[v.viewId] = v;
      }
      const ops = tick.ops.length ? { ...s.ops } : s.ops;
      for (const o of tick.ops) ops[o.opId] = o;
      return {
        seq: tick.seq,
        ...reduceOpening(s, tick.notices),
        throttled: tick.crawl && ["idle", "completed", "failed"].includes(tick.crawl.phase) ? (Object.keys(s.throttled).length ? {} : s.throttled)
          // CRAWL-146 (addendum 11.12.2026): host throttling ends with the run; a resumed run starts unthrottled.
          : tick.crawl && ["paused", "incomplete"].includes(tick.crawl.phase) ? dropHostThrottles(reduceThrottle(s.throttled, tick.notices))
          : reduceThrottle(tick.crawl && tick.crawl.crawlId !== s.crawl?.crawlId ? {} : s.throttled, tick.notices),
        crawlDelays: reduceDelays(tick.crawl && tick.crawl.crawlId !== s.crawl?.crawlId ? {} : s.crawlDelays, tick.notices),
        rejectedSitemaps: reduceRejectedSitemaps(tick.crawl && tick.crawl.crawlId !== s.crawl?.crawlId ? [] : s.rejectedSitemaps, tick.notices),
        crawl: tick.crawl ?? s.crawl,
        finishingShown: tick.crawl && !finishingContinues ? false : s.finishingShown,
        analysis: tick.analysis ?? (tick.crawl && tick.crawl.crawlId !== s.crawl?.crawlId ? null : s.analysis),
        analysisStarting: tick.analysis || tick.crawl && tick.crawl.crawlId !== s.crawl?.crawlId ? false : s.analysisStarting,
        analysisResult: holdResult ? s.analysisResult : reduceAnalysisResult(tick.crawl && tick.crawl.crawlId !== s.crawl?.crawlId ? null : s.analysisResult, tick.notices),
        mcp: tick.mcp ?? s.mcp,
        countsVersion: tick.countsVersion,
        issuesVersion: tick.issuesVersion,
        sidebarVersion: tick.sidebarVersion,
        views,
        ops,
        notices: tick.notices.length > 0 ? [...s.notices, ...tick.notices] : s.notices,
      };
    });
  },
  pushNotice(notice) {
    set((s) => ({ notices: [...s.notices, notice], ...reduceOpening(s, [notice]), throttled: reduceThrottle(s.throttled, [notice]), crawlDelays: reduceDelays(s.crawlDelays, [notice]), rejectedSitemaps: reduceRejectedSitemaps(s.rejectedSitemaps, [notice]), analysisResult: reduceAnalysisResult(s.analysisResult, [notice]) }));
  },
  dismissNotice(notice) {
    set((s) => ({ notices: s.notices.filter((n) => n !== notice) }));
  },
  clearNotices() {
    set({ notices: [] });
  },
}));

/** Verbindet den Event-Bus des Fensters mit dem Sitzungszustand; liefert die Abmeldung. */
export function attachSession(bus: EventBus): () => void {
  const offTick = bus.on("tick", (t) => useSession.getState().applyTick(t));
  const offNotice = bus.on("notice", (n) => useSession.getState().pushNotice(n));
  return () => { offTick(); offNotice(); };
}

function reduceThrottle(before: Record<string, boolean>, notices: Notice[]): Record<string, boolean> {
  if (!notices.some(n => ["memory-throttled", "memory-throttle-cleared", "crawl-throttled", "crawl-throttle-cleared"].includes(n.code))) return before;
  const next = { ...before };
  for (const n of notices) {
    const host = String(n.args.host ?? "");
    if (n.code === "memory-throttled") next["memory"] = true;
    if (n.code === "memory-throttle-cleared") delete next["memory"];
    if (n.code === "crawl-throttled") next[host] = true;
    if (n.code === "crawl-throttle-cleared") delete next[host];
  }
  return next;
}

/** Keeps only the memory throttle (CRAWL-129); host entries (CRAWL-146) belong to a running crawl. */
function dropHostThrottles(before: Record<string, boolean>): Record<string, boolean> {
  if (Object.keys(before).every(key => key === "memory")) return before;
  return "memory" in before ? { memory: true } : {};
}

function reduceDelays(before: SessionState["crawlDelays"], notices: Notice[]): SessionState["crawlDelays"] {
  if (!notices.some(n => n.code === "crawl-delay" && typeof n.args.seconds === "number" && Number.isFinite(n.args.seconds))) return before;
  const next = { ...before };
  for (const n of notices) if (n.code === "crawl-delay" && typeof n.args.seconds === "number" && Number.isFinite(n.args.seconds)) {
    const applied = n.args.applied === true;
    const effectiveSeconds = typeof n.args.effectiveSeconds === "number" && Number.isFinite(n.args.effectiveSeconds)
      ? n.args.effectiveSeconds : applied ? Math.min(60, Math.max(0, n.args.seconds)) : 0;
    next[String(n.args.origin ?? "")] = { seconds: n.args.seconds, effectiveSeconds, applied };
  }
  return next;
}

function reduceRejectedSitemaps(before: SessionState["rejectedSitemaps"], notices: Notice[]): SessionState["rejectedSitemaps"] {
  const added = notices.filter(n => n.code === "crawl-sitemap-rejected").map(n => ({ entry: String(n.args.entry ?? ""), relative: n.args.relative === true }));
  return added.length ? [...before, ...added] : before;
}

function reduceAnalysisResult(before: SessionState["analysisResult"], notices: Notice[]): SessionState["analysisResult"] {
  let result = before;
  for (const notice of notices) {
    if (notice.code === "analysis-completed") result = "done";
    if (notice.code === "analysis-cancelled") result = "cancelled";
    if (notice.code === "analysis-failed") result = "failed";
  }
  return result;
}

function reduceOpening(before: Pick<SessionState, "openingCrawl" | "openError">, notices: Notice[]) {
  let { openingCrawl, openError } = before;
  for (const notice of notices) {
    if (notice.code === "crawl-open-started") { openingCrawl = true; openError = null; }
    if (notice.code === "crawl-open-completed") { openingCrawl = false; openError = null; }
    if (notice.code === "crawl-open-failed") { openingCrawl = false; openError = notice; }
  }
  return { openingCrawl, openError };
}
