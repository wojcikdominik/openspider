// Bereich „KI-Prompts“ neben der Tabelle des Tabs „AI“ (04 INTEG-174): Prompts starten und stoppen, Stand je Prompt mit Sprung in
// den Filter, Antworten zur gewählten URL. Antworten sind Fremdtext und werden nur als Text gezeigt.
import { useEffect, useMemo, useState } from "react";
import { useFormat, useLanguageStore, useT } from "../../../i18n";
import type { OpStatus } from "../../../ipc/gen/OpStatus";
import { useColumns } from "../../../state/columns";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { Button, Select } from "../../../ui/primitives";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import { openConfig, useConfigDialog } from "../../config/frame/store";
import { useDetailSelection } from "../../detail/frame/selection";
import { CostHaltedHint } from "../cost/halted";
import { stopRun } from "../decisions/run/api";
import { aiOpRunning, availability } from "../decisions/run/model";
import { useRunStatus } from "../decisions/run/status";
import { useAiPreview } from "../preview";
import { runMessage, useAiRunMessage } from "../run";
import { promptsApi, PROMPTS_OP, PROMPTS_TAB, urlCells, type Cell, type PromptsView, type PromptView } from "./api";
import { summary, type StatusSummary } from "./model";
import { confirmCrawlCosts, startPrompts } from "./run";
import "./prompts.css";

const ALL = "__all";

/** Zuletzt beendeter Prompt-Lauf. */
function lastRun(ops: Record<string, OpStatus>): OpStatus | undefined {
  return Object.values(ops).filter((o) => o.labelKey === PROMPTS_OP && o.state !== "running").at(-1);
}

/** Was vom letzten Lauf zu melden ist: sein Fehler oder ein Anbieter, der den Schlüssel abgelehnt hat. Befunde einzelner Prompts stehen in der Liste. */
function runProblem(run: OpStatus | undefined, lang: string): string[] {
  if (run?.error) return [runMessage(run.error)];
  const notices = (run?.result as { notices?: { prompt: string; de: string; en: string }[] } | null | undefined)?.notices ?? [];
  return notices.filter((n) => !n.prompt).map((n) => (lang === "de" ? n.de : n.en));
}

/** Prompts des Fensters, neu gelesen nach Crawl-Wechsel, Lauf, Zähländerung und Schließen der Konfiguration. */
function usePrompts(): PromptsView | null {
  const crawl = useSession((s) => s.crawl?.crawlId ?? null);
  const counts = useSession((s) => s.countsVersion);
  const run = useSession((s) => lastRun(s.ops)?.opId);
  const dialogOpen = useConfigDialog((s) => s.open);
  const [view, setView] = useState<PromptsView | null>(null);
  useEffect(() => {
    if (dialogOpen) return;
    const abort = new AbortController();
    promptsApi.list(abort.signal).then((v) => !abort.signal.aborted && setView(v), () => undefined);
    return () => abort.abort();
  }, [crawl, counts, run, dialogOpen]);
  return view;
}

/** Filter und Spalten des Tabs folgen den Prompts: Nach einer Änderung in der Konfiguration lädt die Tab-Leiste sie neu. */
function useCatalogSync(prompts: PromptView[] | undefined): void {
  const filters = useTabs((s) => s.catalog.find((c) => c.id === PROMPTS_TAB)?.filters);
  const wanted = prompts?.flatMap((p) => p.column ?? []).join("\n");
  const known = filters?.map((f) => f.id).filter((id) => id !== "All" && id !== "Errors").join("\n");
  useEffect(() => {
    if (wanted === undefined || known === undefined || wanted === known) return;
    const tabs = useTabs.getState();
    // Der gewählte Filter kann mit seinem Prompt entfallen oder umbenannt sein.
    const filter = tabs.queries[PROMPTS_TAB]?.filter;
    if (tabs.active === PROMPTS_TAB && filter && !["All", "Errors", ...wanted.split("\n")].includes(filter)) tabs.query({ filter: "All" });
    void tabs.load().then(() => useColumns.getState().load(PROMPTS_TAB)).catch(() => undefined);
  }, [wanted, known]);
}

function RunBar({ prompts }: { prompts: PromptView[] }) {
  const t = useT();
  const on = useAiPreview();
  const crawl = useSession((s) => s.crawl);
  const ops = useSession((s) => s.ops);
  const status = useRunStatus(on);
  const lang = useLanguageStore((s) => s.lang);
  const message = useAiRunMessage((s) => s.message);
  const [chosen, setChosen] = useState(ALL);
  const [stopping, setStopping] = useState(false);
  const running = aiOpRunning(ops) || (status.running && crawl?.phase !== "running");
  const problems = message ? [message] : running ? [] : runProblem(lastRun(ops), lang);
  useEffect(() => { if (!running) setStopping(false); }, [running]);
  const runnable = prompts.filter((p) => p.enabled && p.runnable);
  const id = runnable.some((p) => p.id === chosen) ? chosen : undefined;
  const reason = availability(crawl, t).reason ?? (running ? t("ai-run-bar-busy") : runnable.length ? null : t("ai-prompts-none-runnable"));
  const failed = prompts.filter((p) => p.runnable && (id === undefined || p.id === id)).some((p) => summary(p.statuses).failed > 0);
  const stop = () => { setStopping(true); void stopRun().catch(() => setStopping(false)); };
  return (
    <section aria-label={t("ai-prompts-run-region")} className="os-ai-prompts-run">
      {runnable.length > 1 && (
        <Select label={t("ai-prompts-run-which")} value={id ?? ALL} onChange={setChosen}
          options={[{ value: ALL, label: t("ai-prompts-run-all") }, ...runnable.map((p) => ({ value: p.id, label: p.displayName }))]} />
      )}
      <div className="os-cfg-inline">
        <Button variant="primary" data-ai-prompts="start" isDisabled={!!reason} aria-describedby={reason ? "os-ai-prompts-reason" : undefined} onPress={() => void startPrompts("open", id)}>{t("ai-prompts-run")}</Button>
        {failed && <Button data-ai-prompts="failed" isDisabled={!!reason} onPress={() => void startPrompts("failed", id)}>{t("ai-prompts-run-failed")}</Button>}
        {running && <Button data-ai-prompts="stop" isDisabled={stopping} onPress={stop}>{t(stopping ? "ai-run-bar-stopping" : "ai-run-bar-stop")}</Button>}
        {crawl?.phase === "running" && status.awaitingConfirmation && <Button data-ai-prompts="confirm" onPress={() => void confirmCrawlCosts()}>{t("ai-run-bar-confirm")}</Button>}
        <Button data-ai-prompts="edit" onPress={() => openConfig({ anchor: "ai.prompts" })}>{t("ai-prompts-edit")}</Button>
      </div>
      {reason && <p id="os-ai-prompts-reason" className="os-hint" role="status">{reason}</p>}
      <CostHaltedHint on={on} />
      {problems.map((p) => <p key={p} className="os-error" role="alert">{p}</p>)}
    </section>
  );
}

const GROUPS: readonly (keyof StatusSummary)[] = ["done", "refused", "failed", "skipped", "open"];

function PromptRow({ prompt }: { prompt: PromptView }) {
  const t = useT();
  const fmt = useFormat();
  const lang = useLanguageStore((s) => s.lang);
  const known = useTabs((s) => s.catalog.find((c) => c.id === PROMPTS_TAB)?.filters.some((f) => f.id === prompt.column));
  const counts = summary(prompt.statuses);
  const parts = GROUPS.filter((g) => counts[g] > 0).map((g) => t(`ai-prompts-count-${g}`, { count: fmt.integer(counts[g]) }));
  const details = Object.entries(prompt.statuses).map(([status, n]) => `${status}: ${fmt.integer(n)}`).join("\n");
  return (
    <li data-prompt={prompt.id}>
      {prompt.column && known
        ? <button type="button" className="os-cfg-link" onClick={() => useTabs.getState().select(PROMPTS_TAB, prompt.column!)}>{prompt.displayName}</button>
        : <span>{prompt.displayName}</span>}
      <span className="os-hint" title={details || undefined}>{!prompt.enabled ? t("ai-prompts-state-off") : parts.length ? parts.join(" · ") : t("ai-prompts-count-none")}</span>
      {prompt.enabled && prompt.issues.map((i) => (
        <p key={`${i.code}|${i.value}`} className={i.blocking ? "os-error" : "os-cfg-warning"} data-issue={i.code}>
          {i.code === "htmlNotStored" ? t("ai-prompts-no-html") : lang === "de" ? i.de : i.en}
        </p>
      ))}
    </li>
  );
}

function Answers({ prompts }: { prompts: PromptView[] }) {
  const t = useT();
  const selection = useDetailSelection((s) => s.selection);
  const urlId = selection.focus ?? selection.urlIds[0];
  const columns = useMemo(() => prompts.flatMap((p) => (p.column ? [p.column, `${p.column} Status`] : [])), [prompts]);
  const [cells, setCells] = useState<Record<string, Cell> | null>(null);
  useEffect(() => {
    let alive = true;
    if (urlId === undefined) setCells(null);
    else void urlCells(urlId, columns).then((c) => alive && setCells(c), () => alive && setCells(null));
    return () => { alive = false; };
  }, [urlId, columns]);
  const text = (v: Cell | undefined) => (typeof v === "boolean" ? t(v ? "ai-prompts-flagged" : "ai-prompts-not-flagged") : v === null || v === undefined ? "" : String(v));
  const shown = prompts.filter((p) => p.column && cells?.[`${p.column} Status`]);
  return (
    <section aria-label={t("ai-prompts-answers")} className="os-ai-prompts-answers">
      <h3>{t("ai-prompts-answers")}</h3>
      {shown.length === 0 && <p className="os-hint">{t(urlId === undefined ? "ai-prompts-select-row" : "ai-prompts-no-answer")}</p>}
      {shown.map((p) => {
        const answer = text(cells![p.column!]);
        return (
          <article key={p.id} data-answer={p.id}>
            <h4>{p.displayName}</h4>
            {answer ? <p className="os-ai-prompts-answer">{answer}</p> : <p className="os-hint">{String(cells![`${p.column} Status`])}</p>}
          </article>
        );
      })}
    </section>
  );
}

export function PromptsPanel() {
  const t = useT();
  const view = usePrompts();
  useCatalogSync(view?.prompts);
  if (!view?.prompts.length) {
    return (
      <EmptyState state={{ code: "NO_DATA_YET" }}>
        <p>{t("ai-prompts-none")}</p>
        <Button data-ai-prompts="edit" onPress={() => openConfig({ anchor: "ai.prompts" })}>{t("ai-prompts-create")}</Button>
      </EmptyState>
    );
  }
  return (
    <>
      <RunBar prompts={view.prompts} />
      <ul className="os-ai-prompts-list" aria-label={t("ai-prompts-title")}>
        {view.prompts.map((p, i) => <PromptRow key={p.id || i} prompt={p} />)}
      </ul>
      <Answers prompts={view.prompts} />
    </>
  );
}
