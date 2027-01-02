import { useTableSelection } from "./selection";
import { ViewDataSource, isViewGone } from "../../data/ViewDataSource";
import { view } from "../../ipc/view";
import { catalog } from "../../ipc/catalog";
import { IpcError, isSilentError, localError } from "../../ipc/errors";
import { op } from "../../ipc/op";
import { useSession } from "../../state/session";
import type { ViewHandle } from "../../ipc/gen/ViewHandle";
import type { FilterCounts } from "../../ipc/gen/FilterCounts";
import type { ViewSpec } from "../../ipc/gen/ViewSpec";
import type { Tick } from "../../ipc/gen/Tick";
import { SelectionModel } from "../../state/selection";
import { useTabs, type TabQuery } from "../../state/tabs";
import type { SegmentFilter } from "../../ipc/gen/SegmentFilter";
import { useSegments } from "../table-advanced/stores";
import { crawlBegin, type CrawlBegin } from "../../ipc/begin/crawlBegin";

export function tabSpec(tab: string, query: TabQuery, segment: SegmentFilter | null = useSegments.getState().filter): ViewSpec {
  const search = query.rules ? { kind: "rules" as const, tree: query.rules.tree, caseSensitive: query.rules.caseSensitive }
    : query.search ? { kind: "simple" as const, text: query.search } : null;
  return { kind: "tab", tab, filter: query.filter, search, sort: query.sort, ...(segment ? { segment } : {}) };
}
/** A `Stale` answer that no newer version resolves within this time means the view itself is outdated (UI-142). */
export const STALE_RECOVERY_MS = 1500;
/** Replacement views tried before the table gives up keeping the old rows and opens plainly (UI-142). */
export const REPLACE_ATTEMPTS = 3;
/** Pause before the next replacement attempt, multiplied by the attempt number (UI-142). */
export const REPLACE_BACKOFF_MS = 200;
/** After `REPLACE_ATTEMPTS` fruitless replacements the old rows stay and the next round starts after this pause (UI-142). */
export const REPLACE_PAUSE_MS = 5000;
const delay = (ms: number) => new Promise<void>(resolve => setTimeout(resolve, ms));
/** Owns one active view. An open finishing after a tab switch is closed immediately. */
export class TableController {
  source?: ViewDataSource;
  selection = SelectionModel.empty();
  counts: FilterCounts = { version: -1, filters: [] };
  error: unknown = null;
  pending = false;
  /** Where the view of `source` comes from: the window's crawl begin when it was requested (UI-018, `continuesCrawl`). */
  openedAt?: ViewOrigin;
  private generation = 0;
  /** Latest begin this controller has reacted to, and whether its outcome has been handled. */
  private beginSeen = crawlBegin.get().revision;
  private settledSeen = crawlBegin.settled();
  /** Revision of an outstanding begin for which the window saw the core replace its content (released view, new crawl id). */
  private proof = -1;
  /** Origin of the view a plain open is waiting for. */
  private inflight?: ViewOrigin;
  /** Revision of a begin whose answer had to discard a view requested while it was outstanding (its content is unknown):
   * its first crawl id continues nothing. */
  private doubt = -1;
  /** Revision of the begin after which the window's crawl id changed (the first change after a begin uses it up). */
  private consumed = -1;
  private countsRequest = 0;
  private countsEpoch = 0;
  private countsLoading?: Promise<void>;
  private listeners = new Set<() => void>();
  private revision = 0;
  private unsubscribe?: () => void;
  private disposed = false;
  private opening: Promise<void> = Promise.resolve();
  /** Last `Tick.countsVersion` answered with a counts request. It is a tick counter of the core and not comparable with `FilterCounts.version` (change sequence of the file). */
  private countsTick = -1;
  private abortBuild?: () => void;
  /** Tab and query of the active view, for a silent replacement when the core released or outdated it (UI-142). */
  private current?: { tab: string; query: TabQuery };
  /** The released view that is being replaced, and the open generation the replacement belongs to. */
  private replacing?: { source: ViewDataSource; generation: number };
  private staleTimer?: ReturnType<typeof setTimeout>;
  private retryTimer?: ReturnType<typeof setTimeout>;
  subscribe = (cb: () => void) => { this.listeners.add(cb); return () => { this.listeners.delete(cb); }; };
  snapshot = () => this.revision;
  private emit() { this.revision++; for (const cb of this.listeners) cb(); }
  fail = (error: unknown) => {
    if (this.disposed) return;
    // UI-142/UI-018: the core released the active view (e.g. its crawl session was replaced). The table fetches a new
    // one by itself and keeps the rows on screen meanwhile; this is no message for the user.
    if (isViewGone(error)) { this.noteRelease(); if (this.source) void this.replace(this.source); return; }
    if (!isSilentError(error)) { this.error = error; this.emit(); }
  };
  /** The core released a view: with a begin outstanding, it has replaced the content (UI-018). */
  private noteRelease() { if (!crawlBegin.settled()) this.proof = crawlBegin.get().revision; }
  /** Begin state when a view is requested now. */
  private origin(): ViewOrigin {
    const begin = crawlBegin.get(); const settled = crawlBegin.settled();
    return { revision: begin.revision, answer: begin.crawlId, settled, proof: !settled && this.proof === begin.revision, crawl: useSession.getState().crawl?.crawlId };
  }
  /**
   * UI-018, UI-114 (fix-sel): the table shows rows only from a view of the content the core holds now. After a begin in
   * this window (start, open, clear) that is a view requested after the answer, or – while the answer is outstanding –
   * after the window saw the core replace its content. Older rows are hidden at once and cannot be selected.
   */
  get shows(): boolean {
    if (!this.source) return false;
    const begin = crawlBegin.get(); const origin = this.openedAt;
    if (begin.revision === 0) return true;
    // A view that names its crawl shows the answered crawl, or it does not.
    if (crawlBegin.settled() && typeof begin.crawlId === "string" && this.source.crawlId === begin.crawlId) return true;
    return origin !== undefined && origin.revision === begin.revision && (origin.settled || origin.proof);
  }
  /**
   * A begin was sent or has been answered (subscribed to `crawlBegin`). Sending ends the selection and hides the rows.
   * The answer keeps a view requested after it (or for the crawl the window already knows by that id); any other view is
   * replaced by one requested now. A failed begin leaves the core's content as it was: its rows come back, unselected.
   */
  onBegin = () => {
    if (this.disposed) return;
    const begin = crawlBegin.get();
    if (begin.revision !== this.beginSeen) {
      this.beginSeen = begin.revision; this.settledSeen = false;
      this.countsEpoch++; this.countsRequest++; this.countsTick = -1; this.counts = { version: -1, filters: [] };
      this.applySelection(SelectionModel.empty());
    }
    if (this.settledSeen || !crawlBegin.settled()) return;
    this.settledSeen = true;
    const origin = this.openedAt;
    if (begin.crawlId === undefined) {
      // Failed: the view on screen (or the one being opened) shows the content the core still holds.
      if (this.source && origin) { this.openedAt = { ...this.origin(), crawl: origin.crawl }; this.emit(); }
      else if (this.current) void this.open(this.current.tab, this.current.query);
      return;
    }
    const trusted = this.source !== undefined && ((begin.crawlId !== null && this.source.crawlId === begin.crawlId)
      || (origin !== undefined && origin.revision === begin.revision && (origin.settled || (begin.crawlId !== null && origin.crawl === begin.crawlId))));
    if (trusted || !this.current) { this.emit(); return; }
    const discarded = this.source ? origin : this.inflight;
    if (discarded && discarded.revision === begin.revision && !discarded.settled) this.doubt = begin.revision;
    this.applySelection(SelectionModel.empty());
    void this.open(this.current.tab, this.current.query);
  };
  /**
   * The window's crawl id changed from `previous` to `next` (UpperTable). True when the view on screen continues: it shows
   * exactly the crawl this window began and that now arrives (`continuesCrawl`), as the first change after that begin.
   * While a begin is outstanding the change shows that the core holds other content.
   */
  crawlChanged(previous: string | undefined, next: string | undefined): boolean {
    const begin = crawlBegin.get();
    if (previous === next) { if (next !== undefined) this.consumed = begin.revision; return false; }
    if (!crawlBegin.settled()) this.proof = begin.revision;
    const first = this.consumed !== begin.revision; this.consumed = begin.revision;
    // A view that names its crawl decides by that name: its rows (and the selection in them, see `otherCrawl`) belong to
    // the arriving crawl or they do not. Only views without that name fall back to the begin rules below.
    if (this.source?.crawlId !== undefined) return this.source.crawlId === next;
    return first && this.doubt !== begin.revision && this.source !== undefined && continuesCrawl(next, begin, this.openedAt);
  }
  /** Selections made by the user (click, keyboard, context menu); see `focus`. */
  private userSelections = 0;
  /** The user's selection. Changes by the table itself go through `applySelection`. */
  setSelection = (selection: SelectionModel) => { this.userSelections++; useTabs.getState().endFocus(); this.applySelection(selection); };
  private applySelection(selection: SelectionModel) { this.selection = selection; useTableSelection.setState({ selection, viewId: this.source?.viewId, version: this.source?.version }); this.emit(); }
  activate() { this.disposed = false; }
  /**
   * The window's crawl changed. `keepSelection`: the table already shows this crawl (see `continuesCrawl`), so the
   * selection stays (UI-018); only the counts start over.
   */
  resetCrawl(keepSelection = false) {
    this.countsEpoch++; this.countsRequest++; this.countsTick = -1; this.counts = { version: -1, filters: [] };
    if (!keepSelection) this.applySelection(SelectionModel.empty());
  }
  /**
   * Opens a view for tab and query. With `keepRows` (same view, new crawl) the rows on screen stay until the new view
   * has delivered its visible rows (UI-142); otherwise the table shows the loading state meanwhile. With `continues`
   * as well, the new view continues the one on screen like a silent replacement: selection, focus row and position stay
   * (UI-018); used when the session only learns the identity of the crawl the table already shows.
   */
  async open(tab: string, query: TabQuery, options: { keepRows?: boolean; continues?: boolean } = {}): Promise<void> {
    const generation = ++this.generation;
    this.current = { tab, query }; this.clearTimers();
    this.abortBuild?.();
    const previous = this.source;
    if (options.keepRows && previous) {
      this.error = null; this.emit();
      this.opening = this.replace(previous, true, false, options.continues === true);
      await this.opening;
      return;
    }
    this.source = undefined; this.openedAt = undefined; this.unsubscribe?.(); this.pending = true; this.error = null; this.emit();
    // Retain explicit URL ids across tabs; an all-selection belongs to its old snapshot.
    if (this.selection.value.kind === "all") this.applySelection(SelectionModel.empty());
    if (previous) void previous.dispose().catch(this.fail);
    const job = async () => {
      try {
        const columns = await catalog.columns({ tab });
        if (generation !== this.generation || this.disposed) return;
        const requested = this.origin();
        this.inflight = requested;
        let opened: ViewHandle; let handle: ViewHandle | null;
        try {
          opened = await view.open({ spec: tabSpec(tab, query), columns: columns.map(c => c.key) });
          handle = await this.built(opened, generation);
        } finally { if (this.inflight === requested) this.inflight = undefined; }
        if (!handle || generation !== this.generation || this.disposed) { await view.close({ viewId: opened.viewId }); return; }
        const source = this.adopt(handle, query);
        // URL ids of one crawl mean other URLs in another: a view of another crawl starts without selection.
        if (otherCrawl(previous, source)) this.applySelection(SelectionModel.empty());
        this.source = source; this.openedAt = requested; this.unsubscribe = source.subscribe(() => this.emit());
        useTableSelection.setState({ selection: this.selection, viewId: source.viewId, version: source.version });
        this.pending = false; this.emit();
        // Version announcements that reached the session store before this source existed (UI-142, A01-21).
        const announced = useSession.getState().views[source.viewId];
        if (announced && announced.version > source.version) await source.onViewChanged(announced.version, announced.total ?? source.total);
        else await source.ensureRange(0, 30);
      } catch (error) { if (generation === this.generation) { this.pending = false; this.fail(error); } }
    };
    this.opening = job();
    await this.opening;
  }
  private adopt(handle: ViewHandle, query: TabQuery, predecessor?: ViewDataSource): ViewDataSource {
    const source = new ViewDataSource(handle, view, predecessor);
    source.setSorted(query.sort.length > 0); source.onError = this.fail;
    source.onStale = () => this.stale(source);
    return source;
  }
  /**
   * `Stale` is normal while a crawl writes: the next tick brings the newer version. When no newer version arrives, the
   * view is outdated in the core (e.g. its crawl configuration changed) and every request would stay `Stale`, leaving
   * empty rows; the table then replaces it (UI-142).
   */
  private stale(source: ViewDataSource): void {
    if (this.disposed || source !== this.source || this.staleTimer) return;
    const version = source.version;
    this.staleTimer = setTimeout(() => {
      this.staleTimer = undefined;
      if (!this.disposed && source === this.source && source.version === version) void this.replace(source);
    }, STALE_RECOVERY_MS);
  }
  private clearTimers(): void { clearTimeout(this.staleTimer); this.staleTimer = undefined; clearTimeout(this.retryTimer); this.retryTimer = undefined; }
  /**
   * Opens the same tab and query again under a new handle while the released view stays on screen, then swaps both
   * at the position the user looked at (UI-142, UI-018). The new view is installed only once it delivered the rows of
   * the visible window; a replacement that is released or outdated itself is dropped and tried again, up to
   * `REPLACE_ATTEMPTS` times per round with rounds `REPLACE_PAUSE_MS` apart. A tab switch or a new crawl in the meantime
   * wins. `opening`: called from `open` for a new crawl, where an error is shown like the error of a plain open.
   * `continues`: with `opening`, the crawl is not new to the table (see `continuesCrawl`); the new view continues the old one.
   */
  private async replace(released: ViewDataSource, opening = false, resumed = false, continues = false): Promise<void> {
    const target = this.current;
    const generation = this.generation;
    if (this.disposed || released !== this.source || !target) return;
    if (this.replacing?.source === released && this.replacing.generation === generation) return;
    // A paused round resumes by its timer only; requests failing meanwhile do not open views in a loop.
    if (this.retryTimer && !resumed) return;
    const token = { source: released, generation };
    this.replacing = token; this.clearTimers();
    const { first, last } = released.visible;
    const live = () => generation === this.generation && !this.disposed && this.source === released;
    try {
      for (let attempt = 0; attempt < REPLACE_ATTEMPTS; attempt++) {
        if (attempt > 0) { await delay(REPLACE_BACKOFF_MS * attempt); if (!live()) return; }
        let source: ViewDataSource;
        let requested: ViewOrigin;
        try {
          const columns = await catalog.columns({ tab: target.tab });
          if (!live()) return;
          requested = this.origin();
          const opened = await view.open({ spec: tabSpec(target.tab, target.query), columns: columns.map(c => c.key) });
          const handle = await this.built(opened, generation);
          if (!handle || !live()) { await view.close({ viewId: opened.viewId }).catch(() => undefined); return; }
          // A silent replacement continues the released view (selection, focus row, position); a new crawl does not (UI-018).
          source = this.adopt(handle, target.query, opening && !continues ? undefined : released);
        } catch (error) {
          if (!live()) return;
          if (isViewGone(error)) { this.noteRelease(); continue; }
          if (opening) this.drop(released);
          this.fail(error);
          return;
        }
        // Rows for the visible window first: the swap never shows placeholders (UI-142, A01-07).
        const from = Math.min(first, Math.max(0, source.total - 1));
        const to = Math.min(last, Math.max(0, source.total - 1));
        await source.ensureRange(from, to);
        if (!live()) { await source.dispose().catch(() => undefined); return; }
        // The source swallows a failed load (released or outdated replacement): try another one.
        if (!loaded(source, from, to)) { await source.dispose().catch(() => undefined); continue; }
        // Every view carries its own origin, also a silent replacement (fix-sel B2).
        await this.install(source, released, requested);
        return;
      }
      // No replacement delivered rows: the old rows stay, the next round follows after a pause.
      if (live()) this.retryTimer = setTimeout(() => { this.retryTimer = undefined; void this.replace(released, opening, true, continues); }, REPLACE_PAUSE_MS);
    } finally {
      if (this.replacing === token) this.replacing = undefined;
    }
  }
  /** Shows `source` in place of `released` and frees the latter. */
  private async install(source: ViewDataSource, released: ViewDataSource, openedAt: ViewOrigin): Promise<void> {
    this.unsubscribe?.();
    this.source = source; this.openedAt = openedAt; this.unsubscribe = source.subscribe(() => this.emit());
    this.pending = false;
    // A silent replacement may come from content that replaced the crawl meanwhile (another window, CLI/MCP, scheduler).
    if (this.selection.value.kind === "all" || otherCrawl(released, source)) this.applySelection(SelectionModel.empty());
    else useTableSelection.setState({ selection: this.selection, viewId: source.viewId, version: source.version });
    if (isViewGone(this.error)) this.error = null;
    this.emit();
    void released.dispose().catch(() => undefined);
    // A version announced for the new handle before it was installed (UI-142, A01-21).
    const announced = useSession.getState().views[source.viewId];
    if (announced && announced.version > source.version) await source.onViewChanged(announced.version, announced.total ?? source.total);
  }
  /** Removes `released` from the screen without a successor (an open for a new crawl failed). */
  private drop(released: ViewDataSource): void {
    this.unsubscribe?.(); this.unsubscribe = undefined;
    this.source = undefined; this.openedAt = undefined; this.pending = false;
    void released.dispose().catch(() => undefined);
    this.emit();
  }
  /**
   * `view.open` answers `building` when the build outlasts the core's synchronous window (it does while a crawl writes):
   * the handle then has neither columns nor version. Wait for the build operation and continue with the handle it delivers
   * (A01-16, A01-09). Resolves `null` when a newer open or `dispose` superseded this one.
   */
  private built(handle: ViewHandle, generation: number): Promise<ViewHandle | null> {
    if (handle.state !== "building") return Promise.resolve(handle);
    const opId = handle.op?.opId;
    if (!opId) return Promise.reject(new IpcError(localError("Internal", "err-internal")));
    return new Promise<ViewHandle | null>((resolve, reject) => {
      let off: (() => void) | undefined;
      let finished = false;
      const finish = (value: ViewHandle | null, error?: unknown) => {
        if (finished) return;
        finished = true; off?.(); if (this.abortBuild === abort) this.abortBuild = undefined;
        if (error !== undefined) reject(error);
        else {
          if (value === null) void op.cancel({ opId }).catch(() => undefined);
          resolve(value);
        }
      };
      const abort = () => finish(null);
      const check = () => {
        if (generation !== this.generation || this.disposed) { finish(null); return; }
        const status = useSession.getState().ops[opId];
        if (!status || status.state === "running") return;
        if (status.state === "done") {
          const result = status.result as Partial<ViewHandle> | null | undefined;
          if (result && typeof result.viewId === "string" && Array.isArray(result.columns)) finish(result as ViewHandle);
          else finish(null, new IpcError(localError("Internal", "err-internal")));
        } else if (status.state === "failed") finish(null, new IpcError(status.error ?? localError("Internal", "err-internal")));
        else finish(null);
      };
      this.abortBuild = abort;
      off = useSession.subscribe(check);
      check();
    });
  }
  async refreshCounts(): Promise<void> {
    this.countsRequest++;
    if (this.countsLoading) return this.countsLoading;
    // Ticks may arrive faster than a complete filter-count snapshot can be read.
    // Keep one request in flight and coalesce all intervening ticks into one follow-up.
    const refresh = async () => {
      let requested: number;
      do {
        requested = this.countsRequest;
        const epoch = this.countsEpoch;
        const segment = useSegments.getState().filter;
        try {
          const counts = await catalog.filterCounts(segment ? { segment } : {});
          if (!this.disposed && epoch === this.countsEpoch && JSON.stringify(segment) === JSON.stringify(useSegments.getState().filter) && counts.version >= this.counts.version) {
            this.counts = counts; this.emit();
          }
        } catch (error) { this.fail(error); }
      } while (!this.disposed && requested !== this.countsRequest);
    };
    this.countsLoading = refresh();
    try { await this.countsLoading; }
    finally { this.countsLoading = undefined; }
  }
  async tick(tick: Tick): Promise<void> {
    const jobs: Promise<void>[] = [];
    if (tick.countsVersion !== this.countsTick) { this.countsTick = tick.countsVersion; jobs.push(this.refreshCounts()); }
    const source = this.source;
    const changed = tick.views.find(v => v.viewId === source?.viewId);
    if (source && changed) jobs.push(source.onViewChanged(changed.version, changed.total ?? source.total));
    await Promise.all(jobs);
    if (source && source === this.source) this.applySelection(this.selection.forVersion(source.viewId, source.version));
  }
  /**
   * Selects the row of `id` and returns its position. Finding it takes several requests; a selection the user makes
   * meanwhile is newer and stays as it is (UI-012): otherwise seven marked URLs shrank to one, also in an open context
   * menu, and actions such as AI suggestions (AI-070) ran for the wrong URLs. `keep`: a selection containing the row stays.
   */
  async focus(id: number, keep = false): Promise<number | null> {
    const asked = this.userSelections;
    await this.opening;
    const source = this.source;
    if (!source) return null;
    const row = await source.locate(id);
    if (source !== this.source || asked !== this.userSelections) return null;
    if (row === null) { if (this.selection.value.kind === "ids" && this.selection.value.ids.length === 1) this.applySelection(SelectionModel.empty()); return null; }
    await source.ensureRow(row);
    if (source !== this.source || asked !== this.userSelections) return null;
    if (!keep || !this.selection.has(id)) this.applySelection(this.selection.select(id));
    source.setFocus(id, row);
    return row;
  }
  dispose() {
    this.clearTimers();
    this.disposed = true; this.generation++; this.countsRequest++; this.abortBuild?.(); this.unsubscribe?.(); this.listeners.clear();
    void this.source?.dispose().catch(() => undefined); this.source = undefined; this.openedAt = undefined;
    useTableSelection.setState({ selection: SelectionModel.empty(), viewId: undefined, version: undefined });
  }
}
/** The window's crawl begin when a view was requested (UI-018, fix-sel). */
export interface ViewOrigin {
  /** `crawlBegin` revision and answer at the request. */
  revision: number;
  answer: string | null | undefined;
  /** The begin had been answered (or had failed): the core held its content. */
  settled: boolean;
  /** The answer was outstanding, but the window had seen the core replace its content. */
  proof: boolean;
  /** The window's crawl id at the request. */
  crawl: string | undefined;
}
/**
 * UI-018: the window learns a crawl's id from its status, which can arrive after the table already opened a view and the
 * user selected rows in it (a short crawl reports its status first with its end and the automatic analysis). That view
 * shows the arriving crawl only if this window began it (`crawl.start`/`crawl.open`, answered with this id) and requested
 * the view after the answer. Content from elsewhere (no begin in this window) counts as a new crawl.
 */
export function continuesCrawl(next: string | undefined, begin: CrawlBegin, origin: ViewOrigin | undefined): boolean {
  return next !== undefined && origin !== undefined && begin.revision > 0 && origin.revision === begin.revision
    && origin.settled && begin.crawlId === next && origin.answer === next;
}
/** Both views name their crawl and the crawls differ (fix-sel, UI-018). */
function otherCrawl(before: ViewDataSource | undefined, after: ViewDataSource): boolean {
  return before?.crawlId !== undefined && after.crawlId !== undefined && before.crawlId !== after.crawlId;
}
/** All rows of the inclusive window are in memory (an empty view has none to load). */
function loaded(source: ViewDataSource, first: number, last: number): boolean {
  if (source.total <= 0) return true;
  for (let row = first; row <= last; row++) if (source.rowKey(row) === undefined) return false;
  return true;
}
