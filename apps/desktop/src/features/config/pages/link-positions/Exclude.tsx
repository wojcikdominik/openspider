// Abschnitt „Nicht verfolgen“ (INTEG-085): Regeln, deren Links gespeichert, aber nicht verfolgt werden, mit der
// Trefferzahl des geöffneten Crawls als Vorschau (gerechnet vom Kern mit dem Entwurf).
import { useEffect, useState } from "react";
import { useFormat, useT } from "../../../../i18n";
import { config } from "../../../../ipc/config";
import { useConfig, useConfigValue } from "../../frame/context";
import { FieldFrame } from "../../frame/fields";
import { useDebouncedValue } from "../../frame/hooks";
import { Action, Choice, Input, RowActions, RowIssues, moveRow } from "../custom-search/shared";

export interface ExcludeRule { name: string; positions: string[]; path_contains: string[]; allow_url: string; scope: "internal" | "all" }
export const EXCLUDE_PATH = "link_positions.exclude";
const NO_RULES: ExcludeRule[] = [];

/** Trefferzahl je Regel; `undefined` = noch keine Antwort oder Muster ungültig, `null` = keine gespeicherten Link-Pfade. */
function useHits(rules: ExcludeRule[]): number[] | null | undefined {
  const { draft } = useConfig();
  const key = useDebouncedValue(rules.length ? JSON.stringify(draft.get("link_positions")) : "", 200);
  const [hits, setHits] = useState<number[] | null>();
  useEffect(() => {
    setHits(undefined);
    const dto = key ? draft.toDto() : null;
    if (!dto) return;
    const controller = new AbortController();
    void config.positionRulePreview(dto, controller.signal).then(r => { if (!controller.signal.aborted) setHits(r.links); }).catch(() => undefined);
    return () => controller.abort();
    // `draft` wechselt mit jeder Prüfung; gerechnet wird nur bei geänderten Regeln.
  }, [key]);
  return hits;
}

export function Exclude() {
  const t = useT(); const format = useFormat();
  const { value, set, lock } = useConfigValue<ExcludeRule[] | undefined>(EXCLUDE_PATH); const rules = value ?? NO_RULES; const disabled = !!lock;
  const names = [...new Set((useConfigValue<{ position: string }[] | undefined>("link_positions.rules").value ?? []).map(r => r.position).filter(p => p.trim()))];
  const hits = useHits(rules);
  const update = (i: number, p: Partial<ExcludeRule>) => set(rules.map((r, n) => n === i ? { ...r, ...p } : r));
  return <FieldFrame path={EXCLUDE_PATH} showIssues={false}><p className="os-hint">{t("fach-exclude-hint")}</p>{rules.map((r, i) => <fieldset key={i} className="os-cfg-group"><legend>{r.name || t("fach-exclude-rule", { n: i + 1 })}</legend>
    <Input label={t("fach-name")} path={`${EXCLUDE_PATH}[${i}].name`} value={r.name} onChange={name => update(i, { name })} disabled={disabled} />
    <div className="os-cfg-inline" role="group" aria-label={t("fach-exclude-positions")}>{[...new Set([...names, ...r.positions])].map(p => <label key={p}><input type="checkbox" checked={r.positions.includes(p)} disabled={disabled}
      onChange={e => update(i, { positions: e.target.checked ? [...r.positions, p] : r.positions.filter(x => x !== p) })} />{p}</label>)}</div>
    <Input multiline label={t("fach-exclude-paths")} path={`${EXCLUDE_PATH}[${i}].path_contains`} value={r.path_contains.join("\n")} onChange={v => update(i, { path_contains: v === "" ? [] : v.split(/\r?\n/) })} disabled={disabled} />
    <Input label={t("fach-exclude-allow")} path={`${EXCLUDE_PATH}[${i}].allow_url`} value={r.allow_url} onChange={allow_url => update(i, { allow_url })} disabled={disabled} />
    <Choice label={t("fach-exclude-scope")} value={r.scope} options={["internal", "all"]} onChange={v => update(i, { scope: v as ExcludeRule["scope"] })} disabled={disabled} />
    <RowIssues path={`${EXCLUDE_PATH}[${i}]`} />
    {hits !== undefined && <p className="os-hint" role="status">{hits ? t("fach-exclude-hits", { count: format.integer(hits[i] ?? 0) }) : t("fach-exclude-no-paths")}</p>}
    <RowActions index={i} count={rules.length} disabled={disabled} remove={() => set(rules.filter((_, n) => n !== i))} move={to => set(moveRow(rules, i, to))} />
  </fieldset>)}<Action disabled={disabled} onClick={() => set([...rules, { name: "", positions: [], path_contains: [], allow_url: "", scope: "internal" }])}>{t("fach-exclude-add")}</Action></FieldFrame>;
}
