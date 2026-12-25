// Ansicht „Redirect-Mapping“ (M4-R01; 08 AI-080 bis AI-084): Einrichtung, Tabelle mit den Filtern der Spec, Detail mit
// Kandidaten und manueller Zuordnung, Schwellen ohne neue Anfragen, Prüfung und Export.
import "../settings/ai.css";
import "./redirects.css";
import { useCallback, useEffect, useRef, useState } from "react";
import { useFormat, useT } from "../../../i18n";
import { client } from "../../../ipc/client";
import { toCmdError, type CmdError } from "../../../ipc/errors";
import type { OpHandle } from "../../../ipc/gen/OpHandle";
import { useSession } from "../../../state/session";
import { Button, Checkbox, RadioGroup, Select, TextField } from "../../../ui/primitives";
import { lockHint, useAiCrawlLock } from "../cost/lock";
import { startAiRun } from "../run";
import { waitForOp } from "../search/api";
import {
  DEFAULT_EXPORT,
  DEFAULT_SETTINGS,
  PAGE_SIZE,
  STATUSES,
  nativeRedirectsDesktop,
  redirectsApi,
  redirectsErrorText,
  type ExportOptions,
  type Fallback,
  type Issue,
  type List,
  type MappingStatus,
  type RedirectsDesktop,
  type Row,
  type RunResult,
  type Settings,
  type Thresholds,
} from "./api";

type Message = { kind: "ok" | "error"; text: string } | null;

const num = (text: string) => (text.trim() === "" ? NaN : Number(text.trim().replace(",", ".")));
const orNull = (text: string) => (text.trim() === "" ? null : text.trim());
const statusKey = (s: MappingStatus) => `ai-redirects-status-${s.toLowerCase().replace(" ", "-")}`;

interface ThresholdDraft { accept: string; review: string; fallback: Fallback; defaultPage: string }
const thresholdDraft = (v: Thresholds): ThresholdDraft => ({ accept: String(v.accept), review: String(v.review), fallback: v.fallback, defaultPage: v.defaultPage ?? "" });
const thresholdsOf = (d: ThresholdDraft): Thresholds => ({ accept: num(d.accept), review: num(d.review), fallback: d.fallback, defaultPage: orNull(d.defaultPage) });
const thresholdError = (v: Thresholds): string | null => (Number.isNaN(v.accept) ? "accept" : Number.isNaN(v.review) ? "review" : null);

function ThresholdFields({ draft, onChange, isDisabled }: { draft: ThresholdDraft; onChange(d: ThresholdDraft): void; isDisabled: boolean }) {
  const t = useT();
  return (
    <>
      <TextField label={t("ai-redirects-field-accept")} value={draft.accept} inputMode="decimal" isDisabled={isDisabled} onChange={(accept) => onChange({ ...draft, accept })} />
      <TextField label={t("ai-redirects-field-review")} value={draft.review} inputMode="decimal" isDisabled={isDisabled} onChange={(review) => onChange({ ...draft, review })} />
      <Select label={t("ai-redirects-fallback")} value={draft.fallback} isDisabled={isDisabled} onChange={(v) => onChange({ ...draft, fallback: v as Fallback })}
        options={(["none", "parent", "default"] as const).map((v) => ({ value: v, label: t(`ai-redirects-fallback-${v}`) }))} />
      <TextField label={t("ai-redirects-field-defaultPage")} value={draft.defaultPage} isDisabled={isDisabled} onChange={(defaultPage) => onChange({ ...draft, defaultPage })} />
    </>
  );
}

function PathField({ label, value, onChange, choose, isDisabled }: { label: string; value: string; onChange(v: string): void; choose: (() => Promise<string | null> | null) | null; isDisabled: boolean }) {
  const t = useT();
  return (
    <div className="os-ai-redirects-row">
      <TextField label={label} value={value} onChange={onChange} isDisabled={isDisabled} />
      {choose && <Button isDisabled={isDisabled} aria-label={t("ai-redirects-choose-for", { field: label })} onPress={() => void choose()?.then((p) => { if (p) onChange(p); })}>{t("ai-redirects-choose")}</Button>}
    </div>
  );
}

function Setup({ initial, busy, onStart, desktop }: { initial: Settings; busy: boolean; onStart(s: Settings, withoutAi: boolean): void; desktop: RedirectsDesktop }) {
  const t = useT();
  const [s, setS] = useState(initial);
  const [numbers, setNumbers] = useState({ maxCandidates: String(initial.maxCandidates), minSimilarity: String(initial.minSimilarity), excerptChars: String(initial.excerptChars) });
  const [limits, setLimits] = useState(() => thresholdDraft(initial.thresholds));
  const [hosts, setHosts] = useState(initial.hostRewrites.length ? initial.hostRewrites : [{ from: "", to: "" }]);
  const [error, setError] = useState<string | null>(null);
  const native = client.transportName === "tauri" || desktop !== nativeRedirectsDesktop;
  const set = (patch: Partial<Settings>) => setS((old) => ({ ...old, ...patch }));
  const start = (withoutAi: boolean) => {
    const value: Settings = {
      ...s,
      hostRewrites: hosts.map((h) => ({ from: h.from.trim(), to: h.to.trim() })).filter((h) => h.from !== "" || h.to !== ""),
      maxCandidates: num(numbers.maxCandidates),
      minSimilarity: num(numbers.minSimilarity),
      excerptChars: num(numbers.excerptChars),
      thresholds: thresholdsOf(limits),
    };
    const wrong = !Number.isInteger(value.maxCandidates) || value.maxCandidates < 1 ? "maxCandidates"
      : Number.isNaN(value.minSimilarity) ? "minSimilarity"
        : !Number.isInteger(value.excerptChars) || value.excerptChars < 1 ? "excerptChars" : thresholdError(value.thresholds);
    if (value.source.path.trim() === "") return setError(t("ai-redirects-err-no-source"));
    if (wrong) return setError(t("ai-redirects-err-setting", { field: t(`ai-redirects-field-${wrong}`) }));
    setError(null);
    onStart(value, withoutAi);
  };
  const text = (key: "sourceSegment" | "sourceRegex" | "targetSegment" | "targetRegex") => (
    <TextField label={t(`ai-redirects-field-${key}`)} value={s[key] ?? ""} isDisabled={busy} onChange={(v) => set({ [key]: orNull(v) })} />
  );
  const method = (key: keyof Settings["methods"]) => (
    <Checkbox isSelected={s.methods[key]} isDisabled={busy} onChange={(on) => set({ methods: { ...s.methods, [key]: on } })}>{t(`ai-redirects-use-${key}`)}</Checkbox>
  );
  const number = (key: keyof typeof numbers) => (
    <TextField label={t(`ai-redirects-field-${key}`)} value={numbers[key]} inputMode="decimal" isDisabled={busy} onChange={(v) => setNumbers({ ...numbers, [key]: v })} />
  );
  return (
    <div className="os-ai-redirects" data-ai-redirects-setup>
      <fieldset>
        <legend>{t("ai-redirects-source")}</legend>
        <RadioGroup label={t("ai-redirects-source-kind")} value={s.source.kind} orientation="horizontal" isDisabled={busy}
          onChange={(kind) => set({ source: { ...s.source, kind: kind as "crawl" | "list" } })}
          options={[{ value: "crawl", label: t("ai-redirects-source-crawl") }, { value: "list", label: t("ai-redirects-source-list") }]} />
        <PathField label={t("ai-redirects-source-path")} value={s.source.path} isDisabled={busy} onChange={(path) => set({ source: { ...s.source, path } })}
          choose={native ? () => desktop.open(t("ai-redirects-source"), s.source.kind) : null} />
        {s.source.kind === "crawl" && text("sourceSegment")}
        {text("sourceRegex")}
      </fieldset>
      {s.source.kind === "list" && <p className="os-hint">{t("ai-redirects-list-hint")}</p>}
      <fieldset>
        <legend>{t("ai-redirects-target")}</legend>
        <PathField label={t("ai-redirects-target-path")} value={s.target ?? ""} isDisabled={busy} onChange={(v) => set({ target: orNull(v) })}
          choose={native ? () => desktop.open(t("ai-redirects-target"), "crawl") : null} />
        {text("targetSegment")}
        {text("targetRegex")}
      </fieldset>
      <p className="os-hint">{t("ai-redirects-target-hint")}</p>
      <fieldset>
        <legend>{t("ai-redirects-hosts")}</legend>
        {hosts.map((h, i) => (
          <div key={i} className="os-ai-redirects-row">
            <TextField label={t("ai-redirects-host-from", { n: i + 1 })} value={h.from} placeholder="www.example.com" isDisabled={busy} onChange={(from) => setHosts(hosts.map((x, j) => (j === i ? { ...x, from } : x)))} />
            <TextField label={t("ai-redirects-host-to", { n: i + 1 })} value={h.to} placeholder="www.example.org" isDisabled={busy} onChange={(to) => setHosts(hosts.map((x, j) => (j === i ? { ...x, to } : x)))} />
          </div>
        ))}
        <Button isDisabled={busy} onPress={() => setHosts([...hosts, { from: "", to: "" }])}>{t("ai-redirects-host-add")}</Button>
      </fieldset>
      <fieldset>
        <legend>{t("ai-redirects-methods")}</legend>
        {method("exactPath")}
        {method("slug")}
        {method("title")}
        {method("embedding")}
        {number("maxCandidates")}
        {number("minSimilarity")}
        {number("excerptChars")}
      </fieldset>
      <fieldset>
        <legend>{t("ai-redirects-thresholds")}</legend>
        <ThresholdFields draft={limits} onChange={setLimits} isDisabled={busy} />
      </fieldset>
      {error && <p className="os-error" role="alert" data-ai-redirects-setup-error>{error}</p>}
      <div className="os-ai-redirects-row">
        <Button variant="primary" isDisabled={busy} onPress={() => start(false)}>{t("ai-redirects-start")}</Button>
        <Button isDisabled={busy} onPress={() => start(true)}>{t("ai-redirects-start-without-ai")}</Button>
      </div>
      <p className="os-hint">{t("ai-redirects-start-hint")}</p>
    </div>
  );
}

function useHint(): (row: Row) => string | null {
  const t = useT();
  return (row) => (row.hint ? t(`ai-redirects-hint-${row.hint.kind}`, { status: row.hint.status ?? "" }) : null);
}

const COLUMNS = ["old-address", "old-status-code", "old-title", "new-address", "new-title", "method", "confidence", "similarity", "probability-source", "mapping-status", "alternatives"] as const;

function Table({ rows, selected, onSelect }: { rows: Row[]; selected: string | null; onSelect(address: string): void }) {
  const t = useT();
  const fmt = useFormat();
  const hint = useHint();
  const ratio = (v: number | null) => (v === null ? "" : fmt.decimal(v, 4));
  return (
    <div className="os-ai-scroll os-ai-redirects-scroll" role="region" aria-label={t("ai-redirects-table")} tabIndex={0}>
      <table className="os-ai-table os-ai-redirects-table" data-ai-redirects-table>
        <thead><tr>{COLUMNS.map((c) => <th key={c} scope="col">{t(`ai-redirects-col-${c}`)}</th>)}</tr></thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.oldAddress} data-ai-redirects-row={r.oldAddress} data-status={r.mappingStatus} aria-current={r.oldAddress === selected || undefined}>
              <td><Button onPress={() => onSelect(r.oldAddress)}>{r.oldAddress}</Button></td>
              <td>{r.oldStatusCode ?? ""}</td>
              <td>{r.oldTitle ?? ""}</td>
              <td data-col="new-address">{r.newAddress ?? ""}</td>
              <td>{r.newTitle ?? ""}</td>
              <td data-col="method">{r.method ?? ""}</td>
              <td data-col="confidence">{ratio(r.confidence)}</td>
              <td>{ratio(r.similarity)}</td>
              <td>{r.probabilitySource ?? ""}</td>
              <td data-col="mapping-status">{t(statusKey(r.mappingStatus))}{r.hint && <> – {hint(r)}</>}</td>
              <td>{r.alternatives.join(", ")}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Detail({ row, blocked, onManual }: { row: Row; blocked: boolean; onManual(target: string | null): void }) {
  const t = useT();
  const fmt = useFormat();
  const hint = useHint();
  const [target, setTarget] = useState(row.newAddress ?? "");
  return (
    <section className="os-ai-redirects os-ai-redirects-detail" aria-labelledby="ai-redirects-detail" data-ai-redirects-detail>
      <h4 id="ai-redirects-detail" className="os-settings-heading">{row.oldAddress}</h4>
      {row.hint && <p className="os-hint">{hint(row)}</p>}
      {row.candidates.length === 0 ? <p className="os-hint">{t("ai-redirects-candidates-none")}</p> : (
        <table className="os-ai-table" aria-label={t("ai-redirects-candidates")} data-ai-redirects-candidates>
          <thead><tr>
            <th scope="col">{t("ai-redirects-col-new-address")}</th>
            <th scope="col">{t("ai-redirects-col-method")}</th>
            <th scope="col">{t("ai-redirects-col-similarity")}</th>
            <th scope="col">{t("ai-redirects-action")}</th>
          </tr></thead>
          <tbody>
            {row.candidates.map((c) => (
              <tr key={c.address}>
                <td>{c.address}</td>
                <td>{c.method}</td>
                <td>{c.similarity === null ? "" : fmt.decimal(c.similarity, 4)}</td>
                <td><Button isDisabled={blocked} aria-label={t("ai-redirects-use-candidate-for", { address: c.address })} onPress={() => onManual(c.address)}>{t("ai-redirects-use-candidate")}</Button></td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className="os-ai-redirects-row">
        <TextField label={t("ai-redirects-manual-target")} value={target} onChange={setTarget} isDisabled={blocked} />
        <Button isDisabled={blocked || target.trim() === ""} onPress={() => onManual(target.trim())}>{t("ai-redirects-manual-set")}</Button>
        {row.method === "manual" && <Button isDisabled={blocked} onPress={() => onManual(null)}>{t("ai-redirects-manual-reset")}</Button>}
      </div>
    </section>
  );
}

const FILE_NAMES = { htaccess: ".htaccess", nginx: "redirects.conf", csv: "redirects.csv" } as const;

function ExportSection({ desktop, version }: { desktop: RedirectsDesktop; version: number }) {
  const t = useT();
  const [o, setO] = useState<ExportOptions>(DEFAULT_EXPORT);
  const [report, setReport] = useState(false);
  const [askPath, setAskPath] = useState(false);
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [issues, setIssues] = useState<Issue[] | null>(null);
  const [message, setMessage] = useState<Message>(null);
  // Andere Optionen oder eine andere Zuordnung: Der gezeigte Prüfbericht gilt nicht mehr.
  useEffect(() => { setIssues(null); setMessage(null); }, [o, version]);
  const act = async (action: () => Promise<{ issues: Issue[]; text: string }>) => {
    setBusy(true);
    setMessage(null);
    try {
      const r = await action();
      setIssues(r.issues);
      setMessage({ kind: "ok", text: r.text });
    } catch (e) {
      setMessage({ kind: "error", text: redirectsErrorText(t, toCmdError(e)) });
    } finally {
      setBusy(false);
    }
  };
  const write = (p: string) => act(async () => {
    const r = await redirectsApi.export(o, p, report ? `${p}.report.csv` : null);
    setAskPath(false);
    return { issues: r.issues, text: t("ai-redirects-exported", { count: r.written, path: r.path }) };
  });
  const start = async () => {
    const chosen = desktop.save(t("ai-redirects-export"), FILE_NAMES[o.format]);
    if (chosen === null) return setAskPath(true);
    const p = await chosen;
    if (p) await write(p);
  };
  const flag = (key: "relative" | "includeReview" | "includeFallback" | "resolveChains") => (
    <Checkbox isSelected={o[key]} isDisabled={busy} onChange={(on) => setO({ ...o, [key]: on })}>{t(`ai-redirects-export-${key}`)}</Checkbox>
  );
  return (
    <section className="os-ai-redirects" aria-labelledby="ai-redirects-export" data-ai-redirects-export>
      <h4 id="ai-redirects-export" className="os-settings-heading">{t("ai-redirects-export-heading")}</h4>
      <div className="os-ai-redirects-row">
        <Select label={t("ai-redirects-export-format")} value={o.format} isDisabled={busy} onChange={(v) => setO({ ...o, format: v as ExportOptions["format"] })}
          options={(["htaccess", "nginx", "csv"] as const).map((v) => ({ value: v, label: t(`ai-redirects-format-${v}`) }))} />
        <Select label={t("ai-redirects-field-statusCode")} value={String(o.statusCode)} isDisabled={busy} onChange={(v) => setO({ ...o, statusCode: v === "308" ? 308 : 301 })}
          options={[{ value: "301", label: "301" }, { value: "308", label: "308" }]} />
        {flag("relative")}
        {flag("includeReview")}
        {flag("includeFallback")}
        {flag("resolveChains")}
        <Checkbox isSelected={report} isDisabled={busy} onChange={setReport}>{t("ai-redirects-export-report")}</Checkbox>
      </div>
      <div className="os-ai-redirects-row">
        <Button isDisabled={busy} onPress={() => void act(async () => {
          const r = await redirectsApi.check(o);
          return { issues: r.issues, text: t("ai-redirects-checked", { count: r.written, issues: r.issues.length }) };
        })}>{t("ai-redirects-check")}</Button>
        <Button isDisabled={busy} onPress={() => void start()}>{t("ai-redirects-export")}</Button>
      </div>
      {askPath && (
        <div className="os-ai-redirects-row">
          <TextField label={t("ai-redirects-export-path")} value={path} onChange={setPath} isDisabled={busy} />
          <Button isDisabled={busy || path.trim() === ""} onPress={() => void write(path.trim())}>{t("ai-redirects-export-write")}</Button>
          <Button isDisabled={busy} onPress={() => setAskPath(false)}>{t("ai-redirects-cancel")}</Button>
        </div>
      )}
      {message && <p className={message.kind === "error" ? "os-error" : "os-hint"} role={message.kind === "error" ? "alert" : "status"} data-ai-redirects-export-message>{message.text}</p>}
      {issues && issues.length > 0 && (
        <div className="os-ai-scroll os-ai-redirects-scroll" role="region" aria-label={t("ai-redirects-issues")} tabIndex={0}>
          <table className="os-ai-table os-ai-redirects-table" data-ai-redirects-issues>
            <thead><tr>
              <th scope="col">{t("ai-redirects-col-issue")}</th>
              <th scope="col">{t("ai-redirects-col-old-address")}</th>
              <th scope="col">{t("ai-redirects-col-new-address")}</th>
            </tr></thead>
            <tbody>{issues.map((i, n) => <tr key={n} data-issue={i.issue}><td>{t(`ai-redirects-issue-${i.issue}`)}</td><td>{i.oldAddress}</td><td>{i.newAddress}</td></tr>)}</tbody>
          </table>
        </div>
      )}
    </section>
  );
}

function ThresholdSection({ value, blocked, onApply }: { value: Thresholds; blocked: boolean; onApply(v: Thresholds): void }) {
  const t = useT();
  const [draft, setDraft] = useState(() => thresholdDraft(value));
  const parsed = thresholdsOf(draft);
  return (
    <fieldset data-ai-redirects-thresholds>
      <legend>{t("ai-redirects-thresholds")}</legend>
      <ThresholdFields draft={draft} onChange={setDraft} isDisabled={blocked} />
      <Button isDisabled={blocked || thresholdError(parsed) !== null} onPress={() => onApply(parsed)}>{t("ai-redirects-apply")}</Button>
    </fieldset>
  );
}

/** Inhalt der Ansicht (ohne Rahmen; der Host legt ihn in einen Dialog). */
export function RedirectsBody({ desktop = nativeRedirectsDesktop }: { desktop?: RedirectsDesktop }) {
  const t = useT();
  const crawlId = useSession((s) => s.crawl?.crawlId ?? null);
  const lock = useAiCrawlLock();
  const [status, setStatus] = useState<MappingStatus | null>(null);
  const [search, setSearch] = useState("");
  const [offset, setOffset] = useState(0);
  const [list, setList] = useState<List | null>(null);
  const [error, setError] = useState<CmdError | null>(null);
  const [message, setMessage] = useState<Message>(null);
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [version, setVersion] = useState(0);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => {
    setList(null);
    setSelected(null);
    setEditing(false);
    setMessage(null);
    setOffset(0);
  }, [crawlId]);
  useEffect(() => {
    const abort = new AbortController();
    redirectsApi.list({ status, search, offset }, abort.signal)
      .then((l) => {
        if (abort.signal.aborted) return;
        setError(null);
        setList(l);
        // Nach einer Änderung kann die Seite hinter dem Ende liegen.
        if (l.rows.length === 0 && offset > 0) setOffset(0);
      })
      .catch((e) => { if (!abort.signal.aborted) setError(toCmdError(e)); });
    return () => abort.abort();
  }, [status, search, offset, crawlId, version]);
  const act = useCallback(async (action: () => Promise<Message>) => {
    setBusy(true);
    setMessage(null);
    let next: Message;
    try {
      next = await action();
    } catch (e) {
      next = { kind: "error", text: redirectsErrorText(t, toCmdError(e)) };
    }
    if (!mounted.current) return;
    setMessage(next);
    setBusy(false);
    setVersion((n) => n + 1);
  }, [t]);
  const start = (settings: Settings, withoutAi: boolean) => act(async () => {
    let op: OpHandle;
    if (withoutAi) {
      await redirectsApi.plan(settings);
      op = await client.invoke<OpHandle>("ai.redirectsRun", { tasks: [], withoutAi: true });
    } else {
      const started = await startAiRun({ tasks: ["redirect-confirm"], sample: null, budgetMicroUsd: null }, "ai.redirectsRun", { prepare: () => redirectsApi.plan(settings) });
      if (started.state === "declined") return { kind: "ok", text: t("ai-redirects-declined") };
      if (started.state === "failed") return { kind: "error", text: redirectsErrorText(t, started.error) };
      op = started.op;
    }
    const done = await waitForOp(op.opId);
    if (done.state !== "done") return { kind: "error", text: done.error ? redirectsErrorText(t, done.error) : t("ai-redirects-cancelled") };
    const r = done.result as unknown as RunResult;
    if (r.commitErrors.length > 0) return { kind: "error", text: t("ai-redirects-save-failed") };
    if (r.end !== "NeedsConfirmation" && mounted.current) setEditing(false);
    const known = ["Completed", "Stopped", "Paused", "Aborted", "NeedsConfirmation"].includes(r.end);
    return { kind: r.end === "Completed" ? "ok" : "error", text: t(`ai-redirects-end-${known ? r.end : "SaveFailed"}`, { requests: r.requests }) };
  });
  if (error?.code === "NoCrawl") return <p className="os-hint" data-ai-redirects-no-crawl>{t("ai-redirects-no-crawl")}</p>;
  const blocked = busy || !!lock;
  const row = list?.rows.find((r) => r.oldAddress === selected);
  const setup = list !== null && (editing || !list.settings);
  const invalid = list?.notes?.invalidLines ?? [];
  return (
    <div className="os-ai-redirects" data-ai-redirects aria-busy={busy}>
      {lock && <p className="os-hint" role="note">{lockHint(t, lock)}</p>}
      {message && <p className={message.kind === "error" ? "os-error" : "os-hint"} role={message.kind === "error" ? "alert" : "status"} data-ai-redirects-message={message.kind}>{message.text}</p>}
      {busy && <p className="os-hint" role="status">{t("ai-redirects-running")}</p>}
      {error && <p className="os-error" role="alert" data-ai-redirects-error>{redirectsErrorText(t, error)}</p>}
      {!list && !error && <p className="os-hint">{t("ai-redirects-loading")}</p>}
      {setup && <Setup key={crawlId} initial={list.settings ?? DEFAULT_SETTINGS} busy={blocked} onStart={(s, w) => void start(s, w)} desktop={desktop} />}
      {setup && list.settings && <Button isDisabled={busy} onPress={() => setEditing(false)}>{t("ai-redirects-back")}</Button>}
      {list?.settings && !setup && (
        <>
          <div className="os-ai-redirects-row">
            <Select label={t("ai-redirects-filter")} value={status ?? "all"} onChange={(v) => { setStatus(v === "all" ? null : (v as MappingStatus)); setOffset(0); }}
              options={[{ value: "all", label: t("ai-redirects-status-all") }, ...STATUSES.map((s) => ({ value: s as string, label: `${t(statusKey(s))} (${list.counts[s] ?? 0})` }))]} />
            <TextField label={t("ai-redirects-search")} value={search} onChange={(v) => { setSearch(v); setOffset(0); }} />
            <Button isDisabled={busy} onPress={() => setEditing(true)}>{t("ai-redirects-edit")}</Button>
          </div>
          {list.notes?.urlFeaturesOnly && <p className="os-hint" role="note" data-ai-redirects-url-only>{t("ai-redirects-url-only")}</p>}
          {list.notes?.noEmbeddings && <p className="os-hint" role="note" data-ai-redirects-no-embeddings>{t("ai-redirects-no-embeddings")}</p>}
          {!!list.notes?.duplicates && <p className="os-hint">{t("ai-redirects-duplicates", { count: list.notes.duplicates })}</p>}
          {invalid.length > 0 && <p className="os-hint">{t("ai-redirects-invalid-lines", { count: invalid.length, lines: invalid.slice(0, 10).join(", ") })}</p>}
          {list.rows.length === 0 ? <p className="os-hint" data-ai-redirects-empty>{t("ai-redirects-empty")}</p> : <Table rows={list.rows} selected={selected} onSelect={setSelected} />}
          {list.total > PAGE_SIZE && (
            <div className="os-ai-redirects-row">
              <Button isDisabled={offset === 0} onPress={() => setOffset(Math.max(0, offset - PAGE_SIZE))}>{t("ai-redirects-previous")}</Button>
              <span>{t("ai-redirects-page", { from: offset + 1, to: offset + list.rows.length, total: list.total })}</span>
              <Button isDisabled={offset + PAGE_SIZE >= list.total} onPress={() => setOffset(offset + PAGE_SIZE)}>{t("ai-redirects-next")}</Button>
            </div>
          )}
          {row && <Detail key={`${row.oldAddress} ${row.newAddress ?? ""}`} row={row} blocked={blocked} onManual={(target) => void act(async () => { await redirectsApi.manual(row.oldAddress, target); return { kind: "ok", text: t("ai-redirects-saved") }; })} />}
          <ThresholdSection key={JSON.stringify(list.settings.thresholds)} value={list.settings.thresholds} blocked={blocked}
            onApply={(v) => void act(async () => { await redirectsApi.thresholds(v); return { kind: "ok", text: t("ai-redirects-saved") }; })} />
          <ExportSection desktop={desktop} version={version} />
        </>
      )}
    </div>
  );
}
