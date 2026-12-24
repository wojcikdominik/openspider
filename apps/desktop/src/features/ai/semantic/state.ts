// Zustand der Embeddings der geöffneten Crawl-Datei für Leiste, Suche und Hinweise.
import { useCallback, useEffect, useState } from "react";
import { currentLanguage, getT } from "../../../i18n";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import { toCmdError } from "../../../ipc/errors";
import { useSession } from "../../../state/session";
import { useConfigDialog } from "../../config/frame/store";
import { aiPreviewOn } from "../preview";
import { usePrefs } from "../../../state/prefs";
import { runMessage } from "../run";
import { EMBEDDING_OP, EMBEDDING_STEP, semanticApi, semanticMessage, type SemanticStatus } from "./api";

/** Liest den Zustand neu nach Crawl-Wechsel, Crawl-Ende, Lauf, Analyse und Konfigurationsdialog; ohne Schalter „KI“ nie. */
export function useSemanticStatus(): { status: SemanticStatus | null; running: boolean; reload: () => void } {
  const on = usePrefs((s) => aiPreviewOn(s.dto));
  const crawlId = useSession((s) => s.crawl?.crawlId ?? null);
  const phase = useSession((s) => s.crawl?.phase ?? null);
  const dialogOpen = useConfigDialog((s) => s.open);
  const running = useSession((s) => Object.values(s.ops).some((o) => o.labelKey === EMBEDDING_OP && o.state === "running"));
  const step = useSession((s) => {
    const found = s.analysis?.steps.find((x) => x.step === EMBEDDING_STEP);
    return `${s.analysis?.running ?? ""}:${found?.state ?? ""}:${found?.stale ?? ""}`;
  });
  const [status, setStatus] = useState<SemanticStatus | null>(null);
  const [tick, setTick] = useState(0);
  const reload = useCallback(() => setTick((n) => n + 1), []);
  useEffect(() => {
    if (!on || crawlId === null || dialogOpen) {
      if (!on || crawlId === null) setStatus(null);
      return;
    }
    const abort = new AbortController();
    semanticApi.status(abort.signal)
      .then((s) => { if (!abort.signal.aborted) setStatus(s); })
      .catch(() => { if (!abort.signal.aborted) setStatus(null); });
    return () => abort.abort();
  }, [on, crawlId, phase, dialogOpen, running, step, tick]);
  return { status, running, reload };
}

/** Text eines Fehlers der Embedding-Commands in der Sprache der Oberfläche. */
export function errorText(e: unknown): string {
  const error = toCmdError(e);
  const t = getT();
  return semanticMessage(error, t) ?? runMessage(error, t);
}

/** Was der zuletzt beendete Lauf zu melden hat: sein Fehler, Hinweise und Seiten, die trotz Auftrag ohne Ergebnis blieben. */
export function runProblems(ops: Record<string, OpStatus>): string[] {
  const run = Object.values(ops).filter((o) => o.labelKey === EMBEDDING_OP && o.state !== "running").at(-1);
  if (run?.state === "cancelled") return [];
  if (run?.error) return [errorText(run.error)];
  type Message = { de: string; en: string };
  const result = run?.result as { notices?: Message[]; commitErrors?: Message[] } | null | undefined;
  const texts = (list?: Message[]) => (list ?? []).map((m) => (currentLanguage() === "de" ? m.de : m.en));
  const notices = texts(result?.notices);
  const lost = [...new Set(texts(result?.commitErrors))];
  return lost.length ? [...notices, getT()("semantic-run-incomplete", { detail: lost.join("; ") })] : notices;
}
