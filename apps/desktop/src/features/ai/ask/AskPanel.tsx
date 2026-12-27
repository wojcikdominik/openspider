// „Frag den Crawl“ in der rechten Seitenleiste (08 AI-100 bis AI-105): Frage, Abfrage im Editor, Ergebnis, Verlauf.
import { useCallback, useEffect, useState, type FormEvent } from "react";
import { openSettingsWindow } from "../../../app/windows";
import { useLanguageStore, useT } from "../../../i18n";
import { segment } from "../../../ipc/segment";
import { useSession } from "../../../state/session";
import { Button } from "../../../ui/primitives/Button";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import { Checkbox } from "../../../ui/primitives/fields";
import { openExport } from "../../export/model";
import { askApi, type Queries, type StoredQuery, type Views } from "./api";
import { clearFilterView, openFilterView, useAskFilter, watchFilterView } from "./filterView";
import { askErrorText, askQuestion, runQuery, showCrawl, useAsk } from "./model";
import { ResultTable } from "./ResultTable";
import { SqlEditor } from "./SqlEditor";
import "./ask.css";

const SEGMENT_COLOR = "#1E88E5";
const NO_QUERIES: Queries = { saved: [], history: [], inProfiles: [], profiles: [] };

function NumberField({ label, value, min, max, onChange }: { label: string; value: number; min: number; max: number; onChange: (n: number) => void }) {
  const [text, setText] = useState(String(value));
  const n = Number(text);
  const valid = /^\d+$/.test(text) && n >= min && n <= max;
  return <label className="os-label">{label}
    <input className="os-input" inputMode="numeric" value={text} aria-invalid={!valid || undefined}
      onChange={(e) => { setText(e.target.value); const next = Number(e.target.value); if (/^\d+$/.test(e.target.value) && next >= min && next <= max) onChange(next); }}
      onBlur={() => { if (!valid) setText(String(value)); }} />
  </label>;
}

export function AskPanel() {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const crawl = useSession((s) => s.crawl?.crawlId ?? null);
  const s = useAsk();
  const filter = useAskFilter((f) => f.open);
  const [schema, setSchema] = useState<{ text: string; views: Views } | null>(null);
  const [queries, setQueries] = useState<Queries>(NO_QUERIES);
  const [saveName, setSaveName] = useState("");
  /** Ziel von „Speichern“: leer = Crawl-Datei, sonst Name des Profils. */
  const [target, setTarget] = useState("");
  const [note, setNote] = useState<string | null>(null);
  const fail = useCallback((e: unknown) => useAsk.setState({ error: askErrorText(e) }), []);
  const reload = useCallback(() => { askApi.queries().then(setQueries).catch(() => undefined); }, []);
  useEffect(() => watchFilterView(), []);
  useEffect(() => {
    showCrawl(crawl);
    setSchema(null); setQueries(NO_QUERIES); setNote(null);
    if (crawl === null) return;
    let live = true;
    askApi.schema().then((x) => { if (live) setSchema(x); }).catch((e: unknown) => { if (live) fail(e); });
    askApi.queries().then((x) => { if (live) setQueries(x); }).catch(() => undefined);
    return () => { live = false; };
  }, [crawl, fail]);
  if (crawl === null) return <div className="os-ask" data-ai-area="ask"><EmptyState state={{ code: "NO_DATA_YET" }} /></div>;

  const money = (micro: number) => new Intl.NumberFormat(lang, { minimumFractionDigits: 4, maximumFractionDigits: 6 }).format(micro / 1e6);
  const busy = s.busy !== null;
  const noProfiles = queries.profiles.length === 0;
  const submit = (e: FormEvent) => { e.preventDefault(); setNote(null); void askQuestion().then(reload); };
  const execute = () => { setNote(null); void runQuery().then(reload); };
  const explained = s.answer && s.answer.sql === s.sql ? s.answer : null;
  const act = (work: () => Promise<string | null>) => {
    setNote(null); useAsk.setState({ error: null });
    work().then((text) => { if (text) setNote(text); }).catch(fail);
  };
  const showFilter = () => act(async () => {
    const f = await askApi.filter(s.result!.resultId);
    await openFilterView(f.tab, f.tree, t("ask-filter-text", { count: f.addresses }));
    return null;
  });
  const saveSegment = () => act(async () => {
    const f = await askApi.filter(s.result!.resultId);
    const list = await segment.list();
    const taken = new Set(list.map((d) => d.name.toLowerCase()));
    const base = (saveName.trim() || s.name || t("ai-ask-title")).slice(0, 58).trim();
    let name = base;
    for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${base} (${n})`;
    const ids = new Set(list.map((d) => d.id));
    let id = "segment-ask";
    for (let n = 2; ids.has(id); n++) id = `segment-ask-${n}`;
    await segment.save({ segments: [...list, { id, name, color: SEGMENT_COLOR, order: list.length, rules: f.tree }] });
    return t("ask-segment-saved", { name });
  });
  const save = () => act(async () => { await askApi.save(saveName.trim(), s.question, s.sql, target); reload(); return t("ask-saved", { name: saveName.trim() }); });
  const remove = (work: Promise<unknown>) => act(async () => { await work; reload(); return null; });
  const load = (q: Pick<StoredQuery, "name" | "question" | "sql">) => useAsk.setState({ sql: q.sql, question: q.question, name: q.name || q.question, answer: null, steps: [], result: null, queryError: null, error: null, confirmCost: null });
  const entry = (key: string | number, title: string, q: Pick<StoredQuery, "name" | "question" | "sql">, onRemove: () => void, hint?: string) => <li key={key}>
    <button type="button" className="os-link" disabled={busy} title={q.sql} onClick={() => load(q)}>{title}</button>
    {hint && <span className="os-hint">{hint}</span>}
    <Button variant="tool" isDisabled={busy} aria-label={t("ask-delete", { name: title })} onPress={onRemove}>{t("ask-delete-short")}</Button>
  </li>;
  const listed = (label: string, list: StoredQuery[], empty: string) => <details className="os-ask-list">
    <summary>{label}</summary>
    {list.length === 0 ? <p className="os-hint">{empty}</p> : <ul>{list.map((q) => entry(q.id, q.name || q.question, q, () => remove(askApi.remove(q.id))))}</ul>}
  </details>;

  return <div className="os-ask" data-ai-area="ask" aria-busy={busy}>
    <form onSubmit={submit}>
      <label className="os-label">{t("ask-question")}
        <textarea className="os-input" rows={3} maxLength={2000} value={s.question} onChange={(e) => useAsk.setState({ question: e.target.value, confirmCost: null })}
          onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); e.currentTarget.form?.requestSubmit(); } }} /></label>
      <Checkbox isSelected={s.confirm} isDisabled={busy} onChange={(confirm) => useAsk.setState({ confirm })}>{t("ask-confirm")}</Checkbox>
      <details>
        <summary>{t("ask-options")}</summary>
        <div className="os-ask-options">
          <Checkbox isSelected={s.samples} isDisabled={busy} onChange={(samples) => useAsk.setState({ samples })}>{t("ask-samples")}</Checkbox>
          <p className="os-hint">{t("ask-samples-hint")}</p>
          <label className="os-label">{t("ask-rounds")}
            <select className="os-input" value={s.rounds} onChange={(e) => useAsk.setState({ rounds: Number(e.target.value) })}>
              {[0, 1, 2].map((n) => <option key={n} value={n}>{n}</option>)}
            </select></label>
          <NumberField label={t("ask-timeout")} value={s.timeoutSecs} min={1} max={120} onChange={(timeoutSecs) => useAsk.setState({ timeoutSecs })} />
          <NumberField label={t("ask-row-limit")} value={s.rowLimit} min={100} max={1_000_000} onChange={(rowLimit) => useAsk.setState({ rowLimit })} />
        </div>
      </details>
      <Button type="submit" variant="primary" isDisabled={busy || !s.question.trim()}>{t(s.busy === "ask" ? "ask-asking" : "ask-send")}</Button>
    </form>
    {s.confirmCost && <div role="alert">
      <p>{s.confirmCost.cost === null ? t("ask-cost-unpriced") : t("ask-cost", { cost: money(s.confirmCost.cost) })}</p>
      <Button variant="secondary" onPress={() => void askQuestion({ correct: s.confirmCost!.correct, confirmed: true }).then(reload)}>{t("ask-cost-send")}</Button>
    </div>}
    {s.error && <div role="alert"><p className="os-error">{s.error}</p>
      {s.error === t("ask-err-no-provider") && <Button variant="secondary" onPress={() => void openSettingsWindow("ai")}>{t("semantic-open-accounts")}</Button>}</div>}
    {note && <p role="status" className="os-hint">{note}</p>}

    <SqlEditor label={t("ask-sql")} value={s.sql} onChange={(sql) => useAsk.setState({ sql })} views={schema?.views ?? {}} onRun={execute} />
    <div className="os-ask-actions">
      <Button variant="primary" isDisabled={busy || !s.sql.trim()} onPress={execute}>{t(s.busy === "run" ? "ask-running" : "ask-run")}</Button>
      {s.answer && <span className="os-hint">{s.answer.cached ? t("ask-cached") : t("ask-cost-paid", { cost: money(s.answer.costMicroUsd), model: s.answer.model })}</span>}
    </div>
    {s.queryError && <p className="os-error" role="alert">{s.queryError.message}</p>}
    {s.steps.length > 1 && <details open className="os-ask-steps"><summary>{t("ask-steps")}</summary>
      <ol>{s.steps.map((step, i) => <li key={i}><pre>{step.sql}</pre>{step.error && <p className="os-error">{step.error.message}</p>}</li>)}</ol>
    </details>}
    {explained && <section aria-label={t("ask-explanation")} className="os-ask-explanation">
      <p>{explained.explanation}</p>
      {explained.assumptions.length > 0 && <><strong>{t("ask-assumptions")}</strong><ul>{explained.assumptions.map((a, i) => <li key={i}>{a}</li>)}</ul></>}
    </section>}

    {filter && <Button variant="secondary" onPress={clearFilterView}>{t("ask-filter-clear")}</Button>}
    {s.result && <>
      <p role="status" className="os-hint">{t("ask-rows", { count: s.result.total })}{s.result.notice && <> · {s.result.notice}</>}</p>
      <ResultTable key={s.result.resultId} result={s.result} onError={fail} />
      <div className="os-ask-actions">
        {s.result.hasAddress && s.result.total > 0 && <>
          <Button variant="secondary" isDisabled={busy} onPress={showFilter}>{t("ask-filter")}</Button>
          <Button variant="secondary" isDisabled={busy} onPress={saveSegment}>{t("ask-segment")}</Button></>}
        <Button variant="secondary" isDisabled={busy} onPress={() => openExport({ kind: "sidebar", which: "askCrawl", name: s.name })}>{t("sidebar-export")}</Button>
      </div>
    </>}

    <div className="os-ask-save">
      <label className="os-label">{t("ask-name")}
        <input className="os-input" maxLength={200} value={saveName} onChange={(e) => setSaveName(e.target.value)} /></label>
      <label className="os-label">{t("ask-save-target")}
        <select className="os-input" value={target} aria-describedby={noProfiles ? "ask-no-profile" : undefined} onChange={(e) => setTarget(e.target.value)}>
          <option value="">{t("ask-save-crawl")}</option>
          {noProfiles && <option value="none" disabled>{t("ask-save-any-profile")}</option>}
          {queries.profiles.map((name) => <option key={name} value={name}>{t("ask-save-profile", { name })}</option>)}
        </select></label>
      <Button variant="secondary" isDisabled={busy || !saveName.trim() || !s.sql.trim()} onPress={save}>{t("ask-save")}</Button>
    </div>
    {noProfiles && <p id="ask-no-profile" className="os-hint">{t("ask-save-no-profile")}</p>}
    {listed(t("ask-saved-queries"), queries.saved, t("ask-saved-empty"))}
    {queries.inProfiles.length > 0 && <details className="os-ask-list">
      <summary>{t("ask-profile-queries")}</summary>
      <ul>{queries.inProfiles.map((q) => entry(JSON.stringify([q.profile, q.name]), q.name, q,
        () => remove(askApi.removeFromProfile(q.profile, q.name)), t("ask-save-profile", { name: q.profile })))}</ul>
    </details>}
    {listed(t("ask-history"), queries.history, t("ask-history-empty"))}
    <details><summary>{t("ask-schema")}</summary>
      <p className="os-hint">{t("ask-schema-hint")}</p>
      <pre className="os-ask-schema" tabIndex={0}>{schema?.text ?? ""}</pre></details>
  </div>;
}
