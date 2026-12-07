// Bereich „KI-Suche“ (M4-S02): Report „AI Crawler Access“ mit Auswahl der Tokens (08 AI-121) und Bereich „llms.txt“ mit
// Detailansicht der Befunde (AI-123). Beide Prüfungen laufen über `ai.searchRun`; der gespeicherte Stand wird beim Öffnen
// gelesen. Leerzustände nach UI-016; alles nur mit Schalter „KI (Vorschau)“ (die Einbindung prüft den Schalter).
// M4-S02b (08 AI-121, Nachtrag 29.11.2026, K4-80): Die Crawl-Analyse wertet den Zugriff im Teilschritt „AI Search“ aus;
// nach ihrem Ende liest der Bereich den gespeicherten Stand neu. Die llms.txt prüft in 1.1 nur die Schaltfläche.
import { useCallback, useEffect, useMemo, useState } from "react";
import { useT, type TFn } from "../../../i18n";
import { useSession } from "../../../state/session";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import {
  DEFAULT_SIZE_WARNING_MB,
  errorOf,
  loadResults,
  runSearch,
  type AccessRow,
  type CatalogEntry,
  type Category,
  type LlmsFile,
  type SearchResults,
} from "./api";
import "./search.css";

const CATEGORIES: Category[] = ["search", "user-fetch", "training", "control-token"];
const MB = 1024 * 1024;

const ACCESS_KEYS: Record<AccessRow["access"], string> = {
  Allowed: "ai-search-access-allowed",
  "Partially Blocked": "ai-search-access-partially-blocked",
  Blocked: "ai-search-access-blocked",
  "No robots.txt": "ai-search-access-no-robots",
  "robots.txt Error": "ai-search-access-robots-error",
};

const STATE_KEYS: Record<LlmsFile["state"], string> = {
  checked: "ai-search-llms-state-checked",
  missing: "ai-search-llms-state-missing",
  no_response: "ai-search-llms-state-no-response",
  blocked_by_robots: "ai-search-llms-state-blocked",
};

/** Meldung zu einer Ablehnung des Kerns. */
export function searchMessage(t: TFn, e: unknown): string {
  const err = errorOf(e);
  switch (err.messageKey) {
    case "err-ai-search-crawl-running":
      return t("ai-search-crawl-running");
    case "err-crawl-readonly":
      return t("ai-search-read-only");
    case "err-ai-preview-off":
      return t("ai-search-preview-off");
    default:
      return t("ai-search-failed", { detail: err.detail ?? err.messageKey });
  }
}

function yesNo(t: TFn, v: boolean | null): string {
  if (v === null) return "";
  return t(v ? "ai-search-yes" : "ai-search-no");
}

function noteText(t: TFn, row: AccessRow): string {
  if (row.noteKind === "control-token") return t("ai-search-note-control-token");
  if (row.noteKind === "robots-not-fetched") return t("ai-search-note-robots-not-fetched");
  return row.note;
}

function TokenSelection({ catalog, selected, onChange }: { catalog: CatalogEntry[]; selected: Set<string>; onChange: (next: Set<string>) => void }) {
  const t = useT();
  const toggle = (token: string, on: boolean) => {
    const next = new Set(selected);
    if (on) next.add(token);
    else next.delete(token);
    onChange(next);
  };
  return <fieldset className="os-ai-search-tokens">
    <legend>{t("ai-search-tokens-legend")}</legend>
    {CATEGORIES.map((cat) => {
      const entries = catalog.filter((e) => e.category === cat);
      if (!entries.length) return null;
      return <div key={cat} className="os-ai-search-token-group" role="group" aria-label={t(`ai-search-category-${cat}`)}>
        <span className="os-ai-search-token-group-title">{t(`ai-search-category-${cat}`)}</span>
        {entries.map((e) => <label key={e.token} className="os-ai-search-token">
          <input type="checkbox" checked={selected.has(e.token)} onChange={(ev) => toggle(e.token, ev.target.checked)} />
          <span>{e.token}</span>
          {e.deprecated && <span className="os-hint">{t("ai-search-token-deprecated")}</span>}
        </label>)}
      </div>;
    })}
  </fieldset>;
}

function AccessTable({ rows }: { rows: AccessRow[] }) {
  const t = useT();
  return <div className="os-ai-search-scroll" role="region" aria-label={t("ai-search-access-title")} tabIndex={0}>
    <table className="os-ai-search-table" aria-label={t("ai-search-access-title")}>
      <thead><tr>
        {["host", "token", "operator", "category", "matched-group", "homepage-allowed", "blocked-urls", "blocked-pct", "access", "matched-rule", "note"].map((k) => <th key={k} scope="col">{t(`ai-search-col-${k}`)}</th>)}
      </tr></thead>
      <tbody>
        {rows.map((r) => <tr key={`${r.host} ${r.token}`} data-access={r.access}>
          <td>{r.host}</td>
          <td>{r.token}</td>
          <td>{r.operator}</td>
          <td>{t(`ai-search-category-${r.category}`)}</td>
          <td>{r.matchedGroup === "none" ? t("ai-search-group-none") : r.matchedGroup}</td>
          <td>{yesNo(t, r.homepageAllowed)}</td>
          <td className="os-ai-search-num">{r.blockedUrls}</td>
          <td className="os-ai-search-num">{r.blockedPct}</td>
          <td>{t(ACCESS_KEYS[r.access])}</td>
          <td>{r.matchedRuleLine ? t("ai-search-rule-line", { line: r.matchedRuleLine, rule: r.matchedRule }) : ""}</td>
          <td>{noteText(t, r)}</td>
        </tr>)}
      </tbody>
    </table>
  </div>;
}

function LlmsDetail({ file }: { file: LlmsFile }) {
  const t = useT();
  return <section className="os-ai-search-detail" aria-label={t("ai-search-llms-detail", { file: file.file, host: file.host })}>
    <h4>{t("ai-search-llms-detail", { file: file.file, host: file.host })}</h4>
    <p className="os-ai-search-address">{file.url}</p>
    {file.findings.length === 0
      ? <p>{t("ai-search-llms-no-findings")}</p>
      : <ul className="os-ai-search-findings">
        {file.findings.map((f, i) => <li key={i} data-code={f.code}>
          {t("ai-search-finding", { line: f.line, code: f.code, severity: t(`ai-search-severity-${f.severity}`) })}
          {f.detail ? <span className="os-hint"> {f.detail}</span> : null}
        </li>)}
      </ul>}
    {file.linkChecks.length > 0 && <table className="os-ai-search-table" aria-label={t("ai-search-links-title")}>
      <thead><tr>{["line", "title", "url", "source", "status", "indexable"].map((k) => <th key={k} scope="col">{t(`ai-search-link-col-${k}`)}</th>)}</tr></thead>
      <tbody>{file.linkChecks.map((l, i) => <tr key={i}>
        <td className="os-ai-search-num">{l.line}</td>
        <td>{l.title}</td>
        <td>{l.url || l.href}</td>
        <td>{t(`ai-search-link-source-${l.source.replace(/_/g, "-")}`)}</td>
        <td className="os-ai-search-num">{l.statusCode ?? ""}</td>
        <td>{yesNo(t, l.indexable)}</td>
      </tr>)}</tbody>
    </table>}
  </section>;
}

function LlmsTable({ files, onDetail, open }: { files: LlmsFile[]; onDetail: (i: number) => void; open: number | null }) {
  const t = useT();
  const cols = ["host", "file", "status-code", "content-type", "size", "encoding", "valid", "errors", "warnings", "sections", "links", "broken-links", "non-indexable-links", "external-links"];
  return <div className="os-ai-search-scroll" role="region" aria-label={t("ai-search-llms-title")} tabIndex={0}>
    <table className="os-ai-search-table" aria-label={t("ai-search-llms-title")}>
      <thead><tr>{cols.map((k) => <th key={k} scope="col">{t(`ai-search-llms-col-${k}`)}</th>)}<th scope="col">{t("ai-search-llms-col-details")}</th></tr></thead>
      <tbody>{files.map((f, i) => {
        const checked = f.state === "checked";
        const n = (v: number) => (checked ? String(v) : "");
        return <tr key={`${f.host} ${f.file}`} data-state={f.state}>
          <td>{f.host}</td>
          <td>{f.file}</td>
          <td className="os-ai-search-num">{f.state === "checked" || f.statusCode ? (f.statusCode ?? "") : t(STATE_KEYS[f.state])}</td>
          <td>{f.contentType}</td>
          <td className="os-ai-search-num">{f.size ?? ""}</td>
          <td>{f.encoding}</td>
          <td>{checked ? yesNo(t, f.valid) : t(STATE_KEYS[f.state])}</td>
          <td className="os-ai-search-num">{n(f.errors)}</td>
          <td className="os-ai-search-num">{n(f.warnings)}</td>
          <td className="os-ai-search-num">{n(f.sections)}</td>
          <td className="os-ai-search-num">{n(f.links)}</td>
          <td className="os-ai-search-num">{n(f.brokenLinks)}</td>
          <td className="os-ai-search-num">{n(f.nonIndexableLinks)}</td>
          <td className="os-ai-search-num">{n(f.externalLinks)}</td>
          <td>{checked && <button type="button" className="os-btn" aria-expanded={open === i} onClick={() => onDetail(i)}>{t("ai-search-llms-show", { file: f.file, host: f.host })}</button>}</td>
        </tr>;
      })}</tbody>
    </table>
  </div>;
}

/** Inhalt des Bereichs: gespeicherter Stand beim Öffnen, Prüfungen über `ai.searchRun`. */
export function AiSearchPanel() {
  const t = useT();
  const [results, setResults] = useState<SearchResults | null>(null);
  const [noCrawl, setNoCrawl] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [running, setRunning] = useState<"robots" | "llms" | null>(null);
  const [selected, setSelected] = useState<Set<string> | null>(null);
  const [crawlLinks, setCrawlLinks] = useState(true);
  const [sizeMb, setSizeMb] = useState(DEFAULT_SIZE_WARNING_MB);
  const [detail, setDetail] = useState<number | null>(null);
  // Ende einer Crawl-Analyse: gespeicherten Stand neu lesen (Auswertung aus dem Teilschritt „AI Search“).
  const analysisResult = useSession((s) => s.analysisResult);

  const apply = useCallback((r: SearchResults) => {
    setResults(r);
    setNoCrawl(false);
    setSelected((prev) => {
      if (prev) return prev;
      const stored = r.access && !r.access.defaultSelection ? new Set(r.access.tokens) : null;
      return stored ?? new Set(r.catalog.filter((e) => e.defaultSelected).map((e) => e.token));
    });
    if (r.llms) {
      setCrawlLinks(r.llms.options.crawlLinks);
      setSizeMb(Math.round(r.llms.options.sizeWarningBytes / MB));
    }
  }, []);

  useEffect(() => {
    let alive = true;
    loadResults().then((r) => alive && apply(r)).catch((e) => {
      if (!alive) return;
      if (errorOf(e).code === "NoCrawl") setNoCrawl(true);
      else setMessage(searchMessage(t, e));
    });
    return () => {
      alive = false;
    };
  }, [apply, t, analysisResult]);

  const catalog = results?.catalog ?? [];
  const defaults = useMemo(() => new Set(catalog.filter((e) => e.defaultSelected).map((e) => e.token)), [catalog]);
  const chosen = selected ?? defaults;
  const isDefault = chosen.size === defaults.size && [...chosen].every((x) => defaults.has(x));

  const run = async (task: "robots" | "llms") => {
    setRunning(task);
    setMessage(null);
    try {
      const args = task === "robots"
        ? { tasks: ["robots"], tokens: isDefault ? null : catalog.map((e) => e.token).filter((x) => chosen.has(x)) }
        : { tasks: ["llms"], llms: { crawlLinks, sizeWarningBytes: Math.max(1, sizeMb) * MB } };
      apply(await runSearch(args));
      setDetail(null);
    } catch (e) {
      setMessage(searchMessage(t, e));
    } finally {
      setRunning(null);
    }
  };

  // UI-016: Ohne Crawl erklärt der Leerzustand der Tabelle den leeren Tab (`NO_DATA_YET`); der Bereich zeigt nur einen
  // Hinweis, keinen zweiten Leerzustand (M4-S02b, Nacharbeit 2). Fachliche Leerzustände nur mit geöffnetem Crawl.
  if (noCrawl) {
    return <div className="os-ai-search" data-ai-area="search">
      <p className="os-hint">{t("ai-search-no-crawl")}</p>
    </div>;
  }

  const files = results?.llms?.files ?? [];
  return <div className="os-ai-search" data-ai-area="search">
    {message && <p role="alert" className="os-ai-search-message">{message}</p>}
    <section aria-labelledby="os-ai-search-access-h">
      <h3 id="os-ai-search-access-h">{t("ai-search-access-title")}</h3>
      <p className="os-hint">{t("ai-search-access-hint")}</p>
      {results && <TokenSelection catalog={catalog} selected={chosen} onChange={setSelected} />}
      <div className="os-ai-search-actions">
        <button type="button" className="os-btn" disabled={!results || running !== null || isDefault} onClick={() => setSelected(new Set(defaults))}>{t("ai-search-tokens-default")}</button>
        <button type="button" className="os-btn os-btn-primary" disabled={!results || running !== null || chosen.size === 0} onClick={() => void run("robots")}>
          {running === "robots" ? t("ai-search-running") : t("ai-search-access-run")}
        </button>
      </div>
      {results?.access
        ? <><p className="os-hint">{t("ai-search-evaluated-at", { at: results.access.evaluatedAt })}</p><AccessTable rows={results.access.rows} /></>
        : <EmptyState state={{ code: "NO_DATA_YET" }}><p className="os-hint">{t("ai-search-access-empty")}</p></EmptyState>}
    </section>
    <section aria-labelledby="os-ai-search-llms-h">
      <h3 id="os-ai-search-llms-h">{t("ai-search-llms-title")}</h3>
      <p className="os-hint">{t("ai-search-llms-hint")}</p>
      <div className="os-ai-search-options">
        <label><input type="checkbox" checked={crawlLinks} onChange={(e) => setCrawlLinks(e.target.checked)} /> {t("ai-search-llms-crawl-links")}</label>
        <label>{t("ai-search-llms-size-warning")} <input type="number" min={1} step={1} value={sizeMb} onChange={(e) => setSizeMb(Number(e.target.value) || DEFAULT_SIZE_WARNING_MB)} /></label>
        <button type="button" className="os-btn os-btn-primary" disabled={!results || running !== null} onClick={() => void run("llms")}>
          {running === "llms" ? t("ai-search-running") : t("ai-search-llms-run")}
        </button>
      </div>
      {results?.llms
        ? <>
          <p className="os-hint">{t("ai-search-checked-at", { at: results.llms.checkedAt })}</p>
          {files.length ? <LlmsTable files={files} open={detail} onDetail={(i) => setDetail(detail === i ? null : i)} /> : <p>{t("ai-search-llms-no-hosts")}</p>}
          {detail !== null && files[detail] && <LlmsDetail file={files[detail]} />}
        </>
        : <EmptyState state={{ code: "NO_DATA_YET" }}><p className="os-hint">{t("ai-search-llms-empty")}</p></EmptyState>}
    </section>
  </div>;
}
