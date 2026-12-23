// Embeddings auf der Konfigurationsseite „KI“ (INTEG-180, INTEG-184): Hauptschalter, Teilfunktionen, Schwellen, Regeln. Anbieter und
// Modell stehen in der Modellwahl derselben Seite (Aufgabe `embedding`).
import { useId, useState } from "react";
import { useLanguageStore, useT } from "../../../i18n";
import { Button, Checkbox } from "../../../ui/primitives";
import { useConfig } from "../../config/frame/context";
import { Action, Input, RowActions, RowIssues, moveRow } from "../../config/pages/custom-search/shared";
import "./semantic.css";

type Mode = "include" | "exclude";
interface Rule { mode: Mode; regex: string }
interface PairRule { source_regex: string; target_regex: string }

/** Wert des Entwurfs mit Setzer. */
function useDraft<T>(path: string): { value: T | undefined; set: (value: T) => void } {
  const { draft } = useConfig();
  return { value: draft.get<T>(path), set: (value) => draft.set(path, value) };
}

function Toggle({ path, label, disabled = false }: { path: string; label: string; disabled?: boolean }) {
  const { value, set } = useDraft<boolean>(path);
  return <div data-setting-anchor={path}><Checkbox isSelected={value === true} isDisabled={disabled} onChange={set}>{label}</Checkbox></div>;
}

/** Eigene Prompts der Kategorie Embeddings aus dem Entwurf; ohne Namen steht die Kennung da (INTEG-166). */
export function embeddingPrompts(prompts: readonly unknown[]): { id: string; name: string }[] {
  return prompts.flatMap((p) => {
    const def = p as { id?: unknown; name?: unknown; category?: unknown } | null;
    if (typeof def?.id !== "string" || def.category !== "embeddings") return [];
    return [{ id: def.id, name: typeof def.name === "string" && def.name.trim() ? def.name.trim() : def.id }];
  });
}

/** Dezimalzahl mit Punkt oder Komma; was außerhalb der Grenzen liegt, lehnt das Feld mit Meldung ab und behält den alten Wert. */
export function parseThreshold(text: string, min: number, max: number): number | null {
  const value = /^\s*\d*[.,]?\d+\s*$/.test(text) ? Number(text.trim().replace(",", ".")) : NaN;
  return value >= min && value <= max ? value : null;
}

function Threshold({ path, label, min, max, disabled }: { path: string; label: string; min: number; max: number; disabled: boolean }) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const id = useId();
  const { value, set } = useDraft<number>(path);
  const [text, setText] = useState<string | null>(null);
  const invalid = text !== null && parseThreshold(text, min, max) === null;
  const number = (n: number) => new Intl.NumberFormat(lang, { minimumFractionDigits: 2, maximumFractionDigits: 6, useGrouping: false }).format(n);
  return <div data-setting-anchor={path}>
    <label className="os-label" htmlFor={id}>{label}
      <input id={id} className="os-input" inputMode="decimal" disabled={disabled} value={text ?? number(value ?? min)}
        aria-invalid={invalid || undefined} aria-describedby={`${id}-hint`}
        onChange={(e) => { setText(e.target.value); const next = parseThreshold(e.target.value, min, max); if (next !== null) set(next); }}
        onBlur={() => { if (!invalid) setText(null); }} />
    </label>
    <p id={`${id}-hint`} className={invalid ? "os-error" : "os-hint"} role={invalid ? "alert" : undefined}>{t(invalid ? "semantic-threshold-invalid" : "semantic-threshold-range", { min: number(min), max: number(max) })}</p>
  </div>;
}

/** Fehlende Speicher-Einstellungen wie `CrawlConfig::missing_embedding_text` im Kern: `null` = Seitentexte sind da. */
export function missingText(get: (path: string) => unknown): "html" | "rendered" | "both" | null {
  if (get("ai.store_inputs") !== false) return null;
  const html = get("extraction.store_html") === true;
  if (get("rendering.mode") !== "javascript") return html ? null : "html";
  const rendered = get("extraction.store_rendered_html") === true;
  return html ? (rendered ? null : "rendered") : rendered ? "html" : "both";
}

function Rules({ disabled }: { disabled: boolean }) {
  const t = useT();
  const { value = [], set } = useDraft<Rule[]>("embeddings.rules");
  const update = (i: number, change: Partial<Rule>) => set(value.map((r, n) => (n === i ? { ...r, ...change } : r)));
  return <fieldset className="os-cfg-group" data-setting-anchor="embeddings.rules"><legend>{t("semantic-rules")}</legend>
    <p className="os-hint">{t("semantic-rules-hint")}</p>
    {value.map((r, i) => <div key={i} className="os-cfg-group">
      <label className="os-label">{t("semantic-rule-mode")}
        <select className="os-input" disabled={disabled} value={r.mode} onChange={(e) => update(i, { mode: e.target.value as Mode })}>
          <option value="include">{t("semantic-rule-include")}</option><option value="exclude">{t("semantic-rule-exclude")}</option>
        </select></label>
      <Input label={t("semantic-rule-regex")} value={r.regex} disabled={disabled} path={`embeddings.rules[${i}].regex`} onChange={(regex) => update(i, { regex })} />
      <RowIssues path={`embeddings.rules[${i}]`} />
      <RowActions index={i} count={value.length} disabled={disabled} remove={() => set(value.filter((_, n) => n !== i))} move={(to) => set(moveRow(value, i, to))} />
    </div>)}
    <Action disabled={disabled} onClick={() => set([...value, { mode: "exclude", regex: "" }])}>{t("semantic-rule-add")}</Action>
  </fieldset>;
}

function PairRules({ disabled }: { disabled: boolean }) {
  const t = useT();
  const { value = [], set } = useDraft<PairRule[]>("embeddings.pair_rules");
  const update = (i: number, change: Partial<PairRule>) => set(value.map((r, n) => (n === i ? { ...r, ...change } : r)));
  return <fieldset className="os-cfg-group" data-setting-anchor="embeddings.pair_rules"><legend>{t("semantic-pairs")}</legend>
    <p className="os-hint">{t("semantic-pairs-hint")}</p>
    {value.map((r, i) => <div key={i} className="os-cfg-group">
      <Input label={t("semantic-pair-source")} value={r.source_regex} disabled={disabled} path={`embeddings.pair_rules[${i}].source_regex`} onChange={(source_regex) => update(i, { source_regex })} />
      <Input label={t("semantic-pair-target")} value={r.target_regex} disabled={disabled} path={`embeddings.pair_rules[${i}].target_regex`} onChange={(target_regex) => update(i, { target_regex })} />
      <RowIssues path={`embeddings.pair_rules[${i}]`} />
      <RowActions index={i} count={value.length} disabled={disabled} remove={() => set(value.filter((_, n) => n !== i))} move={(to) => set(moveRow(value, i, to))} />
    </div>)}
    <Action disabled={disabled} onClick={() => set([...value, { source_regex: "", target_regex: "" }])}>{t("semantic-pair-add")}</Action>
  </fieldset>;
}

export function EmbeddingsSettings() {
  const t = useT();
  const { draft } = useConfig();
  const on = draft.get<boolean>("embeddings.enabled") === true;
  const source = draft.get<string>("embeddings.source_prompt") ?? "";
  const prompts = embeddingPrompts(draft.get<unknown[]>("ai.prompts") ?? []);
  // Ein eigener Prompt bestimmt seine Eingabe selbst und braucht nicht unbedingt einen Seitentext.
  const missing = source ? null : missingText((path) => draft.get(path));
  return <section aria-labelledby="ai-embeddings-heading" data-embeddings-settings>
    <h4 id="ai-embeddings-heading" className="os-settings-heading">{t("semantic-settings-title")}</h4>
    <Toggle path="embeddings.enabled" label={t("semantic-enabled")} />
    <p className="os-hint">{t("semantic-enabled-hint")}</p>
    {on && missing && <div className="os-semantic-warning" role="alert" data-embeddings-missing-text={missing}>
      <p className="os-error">{t(`semantic-needs-${missing}`)}</p>
      <Button variant="secondary" onPress={() => {
        if (missing !== "rendered") draft.set("extraction.store_html", true);
        if (missing !== "html") draft.set("extraction.store_rendered_html", true);
      }}>{t("semantic-store-html")}</Button>
      <Button variant="secondary" onPress={() => draft.set("ai.store_inputs", true)}>{t("semantic-store-inputs")}</Button>
    </div>}
    <div data-setting-anchor="embeddings.source_prompt">
      <label className="os-label">{t("semantic-source")}
        <select className="os-input" disabled={!on} value={source} onChange={(e) => draft.set("embeddings.source_prompt", e.target.value || null)}>
          <option value="">{t("semantic-source-default")}</option>
          {prompts.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          {source && !prompts.some((p) => p.id === source) && <option value={source}>{t("semantic-source-unknown", { prompt: source })}</option>}
        </select></label>
      {source && <p className="os-hint">{t("semantic-source-own-hint")}</p>}
    </div>
    <Toggle path="embeddings.similarity_enabled" label={t("semantic-similarity")} disabled={!on} />
    <Threshold path="embeddings.similarity_threshold" label={t("semantic-similarity-threshold")} min={0.5} max={1} disabled={!on} />
    <Toggle path="embeddings.low_relevance_enabled" label={t("semantic-relevance")} disabled={!on} />
    <Threshold path="embeddings.low_relevance_threshold" label={t("semantic-relevance-threshold")} min={0} max={1} disabled={!on} />
    <Toggle path="embeddings.only_indexable" label={t("semantic-only-indexable")} disabled={!on} />
    <Rules disabled={!on} />
    <Toggle path="embeddings.compare_within_rule" label={t("semantic-within-rule")} disabled={!on} />
    <PairRules disabled={!on} />
  </section>;
}
