// Eigene KI-Prompts (04 INTEG-162 bis -174): Antworten von `ai.promptsList`, `ai.promptsCheck` und `ai.promptsRun`
// (`crates/os-app/src/commands/ai_prompts.rs`) und die Zellen des Tabs „AI“ für eine URL. Prüfen, benennen und zählen tut der Kern.
import { create } from "zustand";
import { ai } from "../../../ipc/ai";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import { view } from "../../../ipc/view";

export const PROMPTS_TAB = "AI";
export const PROMPTS_OP = "op-ai-prompts";

export interface PromptIssue {
  code: string;
  /** Feld des Prompts; leer = der ganze Eintrag. */
  field: string;
  value: string;
  blocking: boolean;
  de: string;
  en: string;
}

export interface PromptView {
  id: string;
  displayName: string;
  enabled: boolean;
  runnable: boolean;
  /** Name der Ergebnisspalte und des Filters; `null` = der Prompt hat keine. */
  column: string | null;
  version: string | null;
  contentLimit: number | null;
  issues: PromptIssue[];
  statuses: Record<string, number>;
}

export interface PromptsView {
  prompts: PromptView[];
  maxPrompts: number;
  defaultContentChars: number;
  categories: Record<string, string[]>;
  providerNames: Record<string, string>;
  urlDetails: string[];
  placeholders: string[];
  extractors: string[];
}

export type DraftCheck = Pick<PromptsView, "prompts" | "placeholders" | "extractors">;

const as = <T,>(v: JsonValue): T => v as unknown as T;

/** Anzeigenamen je Kennung aus der letzten Liste, für den Kostenvoranschlag (dort heißt die Aufgabe `prompt:<Kennung>`). */
const useNames = create<Record<string, string>>(() => ({}));

/** Aufgabe eines Voranschlags als Anzeigetext. */
export function useTaskLabel(): (task: string) => string {
  const names = useNames();
  return (task) => (task.startsWith("prompt:") ? names[task.slice("prompt:".length)] ?? task : task);
}

export const promptsApi = {
  list: async (signal?: AbortSignal): Promise<PromptsView> => {
    const v = as<PromptsView>(await ai.promptsList(signal));
    useNames.setState(Object.fromEntries(v.prompts.map((p) => [p.id, p.displayName])), true);
    return v;
  },
  /** Prüft einen Entwurf; `config` ist die Konfiguration im Entwurf. */
  check: async (prompts: readonly unknown[], config: unknown, signal?: AbortSignal): Promise<DraftCheck> =>
    as<DraftCheck>(await ai.promptsCheck({ prompts, config } as unknown as JsonValue, signal)),
};

export type Cell = string | number | boolean | null;

/** Zellen des Tabs „AI“ für eine URL; `null`, wenn sie dort keine Zeile hat. */
export async function urlCells(urlId: number, columns: string[]): Promise<Record<string, Cell> | null> {
  if (!columns.length) return {};
  const { viewId, version } = await view.open({ spec: { kind: "tab", tab: PROMPTS_TAB, filter: "All", sort: [] }, columns });
  try {
    const index = await view.locate({ viewId, urlId });
    if (index === null || index === undefined) return null;
    const rows = await view.rows({ viewId, version, offset: index, limit: 1, columns });
    const cells = rows.cells[0];
    return cells ? Object.fromEntries(rows.columns.map((c, i) => [c, cells[i] ?? null])) : null;
  } finally {
    void view.close({ viewId }).catch(() => undefined);
  }
}
