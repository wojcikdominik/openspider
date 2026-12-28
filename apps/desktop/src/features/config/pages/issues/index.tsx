// Seite „Issues“ (UI-151): Typ, Priorität und „an/aus“ je Issue des Katalogs. Wirkt sofort und auch während eines Crawls.
import "./issues.css";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useT } from "../../../../i18n";
import { filterLabel, tabLabel } from "../../../../i18n/canon";
import { config as configApi } from "../../../../ipc/config";
import { toCmdError } from "../../../../ipc/errors";
import type { IssueCatalogEntry } from "../../../../ipc/gen/IssueCatalogEntry";
import type { IssuePriorityDto } from "../../../../ipc/gen/IssuePriorityDto";
import type { IssueTypeDto } from "../../../../ipc/gen/IssueTypeDto";
import { Banner, Button, SearchField } from "../../../../ui/primitives";
import { messageText, useConfigValue } from "../../frame/context";
import { definePage, f } from "../../frame/definePage";
import { useConfigDialog } from "../../frame/store";
import { change, deviates, effective, issueAnchor, OVERRIDES_PATH, PRIORITIES, reset, rowId, TYPES, type IssueOverride, type IssueSettings } from "./model";

const Row = memo(function Row({ entry, name, now, changed, locked, onChange, onReset }: {
  entry: IssueCatalogEntry;
  name: string;
  now: IssueSettings;
  changed: boolean;
  locked: boolean;
  onChange: (entry: IssueCatalogEntry, patch: Partial<IssueSettings>) => void;
  onReset: (id: string) => void;
}) {
  const t = useT();
  return (
    <tr data-issue={entry.id} data-setting-anchor={issueAnchor(rowId(entry))} data-off={now.enabled ? undefined : "true"}>
      <th scope="row">{name}</th>
      <td>
        {t(`sidebar-type-${entry.type}`)} / {t(`sidebar-priority-${entry.priority}`)}
      </td>
      <td>
        <select aria-label={t("config-issues-type-of", { name })} value={now.type} disabled={locked} onChange={(e) => onChange(entry, { type: e.target.value as IssueTypeDto })}>
          {TYPES.map((v) => <option key={v} value={v}>{t(`sidebar-type-${v}`)}</option>)}
        </select>
      </td>
      <td>
        <select aria-label={t("config-issues-priority-of", { name })} value={now.priority} disabled={locked} onChange={(e) => onChange(entry, { priority: e.target.value as IssuePriorityDto })}>
          {PRIORITIES.map((v) => <option key={v} value={v}>{t(`sidebar-priority-${v}`)}</option>)}
        </select>
      </td>
      <td>
        <input type="checkbox" role="switch" aria-label={t("config-issues-on-of", { name })} checked={now.enabled} disabled={locked} onChange={(e) => onChange(entry, { enabled: e.target.checked })} />
      </td>
      <td>
        {changed && (
          <button type="button" aria-label={t("config-issues-reset-of", { name })} disabled={locked} onClick={() => onReset(entry.id)}>
            {t("config-issues-reset")}
          </button>
        )}
      </td>
    </tr>
  );
});

function IssueTable() {
  const t = useT();
  const { value: list, set, lock, issues } = useConfigValue<IssueOverride[] | undefined>(OVERRIDES_PATH);
  const [catalog, setCatalog] = useState<IssueCatalogEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const table = useRef<HTMLTableElement>(null);
  useEffect(() => {
    const abort = new AbortController();
    configApi.issueCatalog(abort.signal).then(setCatalog, (e: unknown) => {
      if (abort.signal.aborted) return;
      const err = toCmdError(e);
      setError(messageText(t, err.messageKey, err.args, err.detail));
    });
    return () => abort.abort();
  }, [t]);

  // Die Zeilen kommen nach dem Öffnen: Das Sprungziel „Issue anpassen…“ wird erst jetzt gefunden.
  const anchor = useConfigDialog((s) => s.anchor);
  const revision = useConfigDialog((s) => s.revision);
  useEffect(() => {
    if (!catalog || !anchor?.startsWith(`${OVERRIDES_PATH}.`)) return;
    setSearch("");
    const frame = requestAnimationFrame(() => {
      const row = [...(table.current?.querySelectorAll<HTMLElement>("[data-setting-anchor]") ?? [])].find((r) => r.dataset.settingAnchor === anchor);
      row?.scrollIntoView?.({ block: "center" });
      row?.querySelector("select")?.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [catalog, anchor, revision]);

  // Die Zeilen sind gemerkt; die Rückrufe lesen deshalb den jeweils letzten Stand.
  const latest = useRef({ list, set });
  latest.current = { list, set };
  const onChange = useCallback((entry: IssueCatalogEntry, patch: Partial<IssueSettings>) => latest.current.set(change(entry, latest.current.list, patch)), []);
  const onReset = useCallback((id: string) => latest.current.set(reset(latest.current.list, id)), []);

  const named = useMemo(
    () => (catalog ?? []).map((entry) => ({ entry, name: `${tabLabel(t, entry.tab)}: ${filterLabel(t, { id: entry.filter, labelTemplate: entry.labelTemplate })}` })),
    [catalog, t],
  );
  const needle = search.trim().toLocaleLowerCase();
  // Wie im Issues-Tab findet die Suche auch die englischen Namen.
  const rows = named.filter(({ entry, name }) => [name, `${entry.tab}: ${entry.filter}`].some((n) => n.toLocaleLowerCase().includes(needle)));
  const unknown = issues.filter((i) => i.warning).flatMap((i) => {
    const at = /^issues\.overrides\[(\d+)\]/.exec(i.path);
    return at ? [list?.[Number(at[1])]?.id ?? ""] : [];
  });
  return (
    <>
      {error && <Banner kind="error">{error}</Banner>}
      {unknown.length > 0 && <Banner kind="warning">{t("config-issues-unknown", { count: unknown.length, ids: unknown.join(", ") })}</Banner>}
      <div className="os-cfg-issues-tools">
        <SearchField label={t("config-issues-search")} clearLabel={t("config-search-clear")} value={search} onChange={setSearch} onClear={() => setSearch("")} />
        <Button variant="secondary" onPress={() => set(undefined)} isDisabled={lock !== null || !list?.length}>
          {t("config-issues-reset-all")}
        </Button>
      </div>
      {!catalog && !error && <p className="os-hint" role="status">{t("config-loading")}</p>}
      {catalog && (
        <table ref={table} className="os-cfg-table os-cfg-issues" aria-label={t("config-page-issues")}>
          <thead>
            <tr>
              <th scope="col">{t("sidebar-issue-name")}</th>
              <th scope="col">{t("config-issues-standard")}</th>
              <th scope="col">{t("sidebar-type")}</th>
              <th scope="col">{t("sidebar-priority")}</th>
              <th scope="col">{t("config-issues-on")}</th>
              <th scope="col">
                <span className="os-sr-only">{t("config-issues-reset")}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map(({ entry, name }) => (
              <IssueRowOf key={entry.id} entry={entry} name={name} list={list} locked={lock !== null} onChange={onChange} onReset={onReset} />
            ))}
          </tbody>
        </table>
      )}
      {catalog && rows.length === 0 && <p className="os-hint">{t("config-issues-none")}</p>}
    </>
  );
}

/** Rechnet die wirksamen Werte aus und hält das Objekt stabil, solange sich für dieses Issue nichts ändert. */
function IssueRowOf({ list, ...rest }: { entry: IssueCatalogEntry; name: string; list: readonly IssueOverride[] | undefined; locked: boolean; onChange: (entry: IssueCatalogEntry, patch: Partial<IssueSettings>) => void; onReset: (id: string) => void }) {
  const { enabled, type, priority } = effective(rest.entry, list);
  const now = useMemo(() => ({ enabled, type, priority }), [enabled, type, priority]);
  return <Row {...rest} now={now} changed={deviates(rest.entry, list)} />;
}

export const page = definePage({
  id: "issues",
  order: 165,
  anchors: [OVERRIDES_PATH],
  fields: [f(OVERRIDES_PATH, { hidden: true, labelKey: "config-page-issues" })],
  descriptionKey: "config-issues-desc",
  After: IssueTable,
});
