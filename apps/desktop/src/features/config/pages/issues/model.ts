// Anpassungen von Issues (UI-151, `issues.overrides`): reine Logik der Seite „Issues“ und des Kontextmenüs im Issues-Tab.
// Geschrieben wird nur, was vom Katalog abweicht; ohne Abweichung verschwindet die Liste aus der Konfiguration.
import type { IssueCatalogEntry } from "../../../../ipc/gen/IssueCatalogEntry";
import type { IssuePriorityDto } from "../../../../ipc/gen/IssuePriorityDto";
import type { IssueTypeDto } from "../../../../ipc/gen/IssueTypeDto";

export const OVERRIDES_PATH = "issues.overrides";
/** Kennung einer Zeile im Issues-Tab (`IssueRow.id`) zu einem Katalogeintrag. */
export const rowId = (entry: Pick<IssueCatalogEntry, "tab" | "labelTemplate">): string => `${entry.tab}/${entry.labelTemplate}`;
/** Sprungziel eines Issues auf der Seite (`openConfig({ anchor })`), aus der Kennung der Zeile. */
export const issueAnchor = (row: string): string => `${OVERRIDES_PATH}.${row}`;

export const TYPES: readonly IssueTypeDto[] = ["issue", "warning", "opportunity"];
export const PRIORITIES: readonly IssuePriorityDto[] = ["high", "medium", "low"];

/** Ein Eintrag in `[[issues.overrides]]`; Typ und Priorität stehen dort groß geschrieben. */
export interface IssueOverride {
  id: string;
  enabled?: boolean;
  type?: string;
  priority?: string;
}
export interface IssueSettings {
  enabled: boolean;
  type: IssueTypeDto;
  priority: IssuePriorityDto;
}

const capital = (v: string): string => v.charAt(0).toUpperCase() + v.slice(1);
/** Der letzte Eintrag einer Kennung gilt (wie im Kern). */
const entryOf = (list: readonly IssueOverride[] | undefined, id: string) => list?.filter((o) => o.id === id).at(-1);

export function effective(entry: IssueCatalogEntry, list: readonly IssueOverride[] | undefined): IssueSettings {
  const o = entryOf(list, entry.id);
  return {
    enabled: o?.enabled ?? entry.enabled,
    type: (o?.type?.toLowerCase() as IssueTypeDto | undefined) ?? entry.type,
    priority: (o?.priority?.toLowerCase() as IssuePriorityDto | undefined) ?? entry.priority,
  };
}

export function deviates(entry: IssueCatalogEntry, list: readonly IssueOverride[] | undefined): boolean {
  const now = effective(entry, list);
  return now.enabled !== entry.enabled || now.type !== entry.type || now.priority !== entry.priority;
}

/** Neue Liste nach einer Änderung; `undefined` ohne Einträge, damit der Abschnitt entfällt. */
export function change(entry: IssueCatalogEntry, list: readonly IssueOverride[] | undefined, patch: Partial<IssueSettings>): IssueOverride[] | undefined {
  const next = { ...effective(entry, list), ...patch };
  const own: IssueOverride = {
    id: entry.id,
    ...(next.enabled !== entry.enabled && { enabled: next.enabled }),
    ...(next.type !== entry.type && { type: capital(next.type) }),
    ...(next.priority !== entry.priority && { priority: capital(next.priority) }),
  };
  return replaceEntry(list, entry.id, Object.keys(own).length > 1 ? own : null);
}

export const reset = (list: readonly IssueOverride[] | undefined, id: string) => replaceEntry(list, id, null);

function replaceEntry(list: readonly IssueOverride[] | undefined, id: string, own: IssueOverride | null): IssueOverride[] | undefined {
  const rows = list ?? [];
  const at = rows.findIndex((o) => o.id === id);
  const rest = rows.filter((o) => o.id !== id);
  if (own) rest.splice(at < 0 ? rest.length : at, 0, own);
  return rest.length > 0 ? rest : undefined;
}
