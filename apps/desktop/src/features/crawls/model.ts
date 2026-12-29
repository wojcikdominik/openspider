import { create } from "zustand";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { CrawlControlRequest } from "../../ipc/gen/CrawlControlRequest";
import type { OwnerKind } from "../../ipc/gen/OwnerKind";
import type { Formatters } from "../../i18n/format";

export const useCrawlsDialog = create<{ open: boolean; returnFocus: HTMLElement | null }>(() => ({ open: false, returnFocus: null }));
export const openCrawls = (opener?: HTMLElement) => useCrawlsDialog.setState({ open: true, returnFocus: opener ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null) });
export type Column = "project" | "name" | "mode" | "startUrl" | "startedAt" | "durationMs" | "urls" | "fileBytes" | "phase" | "locked" | "crawlId";
export const columns: Column[] = ["project", "name", "mode", "startUrl", "startedAt", "durationMs", "urls", "fileBytes", "phase", "locked", "crawlId"];
export function cell(row: CrawlListing, column: Column): string | number | boolean {
  if (column === "project" || column === "startUrl" || column === "durationMs" || column === "locked") return row[column] ?? "";
  return row.crawl[column];
}
/**
 * OUT-228/UI-121: the management shows start time, duration, URL count and size in the UI language with the app's
 * shared formatters; sorting keeps the raw values of `cell`.
 */
export function displayCell(row: CrawlListing, column: Column, f: Formatters): string {
  if (column === "startedAt") {
    const started = new Date(row.crawl.startedAt);
    return row.crawl.startedAt && !Number.isNaN(started.getTime()) ? f.dateTime(started) : row.crawl.startedAt;
  }
  if (column === "durationMs") return row.durationMs == null ? "" : f.duration(row.durationMs / 1000);
  if (column === "urls") return f.integer(row.crawl.urls);
  if (column === "fileBytes") return f.bytes(row.crawl.fileBytes);
  return String(cell(row, column));
}
/** CRAWL-128: a stopped crawl stays `Completed` (export key) but the management shows „Abgeschlossen (gestoppt)“. */
export function phaseKey(row: CrawlListing): string {
  return row.crawl.phase === "completed" && row.endReason === "stopped" ? "crawls-phase-completed-stopped" : `crawls-phase-${row.crawl.phase}`;
}
export function sortRows(rows: CrawlListing[], column: Column, direction: "asc" | "desc"): CrawlListing[] {
  return [...rows].sort((a, b) => {
    const x = cell(a, column), y = cell(b, column);
    const order = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y), "und", { numeric: true });
    return (direction === "asc" ? order : -order) || a.crawl.crawlId.localeCompare(b.crawl.crawlId);
  });
}
/**
 * OUT-286: what the app may ask the process that leads this crawl. `null`: no other process leads it (or it is an owner
 * that neither crawls nor waits); not `reachable`: the buttons stay disabled with a tooltip. `pausable`: it only waits for
 * unresponsive hosts (CRAWL-149) and may also be paused.
 */
export function foreignControl(row: CrawlListing | undefined): { request: CrawlControlRequest; reachable: boolean; pausable: boolean } | null {
  const owner = row?.crawl.owner;
  if (!row || !owner?.live || owner.controllable) return null;
  const request = row.crawl.phase === "running" ? "pause" : owner.waiting || row.crawl.waitingForHosts ? "resume" : null;
  return request && { request, reachable: owner.reachable === true, pausable: request === "pause" || row.crawl.waitingForHosts === true };
}
/** Canonical owner name as in the crawl file (AGENT-020). */
export const ownerName = (kind: OwnerKind): string => (kind === "mcp" ? "mcp-stdio" : kind);
export function permissions(rows: CrawlListing[]) {
  const any = rows.length > 0 && rows.length <= 1000;
  const running = rows.some(r => r.crawl.phase === "running");
  // OUT-286/OUT-287: a crawl waiting in another process is protected like a running one.
  const busy = running || rows.some(r => r.crawl.owner.waiting === true || r.crawl.waitingForHosts === true);
  const locked = rows.some(r => r.locked);
  return { open: rows.length === 1, resume: rows.length === 1 && rows[0]!.canResume,
    rename: rows.length === 1 && !busy && !locked, delete: any && !busy && !locked,
    move: any && !busy, export: any && !busy, duplicate: any && !busy, lock: any && !busy, unlock: any && !busy, copyIds: any, reveal: any,
    // OUT-140: exactly two completed or idle files may be compared.
    compare: rows.length === 2 && !busy };
}
// Former local recent list of the crawl management (up to beta.3). Since 09.11.2026 the UI state (`help/recent.ts`)
// holds the one recent list; the old entries are handed over once and the key is cleared only after that succeeded.
const recentKey = "openspider.recent-crawls.v1";
export function readRecent(): string[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(recentKey) ?? "[]");
    return Array.isArray(value) ? [...new Set(value.filter((v): v is string => typeof v === "string"))].slice(0, 10) : [];
  } catch { return []; }
}
export function clearLegacyRecent(): void {
  try { localStorage.removeItem(recentKey); } catch { /* nothing left to clear */ }
}
export function writeRecent(paths: string[]): string[] {
  const next = [...new Set(paths)].slice(0, 10);
  try { localStorage.setItem(recentKey, JSON.stringify(next)); } catch { /* Opening still works when persistence is unavailable. */ }
  return next;
}
