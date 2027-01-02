// Bereich neben der Tabelle des Tabs „AI Decisions“ (M4-D02a): Schwellwertfelder je Frage (08 AI-037, Schieberegler + Zahl,
// Profil `ai.thresholds.<id>`; wirken ohne Request mit der nächsten Abfrage), Meldungen des letzten Laufs von
// „KI-Analyse starten“ (`notices`, u. a. „Profileintrag nicht verwendet“, AI-031 Nachtrag K4-95) und der Hinweis „Frage
// aktualisiert (…) – neu analysieren?“ (AI-031). Die Schaltflächen des Laufs baut M4-D02b.
import { useEffect, useMemo, useState } from "react";
import { useFormat, useLanguageStore, useT } from "../../../i18n";
import type { CrawlConfigDto } from "../../../ipc/gen/CrawlConfigDto";
import { useSession } from "../../../state/session";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import { loadConfig, saveThresholds, storedVersions } from "./api";
import {
  activeQuestions,
  outdated,
  profileThresholds,
  resolveThresholds,
  runNotices,
  type ProfileThresholds,
  type QuestionInfo,
} from "./model";
import "./decisions.css";

type Patch = Partial<Record<keyof ProfileThresholds, number | [number, number] | null>>;

/** Rundung auf die Anzeige mit zwei Nachkommastellen (Schieberegler, Schritt 0,01). */
const round2 = (v: number) => Math.round(v * 100) / 100;

/** Prüfung eines Werts (08 AI-037, Klärung K4-103): Fehlerschlüssel oder `null`. */
type Check = (v: number) => string | null;
const unit: Check = (v) => (Number.isFinite(v) && v >= 0 && v <= 1 ? null : "ai-decisions-invalid-unit");

/**
 * Getippter Text → Zahl (08 AI-037, Nachtrag 08.12.2026, A4-15): Komma und Punkt gelten in jeder Oberflächensprache als
 * Dezimaltrenner; leer, Buchstaben oder mehrere Trenner ergeben `NaN` und damit eine Meldung am Feld statt eines stillen Werts.
 */
const parseDraft = (text: string) => {
  const t = text.trim();
  return /^[+-]?(\d+([.,]\d*)?|[.,]\d+)$/.test(t) ? Number(t.replace(",", ".")) : NaN;
};

function Slider({ id, label, value, onCommit, check = unit, max = 1, step = 0.01 }: { id: string; label: string; value: number; onCommit: (v: number) => void; check?: Check; max?: number; step?: number }) {
  const t = useT();
  const fmt = useFormat();
  // Textfeld statt Zahlenfeld (08 AI-037, Nachtrag 08.12.2026, A4-15): ohne Fokus zwei Nachkommastellen mit dem Trenner der
  // Oberflächensprache; während der Eingabe steht genau der getippte Text (`text`) im Feld, unabhängig vom WebView.
  const [draft, setDraft] = useState(value);
  const [text, setText] = useState<string | null>(null);
  const [focused, setFocused] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Entwurf folgt dem gespeicherten Wert nur, wenn dieser sich ändert – beim Rendern statt in einem Effekt: Ein Effekt lief
  // auch beim Einhängen und konnte eine Eingabe überschreiben, die vor ihm ankam (fix-decisions-threshold-race). Während der
  // Eingabe bleibt der getippte Text stehen.
  const [shown, setShown] = useState(value);
  if (!Object.is(shown, value)) {
    setShown(value);
    if (!focused) {
      setDraft(value);
      setText(null);
      setError(null);
    }
  }
  // Ungültige Werte werden nicht still begrenzt oder gespeichert, sondern am Feld gemeldet (K4-103).
  const commit = (v: number) => {
    const problem = check(v);
    setError(problem);
    if (!problem && v !== value) onCommit(v);
    return !problem;
  };
  const formatted = Number.isFinite(draft) ? fmt.decimal(round2(draft), 2) : "";
  const display = text ?? formatted;
  // Unveränderte Anzeige (gerundet) wird nicht als Eingabe übernommen – sonst speicherte Verlassen still den gerundeten Wert.
  const take = (raw: string) => (raw === formatted && error === null ? null : parseDraft(raw));
  const typed = text === null ? draft : parseDraft(text);
  const errorId = `${id}-error`;
  return <div className="os-ai-decisions-threshold">
    <label htmlFor={`${id}-range`}>{label}</label>
    <input id={`${id}-range`} type="range" min={0} max={max} step={step} value={Math.min(max, Math.max(0, Number.isFinite(typed) ? typed : 0))}
      onChange={(e) => { setDraft(Number(e.currentTarget.value)); setText(null); }}
      onPointerUp={(e) => commit(Number(e.currentTarget.value))}
      onKeyUp={(e) => commit(Number(e.currentTarget.value))} />
    <input aria-label={label} type="text" inputMode="decimal" value={display}
      aria-invalid={error ? "true" : undefined} aria-describedby={error ? errorId : undefined}
      onFocus={() => setFocused(true)}
      onChange={(e) => setText(e.currentTarget.value)}
      onBlur={(e) => {
        setFocused(false);
        const v = take(e.currentTarget.value);
        if (v === null) return setText(null);
        if (commit(v)) {
          setDraft(v);
          setText(null);
        }
      }}
      onKeyDown={(e) => { if (e.key !== "Enter") return; const v = take(e.currentTarget.value); if (v !== null) commit(v); }} />
    {error && <p id={errorId} role="alert" className="os-ai-decisions-field-error">{t(error)}</p>}
  </div>;
}

function QuestionThresholds({ q, config, onSave }: { q: QuestionInfo; config: unknown; onSave: (id: string, patch: Patch) => void }) {
  const t = useT();
  const th = resolveThresholds(profileThresholds(config, q.id), q.definition);
  const id = `os-ai-th-${q.id}`;
  return <fieldset className="os-ai-decisions-question" data-question={q.id}>
    <legend>{q.name}</legend>
    {q.type === "predicate" && <>
      <Slider id={`${id}-true`} label={t("ai-decisions-true-at", { name: q.name })} value={th.trueAt} onCommit={(v) => onSave(q.id, { true_at: v })} />
      <Slider id={`${id}-from`} label={t("ai-decisions-uncertain-from", { name: q.name })} value={th.uncertain[0]}
        check={(v) => unit(v) ?? (v > th.uncertain[1] ? "ai-decisions-invalid-band" : null)}
        onCommit={(v) => onSave(q.id, { uncertain: [v, th.uncertain[1]] })} />
      <Slider id={`${id}-to`} label={t("ai-decisions-uncertain-to", { name: q.name })} value={th.uncertain[1]}
        check={(v) => unit(v) ?? (v < th.uncertain[0] ? "ai-decisions-invalid-band" : null)}
        onCommit={(v) => onSave(q.id, { uncertain: [th.uncertain[0], v] })} />
    </>}
    {q.type === "choice" && <Slider id={`${id}-low`} label={t("ai-decisions-low-confidence", { name: q.name })} value={th.lowConfidenceBelow}
      onCommit={(v) => onSave(q.id, { low_confidence_below: v })} />}
    {q.type === "score" && <Slider id={`${id}-below`} label={t("ai-decisions-below", { name: q.name })} value={th.below ?? 0} max={10} step={0.1}
      check={(v) => (Number.isFinite(v) && v >= 0 ? null : "ai-decisions-invalid-below")}
      onCommit={(v) => onSave(q.id, { below: v > 0 ? v : null })} />}
  </fieldset>;
}

/** Hinweise „Frage aktualisiert“ je aktiver Frage (Versionen aus der Spalte `<Q> Version` des Kerns). */
function useOutdated(questions: QuestionInfo[], key: string): { q: QuestionInfo; from: string; to: string }[] {
  const [hints, setHints] = useState<{ q: QuestionInfo; from: string; to: string }[]>([]);
  useEffect(() => {
    let alive = true;
    void (async () => {
      const out: { q: QuestionInfo; from: string; to: string }[] = [];
      for (const q of questions) {
        try {
          const hint = outdated(q, await storedVersions(`${q.name} Version`));
          if (hint) out.push({ q, ...hint });
        } catch {
          // Ohne Ansicht (kein Crawl, Tab nicht verfügbar) kein Hinweis.
        }
      }
      if (alive) setHints(out);
    })();
    return () => { alive = false; };
  }, [key]);
  return hints;
}

export function DecisionsPanel() {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const crawl = useSession((s) => s.crawl?.crawlId);
  const ops = useSession((s) => s.ops);
  const [dto, setDto] = useState<CrawlConfigDto | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    void loadConfig(controller.signal).then(setDto).catch(() => undefined);
    return () => controller.abort();
  }, [crawl]);
  const questions = useMemo(() => activeQuestions(dto?.config), [dto]);
  const notices = runNotices(ops, lang);
  const runs = Object.values(ops).filter((o) => o.labelKey === "op-ai-decisions" && o.state === "done").length;
  const hints = useOutdated(questions, `${crawl ?? ""}:${questions.map((q) => `${q.id}@${q.version}`).join(",")}:${runs}`);
  const save = (id: string, patch: Patch) => {
    setError(null);
    void saveThresholds(id, patch).then(setDto).catch((e: unknown) => setError(t("ai-decisions-save-failed", { detail: String((e as { messageKey?: string })?.messageKey ?? e) })));
  };
  // Meldungen ohne Frage (z. B. Zusammenfassung der Bildabrufe, AI-026) stehen ohne Vorsatz; auch wenn nur Bildfragen aktiv sind.
  const noticeList = notices.length > 0 && <ul className="os-ai-decisions-notices" aria-label={t("ai-decisions-notices")}>
    {notices.map((n, i) => <li key={`${n.question}-${i}`} data-notice={n.question}>{n.question && <><strong>{n.question}</strong>: </>}{n.text}</li>)}
  </ul>;
  if (!questions.length) return <EmptyState state={{ code: "NO_DATA_YET" }}><p>{t("ai-decisions-no-questions")}</p>{noticeList}</EmptyState>;
  return <div className="os-ai-decisions">
    {hints.map((h) => <p key={h.q.id} className="os-ai-decisions-outdated" role="status" data-outdated={h.q.id}>
      {t("ai-decisions-outdated", { name: h.q.name, from: h.from, to: h.to })}
    </p>)}
    {noticeList}
    <h3>{t("ai-decisions-thresholds")}</h3>
    <p className="os-ai-decisions-help">{t("ai-decisions-thresholds-help")}</p>
    {questions.map((q) => <QuestionThresholds key={q.id} q={q} config={dto?.config} onSave={save} />)}
    {error && <p role="alert">{error}</p>}
  </div>;
}
