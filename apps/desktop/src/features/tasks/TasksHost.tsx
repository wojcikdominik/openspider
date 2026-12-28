import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useT, useFormat } from "../../i18n";
import { crawls } from "../../ipc/crawls";
import { tasks } from "../../ipc/tasks";
import { op } from "../../ipc/op";
import type { TaskDef } from "../../ipc/gen/TaskDef";
import type { TaskInfo } from "../../ipc/gen/TaskInfo";
import type { TaskRunRow } from "../../ipc/gen/TaskRunRow";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { OpHandle } from "../../ipc/gen/OpHandle";
import { useSession } from "../../state/session";
import { useAction } from "../../ui/actions";
import { registerMenuContributions } from "../../ui/menu/registry";
import { Button, Dialog, DialogFooter } from "../../ui/primitives";
import { TaskRunNote } from "../evnxt";
import { foreignControl } from "../crawls/model";
import { TaskEditor } from "./TaskEditor";
import { duplicateTask, duration, newTask, openTasks, runResult, taskError, useTaskOperations, useTaskWindow } from "./model";
import { taskDesktop, type TaskDesktop } from "./native";
import "./tasks.css";

const openRun = (run: TaskRunRow | null | undefined): run is TaskRunRow => run?.state === "running" || run?.state === "paused";
interface Row { info: TaskInfo; task?: TaskDef; reasons: string[] }

export function TasksHost({ desktop = taskDesktop }: { desktop?: TaskDesktop }) {
  const open = useTaskWindow(s => s.open);
  useAction("tasks.open", openTasks);
  useEffect(() => registerMenuContributions("features/tasks", [{ menu: "file", group: "tasks", order: 40, items: [{ id: "tasks.open", action: "tasks.open", labelKey: "tasks-title" }] }]), []);
  // Operation handles are kept in the feature store when this dialog is closed.
  return open ? <TaskManager desktop={desktop} onClose={() => useTaskWindow.getState().setOpen(false)} /> : null;
}

export function TaskManager({ desktop = taskDesktop, onClose }: { desktop?: TaskDesktop; onClose(): void }) {
  const t = useT();
  const f = useFormat();
  const [rows, setRows] = useState<Row[]>([]);
  // OUT-286: the crawls of the open runs; their owner says whether pausing and resuming is possible.
  const [led, setLed] = useState<CrawlListing[]>([]);
  // Requested, but not yet visible in the crawl file: the button stays disabled until then.
  const [asked, setAsked] = useState<{ crawlId: string; request: "pause" | "resume" } | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const [editor, setEditor] = useState<TaskDef | null>(null);
  const [history, setHistory] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const lock = useRef(false);
  const request = useRef(0);
  const seen = useRef(new Set<string>());
  const localHandles = useTaskOperations(s => s.handles);
  // The core supplies handles for OS-scheduled runs; local starts are deduplicated by opId.
  const handles = useMemo(() => {
    const merged = { ...localHandles };
    for (const { info } of rows) {
      const run = info.lastRun;
      if (openRun(run) && run.operation && !Object.values(merged).some(h => h.opId === run.operation!.opId)) {
        merged[`run:${info.id}:${run.runId}`] = run.operation;
      }
    }
    return merged;
  }, [localHandles, rows]);
  const statuses = useSession(s => s.ops);
  const refresh = useCallback(async () => {
    const sequence = ++request.current;
    const list = await tasks.list();
    const result = await Promise.all(list.map(async info => {
      try {
        const task = await tasks.get({ id: info.id });
        const issues = await tasks.validate({ task });
        return { info, task, reasons: [...issues.filter(i => !i.warning).map(i => `${i.path}: ${t(i.messageKey, i.args)}`), ...(info.enabled && !info.registered ? [t("tasks-not-registered")] : [])] };
      } catch (e) { return { info, reasons: [taskError(e)] }; }
    }));
    const running = list.flatMap(info => openRun(info.lastRun) && info.lastRun.crawlId ? [info.lastRun.crawlId] : []);
    const listed = running.length ? await crawls.list({ show: "all" }).catch(() => []) : [];
    if (sequence !== request.current) return;
    setLed(listed.filter(row => running.includes(row.crawl.crawlId)));
    setRows(result); setLoaded(true);
    setSelected(ids => ids.filter(id => result.some(r => r.info.id === id)));
  }, [t]);
  useEffect(() => {
    void refresh().catch(e => setError(taskError(e)));
    // Scheduled runs can begin in another process while this dialog stays open.
    const timer = setInterval(() => { void refresh().catch(e => setError(taskError(e))); }, 5000);
    return () => { clearInterval(timer); request.current++; };
  }, [refresh]);
  const askedRow = asked && led.find(r => r.crawl.crawlId === asked.crawlId);
  const settling = !!asked && foreignControl(askedRow ?? undefined)?.request === asked.request;
  useEffect(() => {
    if (!asked) return;
    if (!settling) { setAsked(null); return; }
    const timer = setInterval(() => { void refresh().catch(() => undefined); }, 1000);
    return () => clearInterval(timer);
  }, [asked, settling, refresh]);
  useEffect(() => {
    let changed = false;
    for (const handle of Object.values(handles)) {
      const status = statuses[handle.opId];
      if (!status || status.state === "running" || seen.current.has(handle.opId)) continue;
      seen.current.add(handle.opId); changed = true;
      if (status.state === "failed") setError(status.error ? taskError(status.error) : t("tasks-operation-failed"));
    }
    if (changed) void refresh().catch(e => setError(taskError(e)));
  }, [handles, statuses, refresh, t]);
  const act = async (fn: () => Promise<void>) => {
    if (lock.current) return;
    lock.current = true; setBusy(true); setError(null);
    try { await fn(); } catch (e) { setError(taskError(e)); }
    finally { lock.current = false; setBusy(false); }
  };
  const row = rows.find(r => r.info.id === selected[0]);
  const one = selected.length === 1 ? row : undefined;
  const track = (key: string, handle: OpHandle) => useTaskOperations.getState().track(key, handle);
  const running = (handle: OpHandle) => !statuses[handle.opId] || statuses[handle.opId].state === "running";
  const transferBusy = Object.entries(handles).some(([key, handle]) => key.startsWith("transfer:") && running(handle));
  const date = (value?: string | null) => value ? f.dateTime(value) : "—";
  return <>
    <Dialog title={t("tasks-title")} isOpen onOpenChange={value => { if (!value && !busy) onClose(); }} size="large" isDismissable={!busy}
      footer={<Button onPress={onClose} isDisabled={busy}>{t("ui-dialog-close")}</Button>}>
      <div className="os-tasks-actions" aria-label={t("tasks-actions")}>
        <Button isDisabled={busy} onPress={() => setEditor(newTask())}>{t("tasks-add")}</Button>
        <Button isDisabled={busy || !one?.task} onPress={() => { if (one?.task) setEditor(one.task); }}>{t("tasks-edit")}</Button>
        <Button isDisabled={busy || !one?.task} onPress={() => { if (one?.task) setEditor(duplicateTask(one.task, `${one.task.name} ${t("tasks-copy")}`)); }}>{t("tasks-duplicate")}</Button>
        <Button isDisabled={busy || !one} onPress={() => { if (one) setDeleting(one.info.id); }}>{t("tasks-delete")}</Button>
        <Button isDisabled={busy || !one || !!one.reasons.length} onPress={() => void act(async () => { if (one) track(`run:${one.info.id}:${Date.now()}`, await tasks.run({ id: one.info.id })); })}>{t("tasks-run")}</Button>
        <Button isDisabled={busy || !one} onPress={() => { if (one) setHistory(one.info.id); }}>{t("tasks-history")}</Button>
        <Button isDisabled={busy || transferBusy || !selected.length} onPress={() => void act(async () => { const path = await desktop.choose("export"); if (path) track("transfer:export", await tasks.export({ ids: selected, path })); })}>{t("tasks-export")}</Button>
        <Button isDisabled={busy || transferBusy} onPress={() => void act(async () => { const path = await desktop.choose("import"); if (path) track("transfer:import", await tasks.import({ path })); })}>{t("tasks-import")}</Button>
        <Button isDisabled={busy} onPress={() => void act(refresh)}>{t("tasks-refresh")}</Button>
      </div>
      {error && <p role="alert">{error}</p>}
      {!loaded && !error && <p role="status">{t("tasks-loading")}</p>}
      {loaded && !rows.length && <p>{t("tasks-empty")}</p>}
      <div className="os-tasks-scroll"><table className="os-tasks-table" aria-label={t("tasks-title")}><thead><tr>
        {["select", "name", "project", "next-run", "interval", "mode", "source", "status", "last-result"].map(key => <th key={key} scope="col">{t(`tasks-${key}`)}</th>)}
      </tr></thead><tbody>{rows.map(({ info, task, reasons }) => <tr key={info.id}>
        <td><input type="checkbox" aria-label={t("tasks-select-name", { name: info.name })} checked={selected.includes(info.id)} onChange={e => setSelected(ids => e.target.checked ? [...ids, info.id] : ids.filter(id => id !== info.id))} /></td>
        <td>{info.name}</td><td>{info.project}</td><td>{date(info.nextRun)}</td><td>{t(`tasks-${info.schedule.kind}`)} {"time" in info.schedule ? info.schedule.time : date(info.schedule.at)}</td>
        <td>{task?.crawl.source.kind === "spider" ? "Spider" : task ? t("tasks-list-mode") : "—"}</td><td>{task?.crawl.source.kind === "spider" ? task.crawl.source.url : task?.crawl.source.path}</td>
        <td>{reasons.length ? t("tasks-invalid") : t("tasks-valid")}{reasons.map((reason, i) => <p key={i}>{reason}</p>)}{!info.enabled && <small>{t("tasks-disabled")}</small>}</td>
        <td>{info.lastRun ? runResult(info.lastRun) : "—"}</td>
      </tr>)}</tbody></table></div>
      <div aria-live="polite">{Object.entries(handles).map(([key, handle]) => {
        const status = statuses[handle.opId];
        const last = key.startsWith("run:") ? rows.find(r => key.startsWith(`run:${r.info.id}:`))?.info.lastRun : null;
        const run = openRun(last) && (!last.operation || last.operation.opId === handle.opId) ? last : null;
        const control = running(handle) && run?.crawlId ? foreignControl(led.find(r => r.crawl.crawlId === run.crawlId)) : null;
        return <div key={handle.opId} className="os-tasks-actions"><span>{key.startsWith("run:") ? rows.find(r => key.startsWith(`run:${r.info.id}:`))?.info.name : t("tasks-transfer")} — {running(handle) && run?.state === "paused" ? t("tasks-result-paused") : status ? t(`tasks-op-${status.state}`) : t("tasks-op-running")}</span>
          {control && run?.crawlId && <span title={control.reachable ? undefined : t("err-crawl-owner-unreachable")}><Button isDisabled={busy || !!asked || !control.reachable} onPress={() => void act(async () => { const next = { crawlId: run.crawlId!, request: control.request }; await crawls.control({ id: next.crawlId, request: next.request }); setAsked(next); })}>{t(`tasks-${control.request}`)}</Button></span>}
          {running(handle) && handle.cancellable && <Button isDisabled={busy} onPress={() => void act(() => op.cancel({ opId: handle.opId }))}>{t("tasks-abort")}</Button>}
        </div>;
      })}</div>
    </Dialog>
    {editor && <TaskEditor initial={editor} onClose={() => setEditor(null)} onSaved={() => { setEditor(null); void act(refresh); }} />}
    {history && <TaskHistory id={history} onClose={() => setHistory(null)} />}
    {deleting && <Dialog title={t("tasks-delete")} description={t("tasks-delete-confirm")} isOpen onOpenChange={open => { if (!open && !busy) setDeleting(null); }}
      footer={<DialogFooter okLabel={t("tasks-delete")} cancelLabel={t("ui-dialog-cancel")} okVariant="danger" okDisabled={busy} onCancel={() => setDeleting(null)} onOk={() => void act(async () => { await tasks.delete({ id: deleting }); setDeleting(null); await refresh(); })} />}>{error && <p role="alert">{error}</p>}</Dialog>}
  </>;
}

export function TaskHistory({ id, onClose }: { id: string; onClose(): void }) {
  const t = useT();
  const f = useFormat();
  const [rows, setRows] = useState<TaskRunRow[]>([]);
  const [offset, setOffset] = useState(0);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const abort = new AbortController(); setBusy(true); setError(null);
    void tasks.history({ id, offset, limit: 100 }, abort.signal).then(setRows).catch(e => { if (!abort.signal.aborted) setError(taskError(e)); }).finally(() => { if (!abort.signal.aborted) setBusy(false); });
    return () => abort.abort();
  }, [id, offset]);
  const date = (value?: string | null) => value ? f.dateTime(value) : "—";
  return <Dialog title={t("tasks-history")} isOpen onOpenChange={open => { if (!open) onClose(); }} size="large" footer={<Button onPress={onClose}>{t("ui-dialog-close")}</Button>}>
    {error && <p role="alert">{error}</p>}
    <div className="os-tasks-scroll"><table className="os-tasks-table" aria-busy={busy}><thead><tr>{["started", "finished", "duration", "result", "urls-crawled", "crawl-id", "directory", "output-files", "message", "open-log"].map(key => <th key={key} scope="col">{t(`tasks-${key}`)}</th>)}</tr></thead>
      <tbody>{rows.map(run => <tr key={run.runId}><td>{date(run.startedAt)}</td><td>{date(run.endedAt)}</td><td>{duration(run)}</td><td>{runResult(run)}</td><td>{run.urlsCrawled == null ? "—" : f.integer(run.urlsCrawled)}</td><td>{run.crawlId ?? "—"}</td><td>{run.outputFolder ?? "—"}</td><td>{run.exports.map(path => <div key={path}>{path}</div>)}</td><td>{run.error}<TaskRunNote run={run.evnxt} /></td><td><Button isDisabled={!run.logPath} onPress={() => void tasks.openLog({ id: run.runId }).catch(e => setError(taskError(e)))}>{t("tasks-open-log")}</Button></td></tr>)}</tbody></table></div>
    <div className="os-tasks-actions"><Button isDisabled={busy || offset === 0} onPress={() => setOffset(n => Math.max(0, n - 100))}>{t("tasks-previous")}</Button><Button isDisabled={busy || rows.length < 100} onPress={() => setOffset(n => n + 100)}>{t("tasks-next")}</Button>
    </div>
  </Dialog>;
}
