import { useShallow } from "zustand/react/shallow";
import { StatusCard } from "../statusbar/StatusCard";
import { needsGuardConfirmation } from "../config/pages/auth-forms/session";
import { useEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import { config } from "../../ipc/config";
import { crawl } from "../../ipc/crawl";
import type { CrawlModeDto } from "../../ipc/gen/CrawlModeDto";
import type { CrawlStartArgs } from "../../ipc/gen/CrawlStartArgs";
import type { StartRequest } from "../../ipc/gen/StartRequest";
import { crawls } from "../../ipc/crawls";
import { nativeCrawlDesktop } from "../crawls/desktop";
import { useCrawlsDialog } from "../crawls/model";
import { CLOUD_CRAWL, CloudStartDialog, openCloudStart, useConnected, useEvnxt } from "../evnxt";
import { Checkbox } from "../../ui/primitives/fields";
import { updateUiState } from "../../state/uistate";
import { uistate } from "../../ipc/uistate";
import { finishingShown, useSession } from "../../state/session";
import { useAction } from "../../ui/actions";
import { Button } from "../../ui/primitives/Button";
import { Dialog, DialogFooter } from "../../ui/primitives/Dialog";
import { Globe, Play, Pause, Square, Trash2, Settings } from "lucide-react";
import { runAction } from "../../ui/actions";
import brandLight from "../../assets/brand/mark-light.svg";
import brandDark from "../../assets/brand/mark-dark.svg";
import { eventBus } from "../../ipc/events";
import { reportError } from "../notifications/controller";
import { enterStartsCrawl, missingFolderSlash, normalizeInput, rememberUrl, startInput, startUrlDiffers, useHeader, validationInput } from "./model";
import { closeComparison, useComparison } from "../compare/model";
import "./header.css";

export function Header() {
  const t = useT();
  // Numeric telemetry belongs to StatusCard; controls only depend on permissions/phase.
  const status = useSession(useShallow(s => s.crawl ? {
    crawlId: s.crawl.crawlId, mode: s.crawl.mode, phase: s.crawl.phase,
    endReason: s.crawl.endReason, activeThreads: s.crawl.activeThreads,
    controllable: s.crawl.owner.controllable, startUrl: s.crawl.startUrl ?? null,
    live: s.crawl.owner.live, reachable: s.crawl.owner.reachable === true, waiting: s.crawl.owner.waiting === true || s.crawl.phase === "paused" && s.crawl.waitingForHosts === true,
  } : null));
  // CRAWL-130: nothing is left to pause or stop; locked together with the status text, after 1 s.
  const finishing = useSession(finishingShown);
  const { mode, url, scope } = useHeader();
  const [history, setHistory] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const [pending, setPending] = useState<"pause" | "stop" | null>(null);
  const [list, setList] = useState("");
  const [listKind, setListKind] = useState("text");
  const [sitemap, setSitemap] = useState("");
  const [listLabel, setListLabel] = useState("");
  const [confirm, setConfirm] = useState<null | { mode?: CrawlModeDto; request?: StartRequest }>(null);
  const [guardRequest, setGuardRequest] = useState<CrawlStartArgs | null>(null);
  const cloudAvailable = useConnected();
  const cloudCrawl = useEvnxt((s) => s.cloudCrawl) && cloudAvailable;
  const [threads, setThreads] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  // B4-ENTER: the arrow keys moved into the suggestion list; the next Enter adopts an entry instead of starting.
  const browsingSuggestions = useRef(false);
  const normalized = startInput(url);
  // CRAWL-001: the check in the core removed credentials; the notice follows with the start of the crawl.
  const credentialsRemoved = useRef(false);
  const normalizedSitemap = startInput(sitemap);
  const sitemapMode = mode === "list" && listKind === "sitemap";
  const validSitemap = normalizedSitemap && /\.xml(?:\.gz)?$/i.test(new URL(normalizedSitemap).pathname);
  const running = status?.phase === "running";
  const lockedHint = finishing ? t("status-finishing-locked") : undefined;
  const resumable = status?.phase === "paused" || status?.phase === "incomplete";
  const foreign = !!status && !status.controllable;
  // OUT-286: a crawl led by another process is paused and resumed there while that process answers; nothing else is.
  const foreignLed = foreign && status.live && (running || status.waiting);
  const canPauseResume = !busy && !pending && (foreign ? foreignLed && status.reachable : true);
  const pauseHint = foreignLed && !status.reachable ? t("err-crawl-owner-unreachable") : lockedHint;
  const hasResults = !!status && status.phase !== "idle";
  const allowed = !busy && !pending && !foreign;
  const comparing = useComparison((c) => !!c.session);
  const shownMode: CrawlModeDto = comparing ? "compare" : mode;
  // UI-113 (OS-Festlegung, Orchestrator 09.11.2026): with a paused or interrupted crawl, Enter in the URL field and
  // Mod+Enter resume it; only a start URL changed against that crawl's takes the ordinary start path (with confirmation).
  const startUrlChanged = resumable && mode === "spider" && startUrlDiffers(normalized, status?.startUrl ?? null);
  const canStart = ["spider", "list", "apis"].includes(mode) && allowed && !running && (!resumable || startUrlChanged) && (mode === "spider" ? !!normalized : sitemapMode ? !!validSitemap : !!list.trim());

  useEffect(() => {
    let live = true;
    void uistate.load().then((dto) => {
      const state = object(dto.state);
      const urls = object(state.header).history;
      if (live && Array.isArray(urls)) setHistory([...new Set(urls.filter((u): u is string => typeof u === "string" && !!normalizeInput(u)))].slice(0, 20));
    }).catch(reportError);
    const loadThreads = () => void config.get().then((dto) => {
      if (live) setThreads(Number(object(object(dto.config).speed).threads) || 0);
    }).catch(() => undefined);
    loadThreads();
    // Configuration changes can arrive during a crawl; the warning follows the configured thread count.
    const off = useSession.subscribe((s, before) => {
      if (s.crawl?.activeThreads !== before.crawl?.activeThreads) loadThreads();
    });
    const offSettings = eventBus.on("settingsChanged", loadThreads);
    return () => { live = false; off(); offSettings(); };
  }, []);

  useEffect(() => {
    if (status) useHeader.setState({ mode: status.mode });
  }, [status?.crawlId, status?.mode]);

  // UI-003 (OS-Festlegung, B3-UI): an opened crawl brings its start URL into the field; it follows only a new
  // crawl (or the URL arriving with a later status), so typing in the field is never overwritten by live ticks.
  // A cleared view (empty crawlId, phase idle) never brings back the start URL of the cleared crawl.
  useEffect(() => {
    if (status?.startUrl && status.crawlId && status.phase !== "idle") useHeader.setState({ url: status.startUrl });
  }, [status?.crawlId, status?.startUrl]);

  useEffect(() => {
    if (!pending || !status) return;
    // Natural completion can win the race with a control request. A paused
    // status is only an acknowledgement for Pause, never for Stop from pause.
    if (pending === "pause" && (status.phase !== "running" || finishing) || pending === "stop" && ["completed", "failed", "idle"].includes(status.phase)) setPending(null);
  }, [pending, status?.phase, status?.endReason, finishing]);

  async function perform(action: () => Promise<unknown>) {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    try { await action(); } catch (e) { setPending(null); reportError(e); }
    finally { busyRef.current = false; setBusy(false); }
  }

  async function saveHistory(value: string) {
    const next = rememberUrl(history, value);
    setHistory(next);
    try {
      await updateUiState(state => {
        const header = object(state.header);
        const saved = Array.isArray(header.history) ? header.history.filter((url): url is string => typeof url === "string") : [];
        return { ...state, header: { ...header, history: rememberUrl([...new Set(saved)], value) } } as typeof state;
      });
    } catch (e) { reportError(e); }
  }

  /** The configuration the crawl will use: that of a stored crawl („Als Cloud Crawl neu starten…“) or the window's own. */
  async function startConfig(request: CrawlStartArgs): Promise<unknown> {
    const { configFromCrawl } = request;
    if (!configFromCrawl) return (await config.get()).config;
    const row = (await crawls.list({ show: "all" })).find((r) => r.crawl.crawlId === configFromCrawl);
    // Not readable here: the core reports an unreadable file itself when the crawl starts.
    return row ? nativeCrawlDesktop.configuration(row.crawl.file).then((dto) => dto.config, () => null) : null;
  }

  async function start(request: CrawlStartArgs, guardConfirmed = false) {
    let started = false;
    await perform(async () => {
      try {
        if (!guardConfirmed && needsGuardConfirmation(await startConfig(request))) {
          setGuardRequest(request);
          return;
        }
        const ref = await crawl.start(request);
        started = true;
        if (request.cloudCrawl) {
          // CLOUD-018: the choice applies to this one crawl; the end of it offers sending. The new crawl takes the view.
          useEvnxt.setState((s) => ({ cloudCrawl: false, cloudCrawls: [...s.cloudCrawls, ref.crawlId] }));
          useCrawlsDialog.setState({ open: false });
        }
      } catch (e) {
        reportError(e, request.source.kind === "spider" ? { startUrl: request.source.url } : {});
      }
    });
    // UI-003: the suggestion list is bookkeeping, not part of the start command. Its read/modify/write of the UI state can
    // outlast a short crawl; holding the command lock for it swallowed Enter and Start after that crawl had finished.
    if (started && credentialsRemoved.current) {
      credentialsRemoved.current = false;
      useSession.getState().pushNotice({ level: "warning", code: "start-credentials-removed", args: {} });
    }
    if (started && request.source.kind === "spider") await saveHistory(request.source.url);
  }

  function requestStart() {
    if (resumable && !startUrlChanged) return pauseResume();
    if (!canStart) return false;
    void (async () => {
      let request = null as StartRequest | null;
      await perform(async () => {
        if (mode === "spider") {
          const input = validationInput(url);
          if (!input) return;
          const validated = await crawl.validateStartUrl({ input });
          credentialsRemoved.current ||= validated.credentialsRemoved;
          useHeader.setState({ url: validated.normalized });
          request = { source: { kind: "spider", url: validated.normalized }, scope };
        } else if (sitemapMode) {
          const input = validationInput(sitemap);
          if (!input) return;
          const validated = await crawl.validateStartUrl({ input });
          credentialsRemoved.current ||= validated.credentialsRemoved;
          if (validated.credentialsRemoved) setSitemap(validated.normalized);
          request = { source: { kind: "list", items: [validated.normalized], label: t("header-sitemap") }, scope: "domain" };
        } else {
          const items = list.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
          const preview = await crawl.parseList({ kind: "text", text: list });
          if (preview.invalid > 0 || preview.valid === 0) {
            useSession.getState().pushNotice({ level: "error", code: "header-list-invalid", args: { count: preview.invalid } });
            return;
          }
          request = { source: mode === "apis" ? { kind: "apis", items } : { kind: "list", items, label: listLabel || t("header-list") }, scope: "domain" };
        }
      });
      if (!request) return;
      // CLOUD-018: the start dialog of a Cloud Crawl also names what happens to the current view; no second question.
      if (mode === "spider" && cloudCrawl && request.source.kind === "spider") {
        openCloudStart({ url: request.source.url, scope: request.scope });
        return;
      }
      // UI-003: the question opens only after the validation released the command lock, so its default action (UI-113:
      // Enter = Replace) is never dropped by that lock. Without results the start follows at once (no task in between, so
      // still one command at a time).
      if (hasResults) setConfirm({ request });
      else await start(request);
    })();
  }

  const pauseResume = () => {
    if (!canPauseResume || finishing || (!running && !resumable)) return false;
    if (running) setPending("pause");
    if (foreign) void perform(() => crawls.control({ id: status!.crawlId, request: running ? "pause" : "resume" }));
    else void perform(() => running ? crawl.pause() : crawl.resume());
  };
  const stop = () => {
    if (!allowed || finishing || (!running && !resumable)) return false;
    setPending("stop");
    void perform(() => crawl.stop());
  };
  const clear = () => {
    if (!allowed || running || !hasResults) return false;
    void perform(() => crawl.clear());
  };
  useAction("crawl.start", requestStart);
  useAction("crawl.pause", pauseResume);
  useAction("crawl.new", clear);
  useAction("header.focusUrl", () => input.current?.focus());

  function applyMode(next: CrawlModeDto) {
    if (!allowed || running || next === mode) return;
    if (hasResults) setConfirm({ mode: next });
    else useHeader.setState({ mode: next });
  }
  function chooseMode(next: CrawlModeDto) {
    // UI-013/OUT-140: while a comparison is open the mode reads „Vergleich“; another mode closes the comparison first and
    // then takes the ordinary path (CRAWL-026): with results beside it, the replacement is confirmed and the view cleared.
    if (comparing) {
      if (next !== "compare") void closeComparison().then(() => { if (!useComparison.getState().session) applyMode(next); });
      return;
    }
    applyMode(next);
  }

  return <div className="os-crawl-header" data-testid="crawl-header">
    <h1 className="os-brand" aria-label="OpenSpider"><img className="os-brand-light" src={brandLight} alt="" /><img className="os-brand-dark" src={brandDark} alt="" /><span>Open<span>Spider</span></span></h1>
    <form onSubmit={(e) => { e.preventDefault(); requestStart(); }}>
      <label className="os-header-mode"><span className="os-visually-hidden">{t("header-mode")}</span><select value={shownMode} disabled={!allowed || running} onChange={(e) => chooseMode(e.target.value as CrawlModeDto)}>
        <option value="spider">{t("header-spider")}</option><option value="list">{t("header-list")}</option><option value="apis">APIs</option>
        {(shownMode === "serp" || shownMode === "compare") && <option value={shownMode}>{t(`header-${shownMode}`)}</option>}
      </select></label>
      {mode === "spider" ? <>
        <label className="os-start-url"><span className="os-visually-hidden">{t("header-url")}</span><Globe size={16} aria-hidden="true" /><input ref={input} value={url} list="os-start-history" aria-invalid={!normalized} aria-describedby={!normalized ? "os-url-error" : undefined}
          onChange={(e) => { browsingSuggestions.current = false; useHeader.setState({ url: e.target.value }); }}
          onKeyDown={(e) => {
            // UI-003/UI-113: Enter = Start. WebKit swallows Enter in a field with suggestions (no keypress, no implicit
            // submission), so the start is triggered here; preventDefault keeps engines that would also submit from
            // starting twice.
            if (e.key === "ArrowDown" || e.key === "ArrowUp") { browsingSuggestions.current = history.length > 0; return; }
            // Any other key leaves the suggestions (Escape mostly never gets here: the shortcut dispatcher takes it in the
            // capture phase, hence also the keyup reset below).
            if (e.key !== "Enter") { browsingSuggestions.current = false; return; }
            const starts = enterStartsCrawl(e.nativeEvent, browsingSuggestions.current);
            if (!e.nativeEvent.isComposing && e.nativeEvent.keyCode !== 229) browsingSuggestions.current = false;
            if (!starts) return;
            e.preventDefault();
            requestStart();
          }}
          onKeyUp={(e) => { if (e.key === "Escape") browsingSuggestions.current = false; }}
          onBlur={() => { browsingSuggestions.current = false; }} autoComplete="off" spellCheck={false} /></label>
        <datalist id="os-start-history">{history.map((u) => <option key={u} value={u} />)}</datalist>
        <label className="os-header-scope"><span className="os-visually-hidden">{t("header-scope")}</span><select value={scope} disabled={!allowed || running || resumable} onChange={(e) => useHeader.setState({ scope: e.target.value as StartRequest["scope"] })}>
          <option value="domain">{t("header-domain")}</option><option value="subdomains">{t("header-subdomains")}</option><option value="folder">{t("header-folder")}</option>
        </select></label>
        {cloudAvailable && <span className="os-evnxt-choice"><Checkbox isSelected={cloudCrawl} isDisabled={!allowed || running || resumable && !startUrlChanged} onChange={(on) => useEvnxt.setState({ cloudCrawl: on })}>{CLOUD_CRAWL}</Checkbox></span>}
      </> : <>
        {mode === "list" && <label>{t("header-source")}<select value={listKind} disabled={!allowed || running} onChange={(e) => setListKind(e.target.value)}>
          <option value="text">{t("header-list")}</option><option value="sitemap">{t("header-sitemap")}</option>
        </select></label>}
        {sitemapMode ? <label className="os-start-url">{t("header-sitemap")}<input value={sitemap} aria-invalid={!validSitemap} onChange={(e) => setSitemap(e.target.value)} /></label> : <>
        <label>{t("header-upload")}<input type="file" accept=".txt,.csv" disabled={!allowed || running} onChange={(e) => {
          const file = e.target.files?.[0];
          if (file) void perform(async () => { setList(await file.text()); setListLabel(file.name); });
          e.target.value = "";
        }} /></label>
        <label className="os-start-url">{t("header-paste")}<textarea value={list} onChange={(e) => { setList(e.target.value); setListLabel(""); }} /></label>
        </>}
      </>}
      {running || resumable || pending ?
        <span className="os-header-control" title={pauseHint}><Button variant="primary" aria-describedby={finishing ? "os-finishing-hint" : undefined} isDisabled={!canPauseResume || finishing || (!running && !resumable)} onPress={pauseResume}>{resumable ? <Play size={16} aria-hidden="true" /> : <Pause size={16} aria-hidden="true" />}{t(pending === "pause" ? "n03-header-pausing" : resumable ? "header-resume" : "header-pause")}</Button></span> :
        <Button variant="primary" type="submit" isDisabled={!canStart}><Play size={16} aria-hidden="true" />{t("header-start")}</Button>}
      <span className="os-header-control" title={lockedHint}><Button aria-describedby={finishing ? "os-finishing-hint" : undefined} isDisabled={!allowed || finishing || (!running && !resumable)} onPress={stop}><Square size={16} aria-hidden="true" />{t(pending === "stop" ? "n03-header-stopping" : "n03-header-stop")}</Button></span>
      {finishing && <span id="os-finishing-hint" className="os-visually-hidden">{lockedHint}</span>}
      <Button isDisabled={!allowed || running || !hasResults} onPress={clear}><Trash2 size={16} aria-hidden="true" />{t("header-clear")}</Button>
      <Button className="os-header-settings" aria-label={t("u35-header-settings")} onPress={() => { runAction("app.settings"); }}><Settings size={16} aria-hidden="true" /></Button>
    </form>
    <StatusCard />
    {!normalized && mode === "spider" && <span id="os-url-error" className="os-header-hint">{t("header-invalid")}</span>}
    {sitemapMode && !validSitemap && <span className="os-header-hint">{t("header-sitemap-hint")}</span>}
    {mode === "spider" && missingFolderSlash(normalized, scope) && <span className="os-header-hint" role="status">{t("header-slash")}</span>}
    {Math.max(threads, status?.activeThreads ?? 0) >= 20 && <span className="os-header-hint" role="status">{t("header-thread-warning")}</span>}
    {foreign && <span className="os-header-hint">{t("header-readonly")}</span>}
    <Dialog title={t("form-login-guard-title")} isOpen={guardRequest !== null} onOpenChange={(open) => { if (!open) setGuardRequest(null); }}
      footer={<DialogFooter okLabel={t("form-login-guard-start")} cancelLabel={t("form-login-cancel")} onCancel={() => setGuardRequest(null)} onOk={() => { const request = guardRequest; setGuardRequest(null); if (request) void start(request, true); }} />}>
      {t("form-login-guard-warning")}
    </Dialog>
    <CloudStartDialog onStart={(request) => void start(request)} />
    <Dialog title={t("header-confirm-title")} isOpen={confirm !== null} onOpenChange={(open) => { if (!open) setConfirm(null); }}
      footer={<DialogFooter okLabel={t("header-confirm")} cancelLabel={t("header-cancel")} onCancel={() => setConfirm(null)} onOk={() => {
        const choice = confirm; setConfirm(null);
        if (choice?.request) void start(choice.request);
        else if (choice?.mode) void perform(async () => { await crawl.clear(); useHeader.setState({ mode: choice.mode! }); });
      }} />}>
      {t("header-confirm-body")}
    </Dialog>
  </div>;
}

function object(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
}
