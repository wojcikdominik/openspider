// Richtlinie (AI-019: „Keine Einschränkung“ / „EU-Verarbeitung erzwingen“ / „Nur lokal“, Standard keine Einschränkung) und
// Crawl-Budget (AI-013, Standard 5,00 USD nach E-5 a; „Unbegrenzt“ nur über die ausdrückliche Checkbox mit Warnhinweis;
// Teilbudget „KI gesamt“; Warnschwelle 80 %) im Konfigurationsdialog, Seite „KI“ (Entwurf `ai.policy`, `ai.budget`).
// M4-N01 C11 (AI-013, Nachtrag 28.11.2026, K4-46): Teilbudgets je Aufgabentyp in `ai.budget.tasks.ai.<aufgabe>`.
import { useEffect, useState } from "react";
import { useFormat, useT } from "../../../i18n";
import { Checkbox, RadioGroup, TextField } from "../../../ui/primitives";
import { useConfig } from "../../config/frame/context";
import { parseUsd, usd } from "../cost/format";
import { aiApi, offeredRows, type BudgetLimits, type Policy, type TaskId } from "./api";

export const POLICIES: readonly Policy[] = ["unrestricted", "eu-only", "local-only"];

export function PolicySetting() {
  const t = useT();
  const { draft } = useConfig();
  const value = (draft.get<string>("ai.policy") ?? "unrestricted") as Policy;
  return (
    <section aria-labelledby="ai-policy-heading" data-ai-policy-setting data-setting-anchor="ai.policy">
      <h4 id="ai-policy-heading" className="os-settings-heading">{t("ai-policy-title")}</h4>
      <RadioGroup
        label={t("ai-policy-label")}
        value={value}
        onChange={(v) => draft.set("ai.policy", v)}
        options={POLICIES.map((p) => ({ value: p, label: t(`ai-policy-${p}`) }))}
      />
      <p className="os-hint" data-ai-policy-hint={value}>{t(`ai-policy-${value}-hint`)}</p>
    </section>
  );
}

const DEFAULT_BUDGET: BudgetLimits = { crawl: 5_000_000, unlimited: false, areas: {}, tasks: {}, warning_percent: 80 };

function UsdField({ label, micro, onChange, allowEmpty, hint }: { label: string; micro: number | null; onChange: (v: number | null) => void; allowEmpty: boolean; hint?: string }) {
  const t = useT();
  const fmt = useFormat();
  const shown = micro === null ? "" : usd(micro, fmt.lang);
  const [text, setText] = useState(shown);
  const [error, setError] = useState<string | null>(null);
  // 08 AI-037, Nachtrag A4-15 (AI-013): Während der Eingabe steht genau der getippte Text im Feld; ein gültiger Wert geht
  // sofort in den Entwurf, die übliche Schreibweise (vier Nachkommastellen) erst nach dem Verlassen. Ändert sich der Wert von
  // außen (Profil geladen), folgt das Feld, sofern es nicht den Fokus hat – beim Rendern statt in einem Effekt, damit keine
  // Eingabe vor dem Effekt verloren geht (wie fix-decisions-threshold-race). Der Wert, den die eigene Eingabe in den Entwurf
  // gegeben hat (`own`), ersetzt den getippten Text nie.
  const [focused, setFocused] = useState(false);
  const [own, setOwn] = useState<number | null | undefined>(undefined);
  const [synced, setSynced] = useState(shown);
  if (synced !== shown) {
    setSynced(shown);
    if (!focused && micro !== own) {
      setText(shown);
      setError(null);
    }
  }
  const emit = (v: number | null) => {
    setError(null);
    setOwn(v);
    onChange(v);
  };
  return (
    <div
      data-ai-usd-field
      onFocus={() => setFocused(true)}
      onBlur={() => {
        setFocused(false);
        setOwn(undefined);
        // Gültiger Text → der Wert des Entwurfs in der üblichen Schreibweise; ein ungültiger bleibt mit Meldung stehen.
        if (error === null) setText(shown);
      }}
    >
      <TextField
        label={label}
        value={text}
        inputMode="decimal"
        description={hint}
        error={error}
        onChange={(v) => {
          setText(v);
          if (v.trim() === "" && allowEmpty) return emit(null);
          const parsed = parseUsd(v, fmt.lang);
          if (parsed === null) setError(t("ai-settings-usd-invalid"));
          else emit(parsed);
        }}
      />
    </div>
  );
}

/** Aufgabentypen wie in der Modellwahl (Zeilen des Kerns zu `ai.settingsSet` mit dem Entwurf `ai`). */
function useTaskIds(draftAi: unknown): TaskId[] {
  const [tasks, setTasks] = useState<TaskId[]>([]);
  useEffect(() => {
    let alive = true;
    aiApi
      .evaluate(draftAi)
      .then((r) => alive && setTasks(offeredRows(r.tasks).map((row) => row.task)))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- die Liste der Aufgabentypen hängt nicht vom Entwurf ab
  }, []);
  return tasks;
}

/** Teilbudgets je Aufgabentyp (AI-013, K4-46): leer = kein Teilbudget, Eingaberegeln wie „KI gesamt“. */
function TaskBudgets({ budget, set }: { budget: BudgetLimits; set: (change: Partial<BudgetLimits>) => void }) {
  const t = useT();
  const { draft } = useConfig();
  const tasks = useTaskIds(draft.get<unknown>("ai"));
  if (tasks.length === 0) return null;
  const limits = budget.tasks.ai ?? {};
  return (
    <fieldset className="os-ai-fieldset" data-ai-task-budgets>
      <legend>{t("ai-budget-tasks")}</legend>
      <p className="os-hint">{t("ai-budget-tasks-hint")}</p>
      {tasks.map((task) => (
        <UsdField
          key={task}
          label={t("ai-budget-task", { task })}
          micro={limits[task] ?? null}
          allowEmpty
          onChange={(v) => {
            const ai = { ...limits };
            if (v === null) delete ai[task];
            else ai[task] = v;
            const next = { ...budget.tasks };
            if (Object.keys(ai).length === 0) delete next.ai;
            else next.ai = ai;
            set({ tasks: next });
          }}
        />
      ))}
    </fieldset>
  );
}

export function BudgetSetting() {
  const t = useT();
  const { draft } = useConfig();
  const budget = { ...DEFAULT_BUDGET, ...(draft.get<BudgetLimits>("ai.budget") ?? {}) };
  const set = (change: Partial<BudgetLimits>) => draft.set("ai.budget", { ...budget, ...change });
  const aiTotal = budget.areas.ai ?? null;
  const [percentText, setPercentText] = useState(String(budget.warning_percent));
  const [percentError, setPercentError] = useState<string | null>(null);
  return (
    <section aria-labelledby="ai-budget-heading" data-ai-budget-setting data-setting-anchor="ai.budget">
      <h4 id="ai-budget-heading" className="os-settings-heading">{t("ai-budget-title")}</h4>
      <UsdField label={t("ai-budget-crawl")} micro={budget.crawl} allowEmpty={false} hint={t("ai-budget-crawl-hint")} onChange={(v) => v !== null && set({ crawl: v })} />
      <Checkbox isSelected={budget.unlimited} onChange={(v) => set({ unlimited: v })}>{t("ai-budget-unlimited")}</Checkbox>
      {budget.unlimited && <p className="os-hint os-ai-warning" role="note" data-ai-unlimited-warning>{t("ai-budget-unlimited-warning")}</p>}
      <UsdField
        label={t("ai-budget-ai-total")}
        micro={aiTotal}
        allowEmpty
        hint={t("ai-budget-ai-total-hint")}
        onChange={(v) => {
          const areas = { ...budget.areas };
          if (v === null) delete areas.ai;
          else areas.ai = v;
          set({ areas });
        }}
      />
      <TaskBudgets budget={budget} set={set} />
      <TextField
        label={t("ai-budget-warning")}
        value={percentText}
        inputMode="numeric"
        error={percentError}
        onChange={(v) => {
          setPercentText(v);
          const n = Number(v);
          if (/^\d+$/.test(v.trim()) && n >= 0 && n <= 100) {
            setPercentError(null);
            set({ warning_percent: n });
          } else setPercentError(t("ai-budget-warning-invalid"));
        }}
      />
    </section>
  );
}
