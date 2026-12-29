import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type RefObject, type UIEvent } from "react";
import { ComparisonNumbers } from "../../compare/ComparisonNumbers";
import { useComparison } from "../../compare/model";
import { useT, useFormat, useLanguageStore, type TFn } from "../../../i18n";
import type { Formatters } from "../../../i18n/format";
import type { FilterInfo } from "../../../ipc/gen/FilterInfo";
import type { FilterStateDto } from "../../../ipc/gen/FilterStateDto";
import type { OverviewDto } from "../../../ipc/gen/OverviewDto";
import type { OverviewTab } from "../../../ipc/gen/OverviewTab";
import { useSession } from "../../../state/session";
import { IssueBadge } from "../issues/IssueBadge";
import { FilterStatus, hasCount } from "../analysis/FilterStatus";
import { useSidebarNavigation } from "../frame/state";
import { ChartPane } from "../overview-chart/ChartPane";
import { OverviewChartArea } from "../overview-chart/OverviewChart";
import { highlighted, NoMatches, OverviewSearch, writeHighlighted } from "./OverviewSearch";
import { filterName, highlightOf, searchOverview, tabName, useOverviewSearch } from "./search";
import { entryKey, LINK_SUMMARY_KEY, SUMMARY_KEYS, useOverviewSelection, type EntryRef } from "./selection";

export { SUMMARY_KEYS };

export function overviewRows(data: OverviewDto, t: TFn): (string | number)[][] {
  const encountered = data.summary.find(r => r.key === SUMMARY_KEYS[0])?.count ?? 0;
  return [[t("sidebar-name"), t("sidebar-urls"), t("sidebar-percent-total")],
    ...SUMMARY_KEYS.flatMap(key => data.summary.filter(r => r.key === key).map(r => [r.key, r.count, r.key === LINK_SUMMARY_KEY ? "–" : `${(encountered ? r.count / encountered * 100 : 0).toFixed(1)} %`])),
    ...data.tabs.flatMap(tab => tab.filters.map(f => [`${tab.tab}: ${f.id}`, hasCount(f.state) ? f.count ?? "–" : "–", hasCount(f.state) && f.pct != null ? `${f.pct.toFixed(1)} %` : "–"]))];
}

const NO_STALE: readonly string[] = [];
const STALE: FilterStateDto = { kind: "stale" };

/** Same function identity across renders, always calling the latest callback (memoized rows stay skipped). */
function useLatest<A extends unknown[]>(callback: (...args: A) => void): (...args: A) => void {
  const latest = useRef(callback);
  latest.current = callback;
  return useCallback((...args: A) => latest.current(...args), []);
}

/** UI-102: is this entry selected? Rows subscribe to their own flag only, so a selection change renders two rows. */
function useSelected(entry: EntryRef): boolean {
  const key = entryKey(entry);
  return useOverviewSelection(s => !!s.entry && entryKey(s.entry) === key);
}
const select = (entry: EntryRef) => useOverviewSelection.getState().select(entry);

/**
 * UI-060 (Nachtrag 11.12.2026): the whole row is the click target, while the name stays the row's one button for keyboard
 * and assistive technology. A click on a control with its own action (the name, „Crawl-Analyse starten“, a settings link)
 * is left to that control.
 */
function rowClick(activate: () => void) {
  return (e: MouseEvent<HTMLTableRowElement>) => {
    const target = e.target instanceof Element ? e.target : null;
    if (target?.closest("button, a, input, select, textarea, [role='button'], [role='link']")) return;
    activate();
  };
}

/** UI-060 (Nachtrag 11.12.2026): Summary rows that navigate, to tab + filter `All`; the other Summary rows stay plain. */
const SUMMARY_NAVIGATION: Readonly<Record<string, string>> = { "Total Internal URLs": "Internal", "Total External URLs": "External" };

/** What the search and the collapsed state change on a mounted filter row (UI-149). `highlight` null: written later. */
type PaintRow = (visible: boolean, highlight: string | null, lang: string) => void;
/** The mounted filter rows by entry key. */
type Rows = Map<string, PaintRow>;

/**
 * One filter row. UI-145/UI-018 (M2-FIX-LIVE): while a crawl runs, the shared count answers every few seconds, and
 * most answers change only `ageMs` or a few dozen of the ~400 filters. TanStack Query keeps unchanged filter objects
 * (structural sharing), so a row renders again only when its own filter, stale mark or selection changes.
 *
 * UI-149: a key press in the search can show, hide and highlight almost all ~400 rows. Rendering them cost up to 38 ms, so
 * rows stay mounted, and only `hidden`, the tree entry and the content of the name button are written to the DOM, by
 * {@link PaintRow} from the layout effect of the Overview. React renders the button without children and never touches these
 * three; a hidden row has no tree entry, so arrow keys skip it.
 */
const FilterRow = memo(function FilterRow({ tab, filter, label, rows, staleStep, startAnalysis }: { tab: string; filter: FilterInfo; label: string; rows: Rows; staleStep: boolean; startAnalysis: () => void }) {
  const f = useFormat();
  const row = useRef<HTMLTableRowElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const entry: EntryRef = { kind: "filter", tab, filter: filter.id };
  const key = entryKey(entry);
  const selected = useSelected(entry);
  const counted = hasCount(filter.state);
  // UI-061 (Nachtrag 11.12.2026): type symbol, type and priority only when the filter counts at least one URL.
  const marked = counted && filter.count != null && filter.count > 0;
  const activate = () => { select(entry); useSidebarNavigation.getState().navigate(tab, filter.id); };
  useLayoutEffect(() => {
    let painted: { visible: boolean; highlight: string } | null = null;
    const paint: PaintRow = (visible, next, lang) => {
      if (!row.current || !button.current) return;
      if (painted?.visible !== visible) {
        row.current.hidden = !visible;
        if (visible) button.current.dataset.ovcEntry = key; else delete button.current.dataset.ovcEntry;
      }
      const highlight = next ?? painted?.highlight ?? "";
      if (painted?.highlight !== highlight) writeHighlighted(button.current, label, highlight, lang);
      painted = { visible, highlight };
    };
    rows.set(key, paint);
    return () => { rows.delete(key); };
  }, [rows, key, label]);
  return <tr ref={row} className={["os-ovc-row", (filter.state.kind === "stale" || staleStep) ? "os-sidebar-stale" : ""].filter(Boolean).join(" ")} onClick={rowClick(activate)}>
    {/* UI-102: a click selects the row and navigates as before (UI-060); so does a click anywhere else in the row. */}
    <th scope="row"><button ref={button} type="button" aria-current={selected || undefined} onClick={activate} />{filter.issue && marked && <IssueBadge badge={filter.issue} />}<FilterStatus state={filter.state} startAnalysis={startAnalysis} />{filter.state.kind !== "stale" && staleStep && <FilterStatus state={STALE} />}</th>
    <td>{counted && filter.count != null ? f.integer(filter.count) : "–"}</td><td>{counted ? percent(f, filter.pct) : "–"}</td>
  </tr>;
});

const TableHead = memo(function TableHead() {
  const t = useT();
  return <thead><tr><th>{t("sidebar-name")}</th><th>{t("sidebar-urls")}</th><th>{t("sidebar-percent-total")}</th></tr></thead>;
});

/** The table of one tab; the search does not render it (see {@link FilterRow}). */
const FilterTable = memo(function FilterTable({ tab, label, collapsed, rows, staleSteps, startAnalysis }: { tab: OverviewTab; label: string; collapsed: boolean; rows: Rows; staleSteps: readonly string[]; startAnalysis: () => void }) {
  const t = useT();
  const lang = useLanguageStore(s => s.lang);
  return <table className="os-sidebar-table" aria-label={label} hidden={collapsed}><TableHead /><tbody>{tab.filters.map(filter =>
    <FilterRow key={filter.id} tab={tab.tab} filter={filter} label={filterName(t, lang, filter).label} rows={rows} staleStep={staleSteps.includes(filter.analysisStep ?? "")} startAnalysis={startAnalysis} />)}</tbody></table>;
});

/** One tab with its filters; `hidden`: the search shows nothing of it (UI-149). `highlight` as in {@link highlightOf}. */
const TabSection = memo(function TabSection({ tab, hidden, highlight, collapsed, rows, staleSteps, toggle, startAnalysis }: { tab: OverviewTab; hidden: boolean; highlight: string; collapsed: boolean; rows: Rows; staleSteps: readonly string[]; toggle: (id: string) => void; startAnalysis: () => void }) {
  const t = useT();
  const lang = useLanguageStore(s => s.lang);
  const entry: EntryRef = { kind: "tab", tab: tab.tab };
  const selected = useSelected(entry);
  const label = tabName(t, lang, tab.tab).label;
  // UI-102: the name selects the block; the arrow (and arrow right/left) expands and collapses it (UI-061). The arrow's
  // accessible name is a translated action, never the glyph.
  return <section hidden={hidden}>
    <div className="os-ovc-group-row">
      <button type="button" className="os-sidebar-toggle" aria-expanded={!collapsed} aria-label={t(collapsed ? "sidebar-tab-expand" : "sidebar-tab-collapse", { tab: label })} data-ovc-toggle={hidden ? undefined : tab.tab} onClick={() => toggle(tab.tab)}><span aria-hidden>{collapsed ? "▸" : "▾"}</span></button>
      <button type="button" className="os-sidebar-group" data-ovc-entry={hidden ? undefined : entryKey(entry)} aria-current={selected || undefined} onClick={() => select(entry)}>{highlighted(label, highlight, lang)}</button>
    </div>
    <FilterTable tab={tab} label={label} collapsed={collapsed} rows={rows} staleSteps={staleSteps} startAnalysis={startAnalysis} />
  </section>;
});

function percent(f: Formatters, n?: number | null): string {
  return n == null ? "–" : `${f.decimal(n, 1)} %`;
}

const NO_TOGGLED: readonly string[] = [];

const SUMMARY: EntryRef = { kind: "summary" };

function SummaryCaption() {
  const t = useT();
  const selected = useSelected(SUMMARY);
  return <caption><button type="button" data-ovc-entry="summary" aria-current={selected || undefined} onClick={() => select(SUMMARY)}>{t("sidebar-summary")}</button></caption>;
}

/** Lower bounds of the real heights in every density: block header, one filter row. */
const MIN_HEADER = 28;
const MIN_ROW = 24;

/** From this many appearing rows on, laying out only the blocks in view first is worth its own cost. */
const MANY_ROWS = 100;

/**
 * UI-149: a broad search changes hundreds of rows at once, most of them below the visible part. In the first frame of a new
 * search text every row appears or disappears, but only rows in view get their highlight, and if many rows appear, the
 * browser lays out only the blocks in view (`content-visibility`, CSS); the rest follows in the next frame. Only at the top of
 * the tree, where the height of the blocks below cannot move what is visible.
 *
 * `paint(height)` writes all rows, highlights those that can lie within `height` pixels, and returns how many rows each block
 * shows and how many of them are new. It uses lower bounds of the real heights, like the height reserved for the blocks:
 * otherwise a block that moves up into view would stay empty for that frame. Returns the `onScroll` handler of the tree:
 * reading `scrollTop` right after the change would force the layout this avoids.
 */
function useVisibleFirst(tree: RefObject<HTMLElement | null>, search: string, paint: (height: number) => { rows: number[]; added: number }): (e: UIEvent<HTMLElement>) => void {
  const latest = useRef(paint);
  latest.current = paint;
  const before = useRef(search);
  const scrolled = useRef(false);
  const frame = useRef(0);
  useEffect(() => () => cancelAnimationFrame(frame.current), []);
  // Runs after the effects of the rows, before the browser paints: new rows and new names are written in the same frame.
  useLayoutEffect(() => {
    const host = tree.current;
    const changed = before.current !== search;
    before.current = search;
    if (changed) {
      cancelAnimationFrame(frame.current);
      delete host?.dataset.ovcVisibleFirst;
    }
    if (!changed || scrolled.current || !host) { paint(Infinity); return; }
    const { rows, added } = paint(window.innerHeight);
    if (added >= MANY_ROWS) {
      host.querySelectorAll<HTMLElement>(":scope > section").forEach((block, i) => block.style.setProperty("contain-intrinsic-block-size", `${MIN_HEADER + (rows[i] ?? 0) * MIN_ROW}px`));
      host.dataset.ovcVisibleFirst = "";
    }
    frame.current = requestAnimationFrame(() => {
      frame.current = requestAnimationFrame(() => {
        latest.current(Infinity);
        delete host.dataset.ovcVisibleFirst;
      });
    });
  });
  return useCallback(e => { scrolled.current = e.currentTarget.scrollTop > 0; }, []);
}

/** Tree keyboard (UI-102): arrow up/down moves the selection, arrow right/left expands/collapses a tab block. */
function onTreeKey(e: KeyboardEvent<HTMLDivElement>, toggle: (id: string) => void, collapsed: readonly string[]): void {
  const target = e.target as HTMLElement;
  const host = e.currentTarget;
  const items = [...host.querySelectorAll<HTMLElement>("[data-ovc-entry]")];
  const own = target.closest<HTMLElement>("[data-ovc-entry],[data-ovc-toggle]");
  if (!own || !host.contains(own)) return;
  const tab = own.dataset.ovcToggle ?? (own.dataset.ovcEntry?.startsWith("tab:") ? own.dataset.ovcEntry.slice(4) : undefined);
  const index = items.indexOf(own.dataset.ovcToggle !== undefined ? items.find(i => i.dataset.ovcEntry === `tab:${own.dataset.ovcToggle}`)! : own);
  const move = (to: HTMLElement | undefined) => {
    if (!to) return;
    to.focus();
    const key = to.dataset.ovcEntry!;
    select(key === "summary" ? SUMMARY : key.startsWith("tab:") ? { kind: "tab", tab: key.slice(4) } : { kind: "filter", tab: key.slice(7, key.indexOf("\u001f")), filter: key.slice(key.indexOf("\u001f") + 1) });
  };
  if (e.key === "ArrowDown") move(items[index + 1]);
  else if (e.key === "ArrowUp") move(items[Math.max(0, index - 1)]);
  else if (e.key === "ArrowRight" && tab !== undefined) { if (collapsed.includes(tab)) toggle(tab); }
  else if (e.key === "ArrowLeft" && tab !== undefined) { if (!collapsed.includes(tab)) toggle(tab); }
  else if (e.key === "ArrowLeft" && own.dataset.ovcEntry?.startsWith("filter:")) {
    const key = own.dataset.ovcEntry;
    move(items.find(i => i.dataset.ovcEntry === `tab:${key.slice(7, key.indexOf("\u001f"))}`));
  } else return;
  e.preventDefault();
}

function OverviewContent({ data, collapsed, toggle, startAnalysis, staleSteps = NO_STALE }: { data: OverviewDto; collapsed: readonly string[]; staleSteps?: readonly string[]; toggle: (id: string) => void; startAnalysis: () => void }) {
  const t = useT();
  const f = useFormat();
  const lang = useLanguageStore(s => s.lang);
  const tree = useRef<HTMLDivElement>(null);
  // UI-149: the search only hides rows. Blocks with matches open for its duration; closing one meanwhile holds for this
  // search text and never touches the saved state, which applies again once the field is empty.
  const search = useOverviewSearch(s => s.text).trim();
  const matches = useMemo(() => searchOverview(data, t, lang, search), [data, t, lang, search]);
  const [closed, setClosed] = useState({ search: "", tabs: NO_TOGGLED });
  const closedNow = closed.search === search ? closed.tabs : NO_TOGGLED;
  const shownCollapsed = matches ? closedNow : collapsed;
  const onToggle = useLatest((id: string) => {
    if (matches) setClosed({ search, tabs: closedNow.includes(id) ? closedNow.filter(x => x !== id) : [...closedNow, id] });
    else toggle(id);
  });
  const onStartAnalysis = useLatest(startAnalysis);
  const [rows] = useState<Rows>(() => new Map());
  const visibleRows = useRef<ReadonlySet<string>>(new Set());
  const onScroll = useVisibleFirst(tree, search, height => {
    let left = height;
    let added = 0;
    const now = new Set<string>();
    const counts = data.tabs.map(tab => {
      const shown = matches ? matches.tabs.get(tab.tab) : tab.filters;
      const open = !!shown && !shownCollapsed.includes(tab.tab);
      const some = open && shown.length < tab.filters.length ? new Set(shown.map(filter => filter.id)) : null;
      if (shown) left -= MIN_HEADER;
      for (const filter of tab.filters) {
        const key = entryKey({ kind: "filter", tab: tab.tab, filter: filter.id });
        const show = open && (!some || some.has(filter.id));
        rows.get(key)?.(show, left <= 0 ? null : show ? highlightOf(filterName(t, lang, filter), search, lang) : "", lang);
        if (!show) continue;
        left -= MIN_ROW;
        now.add(key);
        if (!visibleRows.current.has(key)) added++;
      }
      return open ? shown.length : 0;
    });
    visibleRows.current = now;
    return { rows: counts, added };
  });
  const activeComparison = useComparison(s => !!s.session);
  const navigate = useSidebarNavigation(s => s.navigate);
  const crawl = useSession(s => s.crawl?.crawlId ?? null);
  // UI-102: another crawl (or a cleared one) drops the selection.
  useEffect(() => useOverviewSelection.getState().forCrawl(crawl), [crawl]);
  const encountered = data.summary.find(r => r.key === SUMMARY_KEYS[0])?.count ?? 0;
  if (activeComparison) return <ComparisonNumbers />;
  const content = <div ref={tree} className="os-sidebar-overview" data-searching={matches ? "" : undefined} onScroll={onScroll} onKeyDown={e => onTreeKey(e, onToggle, shownCollapsed)}>
    {(!matches || matches.summary.size > 0) && <table className="os-sidebar-table"><SummaryCaption /><TableHead /><tbody>
      {SUMMARY_KEYS.map((key, i) => {
        const row = data.summary.find(r => r.key === key); if (!row || (matches && !matches.summary.has(key))) return null;
        const tab = SUMMARY_NAVIGATION[key]; const label = highlighted(t(`sidebar-summary-${i}`), search, lang);
        const go = tab ? () => navigate(tab, "All") : undefined;
        return <tr key={key} className={go ? "os-ovc-row" : undefined} onClick={go && rowClick(go)}><th scope="row">{go ? <button type="button" onClick={go}>{label}</button> : label}</th><td>{f.integer(row.count)}</td><td>{key === LINK_SUMMARY_KEY ? "–" : percent(f, encountered ? row.count / encountered * 100 : 0)}</td></tr>;
      })}
    </tbody></table>}
    {data.tabs.map(tab => {
      const hidden = !!matches && !matches.tabs.has(tab.tab);
      return <TabSection key={tab.tab} tab={tab} hidden={hidden} highlight={hidden ? "" : highlightOf(tabName(t, lang, tab.tab), search, lang)} collapsed={shownCollapsed.includes(tab.tab)} rows={rows} staleSteps={staleSteps} toggle={onToggle} startAnalysis={onStartAnalysis} />;
    })}
  </div>;
  // The live region exists before the hint appears, so screen readers announce it.
  const top = <><OverviewSearch tree={tree} /><div aria-live="polite">{matches?.empty && <NoMatches />}</div>{content}</>;
  return <ChartPane tree={top} chart={<OverviewChartArea data={data} startAnalysis={onStartAnalysis} />} />;
}

// Unrelated status ticks must not reconcile every filter row.
export const Overview = memo(OverviewContent);
