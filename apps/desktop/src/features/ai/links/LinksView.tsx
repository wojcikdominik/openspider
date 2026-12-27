// Ansicht „Interne Linkvorschläge“ (M4-L01; 08 AI-090 bis AI-093): Einrichtung, gruppierte Tabelle mit den Filtern der Spec,
// Detail mit hervorgehobenem Anker, Prüfen, Höchstzahlen ohne neue Anfragen und Export.
import "../settings/ai.css";
import "./links.css";
import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { useFormat, useT } from "../../../i18n";
import { toCmdError, type CmdError } from "../../../ipc/errors";
import { exportApi } from "../../../ipc/export";
import { op } from "../../../ipc/op";
import { useSession } from "../../../state/session";
import { Button, Checkbox, ProgressBar, Select, TextField } from "../../../ui/primitives";
import { lockHint, useAiCrawlLock } from "../cost/lock";
import { startAiRun } from "../run";
import { waitForOp } from "../search/api";
import {
  DEFAULT_SETTINGS,
  EXPORT_NAME,
  FILTERS,
  LINK_OPS,
  PAGE_SIZE,
  linksApi,
  linksErrorText,
  nativeFolder,
  splitAnchor,
  type ChooseFolder,
  type Decision,
  type Filter,
  type Group,
  type Limits,
  type List,
  type Row,
  type RunResult,
  type SegmentRule,
  type Settings,
} from "./api";

type Message = { kind: "ok" | "error"; text: string } | null;
type NumberKey = "maxLinkScore" | "maxInlinks" | "candidates" | "minSimilarity" | "maxSourceChars" | "minFit" | "maxPerTarget" | "maxPerSource";
const LIMIT_KEYS = ["minFit", "maxPerTarget", "maxPerSource"] as const;
const DECIMAL: readonly NumberKey[] = ["minSimilarity", "minFit"];

const num = (text: string) => (text.trim() === "" ? NaN : Number(text.trim().replace(",", ".")));
const valid = (key: NumberKey, value: number) => (DECIMAL.includes(key) ? !Number.isNaN(value) : Number.isInteger(value));

function NumberField({ name, value, onChange, isDisabled }: { name: NumberKey; value: string; onChange(v: string): void; isDisabled: boolean }) {
  const t = useT();
  return <TextField label={t(`ai-links-field-${name}`)} value={value} inputMode={DECIMAL.includes(name) ? "decimal" : "numeric"} isDisabled={isDisabled} onChange={onChange} />;
}

function Setup({ initial, segments, busy, onStart }: { initial: Settings; segments: string[]; busy: boolean; onStart(s: Settings): void }) {
  const t = useT();
  const [s, setS] = useState(initial);
  const [numbers, setNumbers] = useState<Partial<Record<NumberKey, string>>>({});
  const [exclude, setExclude] = useState(initial.exclude.length ? initial.exclude : [""]);
  const [pairs, setPairs] = useState(initial.segmentRule.kind === "pairs" ? initial.segmentRule.pairs : []);
  const [error, setError] = useState<string | null>(null);
  const set = (patch: Partial<Settings>) => setS((old) => ({ ...old, ...patch }));
  const field = (name: NumberKey) => <NumberField name={name} value={numbers[name] ?? String(s[name])} isDisabled={busy} onChange={(v) => setNumbers({ ...numbers, [name]: v })} />;
  const names = segments.map((name) => ({ value: name, label: name }));
  const start = () => {
    const typed = Object.fromEntries(Object.entries(numbers).map(([k, v]) => [k, num(v)])) as Partial<Record<NumberKey, number>>;
    const wrong = (Object.keys(typed) as NumberKey[]).find((k) => !valid(k, typed[k]!));
    if (wrong) return setError(t("ai-links-err-setting", { field: t(`ai-links-field-${wrong}`) }));
    setError(null);
    onStart({
      ...s,
      ...typed,
      segmentRule: s.segmentRule.kind === "pairs" ? { kind: "pairs", pairs } : s.segmentRule,
      exclude: exclude.map((x) => x.trim()).filter((x) => x !== ""),
    });
  };
  const rule = (kind: string) => {
    set({ segmentRule: (kind === "pairs" ? { kind, pairs } : { kind }) as SegmentRule });
    if (kind === "pairs" && pairs.length === 0) setPairs([{ from: segments[0]!, to: segments[0]! }]);
  };
  return (
    <div className="os-ai-links" data-ai-links-setup>
      <fieldset>
        <legend>{t("ai-links-targets")}</legend>
        <Select label={t("ai-links-target-pages")} value={s.segment === null ? "auto" : `segment:${s.segment}`} isDisabled={busy}
          onChange={(v) => set({ segment: v === "auto" ? null : v.slice("segment:".length) })}
          options={[{ value: "auto", label: t("ai-links-target-auto") }, ...segments.map((name) => ({ value: `segment:${name}`, label: t("ai-links-target-segment", { name }) }))]} />
        {s.segment === null && (
          <>
            {field("maxLinkScore")}
            {field("maxInlinks")}
            <Checkbox isSelected={s.orphans} isDisabled={busy} onChange={(orphans) => set({ orphans })}>{t("ai-links-orphans")}</Checkbox>
          </>
        )}
      </fieldset>
      {s.segment === null && <p className="os-hint">{t("ai-links-target-hint")}</p>}
      <fieldset>
        <legend>{t("ai-links-sources")}</legend>
        {field("candidates")}
        {field("minSimilarity")}
        {field("maxSourceChars")}
        {segments.length > 0 && (
          <Select label={t("ai-links-field-segmentRule")} value={s.segmentRule.kind} isDisabled={busy} onChange={rule}
            options={(["any", "same", "pairs"] as const).map((v) => ({ value: v, label: t(`ai-links-rule-${v}`) }))} />
        )}
      </fieldset>
      {s.segmentRule.kind === "pairs" && (
        <fieldset>
          <legend>{t("ai-links-pairs")}</legend>
          {pairs.map((p, i) => (
            <div key={i} className="os-ai-links-row">
              <Select label={t("ai-links-pair-from", { n: i + 1 })} value={p.from} isDisabled={busy} options={names} onChange={(from) => setPairs(pairs.map((x, j) => (j === i ? { ...x, from } : x)))} />
              <Select label={t("ai-links-pair-to", { n: i + 1 })} value={p.to} isDisabled={busy} options={names} onChange={(to) => setPairs(pairs.map((x, j) => (j === i ? { ...x, to } : x)))} />
              {pairs.length > 1 && <Button isDisabled={busy} aria-label={t("ai-links-pair-remove", { n: i + 1 })} onPress={() => setPairs(pairs.filter((_, j) => j !== i))}>{t("ai-links-remove")}</Button>}
            </div>
          ))}
          <Button isDisabled={busy} onPress={() => setPairs([...pairs, { from: segments[0]!, to: segments[0]! }])}>{t("ai-links-pair-add")}</Button>
        </fieldset>
      )}
      <fieldset>
        <legend>{t("ai-links-exclusions")}</legend>
        {exclude.map((x, i) => (
          <TextField key={i} label={t("ai-links-exclude", { n: i + 1 })} value={x} isDisabled={busy} onChange={(v) => setExclude(exclude.map((y, j) => (j === i ? v : y)))} />
        ))}
        <Button isDisabled={busy} onPress={() => setExclude([...exclude, ""])}>{t("ai-links-exclude-add")}</Button>
      </fieldset>
      <fieldset>
        <legend>{t("ai-links-limits")}</legend>
        {LIMIT_KEYS.map((k) => <Fragment key={k}>{field(k)}</Fragment>)}
      </fieldset>
      {error && <p className="os-error" role="alert" data-ai-links-setup-error>{error}</p>}
      <div className="os-ai-links-row"><Button variant="primary" isDisabled={busy} onPress={start}>{t("ai-links-start")}</Button></div>
      <p className="os-hint">{t("ai-links-start-hint")}</p>
    </div>
  );
}

const COLUMNS = ["source", "target", "anchor", "sentence", "similarity", "fit", "source-score", "target-score", "target-inlinks", "review"] as const;

function Table({ rows, group, checked, selected, onCheck, onSelect }: { rows: Row[]; group: Group; checked: ReadonlySet<number>; selected: number | null; onCheck(id: number, on: boolean): void; onSelect(id: number): void }) {
  const t = useT();
  const fmt = useFormat();
  const key = (r: Row) => (group === "target" ? r.targetAddress : r.sourceAddress);
  return (
    <div className="os-ai-scroll os-ai-links-scroll" role="region" aria-label={t("ai-links-table")} tabIndex={0}>
      <table className="os-ai-table os-ai-links-table" data-ai-links-table>
        <thead><tr>
          <th scope="col">{t("ai-links-col-select")}</th>
          {COLUMNS.map((c) => <th key={c} scope="col">{t(`ai-links-col-${c}`)}</th>)}
        </tr></thead>
        <tbody>
          {rows.map((r, i) => (
            <Fragment key={r.id}>
              {(i === 0 || key(rows[i - 1]!) !== key(r)) && (
                <tr data-ai-links-group={key(r)}><th scope="colgroup" colSpan={COLUMNS.length + 1}>{t(`ai-links-group-of-${group}`, { address: key(r) })}</th></tr>
              )}
              <tr data-ai-links-row={r.id} data-review={r.review} aria-current={r.id === selected || undefined}>
                <td><Checkbox isSelected={checked.has(r.id)} onChange={(on) => onCheck(r.id, on)}><span className="os-visually-hidden">{t("ai-links-select-row", { anchor: r.anchor, source: r.sourceAddress })}</span></Checkbox></td>
                <td>{r.sourceAddress}</td>
                <td>{r.targetAddress}</td>
                <td><Button onPress={() => onSelect(r.id)}>{r.anchor}</Button></td>
                <td data-col="sentence">{r.sentence}</td>
                <td>{fmt.decimal(r.similarity, 4)}</td>
                <td data-col="fit">{fmt.decimal(r.fit, 2)}</td>
                <td>{r.sourceLinkScore ?? ""}</td>
                <td>{r.targetLinkScore ?? ""}</td>
                <td>{r.targetUniqueInlinks}</td>
                <td data-col="review">{t(`ai-links-review-${r.review}`)}</td>
              </tr>
            </Fragment>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function ReviewButtons({ rows, blocked, onReview }: { rows: Row[]; blocked: boolean; onReview(ids: number[], d: Decision): void }) {
  const t = useT();
  const button = (decision: Decision, applies: (r: Row) => boolean) => {
    const ids = rows.filter(applies).map((r) => r.id);
    return <Button isDisabled={blocked || ids.length === 0} onPress={() => onReview(ids, decision)}>{t(`ai-links-${decision}`)}</Button>;
  };
  return (
    <>
      {button("accept", (r) => r.review !== "Accepted")}
      {button("reject", (r) => r.review !== "Rejected")}
      {button("reset", (r) => r.review !== "Open")}
    </>
  );
}

function Detail({ row, blocked, onReview }: { row: Row; blocked: boolean; onReview(ids: number[], d: Decision): void }) {
  const t = useT();
  const fmt = useFormat();
  const [before, anchor, after] = splitAnchor(row.sentence, row.anchor);
  return (
    <section className="os-ai-links os-ai-links-detail" aria-labelledby="ai-links-detail" data-ai-links-detail>
      <h4 id="ai-links-detail" className="os-settings-heading">{t("ai-links-detail")}</h4>
      <blockquote data-ai-links-sentence>{before}{anchor && <mark>{anchor}</mark>}{after}</blockquote>
      <p>{t("ai-links-from-to", { source: row.sourceAddress, target: row.targetAddress })}</p>
      <p className="os-hint">{t("ai-links-fit-source", { fit: fmt.decimal(row.fit, 2), model: row.model ?? "–" })}</p>
      <div className="os-ai-links-row"><ReviewButtons rows={[row]} blocked={blocked} onReview={onReview} /></div>
    </section>
  );
}

function LimitSection({ value, blocked, onApply }: { value: Limits; blocked: boolean; onApply(v: Limits): void }) {
  const t = useT();
  const [draft, setDraft] = useState(() => ({ minFit: String(value.minFit), maxPerTarget: String(value.maxPerTarget), maxPerSource: String(value.maxPerSource) }));
  const parsed: Limits = { minFit: num(draft.minFit), maxPerTarget: num(draft.maxPerTarget), maxPerSource: num(draft.maxPerSource) };
  return (
    <fieldset data-ai-links-limits>
      <legend>{t("ai-links-limits")}</legend>
      {LIMIT_KEYS.map((k) => <NumberField key={k} name={k} value={draft[k]} isDisabled={blocked} onChange={(v) => setDraft({ ...draft, [k]: v })} />)}
      <Button isDisabled={blocked || LIMIT_KEYS.some((k) => !valid(k, parsed[k]))} onPress={() => onApply(parsed)}>{t("ai-links-apply")}</Button>
    </fieldset>
  );
}

function ExportSection({ chooseFolder, busy, act }: { chooseFolder: ChooseFolder; busy: boolean; act(action: () => Promise<Message>): Promise<void> }) {
  const t = useT();
  const [format, setFormat] = useState<"csv" | "xlsx">("csv");
  const [askPath, setAskPath] = useState(false);
  const [dir, setDir] = useState("");
  const write = (folder: string) => act(async () => {
    const started = await exportApi.bulk({ name: EXPORT_NAME, dir: folder, format, singleWorkbook: false });
    const done = await waitForOp(started.opId);
    if (done.state !== "done") return { kind: "error", text: done.error ? linksErrorText(t, done.error) : t("ai-links-cancelled") };
    setAskPath(false);
    return { kind: "ok", text: t("ai-links-exported", { path: String((done.result as { path?: string } | null)?.path ?? folder) }) };
  });
  const start = async () => {
    const chosen = chooseFolder(t("ai-links-export"));
    if (chosen === null) return setAskPath(true);
    const folder = await chosen;
    if (folder) await write(folder);
  };
  return (
    <section className="os-ai-links" aria-label={t("ai-links-export-heading")} data-ai-links-export>
      <div className="os-ai-links-row">
        <Select label={t("ai-links-export-format")} value={format} isDisabled={busy} onChange={(v) => setFormat(v as "csv" | "xlsx")} options={[{ value: "csv", label: "CSV" }, { value: "xlsx", label: "XLSX" }]} />
        <Button isDisabled={busy} onPress={() => void start()}>{t("ai-links-export")}</Button>
      </div>
      {askPath && (
        <div className="os-ai-links-row">
          <TextField label={t("ai-links-export-folder")} value={dir} onChange={setDir} isDisabled={busy} />
          <Button isDisabled={busy || dir.trim() === ""} onPress={() => void write(dir.trim())}>{t("ai-links-export-write")}</Button>
          <Button isDisabled={busy} onPress={() => setAskPath(false)}>{t("ai-links-cancel")}</Button>
        </div>
      )}
    </section>
  );
}

/** Laufender Vorgang: Fortschritt der Paarsuche, danach nur „Läuft…“; abbrechbar, solange der Kern eine Operation meldet. */
function Running() {
  const t = useT();
  const running = useSession((s) => Object.values(s.ops).find((o) => o.state === "running" && LINK_OPS.includes(o.labelKey)));
  const [cancelled, setCancelled] = useState<string | null>(null);
  const percent = running?.total ? Math.floor((running.done / running.total) * 100) : null;
  return (
    <div className="os-ai-links" data-ai-links-running>
      <p className="os-hint" role="status">{t(percent === null ? "ai-links-running" : "ai-links-searching")}</p>
      {percent !== null && <><ProgressBar label={t("ai-links-searching")} value={percent} /><p className="os-hint">{t("ai-links-percent", { percent })}</p></>}
      {running && (
        <div className="os-ai-links-row">
          <Button isDisabled={cancelled === running.opId} onPress={() => { setCancelled(running.opId); void op.cancel({ opId: running.opId }).catch(() => setCancelled(null)); }}>{t("ai-links-cancel")}</Button>
        </div>
      )}
    </div>
  );
}

/** Inhalt der Ansicht (ohne Rahmen; der Host legt ihn in einen Dialog). */
export function LinksBody({ chooseFolder = nativeFolder }: { chooseFolder?: ChooseFolder }) {
  const t = useT();
  const crawlId = useSession((s) => s.crawl?.crawlId ?? null);
  const lock = useAiCrawlLock();
  const [filter, setFilter] = useState<Filter>("all");
  const [group, setGroup] = useState<Group>("target");
  const [search, setSearch] = useState("");
  const [offset, setOffset] = useState(0);
  const [list, setList] = useState<List | null>(null);
  const [error, setError] = useState<CmdError | null>(null);
  const [message, setMessage] = useState<Message>(null);
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const [checked, setChecked] = useState<ReadonlySet<number>>(new Set());
  const [selected, setSelected] = useState<number | null>(null);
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
    linksApi.list({ filter, group, search, offset }, abort.signal)
      .then((l) => {
        if (abort.signal.aborted) return;
        setError(null);
        setList(l);
        // Nur sichtbare Zeilen bleiben markiert, damit keine Entscheidung ungesehen fällt.
        setChecked((old) => new Set(l.rows.map((r) => r.id).filter((id) => old.has(id))));
        // Nach einer Änderung kann die Seite hinter dem Ende liegen.
        if (l.rows.length === 0 && offset > 0) setOffset(0);
      })
      .catch((e) => { if (!abort.signal.aborted) setError(toCmdError(e)); });
    return () => abort.abort();
  }, [filter, group, search, offset, crawlId, version]);
  const act = useCallback(async (action: () => Promise<Message>) => {
    setBusy(true);
    setMessage(null);
    let next: Message;
    try {
      next = await action();
    } catch (e) {
      next = { kind: "error", text: linksErrorText(t, toCmdError(e)) };
    }
    if (!mounted.current) return;
    setMessage(next);
    setBusy(false);
    setVersion((n) => n + 1);
  }, [t]);
  const start = (settings: Settings) => act(async () => {
    const started = await startAiRun({ tasks: ["link-anchor"], sample: null, budgetMicroUsd: null }, "ai.linksRun", { prepare: () => linksApi.plan(settings) });
    if (started.state === "declined") return { kind: "ok", text: t("ai-links-declined") };
    if (started.state === "failed") return { kind: "error", text: linksErrorText(t, started.error) };
    const done = await waitForOp(started.op.opId);
    if (done.state !== "done") return { kind: "error", text: done.error ? linksErrorText(t, done.error) : t("ai-links-cancelled") };
    const r = done.result as unknown as RunResult;
    if (r.commitErrors.length > 0) return { kind: "error", text: t("ai-links-save-failed") };
    if (r.end !== "NeedsConfirmation" && mounted.current) setEditing(false);
    if (r.end === "Completed" && r.pairs === 0) return { kind: "ok", text: t("ai-links-no-pairs") };
    const known = ["Completed", "Stopped", "Paused", "Aborted", "NeedsConfirmation"].includes(r.end);
    return { kind: r.end === "Completed" ? "ok" : "error", text: t(`ai-links-end-${known ? r.end : "SaveFailed"}`, { requests: r.requests }) };
  });
  const review = (ids: number[], decision: Decision) => void act(async () => {
    const r = await linksApi.review(ids, decision);
    return r.overLimit > 0 ? { kind: "error", text: t("ai-links-over-limit", { changed: r.changed, count: r.overLimit }) } : { kind: "ok", text: t("ai-links-reviewed", { count: r.changed }) };
  });
  if (error?.code === "NoCrawl") return <p className="os-hint" data-ai-links-no-crawl>{t("ai-links-no-crawl")}</p>;
  const blocked = busy || !!lock;
  const row = list?.rows.find((r) => r.id === selected);
  const setup = !!list?.available && (editing || !list.settings);
  const missing = Object.entries(list?.statuses ?? {}).filter(([status]) => status !== "Valid");
  return (
    <div className="os-ai-links" data-ai-links aria-busy={busy}>
      {lock && <p className="os-hint" role="note">{lockHint(t, lock)}</p>}
      {message && <p className={message.kind === "error" ? "os-error" : "os-hint"} role={message.kind === "error" ? "alert" : "status"} data-ai-links-message={message.kind}>{message.text}</p>}
      {busy && <Running />}
      {error && <p className="os-error" role="alert" data-ai-links-error>{linksErrorText(t, error)}</p>}
      {!list && !error && <p className="os-hint">{t("ai-links-loading")}</p>}
      {list && !list.available && <p className="os-hint" role="note" data-ai-links-no-embeddings>{t("ai-links-no-embeddings")}</p>}
      {setup && <Setup key={crawlId} initial={list.settings ?? DEFAULT_SETTINGS} segments={list.segments} busy={blocked} onStart={(s) => void start(s)} />}
      {setup && list.settings && <Button isDisabled={busy} onPress={() => setEditing(false)}>{t("ai-links-back")}</Button>}
      {list?.settings && !setup && (
        <>
          <div className="os-ai-links-row">
            <Select label={t("ai-links-filter")} value={filter} onChange={(v) => { setFilter(v as Filter); setOffset(0); }}
              options={FILTERS.map((f) => ({ value: f, label: `${t(`ai-links-filter-${f}`)} (${list.counts[f]})` }))} />
            <Select label={t("ai-links-group")} value={group} onChange={(v) => { setGroup(v as Group); setOffset(0); }}
              options={(["target", "source"] as const).map((v) => ({ value: v, label: t(`ai-links-group-${v}`) }))} />
            <TextField label={t("ai-links-search")} value={search} onChange={(v) => { setSearch(v); setOffset(0); }} />
            {list.available && <Button isDisabled={busy} onPress={() => setEditing(true)}>{t("ai-links-edit")}</Button>}
          </div>
          {missing.length > 0 && <p className="os-hint" data-ai-links-statuses>{t("ai-links-without", { list: missing.map(([status, n]) => `${status} (${n})`).join(", ") })}</p>}
          {list.rows.length === 0 ? <p className="os-hint" data-ai-links-empty>{t("ai-links-empty")}</p> : (
            <>
              <div className="os-ai-links-row" role="group" aria-label={t("ai-links-selection")}>
                <Button isDisabled={busy} onPress={() => setChecked(new Set(checked.size === list.rows.length ? [] : list.rows.map((r) => r.id)))}>{t(checked.size === list.rows.length ? "ai-links-select-none" : "ai-links-select-all")}</Button>
                <ReviewButtons rows={list.rows.filter((r) => checked.has(r.id))} blocked={blocked} onReview={review} />
              </div>
              <Table rows={list.rows} group={group} checked={checked} selected={selected} onSelect={setSelected}
                onCheck={(id, on) => setChecked((old) => { const next = new Set(old); if (on) next.add(id); else next.delete(id); return next; })} />
            </>
          )}
          {list.total > PAGE_SIZE && (
            <div className="os-ai-links-row">
              <Button isDisabled={offset === 0} onPress={() => setOffset(Math.max(0, offset - PAGE_SIZE))}>{t("ai-links-previous")}</Button>
              <span>{t("ai-links-page", { from: offset + 1, to: offset + list.rows.length, total: list.total })}</span>
              <Button isDisabled={offset + PAGE_SIZE >= list.total} onPress={() => setOffset(offset + PAGE_SIZE)}>{t("ai-links-next")}</Button>
            </div>
          )}
          {row && <Detail row={row} blocked={blocked} onReview={review} />}
          <LimitSection key={LIMIT_KEYS.map((k) => list.settings![k]).join(" ")} value={list.settings} blocked={blocked}
            onApply={(v) => void act(async () => { await linksApi.limits(v); return { kind: "ok", text: t("ai-links-saved") }; })} />
          <ExportSection chooseFolder={chooseFolder} busy={busy} act={act} />
        </>
      )}
    </div>
  );
}
