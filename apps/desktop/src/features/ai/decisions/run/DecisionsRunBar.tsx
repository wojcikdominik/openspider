// Leiste „KI-Lauf“ im Bereich des Tabs „AI Decisions“ (M4-D02b): „KI-Analyse starten“ mit deaktivierten Zuständen und
// Hinweisen (08 AI-039, Nachtrag 26.11.2026; AI-020), Option der automatischen Ausführung (`ai.auto_run`), „Stoppen“,
// solange ein KI-Lauf auf der Crawl-Datei läuft (E14 (2)), Kostenbestätigung während des Crawls (E14 (1)),
// „Budget erhöhen und fortsetzen“ (AI-013) mit dem Hinweis bei Sperre (AI-013, Nachtrag 08.12.2026, `../../cost/halted`) und
// „Neu analysieren“ für aktualisierte Fragen (AI-031). Gestartet wird nur über
// `startAiRun` (M4-D05). Ohne Schalter „KI (Vorschau)“ erscheint nichts.
import { useEffect, useMemo, useState } from "react";
import { useLanguageStore, useT } from "../../../../i18n";
import type { CrawlConfigDto } from "../../../../ipc/gen/CrawlConfigDto";
import { useSession } from "../../../../state/session";
import { Button, Checkbox, Dialog, DialogFooter, RadioGroup, TextField } from "../../../../ui/primitives";
import { CostHaltedHint, refreshCostHalted } from "../../cost/halted";
import { useAiPreview } from "../../preview";
import { confirmCrawlCosts, hasPrompts } from "../../prompts/run";
import { useAiRunMessage } from "../../run";
import { RunProblems } from "../../run/problems";
import type { BudgetLimits, ModelRef } from "../../settings/api";
import { storedVersions } from "../api";
import { activeQuestions, outdated } from "../model";
import { autoRunOf, currentLimits, loadConfig, otherModels, raiseCrawlBudget, saveAutoRun, startSelection, stopRun } from "./api";
import { aiOpRunning, availability, microToUsd, usdToMicro } from "./model";
import { useRunStatus } from "./status";
import { useRunDialogs } from "./store";
import "./run.css";

/** Fragen, deren gespeicherte Ergebnisse aus einer älteren Version stammen (AI-031). */
function useOutdatedIds(dto: CrawlConfigDto | null, key: string): string[] {
  const questions = useMemo(() => activeQuestions(dto?.config), [dto]);
  const [ids, setIds] = useState<string[]>([]);
  useEffect(() => {
    let alive = true;
    void (async () => {
      const out: string[] = [];
      for (const q of questions) {
        try {
          if (outdated(q, await storedVersions(`${q.name} Version`))) out.push(q.id);
        } catch {
          // Ohne Ansicht (Tab nicht verfügbar) kein Hinweis.
        }
      }
      if (alive) setIds(out);
    })();
    return () => { alive = false; };
  }, [questions, key]);
  return ids;
}

function BudgetDialog() {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const open = useRunDialogs((s) => s.budget);
  const close = () => useRunDialogs.setState({ budget: false });
  const [limits, setLimits] = useState<BudgetLimits | null>(null);
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    setError(null);
    void currentLimits().then((l) => { setLimits(l); setText(microToUsd(l.crawl, lang)); }, (e: unknown) => setError(String((e as { messageKey?: string })?.messageKey ?? e)));
  }, [open, lang]);
  const micro = usdToMicro(text);
  const confirm = () => {
    if (micro === null || !limits) { setError(t("ai-run-budget-invalid")); return; }
    close();
    // AI-013, Nachtrag 08.12.2026: nach dem Anheben den Kostenstand neu lesen, damit der Hinweis bei Sperre verschwindet.
    void raiseCrawlBudget(limits, micro).then(() => { refreshCostHalted(); return startSelection("budgetExceeded"); }, (e: unknown) => {
      useAiRunMessage.setState({ message: t("ai-run-failed", { detail: String((e as { messageKey?: string })?.messageKey ?? e) }), error: null });
    });
  };
  return <Dialog title={t("ai-run-budget-title")} isOpen={open} onOpenChange={(o) => { if (!o) close(); }} description={t("ai-run-budget-help")}
    footer={<DialogFooter okLabel={t("ai-run-budget-ok")} cancelLabel={t("ai-run-cancel")} onOk={confirm} onCancel={close} okDisabled={!limits || micro === null} />}>
    <TextField label={t("ai-run-budget-field")} value={text} onChange={setText} inputMode="decimal" autoFocus
      error={micro === null && text !== "" ? t("ai-run-budget-invalid") : error} />
  </Dialog>;
}

const modelKey = (m: ModelRef) => `${m.provider}|${m.model}|${m.endpoint}`;

function ModelDialog() {
  const t = useT();
  const open = useRunDialogs((s) => s.model);
  const close = () => useRunDialogs.setState({ model: false });
  const [models, setModels] = useState<ModelRef[] | null>(null);
  const [choice, setChoice] = useState("");
  useEffect(() => {
    if (!open) return;
    setModels(null);
    void otherModels().then((m) => { setModels(m); setChoice(m[0] ? modelKey(m[0]) : ""); }, () => setModels([]));
  }, [open]);
  const picked = models?.find((m) => modelKey(m) === choice) ?? null;
  const confirm = () => {
    if (!picked) return;
    close();
    void startSelection("refusals", [], picked);
  };
  return <Dialog title={t("ai-run-model-title")} isOpen={open} onOpenChange={(o) => { if (!o) close(); }} description={t("ai-run-model-help")}
    footer={<DialogFooter okLabel={t("ai-run-model-ok")} cancelLabel={t("ai-run-cancel")} onOk={confirm} onCancel={close} okDisabled={!picked} />}>
    {models === null ? <p className="os-hint">{t("ai-run-model-loading")}</p>
      : models.length === 0 ? <p className="os-hint" role="status">{t("ai-run-model-none")}</p>
        : <RadioGroup label={t("ai-run-model-field")} value={choice} onChange={setChoice}
          options={models.map((m) => ({ value: modelKey(m), label: `${m.provider} · ${m.model} (${m.endpoint})` }))} />}
  </Dialog>;
}

export function DecisionsRunBar() {
  const t = useT();
  const on = useAiPreview();
  const crawl = useSession((s) => s.crawl);
  const ops = useSession((s) => s.ops);
  const message = useAiRunMessage((s) => s.message);
  const status = useRunStatus(on);
  const [dto, setDto] = useState<CrawlConfigDto | null>(null);
  const [stopping, setStopping] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  useEffect(() => {
    if (!on) return;
    void loadConfig().then(setDto, () => undefined);
  }, [on, crawl?.crawlId]);
  // Während der Crawl läuft, stoppt der Kopf (Crawl samt KI); die Leiste stoppt nur, was danach noch läuft.
  const running = aiOpRunning(ops) || (status.running && crawl?.phase !== "running");
  useEffect(() => { if (!running) setStopping(false); }, [running]);
  const runs = Object.values(ops).filter((o) => o.labelKey === "op-ai-decisions" && o.state === "done").length;
  const outdatedIds = useOutdatedIds(dto, `${crawl?.crawlId ?? ""}:${runs}`);
  if (!on) return null;
  const avail = availability(crawl, t);
  const busy = running ? t("ai-run-bar-busy") : null;
  const startDisabled = !avail.enabled || running;
  const hint = avail.reason ?? busy;
  const awaiting = crawl?.phase === "running" && status.awaitingConfirmation;
  const auto = autoRunOf(dto);
  const stop = () => { setStopping(true); void stopRun().catch(() => setStopping(false)); };
  return <section className="os-ai-run-bar" aria-label={t("ai-run-bar-region")} data-ai-run-bar>
    <div className="os-ai-run-bar-actions">
      <Button variant="primary" isDisabled={startDisabled} onPress={() => void startSelection("open")}
        aria-describedby={hint ? "os-ai-run-bar-hint" : undefined} data-ai-run="start">{t("ai-run-bar-start")}</Button>
      {running && <Button onPress={stop} isDisabled={stopping} data-ai-run="stop">{t(stopping ? "ai-run-bar-stopping" : "ai-run-bar-stop")}</Button>}
      {awaiting && <Button onPress={() => void (hasPrompts(dto?.config) ? confirmCrawlCosts() : startSelection("open"))} data-ai-run="confirm">{t("ai-run-bar-confirm")}</Button>}
      <Button isDisabled={startDisabled} onPress={() => useRunDialogs.setState({ budget: true })} data-ai-run="raise">{t("ai-run-bar-raise")}</Button>
      {outdatedIds.length > 0 && <Button isDisabled={startDisabled} onPress={() => void startSelection("open", outdatedIds)} data-ai-run="reanalyse">
        {t("ai-run-bar-reanalyse")}</Button>}
    </div>
    {hint && <p id="os-ai-run-bar-hint" className="os-ai-run-bar-hint" role="status">{hint}</p>}
    <CostHaltedHint on={on} />
    <Checkbox isSelected={auto} isDisabled={!dto || !crawl || crawl.owner?.controllable === false} onChange={(v) => {
      setSaveError(null);
      void saveAutoRun(v).then(setDto, (e: unknown) => setSaveError(t("ai-run-failed", { detail: String((e as { messageKey?: string })?.messageKey ?? e) })));
    }}>{t("ai-run-bar-auto")}</Checkbox>
    {(message || saveError) && <p className="os-ai-run-bar-message" role="alert">{saveError ?? message}</p>}
    {/* Die `notices` des Laufs zeigt `DecisionsPanel`. */}
    <RunProblems op="op-ai-decisions" />
    <BudgetDialog />
    <ModelDialog />
  </section>;
}
