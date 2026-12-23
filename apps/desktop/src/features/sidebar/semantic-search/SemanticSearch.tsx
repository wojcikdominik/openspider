import { useId, useState, type FormEvent } from "react";
import { useLanguageStore, useT } from "../../../i18n";
import { toCmdError } from "../../../ipc/errors";
import { useSession } from "../../../state/session";
import { Button } from "../../../ui/primitives/Button";
import { requestConsent } from "../../ai/consent/ConsentDialog";
import { semanticApi, type SearchResult, type SearchView } from "../../ai/semantic/api";
import { parseThreshold } from "../../ai/semantic/EmbeddingsSettings";
import { SemanticGuide } from "../../ai/semantic/SemanticGuide";
import { SetSelect } from "../../ai/semantic/SetSelect";
import { errorText, useSemanticStatus } from "../../ai/semantic/state";
import { openExport } from "../../export/model";
import { saveFile } from "../../detail/rendered/common";
import { navigateToTable } from "../site-structure/navigate";
import "../../ai/semantic/semantic.css";

interface Shown { view: SearchView; query: string; result: SearchResult; crawl: string | undefined }

const csvCell = (value: string | number): string => {
  // Zellen, die eine Tabellenkalkulation als Formel läse, bleiben Text.
  const text = typeof value === "string" && /^[=+\-@\t\r]/.test(value) ? `'${value}` : String(value);
  return /[",\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
};

/** Export der angezeigten Liste (OUT-025); Werte ungerundet. */
export function searchCsv(shown: Pick<Shown, "view" | "query" | "result">): string {
  const rows: (string | number)[][] = shown.view === "query"
    ? [["Query", "Rank", "Address", "Score", "Embedding Model"], ...shown.result.hits.map((h, i) => [shown.query, i + 1, h.address, h.score, shown.result.model ?? ""])]
    : [["Address", "Semantic Relevance Score"], ...shown.result.hits.map((h) => [h.address, h.score])];
  return rows.map((r) => r.map(csvCell).join(",")).join("\r\n") + "\r\n";
}

export function SemanticSearch() {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const number = (n: number, min = 0, max = min) => new Intl.NumberFormat(lang, { minimumFractionDigits: min, maximumFractionDigits: max }).format(n);
  const id = useId();
  const crawl = useSession((s) => s.crawl?.crawlId);
  const { status, running, reload } = useSemanticStatus();
  const [view, setView] = useState<SearchView>("query");
  const [query, setQuery] = useState("");
  const [minScore, setMinScore] = useState<string | null>(null);
  const [shown, setShown] = useState<Shown | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<string | null>(null);
  if (!crawl) return <p>{t("sidebar-no-crawl")}</p>;
  if (!status) return null;
  if (status.missing) return <SemanticGuide missing={status.missing} />;
  const minText = minScore ?? number(status.minScore, 1, 3);
  const min = parseThreshold(minText, 0, 1);
  const current = shown?.crawl === crawl ? shown : null;
  const search = async (next: SearchView, confirmed: boolean) => {
    setBusy(true); setError(null); setConfirm(null);
    try {
      // Nur die Anfrage geht an den Anbieter; die Sicht „Zentroid“ liest gespeicherte Werte.
      if (next === "query" && !(await requestConsent())) return;
      const result = await semanticApi.search({ view: next, query, minScore: min ?? status.minScore, confirmed });
      setShown({ view: next, query, result, crawl });
    } catch (e) {
      const cmd = toCmdError(e);
      if (cmd.messageKey === "err-embeddings-confirm") {
        const cost = (cmd.args as { costMicroUsd?: number | null } | null)?.costMicroUsd;
        setConfirm(typeof cost === "number" ? t("semantic-confirm", { cost: number(cost / 1e6, 4, 6) }) : t("semantic-confirm-unpriced"));
      } else setError(errorText(e));
    } finally { setBusy(false); }
  };
  const submit = (event: FormEvent) => { event.preventDefault(); if (query.trim() && min !== null) void search("query", confirm !== null); };
  const change = (next: SearchView) => { setView(next); setError(null); setConfirm(null); if (next !== "query") void search(next, false); };
  const visible = current && current.view === view ? current : null;
  return <div className="os-semantic-search" aria-busy={busy}>
    <SetSelect status={status} disabled={busy || running} onDone={(e) => { setError(e === null ? null : errorText(e)); setShown(null); reload(); }} />
    <label className="os-label" htmlFor={`${id}-view`}>{t("semantic-view")}
      <select id={`${id}-view`} className="os-input" value={view} onChange={(e) => change(e.target.value as SearchView)}>
        <option value="query">{t("semantic-view-query")}</option>
        <option value="nearest">{t("semantic-view-nearest")}</option>
        <option value="farthest">{t("semantic-view-farthest")}</option>
      </select></label>
    {view === "query" && <form onSubmit={submit}>
      <label className="os-label" htmlFor={`${id}-query`}>{t("semantic-query")}
        <input id={`${id}-query`} className="os-input" value={query} onChange={(e) => { setQuery(e.target.value); setConfirm(null); }} /></label>
      <label className="os-label" htmlFor={`${id}-min`}>{t("semantic-min-score")}
        <input id={`${id}-min`} className="os-input" inputMode="decimal" value={minText} aria-invalid={min === null || undefined} onChange={(e) => setMinScore(e.target.value)} /></label>
      {min === null && <p className="os-error" role="alert">{t("semantic-threshold-invalid", { min: number(0), max: number(1) })}</p>}
      {confirm !== null && <p role="alert">{confirm}</p>}
      <Button type="submit" variant="primary" isDisabled={busy || running || min === null || !query.trim()}>{t(confirm !== null ? "semantic-search-confirm" : "semantic-search")}</Button>
    </form>}
    {error && <p className="os-error" role="alert">{error}</p>}
    {/* OUT-025: ohne Abfrage nichts zu exportieren. */}
    <Button variant="tool" isDisabled={!visible} onPress={() => { if (visible) saveFile("semantic_search.csv", searchCsv(visible), "text/csv;charset=utf-8"); }}>{t("sidebar-export")}</Button>
    <Button variant="tool" isDisabled={!visible} onPress={() => openExport({ kind: "sidebar", which: "semanticSearch", format: "xlsx" })}>{t("semantic-export-xlsx")}</Button>
    {visible && <>
      <p role="status" className="os-hint">{t("semantic-results", { shown: visible.result.hits.length, total: visible.result.total })}</p>
      {visible.result.hits.length > 0 && <table className="os-fach-table" aria-label={t("sidebar-tab-semanticSearch")}>
        <thead><tr><th scope="col">Address</th><th scope="col" className="os-semantic-score">{visible.view === "query" ? "Score" : "Semantic Relevance Score"}</th><th scope="col">Title 1</th></tr></thead>
        <tbody>{visible.result.hits.map((h) => <tr key={h.urlId}>
          <td><button type="button" className="os-link" onClick={() => navigateToTable("Content", "All", { kind: "simple", text: h.address })}>{h.address}</button></td>
          <td className="os-semantic-score">{number(h.score, 3)}</td><td>{h.title ?? ""}</td></tr>)}</tbody>
      </table>}
    </>}
  </div>;
}
