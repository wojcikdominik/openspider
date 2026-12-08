// Schalter „KI“ und Exportkatalog (05 UI-004, Nachtrag 08.12.2026, Befund A4-16): Die Menüs „Bulk-Export“ und „Berichte“
// (Anwendungsmenü und Menüs im Fenster) und die Auswahl im Dialog „Mehrfachexport“ folgen dem Schalter ohne Neustart und ohne
// Änderung der Crawl-Daten. Der Kern lässt KI-Exporte bei ausgeschaltetem Schalter weg (`ai_preview::shows_name`); bis eine neue
// Ladung da ist, und gegen eine vor dem Wechsel gestartete Ladung, die später eintrifft, blendet das Frontend sie selbst aus.
import type { ExportCatalog } from "../../ipc/gen/ExportCatalog";
import type { ExportGroup } from "../../ipc/gen/ExportGroup";
import { usePrefs } from "../../state/prefs";
import { aiPreviewOn, isAiTab } from "../ai/preview";

/** Export- oder Berichtsname eines KI-Tabs (`AI Decisions:All Answers`), wie `ai_preview::is_ai_name` im Kern. */
export function isAiExportName(name: string): boolean {
  const i = name.indexOf(":");
  return i > 0 && isAiTab(name.slice(0, i));
}

const aiGroup = (g: ExportGroup) => isAiTab(g.key) || g.items.some((i) => isAiExportName(i.name));

/** Gruppen ohne KI-Exporte; Gruppen, die danach leer sind, fallen weg. */
export function withoutAiGroups(groups: readonly ExportGroup[]): ExportGroup[] {
  return groups.flatMap((g) => {
    if (isAiTab(g.key)) return [];
    const items = g.items.filter((i) => !isAiExportName(i.name));
    if (items.length === g.items.length) return [g];
    return items.length ? [{ ...g, items }] : [];
  });
}

/** Der Katalog, wie ihn der Schalter zeigt: aus = ohne KI-Exporte und -Berichte. */
export function catalogForSwitch(catalog: ExportCatalog, aiOn: boolean): ExportCatalog {
  if (aiOn || !hasAiExports(catalog)) return catalog;
  return { ...catalog, bulk: withoutAiGroups(catalog.bulk), reports: withoutAiGroups(catalog.reports) };
}

/** Enthält der Katalog KI-Exporte oder -Berichte? */
export function hasAiExports(catalog: ExportCatalog | null | undefined): boolean {
  return !!catalog && (catalog.bulk.some(aiGroup) || catalog.reports.some(aiGroup));
}

/**
 * Meldet, wann der Exportkatalog neu zu laden ist: bei jedem Wechsel des Schalters (auch aus einem anderen Fenster) und, solange
 * der Schalter an ist, bei jeder weiteren Änderung der Einstellungen, für die `stale()` meldet, dass der geladene Katalog keine
 * KI-Einträge hat oder eine Ladung noch läuft. Die zweite Regel deckt die Bestätigung durch den Kern ab: `usePrefs.patch` zeigt
 * den neuen Stand sofort, eine Ladung direkt nach dem Wechsel kann den Kern noch vor dem Speichern erreichen.
 */
export function onAiSwitchChange(stale: () => boolean, reload: () => void): () => void {
  return usePrefs.subscribe((s, prev) => {
    if (s.dto === prev.dto) return;
    const on = aiPreviewOn(s.dto);
    if (on !== aiPreviewOn(prev.dto) || (on && stale())) reload();
  });
}
