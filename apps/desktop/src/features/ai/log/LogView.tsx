// Ansicht „KI-Protokoll“ (M4-U02; 08 AI-014 „Eingaben/Konfiguration“ und Nachtrag 28.11.2026): Tabelle mit den Spalten des
// Protokolls (`os_store::ai::requests::COLUMNS`), Filter nach Aufgabe, Modell, Status und Zeitraum, Summenzeile je Aufgabe und
// Modell (nur hier, nicht in der Exportdatei), Export über den vorhandenen Export `AI:Request Log`. Dazu die Cache-Oberfläche
// aus 08 AI-015 (Nachtrag 28.11.2026): Statistik (Treffer, Einträge, Größe), „KI-Cache aus anderer Crawl-Datei übernehmen…“
// und „Cache für Aufgabe/Frage leeren“ – gesperrt bei fremdem Writer und unterbrochenem Crawl mit dem Hinweis aus 08 AI-020.
// Alle Zahlen kommen aus dem Kern (`ai.costLog`); die Oberfläche rechnet nichts nach.
import "../settings/ai.css";
import "./log.css";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useFormat, useT, type TFn } from "../../../i18n";
import { client } from "../../../ipc/client";
import { describeError, toCmdError, type CmdError } from "../../../ipc/errors";
import { useSession } from "../../../state/session";
import { Button, Select, TextField } from "../../../ui/primitives";
import { openExport } from "../../export";
import { lockHint, useAiCrawlLock } from "../cost/lock";
import {
  NO_FILTER,
  OLLAMA_CLOUD,
  REQUEST_LOG_EXPORT,
  SUM_COLUMNS,
  isMoneyColumn,
  logApi,
  usd6,
  type LogFilter,
  type LogTotals,
  type LogView as View,
} from "./api";

/** Dateiauswahl der App; `null` = keine native Auswahl (Browser/Bridge), dann Pfadfeld. */
export interface LogDesktop {
  chooseCrawlFile(title: string): Promise<string | null> | null;
}

export const nativeLogDesktop: LogDesktop = {
  chooseCrawlFile(title) {
    if (client.transportName !== "tauri") return null;
    return client.invoke<string | null>("dialog.open", {
      options: { title, multiple: false, directory: false, filters: [{ name: "OpenSpider", extensions: ["ospider"] }] },
    });
  },
};

/** Fehlertext einer Aktion der Ansicht in der UI-Sprache. */
export function logErrorText(t: TFn, e: CmdError): string {
  const a = e.args as Record<string, unknown>;
  switch (e.messageKey) {
    case "err-ai-log-date": return t("ai-log-err-date", { value: String(a.value ?? "") });
    case "err-ai-log-range": return t("ai-log-err-range");
    case "err-ai-cache-same-file": return t("ai-log-err-same-file");
    case "err-ai-cache-path": return t("ai-log-err-path");
    case "err-not-a-crawl-file": return t("ai-log-err-not-crawl", { path: String(a.path ?? "") });
    case "err-crawl-newer-version": return t("ai-log-err-newer", { found: String(a.found ?? ""), supported: String(a.supported ?? "") });
    case "err-file-not-found": return t("ai-log-err-missing", { path: String(a.path ?? "") });
    case "err-ai-preview-off": return t("ai-log-err-preview-off");
    case "err-ai-run-foreign": return t("ai-run-foreign", { kind: String(a.kind ?? ""), pid: String(a.pid ?? "") });
    case "err-ai-run-interrupted": return t("ai-run-interrupted");
    case "err-no-crawl": return t("ai-log-no-crawl");
    default: {
      const text = describeError(t, e).text;
      return text && text !== e.messageKey ? text : t("ai-log-err-other", { code: e.code });
    }
  }
}

/** Dezimaltrenner der UI-Sprache (UI-121). */
function decimalSep(fmt: ReturnType<typeof useFormat>): string {
  return fmt.decimal(1.5, 1).includes(",") ? "," : ".";
}

/** Zelle einer Protokollzeile: Beträge mit dem Dezimaltrenner der UI-Sprache, sonst wie in der Exportdatei. */
function rowCell(column: string, text: string, sep: string): string {
  return isMoneyColumn(column) && sep !== "." ? text.replace(".", sep) : text;
}

/** Zelle einer Summenzeile: Tokens als ganze Zahl ohne Gruppierung, Beträge mit sechs Nachkommastellen. */
function sumCell(column: string, t: LogTotals, sep: string): string {
  const get = SUM_COLUMNS[column];
  if (!get) return "";
  const v = get(t);
  return isMoneyColumn(column) ? usd6(v, sep) : String(v);
}

function SumRow({ columns, totals, label, sep, kind }: { columns: string[]; totals: LogTotals; label: string; sep: string; kind: "group" | "total" }) {
  const t = useT();
  return (
    <tr data-ai-log-sum={kind} data-task={totals.task} data-model={totals.model}>
      {columns.map((c, i) => {
        if (i === 0) return <th key={c} scope="row" data-col={c}>{label}</th>;
        const unknown = c === "Cost (USD)" && (totals.priceUnknown ?? 0) > 0;
        if (unknown && totals.provider === OLLAMA_CLOUD) return <td key={c} data-col={c}>{t("ai-log-cost-unknown")}</td>;
        const text = c === "Provider" ? (totals.provider ?? "") : c === "Task" ? totals.task : c === "Model" ? totals.model : sumCell(c, totals, sep);
        return <td key={c} data-col={c}>{unknown ? t("ai-cost-plus-unknown", { amount: text }) : text}</td>;
      })}
    </tr>
  );
}

function LogTable({ view, sep }: { view: View; sep: string }) {
  const t = useT();
  if (view.rows.length === 0) return <p className="os-hint" data-ai-log-empty>{t("ai-log-empty")}</p>;
  const provider = view.columns.indexOf("Provider");
  return (
    <div className="os-ai-scroll os-ai-log-scroll" role="region" aria-label={t("ai-log-table")} tabIndex={0}>
      <table className="os-ai-table os-ai-log-table" data-ai-log-table>
        <thead>
          <tr>{view.columns.map((c) => <th key={c} scope="col">{c}</th>)}</tr>
        </thead>
        <tbody>
          {view.rows.map((row, r) => (
            <tr key={r} data-ai-log-row={r}>
              {row.map((cell, i) => <td key={view.columns[i]} data-col={view.columns[i]}>{view.columns[i] === "Cost (USD)" && cell === "" && row[provider] === OLLAMA_CLOUD ? t("ai-log-cost-unknown") : rowCell(view.columns[i] ?? "", cell, sep)}</td>)}
            </tr>
          ))}
        </tbody>
        <tfoot>
          {view.totals.map((g) => (
            <SumRow key={`${g.task}|${g.model}|${g.provider ?? ""}`} columns={view.columns} totals={g} sep={sep} kind="group" label={t("ai-log-sum", { requests: g.requests })} />
          ))}
          <SumRow columns={view.columns} totals={view.total} sep={sep} kind="total" label={t("ai-log-total", { requests: view.total.requests })} />
        </tfoot>
      </table>
    </div>
  );
}

/**
 * Rahmen eines Datumsfelds: meldet das Verlassen des Felds. `blur` steigt nicht auf; deshalb ein nativer Listener in der
 * Capture-Phase am Rahmen – er hört das `blur` des Eingabefelds selbst (Browser und Testumgebung), genau einmal je Verlassen.
 */
function OnLeave({ onLeave, children }: { onLeave: () => void; children: ReactNode }) {
  const ref = useRef<HTMLSpanElement>(null);
  const latest = useRef(onLeave);
  latest.current = onLeave;
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const handler = (e: Event) => {
      if (e.target instanceof HTMLInputElement) latest.current();
    };
    el.addEventListener("blur", handler, true);
    return () => el.removeEventListener("blur", handler, true);
  }, []);
  return <span ref={ref}>{children}</span>;
}

function Filters({ view, filter, onChange, dateError }: { view: View | null; filter: LogFilter; onChange(f: LogFilter): void; dateError: { field: string; text: string } | null }) {
  const t = useT();
  // Eintrag „Alle“ mit eigener Kennung (die Auswahlliste braucht einen nicht leeren Schlüssel).
  const ALL = "*";
  const all = { value: ALL, label: t("ai-log-filter-all") };
  const opts = (values: string[] | undefined) => [all, ...(values ?? []).map((v) => ({ value: v, label: v }))];
  const set = (k: keyof LogFilter) => (v: string) => onChange({ ...filter, [k]: v === ALL ? "" : v });
  const pick = (v: string) => (v === "" ? ALL : v);
  // Zeitraum: Entwurf je Feld; an den Kern geht er leer, als vollständiger Tag bzw. Zeitpunkt oder beim Verlassen des Felds –
  // nicht bei jedem Tastendruck (sonst meldete der Kern Zwischenstände als ungültig).
  const [draft, setDraft] = useState({ from: filter.from, to: filter.to });
  useEffect(() => setDraft({ from: filter.from, to: filter.to }), [filter.from, filter.to]);
  const edit = (k: "from" | "to") => (v: string) => {
    setDraft((d) => ({ ...d, [k]: v }));
    // Sofort nur bei leerem Feld, vollständigem Tag oder vollständigem Zeitpunkt (endet auf `Z` bzw. Offset), sonst beim Verlassen.
    const x = v.trim();
    if (x === "" || /^\d{4}-\d{2}-\d{2}$/.test(x) || /T.*(Z|[+-]\d{2}:\d{2})$/.test(x)) onChange({ ...filter, [k]: v });
  };
  const commit = (k: "from" | "to") => () => {
    if (draft[k] !== filter[k]) onChange({ ...filter, [k]: draft[k] });
  };
  return (
    <fieldset className="os-ai-log-filters" data-ai-log-filters>
      <legend>{t("ai-log-filters")}</legend>
      <Select label={t("ai-log-filter-task")} value={pick(filter.task)} onChange={set("task")} options={opts(view?.options.tasks)} anchor="ai-log-task" />
      <Select label={t("ai-log-filter-model")} value={pick(filter.model)} onChange={set("model")} options={opts(view?.options.models)} anchor="ai-log-model" />
      <Select label={t("ai-log-filter-status")} value={pick(filter.status)} onChange={set("status")} options={opts(view?.options.statuses)} anchor="ai-log-status" />
      <OnLeave onLeave={commit("from")}><TextField label={t("ai-log-filter-from")} value={draft.from} onChange={edit("from")} placeholder={view?.options.first?.slice(0, 10) ?? "2026-01-01"}
        description={t("ai-log-filter-date-hint")} error={dateError?.field === "from" ? dateError.text : null} anchor="ai-log-from" /></OnLeave>
      <OnLeave onLeave={commit("to")}><TextField label={t("ai-log-filter-to")} value={draft.to} onChange={edit("to")} placeholder={view?.options.last?.slice(0, 10) ?? "2026-12-31"}
        description={t("ai-log-filter-date-hint")} error={dateError?.field === "to" ? dateError.text : null} anchor="ai-log-to" /></OnLeave>
      <Button onPress={() => onChange(NO_FILTER)} isDisabled={Object.values(filter).every((v) => v === "")}>{t("ai-log-filter-reset")}</Button>
    </fieldset>
  );
}

function CacheSection({ view, onChanged, desktop }: { view: View; onChanged(): void; desktop: LogDesktop }) {
  const t = useT();
  const fmt = useFormat();
  const lock = useAiCrawlLock();
  const defs = view.cache.definitions;
  const [definition, setDefinition] = useState(defs[0]?.id ?? "");
  const [confirming, setConfirming] = useState(false);
  const [path, setPath] = useState("");
  const [askPath, setAskPath] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  useEffect(() => {
    if (!defs.some((d) => d.id === definition)) setDefinition(defs[0]?.id ?? "");
  }, [defs, definition]);
  const blocked = lock ? lockHint(t, lock) : !view.writable ? t("ai-log-readonly") : null;
  const run = async (action: () => Promise<string>) => {
    setBusy(true);
    setMessage(null);
    try {
      setMessage({ kind: "ok", text: await action() });
      onChanged();
    } catch (e) {
      setMessage({ kind: "error", text: logErrorText(t, toCmdError(e)) });
    } finally {
      setBusy(false);
    }
  };
  const importFrom = (p: string) => run(async () => {
    const r = await logApi.importCache(p);
    setAskPath(false);
    setPath("");
    return t("ai-log-cache-imported", { imported: r.imported, kept: r.keptExisting });
  });
  const startImport = async () => {
    const chosen = desktop.chooseCrawlFile(t("ai-log-cache-import-title"));
    if (chosen === null) {
      setAskPath(true);
      return;
    }
    const p = await chosen;
    if (p) await importFrom(p);
  };
  const selected = defs.find((d) => d.id === definition);
  return (
    <section className="os-ai-log-cache" aria-labelledby="ai-log-cache-heading" data-ai-log-cache>
      <h4 id="ai-log-cache-heading" className="os-settings-heading">{t("ai-log-cache")}</h4>
      <dl className="os-ai-estimate-summary" data-ai-log-cache-stats>
        <dt>{t("ai-log-cache-hits")}</dt>
        <dd data-stat="hits">{view.cache.hits}</dd>
        <dt>{t("ai-log-cache-entries")}</dt>
        <dd data-stat="entries">{view.cache.entries} ({t("ai-log-cache-refusals", { count: view.cache.refusals })})</dd>
        <dt>{t("ai-log-cache-size")}</dt>
        <dd data-stat="size">{fmt.bytes(view.cache.sizeBytes)}</dd>
      </dl>
      {blocked && <p className="os-hint" role="note" data-ai-log-lock={lock?.reason ?? "readonly"}>{blocked}</p>}
      <div className="os-ai-log-actions">
        {defs.length === 0 ? (
          <p className="os-hint" data-ai-log-cache-none>{t("ai-log-cache-none")}</p>
        ) : (
          <>
            <Select label={t("ai-log-cache-definition")} value={definition} onChange={(v) => { setDefinition(v); setConfirming(false); }}
              options={defs.map((d) => ({ value: d.id, label: t("ai-log-cache-definition-option", { id: d.id, entries: d.entries }) }))}
              isDisabled={busy || !!blocked} anchor="ai-log-cache-definition" />
            <Button variant="danger" isDisabled={busy || !!blocked || !selected} onPress={() => setConfirming(true)} data-ai-log-clear>{t("ai-log-cache-clear")}</Button>
          </>
        )}
        <Button isDisabled={busy || !!blocked} onPress={() => void startImport()} data-ai-log-import>{t("ai-log-cache-import")}</Button>
      </div>
      {confirming && selected && !blocked && (
        <div className="os-ai-log-confirm" role="group" aria-label={t("ai-log-cache-clear")} data-ai-log-clear-confirm>
          <p>{t("ai-log-cache-clear-confirm", { entries: selected.entries, id: selected.id })}</p>
          <Button variant="danger" isDisabled={busy} onPress={() => { setConfirming(false); void run(async () => t("ai-log-cache-cleared", { removed: (await logApi.clearCache(selected.id)).removed })); }}>{t("ai-log-cache-clear-ok")}</Button>
          <Button isDisabled={busy} onPress={() => setConfirming(false)}>{t("ai-log-cache-clear-cancel")}</Button>
        </div>
      )}
      {askPath && !blocked && (
        <div className="os-ai-log-confirm" data-ai-log-import-path>
          <TextField label={t("ai-log-cache-import-path")} value={path} onChange={setPath} anchor="ai-log-import-path" />
          <Button isDisabled={busy} onPress={() => void importFrom(path)}>{t("ai-log-cache-import-start")}</Button>
          <Button isDisabled={busy} onPress={() => setAskPath(false)}>{t("ai-log-cache-clear-cancel")}</Button>
        </div>
      )}
      {message && <p className={message.kind === "error" ? "os-error" : "os-hint"} role={message.kind === "error" ? "alert" : "status"} data-ai-log-message={message.kind}>{message.text}</p>}
    </section>
  );
}

/** Inhalt der Ansicht (ohne Rahmen; der Host legt ihn in einen Dialog). */
export function LogBody({ desktop = nativeLogDesktop }: { desktop?: LogDesktop }) {
  const t = useT();
  const fmt = useFormat();
  const crawlId = useSession((s) => s.crawl?.crawlId ?? null);
  const [filter, setFilter] = useState<LogFilter>(NO_FILTER);
  const [view, setView] = useState<View | null>(null);
  const [error, setError] = useState<CmdError | null>(null);
  const [loading, setLoading] = useState(true);
  const [tick, setTick] = useState(0);
  const seq = useRef(0);
  const reload = useCallback(() => setTick((n) => n + 1), []);
  useEffect(() => {
    const mine = ++seq.current;
    const abort = new AbortController();
    setLoading(true);
    logApi
      .view(filter, abort.signal)
      .then((v) => {
        if (mine !== seq.current) return;
        setView(v);
        setError(null);
      })
      .catch((e) => {
        if (mine !== seq.current) return;
        const err = toCmdError(e);
        if (err.code === "Cancelled" || err.code === "Stale") return;
        setError(err);
        if (err.code !== "InvalidInput") setView(null);
      })
      .finally(() => {
        if (mine === seq.current) setLoading(false);
      });
    return () => abort.abort();
  }, [filter, crawlId, tick]);
  const sep = decimalSep(fmt);
  // Feldfehler des Zeitraums am Feld, mit der Eingabe des Nutzers (der Kern sieht den Tag schon als Zeitpunkt in Ortszeit).
  const dateError =
    error?.messageKey === "err-ai-log-date" || error?.messageKey === "err-ai-log-range"
      ? {
          field: error.field ?? "",
          text: error.messageKey === "err-ai-log-range" ? t("ai-log-err-range") : t("ai-log-err-date", { value: filter[error.field === "to" ? "to" : "from"] }),
        }
      : null;
  if (error?.code === "NoCrawl") return <p className="os-hint" data-ai-log-no-crawl>{t("ai-log-no-crawl")}</p>;
  return (
    <div className="os-ai-log" data-ai-log aria-busy={loading}>
      <Filters view={view} filter={filter} onChange={setFilter} dateError={dateError} />
      <div className="os-ai-log-toolbar">
        <Button onPress={reload} isDisabled={loading}>{t("ai-log-refresh")}</Button>
        <Button onPress={() => openExport({ kind: "bulk", name: REQUEST_LOG_EXPORT })} data-ai-log-export>{t("ai-log-export")}</Button>
        <span className="os-hint" data-ai-log-export-hint>{t("ai-log-export-hint")}</span>
      </div>
      {error && !dateError && <p className="os-error" role="alert" data-ai-log-error>{logErrorText(t, error)}</p>}
      {!view && loading && <p className="os-hint">{t("ai-log-loading")}</p>}
      {view && (
        <>
          {view.rowCount > view.rows.length && (
            <p className="os-hint" data-ai-log-truncated>{t("ai-log-truncated", { shown: view.rows.length, count: view.rowCount })}</p>
          )}
          <LogTable view={view} sep={sep} />
          <CacheSection view={view} onChanged={reload} desktop={desktop} />
        </>
      )}
    </div>
  );
}
