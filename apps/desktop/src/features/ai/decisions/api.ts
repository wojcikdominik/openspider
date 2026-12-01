// Datenwege des Tabs „AI Decisions“ (M4-D02a): nur vorhandene Commands – Konfiguration (`config.get`/`config.set`, Profil
// `ai.thresholds`, K4-72) und Ansichten des Tabs (`view.open`/`view.locate`/`view.rows`/`view.close`). Die Werte
// (Spalten, Schwellwerte im SQL) liefert der Kern; die Oberfläche rechnet sie nicht nach.
import { config as configApi } from "../../../ipc/config";
import type { CrawlConfigDto } from "../../../ipc/gen/CrawlConfigDto";
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import { view } from "../../../ipc/view";
import { DECISIONS_TAB, withThresholds, type ProfileThresholds } from "./model";

export async function loadConfig(signal?: AbortSignal): Promise<CrawlConfigDto> {
  return configApi.get(signal);
}

/** Speichert geänderte Schwellwerte der Frage `id` (Profil und Crawl-Datei des Fensters über `config.set`). */
export async function saveThresholds(
  id: string,
  patch: Partial<Record<keyof ProfileThresholds, number | [number, number] | null>>,
): Promise<CrawlConfigDto> {
  const dto = await configApi.get();
  const next: CrawlConfigDto = { ...dto, config: withThresholds(dto.config, id, patch) as JsonValue };
  await configApi.set(next);
  return next;
}

type Cell = string | number | boolean | null;

async function withView<T>(columns: string[], sortColumn: string | null, dir: "asc" | "desc", run: (viewId: string, version: number) => Promise<T>): Promise<T> {
  const handle = await view.open({
    spec: { kind: "tab", tab: DECISIONS_TAB, filter: "All", sort: sortColumn ? [{ column: sortColumn, dir }] : [] },
    columns,
  });
  try {
    return await run(handle.viewId, handle.version);
  } finally {
    void view.close({ viewId: handle.viewId }).catch(() => undefined);
  }
}

/** Kleinste und größte gespeicherte Version in der Spalte `<Q> Version` (leere Werte stehen immer am Ende). */
export async function storedVersions(column: string): Promise<string[]> {
  const first = async (dir: "asc" | "desc") =>
    withView([column], column, dir, async (viewId, version) => {
      const rows = await view.rows({ viewId, version, offset: 0, limit: 1, columns: [column] });
      const v = rows.cells[0]?.[0];
      return typeof v === "string" ? v : null;
    });
  const out = [await first("asc"), await first("desc")].filter((v): v is string => !!v);
  return [...new Set(out)];
}

/** Zellen der Spalten `columns` für die URL `urlId` im Tab „AI Decisions“ (leer, wenn die URL nicht in G liegt). */
export async function urlCells(urlId: number, columns: string[]): Promise<Record<string, Cell> | null> {
  if (!columns.length) return {};
  return withView(columns, null, "asc", async (viewId, version) => {
    const index = await view.locate({ viewId, urlId });
    if (index === null || index === undefined) return null;
    const rows = await view.rows({ viewId, version, offset: index, limit: 1, columns });
    const cells = rows.cells[0];
    if (!cells) return null;
    return Object.fromEntries(rows.columns.map((c, i) => [c, cells[i] ?? null]));
  });
}
