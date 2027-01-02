import { LiveViewTotal } from "./LiveViewTotal";
import { tabId } from "../../ui/primitives/TabBar";
import { Dashboard } from "../dashboard/Dashboard";
import { HostPauseBar } from "../host-pause";
import { RecheckBar, useRecheck } from "../recheck";
import { ComparisonOverviewUnavailable, ComparisonTable } from "../compare/ComparisonTable";
import { useComparison } from "../compare/model";
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { DataGrid, type GridController } from "../../grid/DataGrid";
import type { ViewDataSource } from "../../data/ViewDataSource";
import { copySelection } from "../../grid/copy";
import { currentLanguage, useT } from "../../i18n";
import { ChevronDown, Columns3, FolderTree, List, Upload } from "lucide-react";
import { columnLabel, filterLabel, tabLabel } from "../../i18n/canon";
import { crawl } from "../../ipc/crawl";
import { eventBus } from "../../ipc/events";
import { toCmdError } from "../../ipc/errors";
import { op } from "../../ipc/op";
import type { Selection } from "../../ipc/gen/Selection";
import type { ViewSpec } from "../../ipc/gen/ViewSpec";
import { columnsForFilter, exportColumns, storedColumns, useColumns } from "../../state/columns";
import { usePrefs } from "../../state/prefs";
import { useSession } from "../../state/session";
import { cycleSort, defaultQuery, useTabs } from "../../state/tabs";
import { useAction } from "../../ui/actions";
import { currentPlatform } from "../../ui/platform";
import { Button, IconButton } from "../../ui/primitives/Button";
import { Dialog, DialogFooter } from "../../ui/primitives/Dialog";
import { ComboBox } from "../../ui/primitives/ComboBox";
import { Badge, Banner, ProgressBar } from "../../ui/primitives/Feedback";
import { Checkbox, SearchField } from "../../ui/primitives/fields";
import { EmptyState } from "../../ui/primitives/EmptyState";
import { Menu, MenuBody, type MenuEntry } from "../../ui/primitives/Menu";
import { Popover } from "react-aria-components";
import { Tooltip } from "../../ui/primitives/Tooltip";
import { FONT_STACKS, SIZES, resolveTokens } from "../../ui/tokens/tokens";
import { resolveTheme, systemPrefersDark } from "../../ui/tokens/theme";
import { ColumnsMenu } from "./ColumnsMenu";
import { confirmsRemoval } from "./RemovalConfirmationSettings";
import { saveTableState } from "../../state/tabs";
import { TableController } from "./controller";
import { tabContextEntries, tabPanel, tabPanelStore } from "../../app/mainRegions";
import { crawlBegin } from "../../ipc/begin/crawlBegin";
import { setDetailSelection } from "../detail/frame/selection";
import { claimNavigation, useSidebarNavigation } from "../sidebar/frame/state";
import { useSharedFilterCount } from "../sidebar/frame/useSidebarQuery";
import { openExport as openExportDialog, registerExportContext } from "../export/model";
import { SelectionModel } from "../../state/selection";
import { contextSelection, openSelected, launchBrowser } from "./actions";
import { allSelectedIds } from "./selection";
import { hasAction, runAction } from "../../ui/actions";
import { registerMenuContributions } from "../../ui/menu/registry";
import { viz } from "../../ipc/viz";
import { view } from "../../ipc/view";
import { segmentLabelColor } from "../../ui/tokens/tokens";
import { AdvancedSearch, parseQuery, searchErrorText, validateRules } from "../table-advanced/AdvancedSearch";
import { ColumnConfigurator } from "../table-advanced/ColumnConfigurator";
import { SegmentControls } from "../table-advanced/SegmentControls";
import { advancedContextEntries } from "../table-advanced/contextEntries";
import { formatRule } from "../table-advanced/query";
import { segmentColor, useSearchHistory, useSegments } from "../table-advanced/stores";
import { isAiTab } from "../ai/preview";
import "./table.css";
import { SemanticBar } from "../ai/semantic/SemanticBar";
import { SemanticGuide } from "../ai/semantic/SemanticGuide";

const SEMANTIC_FILTERS: readonly string[] = ["Semantically Similar", "Low Relevance Content"];

/** The URLs an action was requested for, with their number and the crawl they belong to. */
type PickedSelection = { selection: Selection; total: number; crawlId?: string; address?: string };
/** UI-114: the address of a selection of exactly one URL; `undefined` if it is not (or no longer) in this view. */
async function singleAddress(source: ViewDataSource, { selection, total }: PickedSelection): Promise<string | undefined> {
  if (total !== 1) return undefined;
  try {
    const id = selection.kind === "ids" ? selection.ids[0] : (await allSelectedIds())?.[0];
    const row = id === undefined ? null : await source.locate(id);
    if (row === null) return undefined;
    const rows = await view.rows({ viewId: source.viewId, version: source.version, offset: row, limit: 1, columns: ["Address"] });
    const address = rows.cells[0]?.[0];
    return rows.rowKeys[0] === id && typeof address === "string" ? address : undefined;
  } catch { return undefined; } // The question also works without the address.
}
const ignoreSelection = () => undefined;
const ignoreContext = () => undefined;
export function UpperTable() {
  const active = useComparison(s => !!s.session);
  const overview = useTabs(s => s.view === "overview");
  // UI-150/UI-061 (OS-Festlegung): the overview dashboard is not available in a comparison; the tabs show the comparison.
  // A8 (B4-CMPUI2): every branch carries the panel id the tab bar's `aria-controls` names; the wrapper has no box of its own.
  return active ? overview ? <ComparisonOverviewUnavailable /> : <ComparisonTable />
    : overview ? <div id="data-panel" className="u10-panel-contents"><Dashboard /></div> : <RegularUpperTable />;
}
function RegularUpperTable() {
  const t = useT(); const locale = currentLanguage(); const tabs = useTabs();
  const query = tabs.queries[tabs.active] ?? defaultQuery();
  const appearance = usePrefs(s => s.appearance);
  const crawlId = useSession(s => s.crawl?.crawlId);
  const columnState = useColumns();
  const columns = columnState.byTab[tabs.active] ?? [];
  const shownColumns = columnsForFilter(tabs.active, query.filter, columnState.metadata[tabs.active] ?? [], columns);
  const segments = useSegments();
  const segmentKey = `${JSON.stringify(segments.filter)}:${segments.revision}`;
  const [advanced, setAdvanced] = useState(false);
  const [configurator, setConfigurator] = useState(false);
  const [resetAll, setResetAll] = useState(false);
  const [searchError, setSearchError] = useState<string>();
  const controller = useMemo(() => new TableController(), []);
  useSyncExternalStore(controller.subscribe, controller.snapshot);
  const source = controller.source;
  // fix-sel (UI-018, UI-114): rows of content the core may no longer hold are hidden and cannot be selected.
  const hidden = source !== undefined && !controller.shows;
  const sourceCrawl = source?.crawlId;
  const grid = useRef<GridController | null>(null);
  const search = useRef<HTMLDivElement>(null); const filterRef = useRef<HTMLDivElement>(null);
  const [text, setText] = useState(query.search);
  const [context, setContext] = useState<{ column: string; urlId?: number; x: number; y: number }>();
  const anchor = useRef<HTMLSpanElement>(null);
  const [operation, setOperation] = useState<{ id: string; total: number; action?: "recrawl" | "remove" }>();
  const status = useSession(s => operation ? s.ops[operation.id] : undefined);
  const analysis = useSession(s => s.analysis);
  const [stale, setStale] = useState(false);
  const recheckStale = useRecheck(s => s.stale); // UI-114: „Fehler erneut prüfen“ makes the analysis outdated like a recrawl.
  const [remove, setRemove] = useState(false); const [removal, setRemoval] = useState<PickedSelection>(); const [skipRemoval, setSkipRemoval] = useState(false);
  const [copyConfirm, setCopyConfirm] = useState(false);
  const copyResolve = useRef<((ok: boolean) => void) | undefined>(undefined);
  const confirmLargeCopy = () => new Promise<boolean>(resolve => { copyResolve.current?.(false); copyResolve.current = resolve; setCopyConfirm(true); });
  const [browserConfirm, setBrowserConfirm] = useState(false);
  const browserResolve = useRef<((ok: boolean) => void) | undefined>(undefined);
  const count = source && !hidden ? controller.selection.count(source.total) : 0;
  const current = tabs.catalog.find(tab => tab.id === tabs.active);
  // UI-018 (M2-N27): while the crawl runs, filter counts come from the shared, throttled count. The active filter's
  // chip, list entry and the footer follow the live view total instead (≤ 1 s) when the view is exactly that filter.
  const liveKey = !query.search && !query.rules && !segments.filter ? `${crawlId ?? ""}|${tabs.active}|${query.filter}` : null;
  const openedFor = useRef<string | null>(null);
  const liveCountEnabled = liveKey !== null && openedFor.current === liveKey;
  const filters = (current?.filters ?? []).map(f => controller.counts.filters.find(row => row.tab === tabs.active && row.filter.id === f.id)?.filter ?? f)
    .sort((a, b) => a.id === "All" ? -1 : b.id === "All" ? 1 : 0);
  const activeFilter = filters.find(f => f.id === query.filter);
  const total = filters.find(f => f.id === "All")?.count;
  // UI-006 (Nachtrag 11.12.2026, ruhige Filterleiste): until the table's count answer holds the active filter, its chip
  // and list entry show the shared count of the sidebar (UI-061) when that has a value, so the bar does not shift when
  // the answer arrives late after a tab or filter change. Without such a value the bar behaves as before.
  const answered = controller.counts.filters.some(row => row.tab === tabs.active && row.filter.id === query.filter);
  const sharedCount = useSharedFilterCount(tabs.active, query.filter, segments.filter);
  const earlyCount = answered ? undefined : sharedCount;
  const fail = controller.fail;
  useEffect(() => { controller.activate(); return () => { controller.dispose(); browserResolve.current?.(false); copyResolve.current?.(false); }; }, [controller]);
  // UI-018 (fix-sel): a begin of new content in this window hides the old rows and ends the selection; the first crawl
  // id after it continues the view on screen only if that view shows exactly this crawl (`TableController.crawlChanged`).
  useEffect(() => crawlBegin.subscribe(controller.onBegin), [controller]);
  const knownCrawl = useRef(crawlId);
  const continuedCrawl = useRef<string>(undefined);
  useEffect(() => {
    const continues = controller.crawlChanged(knownCrawl.current, crawlId);
    knownCrawl.current = crawlId; continuedCrawl.current = continues ? crawlId : undefined;
    controller.resetCrawl(continues);
  }, [controller, crawlId]);
  // UI-006: a click in Overview/Issues sets tab, filter and search (A01-03). The store keeps the latest request, so a
  // request made before this table mounted is applied as well. UI-060 (Nachtrag 11.12.2026): every target is applied
  // exactly once, also across a remount (view „Übersicht“ unmounts this table); afterwards the user's choice counts.
  const navigation = useSidebarNavigation(s => s.target);
  useEffect(() => {
    if (!navigation || !tabs.loaded || !claimNavigation(navigation)) return;
    const { spec } = navigation; const store = useTabs.getState();
    if (!store.catalog.some(tab => tab.id === spec.tab)) return;
    if (store.hidden.includes(spec.tab)) void store.show(spec.tab, true).catch(fail);
    if (spec.segment) segments.setFilter(spec.segment);
    store.select(spec.tab, spec.filter);
    const search = spec.search;
    if (search?.kind === "simple") store.query({ search: search.text, rules: null });
    else if (search?.kind === "rules") store.query({ search: "", rules: { tree: search.tree, caseSensitive: search.caseSensitive, text: formatRule(search.tree) } });
    else store.query({ search: "", rules: null });
    grid.current?.scrollTo(0);
  }, [navigation, tabs.loaded]);
  // UI-030/UI-012: the detail pane follows the table selection (A01-02). Only explicit URL ids are published;
  // a select-all stays a table concern and the detail pane shows its focus row.
  const selected = controller.selection;
  // M4-N01 C17: an unchanged table selection (same ids, focus, tab and crawl, e.g. a new but equal selection object) is
  // not published again, so a selection the detail pane received directly (e.g. from a tab panel) stays.
  const publishedSelection = useRef<string | undefined>(undefined);
  useEffect(() => {
    const ids = selected.value.kind === "ids" ? selected.value.ids : selected.focus !== undefined ? [selected.focus] : [];
    // fix-sel: the crawl of the rows the selection was made in (the window's crawl for views without that name).
    const selectionCrawl = sourceCrawl ?? crawlId;
    const key = JSON.stringify([ids, selected.focus ?? null, tabs.active, selectionCrawl ?? null]);
    if (publishedSelection.current === key) return;
    publishedSelection.current = key;
    setDetailSelection({ urlIds: ids, ...(selected.focus !== undefined ? { focus: selected.focus } : {}), topTab: tabs.active, ...(selectionCrawl ? { crawlId: selectionCrawl } : {}) });
  }, [selected, tabs.active, crawlId, sourceCrawl]);
  useEffect(() => () => { publishedSelection.current = undefined; setDetailSelection({ urlIds: [] }); }, []);
  useEffect(() => {
    void columnState.load(tabs.active).catch(fail);
  }, [tabs.active, crawlId]);
  // UI-142: a new crawl releases the view; the same view is opened again while its rows stay on screen.
  const openedView = useRef<{ crawlId?: string; key: string }>(undefined);
  useEffect(() => {
    if (!tabs.loaded) return;
    openedFor.current = !query.search && !query.rules && !segments.filter ? `${crawlId ?? ""}|${tabs.active}|${query.filter}` : null;
    const key = JSON.stringify([tabs.active, query.filter, query.search, query.sort, query.rules ?? null, segmentKey]);
    const keepRows = openedView.current !== undefined && openedView.current.key === key && openedView.current.crawlId !== crawlId;
    const continues = keepRows && continuedCrawl.current === crawlId;
    openedView.current = { crawlId, key }; continuedCrawl.current = undefined;
    void controller.open(tabs.active, query, { keepRows, continues });
    setText(query.search);
    if (query.rules) setText(query.rules.text);
  }, [controller, tabs.loaded, tabs.active, query.filter, query.search, JSON.stringify(query.sort), JSON.stringify(query.rules ?? null), crawlId, segmentKey]);
  useEffect(() => {
    void controller.refreshCounts();
    return eventBus.on("tick", tick => { void controller.tick(tick).catch(fail); });
  }, [controller, crawlId, segmentKey]);
  // UI-004 [M4], AI-070 (fix ai-preview-stale): the core counts the AI filters only while „KI (Vorschau)“ is on, and the
  // switch changes neither the crawl nor the counts version. When the catalog gains or loses AI tabs (the core has applied
  // the switch by then, in every window), the counts are fetched again; otherwise the total of an AI tab stayed „–“.
  const aiCatalog = useMemo(() => tabs.catalog.filter(tab => isAiTab(tab.id)).map(tab => tab.id).join("\n"), [tabs.catalog]);
  const countedAiCatalog = useRef(aiCatalog);
  useEffect(() => {
    if (countedAiCatalog.current === aiCatalog) return;
    countedAiCatalog.current = aiCatalog;
    void controller.refreshCounts().catch(fail);
  }, [controller, aiCatalog]);
  // Segment label colours (UI-020); stable between renders so the grid does not redraw every cell.
  const cellColors = useCallback((column: string, value: unknown) => {
    const color = column === "Segment" ? segmentColor(segments.segments, value) : undefined;
    return color ? { background: color, text: segmentLabelColor(color) } : undefined;
  }, [segments.segments]);
  // Status hints (08 AI-020, K4-38): the core's column metadata maps a cell value to a hint ID; the text comes from the
  // canonical-name catalogs. No mapping in the UI.
  const statusHints = source?.columns;
  const cellHint = useCallback((column: string, value: unknown) => {
    const id = typeof value === "string" ? statusHints?.find(c => c.key === column)?.statusHints?.[value] : undefined;
    return id ? t(id) : undefined;
  }, [statusHints, t]);
  const setGrid = useCallback((value: GridController | null) => { grid.current = value; }, []);
  // M4-N01 C10 (AI-076, K4-39): panel registered for the active tab, shown next to the grid.
  useSyncExternalStore(tabPanelStore.subscribe, tabPanelStore.version);
  const TabPanel = tabPanel(tabs.active);
  // A new view (tab, query, crawl) or a jump (`tabs.focusId`, UI-090) shows the focus row. A silent replacement of the
  // same view (UI-142) is no such event: the selection keeps its rows and anchor, the table its position (UI-012, UI-018).
  // A jump counts once: it waits for the view it asked for and ends there; `select`, `query` and a selection by the user
  // end it earlier. Otherwise every later view put the selection back on the old URL, and „Remove“ (UI-114) deleted it.
  const rowSet = JSON.stringify([tabs.active, query.filter, query.search, query.rules ?? null, segmentKey, crawlId ?? null]);
  const focused = useRef<{ source?: ViewDataSource; rowSet?: string }>({});
  const jumpVersion = tabs.focusId === undefined ? undefined : source?.version;
  useEffect(() => {
    // The controller already opens another view: its source follows and runs this effect again.
    if (!source || controller.source !== source) return;
    const previous = focused.current; focused.current = { source, rowSet };
    const jump = useTabs.getState().focusId;
    if (jump === undefined && previous.source && source.continues(previous.source)) return;
    const id = jump ?? controller.selection.focus;
    if (id === undefined) return;
    const version = source.version;
    let live = true;
    // Another sort order shows the same rows: a multi-selection stays complete (UI-004, UI-114).
    void controller.focus(id, jump === undefined && previous.rowSet === rowSet).then(row => {
      if (!live) return;
      // Not found because view or version changed meanwhile: the jump stays open for the next run.
      if (jump !== undefined && (row !== null || (controller.source === source && source.version === version))) useTabs.getState().endFocus();
      if (row !== null) grid.current?.scrollTo(row);
    }).catch(fail);
    return () => { live = false; };
  }, [source, tabs.focusRequest, jumpVersion]);
  useEffect(() => { if (status?.state === "failed" && status.error) fail(status.error); }, [status]);
  useEffect(() => { if (hidden) setContext(undefined); }, [hidden]);
  // UI-114: removed URLs cannot stay selected; the counter would otherwise keep showing "1 selected" for an empty table.
  useEffect(() => { if (operation?.action === "remove" && status?.state === "done") controller.setSelection(SelectionModel.empty()); }, [operation, status?.state, controller]);
  useEffect(() => { if (analysis && !analysis.running && analysis.steps.length && analysis.steps.every(step => !step.stale)) setStale(false); }, [analysis]);
  const busy = operation !== undefined && (!status || status.state === "running");
  /** The marked URLs as they are now. A select-all names its view and version: the core refuses an outdated one. */
  const pickSelection = (): PickedSelection | undefined => {
    if (!source || !count || busy) return undefined;
    const selection = controller.selection.forVersion(source.viewId, source.version);
    const total = selection.count(source.total);
    return total ? { selection: selection.value, total, ...(source.crawlId ? { crawlId: source.crawlId } : {}) } : undefined;
  };
  // UI-114: the action runs for the URLs marked when it was requested, also if the table changes behind the dialog.
  const actOnSelection = async (action: "recrawl" | "remove", picked = pickSelection()) => {
    if (!picked || busy) return;
    // CRAWL-131, UI-018 (fix-sel): the core refuses the action if it no longer holds the crawl the rows came from.
    const result = await crawl[action]({ selection: picked.selection, ...(picked.crawlId ? { crawlId: picked.crawlId } : {}) });
    setOperation({ id: result.opId, total: picked.total, action }); setStale(true); setContext(undefined);
  };
  const requestRemoval = async (fromKeyboard = false) => {
    const picked = pickSelection();
    if (!picked) return;
    const [asks, address] = await Promise.all([fromKeyboard || confirmsRemoval(), source ? singleAddress(source, picked) : undefined]);
    if (!asks) await actOnSelection("remove", picked);
    else { setSkipRemoval(false); setRemoval({ ...picked, address }); setRemove(true); }
  };
  const copy = (keys: string[], cell = false) => {
    if (!source) return;
    const selection = cell && context?.urlId !== undefined ? controller.selection.select(context.urlId) : controller.selection;
    void copySelection(source, selection, keys, { confirmLarge: confirmLargeCopy, offerExport: () => openExport(), withHeader: false }).catch(fail);
  };
  const openBrowser = () => {
    if (!source) return;
    void openSelected(source, controller.selection, () => new Promise(resolve => { browserResolve.current = resolve; setBrowserConfirm(true); }),
      launchBrowser).catch(fail);
  };
  // OUT-006/UI-015: every table export goes through the shared export dialog (format choice, suggested name, status);
  // the same snapshot backs the toolbar button, the large export button and Mod+E (A01-14).
  // fix-sel: hidden rows (old content after a begin) are not exported either.
  const exportView = source && !hidden ? { kind: "view" as const, tab: tabs.active, filter: query.filter, viewId: source.viewId, version: source.version, columns: exportColumns(shownColumns) } : null;
  const exportKey = JSON.stringify(exportView);
  useEffect(() => exportView ? registerExportContext("view", exportView) : undefined, [exportKey]);
  const openExport = (spec?: ViewSpec) => {
    setContext(undefined);
    if (spec) openExportDialog({ kind: "detail", spec, selection: controller.selection.value, ...(sourceCrawl ? { crawlId: sourceCrawl } : {}) });
    else if (exportView) openExportDialog(exportView);
  };
  useAction("search.focus", () => search.current?.querySelector("input")?.focus());
  useAction("search.clear", () => { tabs.query({ search: "", rules: null }); setText(""); });
  useAction("view.resetAllColumns", () => setResetAll(true));
  useEffect(() => registerMenuContributions("table-advanced", [{ menu: "view", group: "tabs", order: 31, items: [
    { id: "view.resetAllColumns", labelKey: "u20-columns-reset-all", action: "view.resetAllColumns" },
  ] }]), []);
  // Advanced mode: the field takes the text syntax, parsed by the core into the rule tree (UI-011 [P1]).
  const submitSearch = (value: string) => {
    if (!advanced) { tabs.query({ search: value, rules: null }); return; }
    if (!value.trim()) { tabs.query({ search: "", rules: null }); return; }
    void (async () => {
      const parsed = await parseQuery(value);
      const checked = await validateRules(parsed, source?.columns ?? [], locale, t);
      const first = Object.values(checked.errors)[0];
      if (first) { setSearchError(first); return; }
      const rules = { tree: checked.tree, caseSensitive: query.rules?.caseSensitive ?? false, text: formatRule(checked.tree) };
      setSearchError(undefined); tabs.query({ search: "", rules }); void useSearchHistory.getState().add(rules).catch(fail);
    })().catch(error => setSearchError(searchErrorText(t, error)));
  };
  useAction("filter.open", () => filterRef.current?.querySelector("button")?.click());
  useAction("crawl.recrawl", () => { void actOnSelection("recrawl").catch(fail); });
  useAction("table.remove", () => { void requestRemoval(true).catch(fail); });
  useAction("browser.open", openBrowser);
  const showContext = (target: { column: string; urlId?: number; x: number; y: number }) => {
    if (target.urlId !== undefined) controller.setSelection(contextSelection(controller.selection, target.urlId));
    setContext(target);
  };
  useAction("context.menu", () => {
    if (controller.selection.focus === undefined) return false;
    const rect = grid.current?.bounds(1, grid.current.visible().y);
    showContext({ column: "Address", urlId: controller.selection.focus, x: rect?.x ?? 0, y: rect?.y ?? 0 });
  });
  const filterSegmentOf = async (urlId: number | undefined) => {
    if (!source || urlId === undefined) return;
    const row = await source.locate(urlId); if (row === null) return;
    const result = await view.rows({ viewId: source.viewId, version: source.version, offset: row, limit: 1, columns: ["Segment"] });
    const name = result.cells[0]?.[0];
    segments.setFilter(typeof name === "string" && name ? { kind: "segment", name } : { kind: "none" });
  };
  const entries: MenuEntry[] = context && context.urlId === undefined ? [
    { id: "pin", label: t("u10-pin-address"), onAction: () => void columnState.change(tabs.active, columns.map(c => c.key === "Address" ? { ...c, pinned: !c.pinned } : c)).catch(fail) },
    { id: "columns-configure", label: t("u20-columns-title"), onAction: () => setConfigurator(true) },
    { id: "columns-reset-all", label: t("u20-columns-reset-all"), onAction: () => setResetAll(true) },
  ] : [
    { id: "copy-rows", label: t("u10-copy-rows"), onAction: () => copy(exportColumns(shownColumns)) },
    { id: "copy-url", label: t("u10-copy-url"), onAction: () => copy(["Address"]) },
    { id: "copy-cell", label: t("u10-copy-cell"), onAction: () => copy([context?.column ?? "Address"], true) },
    { id: "copy-column", label: t("u10-copy-column"), onAction: () => copy([context?.column ?? "Address"]) },
    { id: "browser", label: t("u10-browser"), onAction: openBrowser },
    { id: "recrawl", label: t("u10-recrawl"), onAction: () => void actOnSelection("recrawl").catch(fail), isDisabled: busy, disabledReason: busy ? t("u10-busy") : undefined },
    { id: "remove", label: t("u10-remove"), onAction: () => { void requestRemoval().catch(fail); }, isDisabled: busy, disabledReason: busy ? t("u10-busy") : undefined },
    ...(["inlinks", "outlinks", "images", "resources", "crawlPath"] as const).map(kind => ({ id: `export-${kind}`, label: t(`u10-export-${kind}`), onAction: () => {
      const urlIds = controller.selection.value.kind === "ids" ? controller.selection.value.ids : [];
      openExport(kind === "crawlPath" ? { kind: "detail", detail: "crawlPath", urlIds, params: null, sort: [] } :
        kind === "images" ? { kind, urlIds, sort: [] } : { kind, urlIds, filter: { id: "All" }, sort: [] });
    } })),
    ...advancedContextEntries(t, { count, hasSegments: segments.segments.length > 0, hasAction }, {
      run: id => { runAction(id); },
      viz: kind => { const id = controller.selection.focus ?? context?.urlId; void viz.open({ kind, rootUrlId: id ?? null }).catch(fail); },
      filterSegment: () => { void filterSegmentOf(context?.urlId ?? controller.selection.focus).catch(fail); },
    }),
    ...tabContextEntries(tabs.active),
  ];
  const available = count > 0;
  const menuEntries = entries.map(e => ({ ...e, isDisabled: e.isDisabled || (!available && context?.urlId !== undefined),
    disabledReason: e.disabledReason ?? (!available ? t("u10-no-selection") : undefined), onAction: () => { e.onAction?.(); setContext(undefined); } }));
  // UI-016 (B3-UI): without an open crawl the core answers `NoCrawl`; that is the state NO_DATA_YET with its padded
  // hint, not an error line above the table plus NO_MATCH.
  const noCrawl = controller.error != null && toCmdError(controller.error).code === "NoCrawl";
  const empty = activeFilter?.state.kind === "needsCrawlAnalysis" ? { code: "NEEDS_CRAWL_ANALYSIS" as const } :
    activeFilter?.state.kind === "needsConfig" ? { code: "FEATURE_DISABLED" as const, arg: activeFilter.state.key } :
    activeFilter?.state.kind === "needsRendering" ? { code: "NEEDS_JS_RENDERING" as const } :
    noCrawl ? { code: "NO_DATA_YET" as const } : null;
  // INTEG-180: Die Embedding-Filter brauchen einen Anbieterlauf oder gespeicherte Texte; der Hinweis nennt die Schritte.
  const semanticMissing = tabs.active === "Content" && activeFilter?.state.kind === "needsConfig" && SEMANTIC_FILTERS.includes(activeFilter.id) ? activeFilter.state.key : null;
  return <section className="u10-table" data-shortcut-scope="table" role="tabpanel" id="data-panel" aria-labelledby={tabs.view === "tabs" ? tabId("data-panel", tabs.active) : undefined} aria-label={tabs.view === "tabs" ? undefined : t("u10-table")}>
    <div className="u10-toolbar" key={tabs.active}>
      <LiveViewTotal source={source} enabled={liveCountEnabled} runningOnly>{liveTotal => {
        const liveFilters = filters.map(f => liveTotal !== undefined && f.id === query.filter && f.state.kind === "ready" ? { ...f, count: liveTotal }
          : earlyCount !== undefined && f.id === query.filter ? { ...f, count: earlyCount } : f);
        const liveActive = liveFilters.find(f => f.id === query.filter);
        return <>
          {/* K2-77: the first filters of the tab (and the active one) as chips with counts; all filters stay in the dropdown. */}
          <div className="u34-chips" role="group" aria-label={t("u34-quick-filters")}>
            {[...liveFilters.slice(0, 3), ...(liveActive && !liveFilters.slice(0, 3).includes(liveActive) ? [liveActive] : [])].map(f => {
              const count = f.state.kind === "needsCrawlAnalysis" || f.count == null ? "" : ` (${new Intl.NumberFormat(locale).format(f.count)})`;
              return <button key={f.id} type="button" className="os-btn u34-chip" title={`${filterLabel(t, f)}${count}`} aria-pressed={query.filter === f.id} onClick={() => tabs.query({ filter: f.id })}>{filterLabel(t, f)}{count}</button>;
            })}
          </div>
          <div ref={filterRef} className="u10-filter"><ComboBox label={t("u10-filter")} selected={query.filter} onSelect={filter => tabs.query({ filter })}
            formatCount={n => new Intl.NumberFormat(locale).format(n)} options={liveFilters.map(f => ({ id: f.id,
              label: filterLabel(t, f),
              count: f.state.kind === "needsCrawlAnalysis" ? null : f.count ?? null,
              hint: f.state.kind === "ready" ? undefined : t(`u10-filter-${f.state.kind}`),
              badge: f.issue ? <><Badge tone={f.issue.issueType === "issue" ? "danger" : f.issue.issueType === "warning" ? "warning" : "neutral"}>{t(`u10-issue-${f.issue.issueType}`)}</Badge>
                <Badge tone={f.issue.priority === "high" ? "danger" : f.issue.priority === "medium" ? "warning" : "neutral"}>{t(`u10-priority-${f.issue.priority}`)}</Badge></> : undefined,
            }))} /></div>
        </>;
      }}</LiveViewTotal>
      <SegmentControls crawlId={crawlId} />
      <div ref={search} className="u20-search" data-invalid={searchError ? "true" : undefined}>
        <SearchField label={t(advanced ? "u20-search-syntax-field" : "u10-search")} placeholder={advanced ? undefined : `${t("u10-search")} …`} value={text} onChange={value => { setText(value); setSearchError(undefined); }}
          isLoading={controller.pending && Boolean(query.search || query.rules)}
          onSubmit={submitSearch} onClear={() => { setText(""); setSearchError(undefined); tabs.query({ search: "", rules: null }); }} clearLabel={t("u10-clear-search")} />
        <Button aria-label={t("u20-search-advanced")} aria-expanded={advanced} onPress={() => setAdvanced(!advanced)}>{advanced ? "▴" : "▾"}</Button>
      </div>
      <div className="u34-segmented" role="group" aria-label={t("u34-view-mode")}>
        <button type="button" className="os-btn u34-segment" aria-pressed="true" aria-label={t("u34-view-list")} title={t("u34-view-list")}><List size={16} aria-hidden /></button>
        <button type="button" className="os-btn u34-segment" aria-pressed="false" disabled aria-label={t("u34-view-tree")} title={t("u34-view-tree-pending")}><FolderTree size={16} aria-hidden /></button>
      </div>
      {/* UI-015: one export entry above the table – the view export, ▾ for the multi export (K2-77 design: „Exportieren ▾“). */}
      <div className="u34-split">
        <Button onPress={() => openExport()} isDisabled={!source || hidden}><Upload size={16} aria-hidden />{t("u10-export")}</Button>
        <Menu label={t("u34-export-more")} entries={[
          { id: "export-view", label: t("u34-export-view"), isDisabled: !source || hidden, onAction: () => openExport() },
          { id: "export-multi", label: t("u34-export-multi"), onAction: () => { runAction("export.multi"); } },
        ]} trigger={<IconButton label={t("u34-export-more")} icon={<ChevronDown size={14} />} />} />
      </div>
      <Tooltip text={t("u20-columns-open")}><IconButton label={t("u20-columns-open")} icon={<Columns3 size={16} aria-hidden="true" />} onPress={() => setConfigurator(true)} isDisabled={!columns.length} /></Tooltip>
      <ColumnsMenu columns={columns} onChange={next => void columnState.change(tabs.active, next).catch(fail)} onReset={() => void columnState.reset(tabs.active).catch(fail)} />
    </div>
    {searchError && <p role="alert" className="u20-error">{searchError}</p>}
    {advanced && <AdvancedSearch columns={source?.columns ?? columnState.metadata[tabs.active] ?? []} value={query.rules} locale={locale}
      onApply={rules => { setSearchError(undefined); setText(rules.text); tabs.query({ search: "", rules }); }}
      onClear={() => { setText(""); tabs.query({ search: "", rules: null }); }} />}
    {/* B3-UI: messages above the table use the Banner primitive inside the toolbar's inline padding (tokens). */}
    {controller.error != null && !noCrawl && <div className="u10-message"><Banner kind="error">{/^err-search/.test(toCmdError(controller.error).messageKey) || toCmdError(controller.error).code === "Timeout"
      ? searchErrorText(t, controller.error) : t(toCmdError(controller.error).messageKey, toCmdError(controller.error).args)}</Banner></div>}
    <HostPauseBar />
    <RecheckBar />
    {(stale || recheckStale) && <p role="status" className="u10-message">{t("u10-stale")}</p>}
    {operation && <div role="status" className="u10-operation">
      <span>{t(`u10-op-${status?.state ?? "running"}`)}</span>
      <progress max={status?.total ?? operation.total} value={status?.done ?? 0} />
      <span>{new Intl.NumberFormat(locale).format(status?.done ?? 0)} / {new Intl.NumberFormat(locale).format(status?.total ?? operation.total)}</span>
      {busy && <Button onPress={() => void op.cancel({ opId: operation.id }).catch(fail)}>{t("u10-cancel")}</Button>}
    </div>}
    {/* M4-E01: Leiste der Embeddings über dem Raster des Tabs „Content“; im Leerzustand übernimmt die Anleitung ihre Aufgaben. */}
    {!semanticMissing && <SemanticBar />}
    <div className="u10-grid-host" data-tab-panel={TabPanel ? tabs.active : undefined}>
      {empty ? semanticMissing ? <SemanticGuide missing={semanticMissing} /> : <EmptyState state={empty} /> : source && columns.length > 0 ? <>
        {/* While hidden, the table shows the state without a crawl; the grid stays mounted (columns, scroll) but out of reach. */}
        {hidden && <EmptyState state={{ code: "NO_DATA_YET" }} />}
        <div hidden={hidden} style={hidden ? undefined : { display: "contents" }}>
        <DataGrid source={source} columns={shownColumns.map(c => ({ ...c, sort: query.sort.find(s => s.column === c.key)?.dir }))}
          selection={controller.selection} onSelectionChange={hidden ? ignoreSelection : controller.setSelection}
          cellColors={cellColors} cellHint={cellHint}
          onSortChange={sort => tabs.query({ sort })} onSortGesture={(column, extend) => tabs.query({ sort: cycleSort(query.sort, column, extend) })}
          headerTitle={column => { const index = query.sort.findIndex(s => s.column === column); const title = columnLabel(t, column); return index < 0 ? title : `${title} ${query.sort[index].dir === "asc" ? "↑" : "↓"}${query.sort.length > 1 ? index + 1 : ""}`; }}
          onColumnsChange={next => void columnState.change(tabs.active, storedColumns(columns, shownColumns, next)).catch(fail)}
          onContextMenu={hidden ? ignoreContext : showContext} onActivate={() => undefined} onError={fail} controller={setGrid}
          confirmLargeCopy={confirmLargeCopy} onExportSelection={() => openExport()}
          rowHeight={SIZES.rowHeight[appearance.density]} locale={locale} ariaLabel={t("u10-table")}
          theme={{ tokens: resolveTokens(resolveTheme(appearance.theme, systemPrefersDark()), appearance.accent),
            fontFamily: FONT_STACKS[currentPlatform()].ui, fontSize: SIZES.fontTable[appearance.density], zebra: appearance.zebra }} />
        </div></> :
        controller.pending ? <ProgressBar label={t("u04-loading")} /> : <EmptyState state={{ code: "NO_MATCH" }} />}
      {TabPanel && <TabPanel />}
    </div>
    <LiveViewTotal source={hidden ? undefined : source}>{liveTotal => {
      const shown = empty ? 0 : liveTotal ?? 0;
      return <div className="u10-counter" role="status">{t("u10-count", { shown, total: total == null && !(source && liveCountEnabled && query.filter === "All") ? "–" : Math.max(total ?? 0, shown) })}
        {(query.search || query.rules) && ` · ${t("u10-search-active")}`}{count > 0 && ` · ${t("u10-selected", { count })}`}</div>;
    }}</LiveViewTotal>
    <span ref={anchor} className="u10-menu-anchor" style={{ left: context?.x ?? 0, top: context?.y ?? 0 }} />
    <Popover triggerRef={anchor} isOpen={context !== undefined} onOpenChange={open => { if (!open) setContext(undefined); }} className="os-popover">
      <MenuBody entries={menuEntries} label={t("u10-context")} />
    </Popover>
    <ColumnConfigurator tab={tabs.active} isOpen={configurator} onOpenChange={setConfigurator}
      tabs={tabs.order.map(id => ({ id, label: tabLabel(t, id) }))} label={id => tabLabel(t, id)} />
    <Dialog title={t("u20-columns-reset-all")} isOpen={resetAll} onOpenChange={setResetAll}
      footer={<DialogFooter okLabel={t("u20-reset")} cancelLabel={t("u10-cancel")} okVariant="danger"
        onOk={() => { setResetAll(false); void columnState.resetAll().catch(fail); }} onCancel={() => setResetAll(false)} />}>
      <p>{t("u20-columns-reset-all-confirm")}</p>
    </Dialog>
    <Dialog title={t("u10-remove")} isOpen={remove} onOpenChange={setRemove}
      footer={<DialogFooter okLabel={t("u10-remove")} cancelLabel={t("u10-cancel")} okVariant="danger"
        onOk={() => { setRemove(false); void (async () => { if (skipRemoval) await saveTableState({ tableConfirmRemove: false }); if (removal) await actOnSelection("remove", removal); })().catch(fail); }} onCancel={() => setRemove(false)} />}>
      <p>{t("u10-remove-confirm", { count: removal?.total ?? 0 })}</p>
      {removal?.address !== undefined && <p className="u10-remove-address">{removal.address}</p>}
      <Checkbox isSelected={skipRemoval} onChange={setSkipRemoval}>{t("u10-dont-ask")}</Checkbox>
    </Dialog>
    <Dialog title={t("u10-copy-rows")} isOpen={copyConfirm} onOpenChange={open => { setCopyConfirm(open); if (!open) copyResolve.current?.(false); }}
      footer={<DialogFooter okLabel={t("u10-copy-rows")} cancelLabel={t("u10-cancel")}
        onOk={() => { copyResolve.current?.(true); setCopyConfirm(false); }} onCancel={() => { copyResolve.current?.(false); setCopyConfirm(false); }} />}>
      {t("u10-large-copy")}
    </Dialog>
    <Dialog title={t("u10-browser")} isOpen={browserConfirm} onOpenChange={open => { setBrowserConfirm(open); if (!open) browserResolve.current?.(false); }}
      footer={<DialogFooter okLabel={t("u10-open")} cancelLabel={t("u10-cancel")}
        onOk={() => { browserResolve.current?.(true); setBrowserConfirm(false); }} onCancel={() => { browserResolve.current?.(false); setBrowserConfirm(false); }} />}>
      {t("u10-browser-confirm", { count: Math.min(10, count) })}
    </Dialog>
  </section>;
}
