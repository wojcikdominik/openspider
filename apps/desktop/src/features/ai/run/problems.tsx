// Was ein beendeter KI-Lauf zu melden hat (08 AI-020): Antworten, die die Crawl-Datei nicht annahm (`commitErrors`), und Meldungen
// ohne Bezug auf eine Frage bzw. einen Prompt (`notices`). Gleiche Form bei `ai.decisionsRun`, `ai.promptsRun` und `ai.suggestRun`.
import { getT, useLanguageStore } from "../../../i18n";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import { useSession } from "../../../state/session";
import { aiOpRunning } from "../decisions/run/model";

interface Message { question?: string; prompt?: string; de: string; en: string }

/** Zuletzt beendeter Lauf mit der Bezeichnung `label`. */
export function lastRun(ops: Record<string, OpStatus>, label: string): OpStatus | undefined {
  return Object.values(ops).filter((o) => o.labelKey === label && o.state !== "running").at(-1);
}

const messages = (run: OpStatus | undefined, field: "notices" | "commitErrors"): Message[] => {
  const list = (run?.result as Record<string, unknown> | null | undefined)?.[field];
  return Array.isArray(list) ? list as Message[] : [];
};
const texts = (list: Message[], lang: string) => [...new Set(list.map((m) => (lang === "de" ? m.de : m.en)))];

/** Meldungen ohne Bezug auf eine Frage bzw. einen Prompt. */
export function generalNotices(run: OpStatus | undefined, lang: string): string[] {
  return texts(messages(run, "notices").filter((n) => !n.question && !n.prompt), lang);
}

/** Verlorene Antworten eines Laufs als eine Meldung mit dem nächsten Schritt; leer, wenn alles gespeichert ist. */
export function lostAnswers(run: OpStatus | undefined, lang: string): string[] {
  const lost = texts(messages(run, "commitErrors"), lang);
  return lost.length ? [getT()("ai-run-lost", { detail: lost.join("; ") })] : [];
}

/** Meldungen des letzten Laufs `op`, solange kein neuer läuft; `notices`, wo die Ansicht sie nicht selbst zeigt. */
export function RunProblems({ op, notices = false }: { op: string; notices?: boolean }) {
  const ops = useSession((s) => s.ops);
  const lang = useLanguageStore((s) => s.lang);
  if (aiOpRunning(ops)) return null;
  const run = lastRun(ops, op);
  const list = [...(notices ? generalNotices(run, lang) : []), ...lostAnswers(run, lang)];
  return <>{list.map((p) => <p key={p} className="os-error" role="alert">{p}</p>)}</>;
}
