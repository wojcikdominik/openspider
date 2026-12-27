// Dropdown „Ausführung“ je Frage (08 AI-035; M4-D06b): „automatisch“, „immer Decisions API“ oder „immer strukturierte Ausgabe
// mit Modell X“. Der Wert steht im Profil (`ai.routing.<id>`), nicht in der Fragendatei; deshalb liegt das Feld außerhalb von
// Formular und JSON-Ansicht. Wählbar sind die Modelle, die der Kern für die Aufgabe der Frage als zuweisbar meldet.
import { useEffect, useState } from "react";
import { useT } from "../../../i18n";
import { Select } from "../../../ui/primitives";
import { aiApi, type ModelRef, type TaskRow } from "../settings/api";
import { refKey, refLabel } from "../settings/TaskTable";
import type { QuestionRouting } from "./api";

const keyOf = (r: QuestionRouting): string => (r.mode === "structured-output" && r.model ? refKey(r.model as ModelRef) : r.mode);

export const AUTOMATIC: QuestionRouting = { mode: "automatic" };

/** Aufgabenzeilen mit den wählbaren Modellen; `null`, solange sie laden, leer ohne Auskunft des Kerns. */
export function useRoutingTasks(): TaskRow[] | null {
  const [tasks, setTasks] = useState<TaskRow[] | null>(null);
  useEffect(() => {
    let alive = true;
    aiApi
      .settings()
      .then((v) => alive && setTasks(v.tasks))
      .catch(() => alive && setTasks([]));
    return () => {
      alive = false;
    };
  }, []);
  return tasks;
}

export function RoutingSelect({ value, subject, tasks, label, error, compact = false, onChange }: {
  value: QuestionRouting;
  subject: string;
  /** Aus [`useRoutingTasks`] (einmal je Dialog). */
  tasks: TaskRow[] | null;
  /** Beschriftung; Standard „Ausführung“. */
  label?: string;
  error?: string;
  /** Ohne Hinweise (Zeile der Bibliothek; dort stehen sie einmal über der Tabelle). */
  compact?: boolean;
  onChange: (next: QuestionRouting) => void;
}) {
  const t = useT();
  const row = tasks?.find((r) => r.task === (subject === "image" ? "decision-vision" : "decision"));
  const models: ModelRef[] = (row?.models ?? [])
    .filter((m) => m.assignable && m.endpoint !== "decisions" && m.endpoint !== "embeddings")
    .map(({ provider, model, endpoint }) => ({ provider, model, endpoint }));
  // Ein gespeichertes Modell bleibt sichtbar, auch wenn es gerade nicht in der Liste steht.
  const stored = value.mode === "structured-output" ? (value.model as ModelRef | undefined) : undefined;
  if (stored && !models.some((m) => refKey(m) === refKey(stored))) models.push(stored);
  const options = [
    { value: "automatic", label: t("ai-q-routing-automatic") },
    { value: "decisions-api", label: t("ai-q-routing-decisions") },
    ...models.map((m) => ({ value: refKey(m), label: t("ai-q-routing-structured", { model: refLabel(m) }) })),
  ];
  // Ein Profileintrag ohne Modell ist unvollständig; er bleibt als solcher sichtbar.
  if (value.mode === "structured-output" && !value.model) options.push({ value: "structured-output", label: t("ai-q-routing-incomplete") });
  return (
    <div data-ai-question-routing>
      <Select
        label={label ?? t("ai-q-routing")}
        value={keyOf(value)}
        options={options}
        onChange={(v) => {
          const model = models.find((m) => refKey(m) === v);
          if (model) onChange({ mode: "structured-output", model });
          else if (v === "automatic" || v === "decisions-api") onChange({ mode: v });
        }}
      />
      {!compact && <p className="os-hint">{t("ai-q-routing-hint")}</p>}
      {!compact && tasks !== null && models.length === 0 && <p className="os-hint">{t("ai-q-routing-no-models")}</p>}
      {error && <p className="os-field-error">{error}</p>}
    </div>
  );
}
