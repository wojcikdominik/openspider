// Umsetzungskontrolle nach einem Recrawl (08 AI-078, M4-V02): „Umsetzung prüfen gegen…“ vergleicht die übernommenen Vorschläge
// eines früheren Crawls mit den Werten des geöffneten Crawls (`ai.suggestImplementation`, liest nur). Der Dialog zeigt je
// Vorschlag `Address`, `Element`, `Accepted Value`, `Current Value`, `Implementation Status` und je Status einen Filter.
import { useEffect, useState } from "react";
import { useT } from "../../../i18n";
import { crawls } from "../../../ipc/crawls";
import { isSilentError, toCmdError } from "../../../ipc/errors";
import type { CrawlListing } from "../../../ipc/gen/CrawlListing";
import { useSession } from "../../../state/session";
import { Button, Dialog, DialogFooter, Select } from "../../../ui/primitives";
import { candidateText, suggestApi, type ImplementationRow } from "./model";

const STATUSES = ["Implemented", "Not Implemented", "Changed Differently", "URL not found", "URL not available"] as const;
/** Filter eines Ergebnisses: `URL not available (404)` → `URL not available`. */
const groupOf = (status: string) => status.replace(/ \(\d+\)$/, "");
const key = (status: string) => `ai-suggestions-impl-${status.toLowerCase().replaceAll(" ", "-")}`;

export function ImplementationButton() {
  const t = useT();
  const [open, setOpen] = useState(false);
  const crawl = useSession((s) => s.crawl);
  return <>
    <Button isDisabled={!crawl} onPress={() => setOpen(true)} data-ai-suggest="implementation">{t("ai-suggestions-impl-open")}</Button>
    {open && <ImplementationDialog currentId={crawl?.crawlId} onClose={() => setOpen(false)} />}
  </>;
}

export function ImplementationDialog({ currentId, onClose }: { currentId?: string | null; onClose: () => void }) {
  const t = useT();
  const [list, setList] = useState<CrawlListing[]>();
  const [previous, setPrevious] = useState("");
  const [rows, setRows] = useState<ImplementationRow[]>();
  const [filter, setFilter] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  useEffect(() => {
    const controller = new AbortController();
    void crawls.list({ show: "crawls" }, controller.signal).then((all) => {
      if (controller.signal.aborted) return;
      const others = all.filter((c) => c.crawl.crawlId !== currentId).sort((a, b) => b.crawl.startedAt.localeCompare(a.crawl.startedAt));
      setList(others);
      setPrevious(others[0]?.crawl.crawlId ?? "");
    }).catch((e) => { if (!controller.signal.aborted && !isSilentError(e)) setError(t(toCmdError(e).messageKey)); });
    return () => controller.abort();
  }, [currentId]);

  const check = async () => {
    if (!previous || busy) return;
    setBusy(true); setError(undefined); setRows(undefined); setFilter(null);
    try {
      setRows((await suggestApi.implementation(previous)).rows);
    } catch (e) {
      const cmd = toCmdError(e);
      setError(cmd.detail ?? t(cmd.messageKey));
    } finally {
      setBusy(false);
    }
  };

  const shown = rows?.filter((r) => filter === null || groupOf(r.status) === filter) ?? [];
  return <Dialog title={t("ai-suggestions-impl-title")} isOpen onOpenChange={(o) => { if (!o) onClose(); }}
    footer={<DialogFooter okLabel={t("ai-suggestions-impl-run")} cancelLabel={t("ai-suggestions-impl-close")} onOk={() => void check()} onCancel={onClose} okDisabled={!previous || busy} />}>
    <div className="os-ai-sugg-impl">
      {list && !list.length ? <p>{t("ai-suggestions-impl-no-crawl")}</p>
        : list && <Select label={t("ai-suggestions-impl-previous")} value={previous} onChange={setPrevious}
          options={list.map((c) => ({ value: c.crawl.crawlId, label: `${c.crawl.name} — ${c.crawl.startedAt}` }))} />}
      <p role="status">{busy ? t("ai-suggestions-impl-busy") : rows ? t("ai-suggestions-impl-count", { count: rows.length }) : ""}</p>
      {error && <p role="alert">{error}</p>}
      {rows && rows.length > 0 && <>
        <div role="group" aria-label={t("ai-suggestions-impl-filter")} className="os-ai-sugg-elements">
          <button type="button" className="os-btn" aria-pressed={filter === null} onClick={() => setFilter(null)}>{t("ai-suggestions-impl-all")} ({rows.length})</button>
          {STATUSES.map((s) => <button key={s} type="button" className="os-btn" aria-pressed={filter === s} onClick={() => setFilter(s)}>
            {t(key(s))} ({rows.filter((r) => groupOf(r.status) === s).length})
          </button>)}
        </div>
        {/* Rollbarer Bereich: per Tastatur erreichbar. */}
        <div className="os-ai-sugg-impl-rows" tabIndex={0} role="region" aria-label={t("ai-suggestions-impl-title")}>
          <table>
            <thead><tr>{["address", "element", "accepted", "current", "status"].map((c) => <th key={c} scope="col">{t(`ai-suggestions-impl-col-${c}`)}</th>)}</tr></thead>
            <tbody>{shown.map((r) => <tr key={`${r.element} ${r.address}`}>
              <td>{r.address}</td>
              <td>{t(`ai-suggestions-element-${r.element}`)}</td>
              <td>{candidateText(t, r.element, r.accepted)}</td>
              <td>{r.current ?? t("ai-suggestions-empty")}</td>
              <td>{t(key(groupOf(r.status)))}{/ \(\d+\)$/.exec(r.status)?.[0] ?? ""}</td>
            </tr>)}</tbody>
          </table>
        </div>
      </>}
    </div>
  </Dialog>;
}
