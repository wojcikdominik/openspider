// „Segmente aus Frage erzeugen…“ (08 AI-040, M4-D04): je gewähltem Wert ein Segment mit einer Regel auf die KI-Spalte.
// Zähler sind die Filterzähler des Tabs „AI Decisions“ (AI-037); angelegt wird über die vorhandenen Segmentwege.
import type { FilterCountRow } from "../../../../ipc/gen/FilterCountRow";
import type { SegmentDef } from "../../../../ipc/gen/SegmentDef";
import { fromGroups, NAME_MAX, newSegment, renumber } from "../../../segments-dialog/model";
import { DECISIONS_TAB, type QuestionInfo } from "../model";

/** Ein Wert der Frage mit seinem Segment. */
export interface ValueOption {
  value: string;
  /** Name des Segments: „AI Page Type: product“, für `true` nur der Name der Frage. */
  name: string;
  /** Spalte der Regel. */
  column: string;
  /** URLs laut Filterzähler. */
  count: number;
}

const FILTER_VALUE: Record<string, string> = { true: "True", false: "False" };

/** Werte der Frage mit mindestens einer URL, in der Reihenfolge der Definition. */
export function valueOptions(q: QuestionInfo, values: readonly string[], counts: readonly FilterCountRow[]): ValueOption[] {
  const column = q.type === "score" ? `${q.name} Level` : q.name;
  return (q.type === "predicate" ? ["true", "false"] : values).flatMap((value) => {
    const filter = `${q.name}: ${q.type === "predicate" ? FILTER_VALUE[value] : value}`;
    const count = counts.find((c) => c.tab === DECISIONS_TAB && c.filter.id === filter)?.filter.count ?? 0;
    return count > 0 ? [{ value, name: value === "true" && q.type === "predicate" ? q.name : `${q.name}: ${value}`, column, count }] : [];
  });
}

/** Werte bzw. Stufen einer Frage aus ihrer Definition (Dateiform, AI-030: `choices[].value`, `levels[].label`). */
export function definitionValues(definition: unknown): string[] {
  const d = (definition ?? {}) as { choices?: { value?: unknown }[]; levels?: { label?: unknown }[] };
  const names = [...(d.choices ?? []).map((c) => c.value), ...(d.levels ?? []).map((l) => l.label)];
  return names.filter((v): v is string => typeof v === "string");
}

export interface Planned {
  segments: SegmentDef[];
  added: string[];
  /** Werte, zu denen es schon ein Segment dieses Namens gibt, oder deren Name zu lang ist. */
  skipped: string[];
}

/** Hängt die Segmente ans Ende der Liste: Segmente des Nutzers behalten Vorrang (erstes passendes gewinnt, CRAWL-134). */
export function appendSegments(existing: readonly SegmentDef[], options: readonly ValueOption[]): Planned {
  const segments = renumber([...existing].sort((a, b) => a.order - b.order));
  const added: string[] = [];
  const skipped: string[] = [];
  for (const o of options) {
    const taken = segments.some((s) => s.name.trim().toLowerCase() === o.name.trim().toLowerCase());
    if (taken || [...o.name].length > NAME_MAX) {
      skipped.push(o.name);
      continue;
    }
    segments.push({ ...newSegment(segments, o.name), rules: fromGroups([[{ column: o.column, op: "equals", value: o.value }]]) });
    added.push(o.name);
  }
  return { segments, added, skipped };
}
