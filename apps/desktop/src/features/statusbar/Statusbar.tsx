import { loginStatus } from "../config/pages/auth-forms/session";
import { useEffect, useId, useState } from "react";
import { currentLanguage, i18n, useFormat, useT } from "../../i18n";
import { isFinishing, useSession, type SessionState } from "../../state/session";
import { McpMenu } from "./McpMenu";
import { EvnxtStatusItem } from "../evnxt";
import { HostPauseStatus } from "../host-pause/HostPauseStatus";
import { AiCostField } from "../ai/cost/CostField";
import { ProgressBar } from "../../ui/primitives/Feedback";
import { Tooltip } from "../../ui/primitives/Tooltip";
import { Focusable } from "react-aria-components";
import { useHeader } from "../header/model";
import { useComparison } from "../compare/model";
import "./statusbar.css";

/** Shortest gap between two status paints (at most four paints/s, UI-013). */
const STATUS_PAINT_MS = 250;

/**
 * Latest snapshot, at most four paints/s (UI-013). Notices are handled immediately by their own subscriber.
 * UI-018: a change after a quiet phase is painted at once, in the next task (e.g. the released end status
 * „Completed“); only a change within 250 ms of the last paint waits for the rest of that gap, and all changes of the gap
 * share one paint.
 */
export function useStatusSnapshot(): SessionState {
  const [snapshot, setSnapshot] = useState(useSession.getState);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let painted = Date.now();
    const paint = () => { timer = undefined; painted = Date.now(); setSnapshot(useSession.getState()); };
    const off = useSession.subscribe((next, before) => {
      if (next.crawl === before.crawl && next.finishingShown === before.finishingShown && next.mcp === before.mcp && next.throttled === before.throttled &&
        next.crawlDelays === before.crawlDelays && next.rejectedSitemaps === before.rejectedSitemaps && next.openingCrawl === before.openingCrawl && next.openError === before.openError &&
        next.analysis === before.analysis && next.analysisStarting === before.analysisStarting && next.analysisResult === before.analysisResult) return;
      if (timer !== undefined) return;
      const since = Date.now() - painted;
      // After a quiet phase in the next task (the tick's own render stays free of status paints, UI-143); a clock set
      // back counts as a quiet phase: never wait longer than one gap.
      timer = setTimeout(paint, since < 0 ? 0 : Math.max(0, STATUS_PAINT_MS - since));
    });
    paint();
    return () => { off(); clearTimeout(timer); };
  }, []);
  return snapshot;
}

/** CRAWL-127: the reason of a failed open as one localized sentence, with the file name where the core names it. */
export function openErrorText(t: (key: string, args?: Record<string, unknown>) => string, args: Record<string, unknown>): string {
  const key = typeof args.messageKey === "string" ? args.messageKey : undefined;
  const params = typeof args.args === "object" && args.args !== null ? args.args as Record<string, unknown> : {};
  return key && i18n.has(currentLanguage(), key) ? t(key, params) : t(`err-code-${String(args.code ?? "internal").toLowerCase()}`);
}

type DelayEntry = { key: string; messageKey: string; seconds: number; effectiveSeconds: number; hosts: string[] };
/**
 * CRAWL-145/UI-013: one status entry per Crawl-delay cause. The core reports each robots.txt origin; the same host
 * over http and https, or several hosts with the same delay and the same effect, read as one sentence and are shown
 * once, with the hosts in the tooltip.
 */
export function delayEntries(delays: SessionState["crawlDelays"]): DelayEntry[] {
  const entries = new Map<string, DelayEntry>();
  for (const [origin, delay] of Object.entries(delays)) {
    const messageKey = delay.applied ? delay.effectiveSeconds < delay.seconds ? "n03-status-delay-capped" : "n03-status-delay-applied" : "n03-status-delay-ignored";
    const key = `${messageKey}|${delay.seconds}|${delay.effectiveSeconds}`;
    let host = origin;
    try { host = new URL(origin).hostname || origin; } catch { /* keep the origin as reported */ }
    const entry = entries.get(key) ?? { key, messageKey, seconds: delay.seconds, effectiveSeconds: delay.effectiveSeconds, hosts: [] };
    if (!entry.hosts.includes(host)) entry.hosts.push(host);
    entries.set(key, entry);
  }
  return [...entries.values()];
}

/** Key of the memory throttle (CRAWL-129) in the shared throttle map; every other key is a host (CRAWL-146). */
const MEMORY_THROTTLE = "memory";
/** CRAWL-146 (addendum 11.12.2026): the throttled hosts, sorted, for the tooltip of the status hint. */
export function throttledHosts(throttled: SessionState["throttled"]): string[] {
  return Object.keys(throttled).filter(key => key !== MEMORY_THROTTLE).sort();
}

/**
 * CRAWL-146 (addendum 11.12.2026), CRAWL-097, UI-013: „Throttled“ while at least one host is throttled; the tooltip
 * names the hosts and explains in one sentence what happens. Reachable by keyboard (focus opens the tooltip) and, for
 * assistive technology, described by the same text.
 */
function ThrottleHint({ hosts }: { hosts: string[] }) {
  const t = useT();
  const id = useId();
  const text = t("status-throttled-tooltip", { count: hosts.length, hosts: hosts.join(", ") });
  return <span>
    <Tooltip text={text}>
      <Focusable><span role="img" aria-label={t("status-throttled")} aria-describedby={id} className="os-status-warning" data-testid="status-throttled">{t("status-throttled")}</span></Focusable>
    </Tooltip>
    <span id={id} className="os-visually-hidden">{text}</span>
  </span>;
}

/**
 * UI-013: every field stays in the bar, but these three give way when the space gets tight (narrow window, wide system
 * font): the label is shortened with an ellipsis, the value stays readable and the tooltip holds the full text.
 */
function YieldingField({ text }: { text: string }) {
  const cut = text.lastIndexOf(": ") + 1;
  return <span className="os-status-yield" title={text}><span>{text.slice(0, cut)}</span><span>{text.slice(cut)}</span></span>;
}

/** UI-013: text of the crawl phase; CRAWL-130: „Finishing crawl“ instead of „Running“ once that phase has lasted 1 s;
 * CRAWL-149: „Paused – no response“ while the whole crawl waits for unresponsive hosts. */
export function crawlPhaseText(t: (key: string) => string, crawl: SessionState["crawl"], finishingShown: boolean): string {
  if ((crawl?.phase === "running" || crawl?.phase === "paused") && crawl.waitingForHosts) return t("status-waiting-hosts");
  return t(finishingShown && isFinishing(crawl) ? "status-finishing" : `status-${crawl?.phase ?? "idle"}`);
}

export function Statusbar() {
  const t = useT();
  const f = useFormat();
  const { crawl: c, finishingShown, mcp, throttled, crawlDelays, rejectedSitemaps, openingCrawl, openError, analysis: storedAnalysis, analysisStarting, analysisResult } = useStatusSnapshot();
  const analysis = analysisStarting ? { steps: [], running: true, current: null, percent: 0 } : storedAnalysis;
  const [sessionLost, setSessionLost] = useState(false);
  useEffect(() => {
    let live = true; setSessionLost(false);
    if (!c) return;
    const refresh = () => void loginStatus().then((rows) => { if (live) setSessionLost(rows.some((r) => r.state === "lost")); }).catch(() => undefined);
    refresh(); const timer = setInterval(refresh, 1000);
    return () => { live = false; clearInterval(timer); };
  }, [c?.crawlId]);
  const chosenMode = useHeader((s) => s.mode);
  // UI-013: an open comparison is the mode „Vergleich“, whatever single crawl is loaded beside it.
  const comparing = useComparison((s) => !!s.session);
  // CRAWL-126: "Paused"/"Stopped" are reported at once; the WAL merge may still finish in the background.
  const stopped = c?.endReason === "stopped";
  const phase = analysis?.running ? t("status-analysis") : stopped && c?.merging ? t("status-stopped-merging") : stopped ? t("n03-status-stopped") : c?.phase === "paused" && c.merging ? t("status-paused-merging") : crawlPhaseText(t, c, finishingShown);
  const unknown = "–";
  const current = analysis?.steps.find((s) => s.step === analysis.current);
  const index = current ? analysis!.steps.indexOf(current) + 1 : null;
  const memory = (bytes: number | null | undefined) => bytes == null ? unknown : f.bytes(bytes);
  return <div className="os-crawl-status" data-testid="crawl-status">
    {openingCrawl && <span role="status" data-testid="crawl-opening">{t("shortcut-crawl-open")}<ProgressBar label={t("shortcut-crawl-open")} /></span>}
    {openError && <div role="alert" data-testid="crawl-open-error">
      <span data-testid="crawl-open-error-text">{openErrorText(t, openError.args)}</span>
      {/* M2-ui-concept 2.6: the technical (English) detail is never part of the sentence; it stays in the details. */}
      <details><summary>{t("notify-details")}</summary><div className="os-status-error-detail" data-testid="crawl-open-error-detail">{typeof openError.args.detail === "string" && <p>{openError.args.detail}</p>}<pre>{JSON.stringify(openError.args)}</pre></div></details>
    </div>}
    <div className="os-status-scroll" role="group" aria-label={t("status-details")} tabIndex={0}>
    <span>{t("status-mode", { mode: t(`header-${comparing ? "compare" : c?.mode ?? chosenMode}`) })}</span>
    {sessionLost && <span role="status" className="os-status-warning">{t("form-login-session-lost")}</span>}
    <span data-testid="crawl-phase">{phase}{c?.endReason === "limit_reached" && ` (${t("status-limit")})`}</span>
    {throttledHosts(throttled).length > 0 ? <ThrottleHint hosts={throttledHosts(throttled)} /> : MEMORY_THROTTLE in throttled && <span className="os-status-warning">{t("status-throttled")}</span>}
    <HostPauseStatus hosts={c?.pausedHosts ?? []} />
    {c?.phase === "running" && delayEntries(crawlDelays).map(entry => <span key={entry.key} title={entry.hosts.join(", ")}>{t(entry.messageKey, { seconds: f.decimal(entry.seconds), effectiveSeconds: f.decimal(entry.effectiveSeconds) })}</span>)}
    {rejectedSitemaps.map(({ entry, relative }, i) => <span key={i} className="os-status-warning" data-testid="status-sitemap-rejected">{t(relative ? "status-sitemap-relative" : "status-sitemap-invalid", { entry })}</span>)}
    <span>{t("status-rate", { value: f.decimal(c?.rate ?? 0) })}</span>
    <span>{t("status-average", { value: f.decimal(c?.avgRate ?? 0) })}</span>
    <span>{t("status-count", { done: f.integer(c?.crawled ?? 0), total: f.integer((c?.crawled ?? 0) + (c?.queued ?? 0)), percent: c?.percent ?? 0 })}</span>
    <YieldingField text={t("status-queued", { value: f.integer(c?.queued ?? 0) })} />
    <span>{t("status-eta", { value: c?.etaS == null || isFinishing(c) ? unknown : f.duration(c.etaS) })}</span>
    <YieldingField text={t("status-threads", { value: c?.activeThreads ?? 0 })} />
    <span className={c?.memoryStage === "paused" ? "os-status-danger" : c?.memoryStage === "warning" ? "os-status-warning" : undefined}>
      {t("status-memory", { used: memory(c?.memoryUsedBytes), limit: memory(c?.memoryLimitBytes) })}
      {c?.memoryStage && c.memoryStage !== "normal" && ` (${t(`status-memory-${c.memoryStage}`)})`}
    </span>
    <YieldingField text={t("status-file", { value: memory(c?.fileBytes) })} />
    </div>
    <McpMenu>
      {mcp?.kind === "connected" ? t(mcp.clients === 1 ? "status-mcp-client" : "status-mcp-clients", { count: mcp.clients }) : mcp?.kind === "ready" ? t("status-mcp-ready", { port: mcp.port }) : t("status-mcp-off")}
    </McpMenu>
    <EvnxtStatusItem />
    {/* UI-013 [M4] (M4-F02): field „Kosten“ as a placeholder, only with the switch „KI (Vorschau)“. */}
    <AiCostField />
    <details><summary>{t("status-details")}</summary><div className="os-status-details">
      <span>{t("status-elapsed", { value: f.duration(c?.elapsedS ?? 0) })}</span>
      <span>{t("status-response", { value: c?.avgResponseTime == null ? unknown : f.decimal(c.avgResponseTime, 3) })}</span>
      <span>{t("status-end-reason", { value: c?.endReason ?? unknown })}</span>
    </div></details>
    {(analysis?.running || analysisResult) && <span role="status" data-testid="analysis-feedback">{t(analysis?.running ? "status-analysis" : `n03-analysis-${analysisResult}`)}</span>}
    {analysis?.running && <div className="os-analysis-progress"><span>{t(`status-step-${analysis.current}`, {}, { fallback: analysis.current ?? t("status-analysis") })}{index && ` ${index}/${analysis.steps.length}`} · {analysis.percent ?? unknown} %</span><ProgressBar label={t("status-analysis")} value={analysis.percent} /></div>}
  </div>;
}
