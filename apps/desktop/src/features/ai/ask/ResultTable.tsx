// Ergebnis einer Abfrage (AI-103): Seiten von 100 Zeilen aus dem Kern, gezeichnet wird nur der sichtbare Ausschnitt (PERF-004).
// Werte sind Inhalte der Website und erscheinen nur als Text.
import { useCallback, useEffect, useRef, useState } from "react";
import { useT } from "../../../i18n";
import { askApi, type Cell, type ResultInfo } from "./api";

export const PAGE = 100;
/** Zeilenhöhe in px, gleich `--os-ask-row` in ask.css. */
const ROW = 28;
const OVERSCAN = 10;

export function ResultTable({ result, onError }: { result: ResultInfo; onError: (e: unknown) => void }) {
  const t = useT();
  const pages = useRef(new Map<number, Cell[][] | null>());
  const [, redraw] = useState(0);
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(320);
  const fail = useRef(onError);
  fail.current = onError;
  const { resultId, total, columns } = result;
  const first = Math.max(0, Math.floor(top / ROW) - OVERSCAN);
  const last = Math.min(total, Math.ceil((top + height) / ROW) + OVERSCAN);
  const host = useCallback((node: HTMLDivElement | null) => { if (node?.clientHeight) setHeight(node.clientHeight); }, []);
  useEffect(() => {
    let live = true;
    const cache = pages.current;
    for (let page = Math.floor(first / PAGE); page * PAGE < last; page++) {
      if (cache.has(page)) continue;
      cache.set(page, null);
      askApi.rows(resultId, page * PAGE, PAGE)
        .then(({ rows }) => { cache.set(page, rows); if (live) redraw((n) => n + 1); })
        .catch((e: unknown) => { cache.delete(page); if (live) fail.current(e); });
    }
    return () => { live = false; };
  }, [resultId, first, last]);
  const rows = Array.from({ length: Math.max(0, last - first) }, (_, i) => first + i);
  return <div ref={host} className="os-ask-result" tabIndex={0} role="region" aria-label={t("ask-result")} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
    <table className="os-fach-table" aria-rowcount={total + 1} aria-label={t("ask-result")}>
      <thead><tr aria-rowindex={1}>{columns.map((c, i) => <th key={i} scope="col">{c}</th>)}</tr></thead>
      <tbody>
        {first > 0 && <tr aria-hidden="true" style={{ height: first * ROW }} />}
        {rows.map((n) => {
          const cells = pages.current.get(Math.floor(n / PAGE))?.[n % PAGE];
          return <tr key={n} aria-rowindex={n + 2}>{columns.map((_, i) => {
            const value = cells?.[i];
            const text = value === undefined ? "…" : value === null ? "" : String(value);
            return <td key={i} title={text} data-number={typeof value === "number" || undefined}>{text}</td>;
          })}</tr>;
        })}
        {last < total && <tr aria-hidden="true" style={{ height: (total - last) * ROW }} />}
      </tbody>
    </table>
  </div>;
}
