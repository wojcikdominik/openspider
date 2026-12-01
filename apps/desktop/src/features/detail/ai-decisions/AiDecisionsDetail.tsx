// Detailbereich „KI-Entscheidungen“ einer URL (08 AI-039; M4-D02a): je aktiver Frage die vollständige Verteilung als Balken
// (Werte und Wahrscheinlichkeiten in Definitionsreihenfolge, aus `<Q> Probabilities` bzw. `<Q> Probability`), Status,
// Quelle, Modell und Version. Die Werte stammen aus dem Tab „AI Decisions“ des Kerns (`view.*`); Anzeige mit
// 2 Nachkommastellen (08 Konventionen). Nur mit Schalter „KI (Vorschau)“ registriert (`detail/frame`).
import { useEffect, useState } from "react";
import { useT } from "../../../i18n";
import { useSession } from "../../../state/session";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import { loadConfig, urlCells } from "../../ai/decisions/api";
import { activeQuestions, type QuestionInfo } from "../../ai/decisions/model";
import type { DetailPanelProps } from "../frame/types";
import "../../ai/decisions/decisions.css";

type Cell = string | number | boolean | null;

/** Spalten des Kerns, die der Detailbereich je Frage liest. */
export function detailColumns(q: QuestionInfo): string[] {
  const n = q.name;
  const values = q.type === "predicate" ? [n, `${n} Probability`]
    : q.type === "choice" ? [n, `${n} Confidence`, `${n} Probabilities`]
      : [`${n} Score`, `${n} Level`, `${n} Confidence`, `${n} Probabilities`];
  return [...values, `${n} Status`, `${n} Source`, `${n} Model`, `${n} Version`];
}

/** Balken einer Frage: `predicate` true/false aus der Wahrscheinlichkeit, sonst die Verteilung aus dem JSON. */
export function bars(q: QuestionInfo, cells: Record<string, Cell>): { label: string; p: number }[] {
  if (q.type === "predicate") {
    const p = cells[`${q.name} Probability`];
    return typeof p === "number" ? [{ label: "true", p }, { label: "false", p: 1 - p }] : [];
  }
  const raw = cells[`${q.name} Probabilities`];
  if (typeof raw !== "string") return [];
  try {
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    return Object.entries(parsed).flatMap(([label, p]) => (typeof p === "number" ? [{ label, p }] : []));
  } catch {
    return [];
  }
}

const two = (p: number) => (Math.round(p * 100) / 100).toFixed(2);
const text = (v: Cell) => (v === null || v === undefined ? "" : String(v));

function Question({ q, cells }: { q: QuestionInfo; cells: Record<string, Cell> }) {
  const t = useT();
  const list = bars(q, cells);
  const value = q.type === "score" ? cells[`${q.name} Level`] : cells[q.name];
  return <section className="os-ai-decisions-question" data-question={q.id}>
    <h3>{q.name}</h3>
    <dl>
      <dt>{t("detail-ai-decisions-value")}</dt><dd data-field="value">{text(value)}</dd>
      <dt>{t("detail-ai-decisions-status")}</dt><dd data-field="status">{text(cells[`${q.name} Status`])}</dd>
      <dt>{t("detail-ai-decisions-source")}</dt><dd data-field="source">{text(cells[`${q.name} Source`])}</dd>
      <dt>{t("detail-ai-decisions-model")}</dt><dd data-field="model">{text(cells[`${q.name} Model`])}</dd>
      <dt>{t("detail-ai-decisions-version")}</dt><dd data-field="version">{text(cells[`${q.name} Version`])}</dd>
    </dl>
    {list.length > 0 && <div className="os-ai-decisions-bars" role="list" aria-label={t("detail-ai-decisions-distribution", { name: q.name })}>
      {list.map((b) => <div key={b.label} className="os-ai-decisions-bar" role="listitem" data-value={b.label}>
        <span>{b.label}</span>
        <span className="os-ai-decisions-bar-track" aria-hidden><span className="os-ai-decisions-bar-fill" style={{ width: `${Math.max(0, Math.min(1, b.p)) * 100}%`, display: "block" }} /></span>
        <span data-field="probability">{two(b.p)}</span>
      </div>)}
    </div>}
  </section>;
}

export function AiDecisionsDetail({ selection }: DetailPanelProps) {
  const t = useT();
  const crawl = useSession((s) => s.crawl?.crawlId);
  const urlId = selection.focus ?? selection.urlIds[0];
  const [state, setState] = useState<{ questions: QuestionInfo[]; cells: Record<string, Cell> | null } | null>(null);
  useEffect(() => {
    let alive = true;
    setState(null);
    if (urlId === undefined) return;
    void (async () => {
      const dto = await loadConfig();
      const questions = activeQuestions(dto.config);
      const cells = await urlCells(urlId, questions.flatMap(detailColumns));
      if (alive) setState({ questions, cells });
    })().catch(() => { if (alive) setState({ questions: [], cells: null }); });
    return () => { alive = false; };
  }, [urlId, crawl]);
  if (urlId === undefined) return <EmptyState state={{ code: "NO_SELECTION" }} />;
  if (!state) return null;
  if (!state.questions.length || !state.cells) return <EmptyState state={{ code: "NO_DATA_YET" }}><p>{t("detail-ai-decisions-empty")}</p></EmptyState>;
  return <div className="os-ai-decisions">
    {state.questions.map((q) => <Question key={q.id} q={q} cells={state.cells!} />)}
  </div>;
}
