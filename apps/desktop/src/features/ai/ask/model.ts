// Zustand und Ablauf von „Frag den Crawl“ je Fenster (AI-101, AI-103, AI-104). Er überlebt den Wechsel des Seitenleisten-Tabs.
import { create } from "zustand";
import { getT } from "../../../i18n";
import { toCmdError } from "../../../ipc/errors";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import { useSession } from "../../../state/session";
import { requestConsent } from "../consent/ConsentDialog";
import { runMessage } from "../run";
import { askApi, askMessage, type Answer, type Attempt, type QueryError, type ResultInfo } from "./api";

/** Eine Version der Abfrage im Verlauf (ursprüngliche SQL, Fehler, korrigierte SQL). */
export type Step = Pick<Attempt, "sql" | "error">;

export interface AskState {
  crawl: string | null;
  question: string;
  samples: boolean;
  confirm: boolean;
  rounds: number;
  timeoutSecs: number;
  rowLimit: number;
  sql: string;
  /** Letzte Antwort des Modells: Erklärung und Annahmen stehen über dem Ergebnis, solange ihre SQL unverändert ist. */
  answer: Attempt | null;
  steps: Step[];
  result: ResultInfo | null;
  /** Name für Export und Segment: Frage oder Name der gespeicherten Abfrage. */
  name: string;
  queryError: QueryError | null;
  error: string | null;
  /** Kosten in Millionstel USD, die bestätigt werden müssen; `null` im Objekt: Preis unbekannt. */
  confirmCost: { cost: number | null; correct: boolean } | null;
  busy: "ask" | "run" | null;
}

const EMPTY = { sql: "", answer: null, steps: [], result: null, name: "", queryError: null, error: null, confirmCost: null, busy: null };
export const INITIAL: AskState = { crawl: null, question: "", samples: false, confirm: true, rounds: 1, timeoutSecs: 10, rowLimit: 10_000, ...EMPTY };
export const useAsk = create<AskState>(() => ({ ...INITIAL }));

/** Ein anderer Crawl beginnt leer; Einstellungen bleiben. */
export function showCrawl(crawl: string | null): void {
  if (useAsk.getState().crawl !== crawl) useAsk.setState({ crawl, question: "", ...EMPTY });
}

export function askErrorText(e: unknown): string {
  const error = toCmdError(e);
  const t = getT();
  return askMessage(error, t) ?? runMessage(error, t);
}

function finished(opId: string): Promise<OpStatus> {
  return new Promise((resolve) => {
    const look = (ops: Record<string, OpStatus>) => { const s = ops[opId]; return s && s.state !== "running" ? s : null; };
    const now = look(useSession.getState().ops);
    if (now) { resolve(now); return; }
    const off = useSession.subscribe((s) => { const done = look(s.ops); if (done) { off(); resolve(done); } });
  });
}

/**
 * Schickt die Frage (Einwilligung, dann genau ein Request) oder mit `correct` die Korrektur der zuletzt gescheiterten Abfrage.
 * Antworten zu einem inzwischen gewechselten Crawl werden verworfen.
 */
export async function askQuestion({ correct = false, confirmed = false }: { correct?: boolean; confirmed?: boolean } = {}): Promise<void> {
  const { question, samples, confirm, rounds, timeoutSecs, rowLimit, crawl, busy } = useAsk.getState();
  if (busy || !question.trim()) return;
  const current = () => useAsk.getState().crawl === crawl;
  useAsk.setState({ busy: "ask", error: null, confirmCost: null, ...(correct ? {} : { answer: null, steps: [], result: null, queryError: null, name: question }) });
  try {
    await askApi.plan(question, samples);
    if (!(await requestConsent())) { await askApi.plan("", false); return; }
    const op = await askApi.run({ question, samples, confirm, rounds, timeoutSecs, rowLimit, correct, confirmed });
    const status = await finished(op.opId);
    if (!current()) return;
    if (status.state !== "done") {
      const cost = (status.error?.args as { costMicroUsd?: number | null } | undefined)?.costMicroUsd ?? null;
      if (status.error?.messageKey === "err-ask-confirm") useAsk.setState({ confirmCost: { cost, correct } });
      else useAsk.setState({ error: status.error ? askErrorText(status.error) : getT()("ask-err-cancelled") });
      return;
    }
    const answer = status.result as unknown as Answer;
    const last = answer.attempts.at(-1);
    if (!last) return;
    useAsk.setState((s) => ({
      sql: last.sql, answer: last, result: answer.result, queryError: last.error,
      steps: [...(correct ? s.steps : []), ...answer.attempts.map(({ sql, error }) => ({ sql, error }))],
      error: answer.stopped ? askErrorText(answer.stopped) : null,
    }));
  } catch (e) {
    if (current()) useAsk.setState({ error: askErrorText(e) });
  } finally {
    if (current()) useAsk.setState({ busy: null });
  }
}

/** Führt die Abfrage so aus, wie sie im Editor steht; kein KI-Request, außer die unveränderte Abfrage des Modells ist zu korrigieren. */
export async function runQuery(): Promise<void> {
  const { sql, name, question, rounds, timeoutSecs, rowLimit, crawl, busy } = useAsk.getState();
  if (busy || !sql.trim()) return;
  const current = () => useAsk.getState().crawl === crawl;
  useAsk.setState({ busy: "run", error: null, queryError: null, result: null });
  let correct = false;
  try {
    const done = await askApi.execute({ sql, name: name || question, rounds, timeoutSecs, rowLimit });
    if (!current()) return;
    useAsk.setState((s) => ({
      result: done.result, queryError: done.error,
      steps: done.error && s.steps.at(-1)?.sql === sql ? [...s.steps.slice(0, -1), { sql, error: done.error }] : s.steps,
    }));
    correct = done.canCorrect;
  } catch (e) {
    if (current()) useAsk.setState({ error: askErrorText(e) });
  } finally {
    if (current()) useAsk.setState({ busy: null });
  }
  if (correct) await askQuestion({ correct: true });
}
