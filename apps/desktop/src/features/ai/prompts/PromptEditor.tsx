// Editor eines Prompts (04 INTEG-162 bis -166, -172, -175, -190). Alle Werte gehen unverändert in den Entwurf; geprüft wird im Kern.
import { useId, useRef, useState, type Ref } from "react";
import { useLanguageStore, useT } from "../../../i18n";
import { Button, Checkbox, Select, TextField } from "../../../ui/primitives";
import { useConfig } from "../../config/frame/context";
import { CLOUD_MARK } from "../settings/api";
import type { PromptIssue, PromptView } from "./api";
import { dimensionsOf, inputOf, inputsFor, isDimensions, limitOn, type InputType, type PromptDraft, type SendEmptyInput, withDimensions } from "./model";
import { ParameterRows } from "./ParameterRows";

export interface EditorLists {
  categories: Record<string, string[]>;
  providerNames: Record<string, string>;
  urlDetails: string[];
  placeholders: string[];
  extractors: string[];
  segments: string[];
  defaultContentChars: number;
  modelsFor: (provider: string, category: string) => string[];
  /** Rechnet das Modell in Ollamas Cloud (08 AI-006)? Solche Modelle sind nie vorbelegt. */
  isCloud?: (provider: string, model: string) => boolean;
}

const CATEGORIES = ["chat", "embeddings", "moderation"];
const NONE = "__none";
const EMPTY: readonly SendEmptyInput[] = ["inherit", "send", "skip"];

/** Befunde des Kerns; zu fehlendem gespeicherten HTML der Weg zur Einstellung (INTEG-162). */
export function IssueList({ issues, id }: { issues: readonly PromptIssue[]; id?: string }) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const { goto } = useConfig();
  if (!issues.length) return null;
  return (
    <div id={id} role="status" className="os-ai-prompt-issues">
      {issues.map((i) => {
        const noHtml = i.code === "htmlNotStored";
        return (
          <div key={`${i.code}|${i.value}`} className="os-cfg-inline" data-issue={i.code}>
            <p className={i.blocking ? "os-error" : "os-cfg-warning"}>{noHtml ? t("ai-prompts-no-html") : lang === "de" ? i.de : i.en}</p>
            {noHtml && <Button onPress={() => goto(i.value.split(" + ")[0]!)}>{t("ai-prompts-open-html")}</Button>}
          </div>
        );
      })}
    </div>
  );
}

/** Textfeld mit Vorschlägen; andere Eingaben bleiben möglich. */
function ModelField({ value, options, isCloud, disabled, issues, onChange }: { value: string; options: string[]; isCloud: (model: string) => boolean; disabled: boolean; issues: PromptIssue[]; onChange: (v: string) => void }) {
  const t = useT();
  const id = useId();
  return (
    <div className="os-field">
      <label className="os-label" htmlFor={id}>{t("ai-prompts-model")}</label>
      <input
        id={id}
        className="os-input"
        list={`${id}-list`}
        value={value}
        disabled={disabled}
        spellCheck={false}
        aria-invalid={issues.length > 0 || undefined}
        aria-describedby={issues.length ? `${id}-issues` : undefined}
        onChange={(e) => onChange(e.target.value)}
      />
      <datalist id={`${id}-list`}>{options.map((m) => <option key={m} value={m} label={isCloud(m) ? `${m} · ${CLOUD_MARK}` : undefined} />)}</datalist>
      {isCloud(value) && <p className="os-hint" data-ai-cloud>{t("ai-prompts-model-cloud")}</p>}
      <IssueList id={`${id}-issues`} issues={issues} />
    </div>
  );
}

function TextArea({ label, value, rows, disabled, issues = [], hint, onChange, inputRef }: {
  label: string;
  value: string;
  rows: number;
  disabled: boolean;
  issues?: PromptIssue[];
  hint?: string;
  onChange: (v: string) => void;
  inputRef?: Ref<HTMLTextAreaElement>;
}) {
  const id = useId();
  const described = [hint && `${id}-hint`, issues.length && `${id}-issues`].filter(Boolean).join(" ");
  return (
    <div className="os-field">
      <label className="os-label" htmlFor={id}>{label}</label>
      <textarea
        id={id}
        ref={inputRef}
        className="os-input os-ai-prompt-text"
        rows={rows}
        value={value}
        disabled={disabled}
        aria-invalid={issues.length > 0 || undefined}
        aria-describedby={described || undefined}
        onChange={(e) => onChange(e.target.value)}
      />
      {hint && <p id={`${id}-hint`} className="os-hint">{hint}</p>}
      <IssueList id={`${id}-issues`} issues={issues} />
    </div>
  );
}

export function PromptEditor({ prompt, view, lists, disabled, onChange }: {
  prompt: PromptDraft;
  view: PromptView | undefined;
  lists: EditorLists;
  disabled: boolean;
  onChange: (next: PromptDraft) => void;
}) {
  const t = useT();
  const textRef = useRef<HTMLTextAreaElement>(null);
  const [moreOpen] = useState(!!prompt.systemPrompt || prompt.parameters?.some((p) => prompt.category !== "embeddings" || !isDimensions(p)) || !!prompt.segment || (prompt.sendEmptyInput ?? "inherit") !== "inherit");
  const patch = (p: Partial<PromptDraft>) => onChange({ ...prompt, ...p });
  const issues = (field: string) => (view?.issues ?? []).filter((i) => i.field === field);

  const input = prompt.input ?? { type: "none" };
  const offered = lists.categories[prompt.provider] ?? [];
  const limit = limitOn(prompt);
  const embeds = prompt.category === "embeddings";
  /** Die Vektorlänge hat bei Embeddings ein eigenes Feld. */
  const parameters = (prompt.parameters ?? []).filter((p) => !embeds || !isDimensions(p));
  const chars = prompt.maxContentChars ?? lists.defaultContentChars;

  /** Werte aus einem geladenen Profil, die nicht (mehr) wählbar sind, bleiben sichtbar. */
  const withCurrent = (values: readonly string[], current: string) => (values.includes(current) ? values : [...values, current]);
  const unavailable = (label: string) => t("ai-prompts-unavailable", { value: label });

  const cloud = (provider: string, model: string) => lists.isCloud?.(provider, model) ?? false;
  const firstModel = (provider: string, category: string) => lists.modelsFor(provider, category).find((m) => !cloud(provider, m)) ?? "";
  const setProvider = (provider: string) => {
    const categories = lists.categories[provider] ?? [];
    const category = categories.includes(prompt.category) ? prompt.category : categories[0] ?? prompt.category;
    patch({ provider, category, model: firstModel(provider, category) });
  };
  const setCategory = (category: string) => patch({ category, model: firstModel(prompt.provider, category) });

  const insert = (placeholder: string) => {
    const text = prompt.prompt ?? "";
    const area = textRef.current;
    const [from, to] = area ? [area.selectionStart, area.selectionEnd] : [text.length, text.length];
    patch({ prompt: text.slice(0, from) + placeholder + text.slice(to) });
    requestAnimationFrame(() => {
      area?.focus();
      area?.setSelectionRange(from + placeholder.length, from + placeholder.length);
    });
  };

  const categoryLabel = (c: string) => (CATEGORIES.includes(c) ? t(`ai-prompts-category-${c}`) : unavailable(c));
  const inputLabel = (i: string) => (i === "image" && !inputsFor(prompt.category).includes(i) ? unavailable(t("ai-prompts-input-image")) : t(`ai-prompts-input-${i.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}`));

  return (
    <div className="os-ai-prompt-editor">
      <TextField label={t("ai-prompts-name")} value={prompt.name ?? ""} placeholder={view?.displayName} isDisabled={disabled} onChange={(name) => patch({ name })} />
      <IssueList issues={[...issues(""), ...issues("id")]} />
      <div className="os-ai-prompt-grid">
        <div>
          <Select label={t("ai-prompts-provider")} value={prompt.provider} isDisabled={disabled} onChange={setProvider}
            options={withCurrent(Object.keys(lists.categories), prompt.provider).map((p) => ({ value: p, label: lists.providerNames[p] ?? p }))} />
          <IssueList issues={issues("provider")} />
        </div>
        <div>
          <Select label={t("ai-prompts-category")} value={prompt.category} isDisabled={disabled} onChange={setCategory}
            options={withCurrent(offered, prompt.category).map((c) => ({ value: c, label: categoryLabel(c) }))} />
          <IssueList issues={issues("category")} />
        </div>
        <ModelField value={prompt.model ?? ""} options={lists.modelsFor(prompt.provider, prompt.category)} isCloud={(m) => cloud(prompt.provider, m)} disabled={disabled} issues={issues("model")} onChange={(model) => patch({ model })} />
      </div>
      {CATEGORIES.includes(prompt.category) && <p className="os-hint">{t(`ai-prompts-category-${prompt.category}-hint`)}</p>}
      {embeds && (
        <div>
          <TextField label={t("ai-prompts-dimensions")} value={dimensionsOf(prompt)} inputMode="numeric" isDisabled={disabled} description={t("ai-prompts-dimensions-hint")}
            onChange={(v) => /^\d{0,5}$/.test(v) && patch({ parameters: withDimensions(prompt, v) })} />
          {!parameters.length && <IssueList issues={issues("parameters")} />}
        </div>
      )}

      <Select label={t("ai-prompts-input")} value={input.type} isDisabled={disabled} onChange={(type) => patch({ input: inputOf(type as InputType, lists.extractors) })}
        options={withCurrent(inputsFor(prompt.category), input.type).map((i) => ({ value: i, label: inputLabel(i) }))} />
      {input.type === "image" && <p className="os-hint">{t("ai-prompts-input-image-hint")}</p>}
      {input.type === "customExtraction" && lists.extractors.length > 0 && (
        <Select label={t("ai-prompts-extractor")} value={input.extractor} isDisabled={disabled} onChange={(extractor) => patch({ input: { type: "customExtraction", extractor } })}
          options={withCurrent(lists.extractors, input.extractor).map((e) => ({ value: e, label: e }))} />
      )}
      {input.type === "urlDetails" && (
        <fieldset className="os-ai-prompt-fields">
          <legend className="os-label">{t("ai-prompts-fields")}</legend>
          {lists.urlDetails.map((f) => (
            <Checkbox key={f} isSelected={input.fields.includes(f)} isDisabled={disabled}
              onChange={(on) => patch({ input: { type: "urlDetails", fields: lists.urlDetails.filter((x) => (x === f ? on : input.fields.includes(x))) } })}>
              {f}
            </Checkbox>
          ))}
        </fieldset>
      )}
      <IssueList issues={issues("input")} />

      <TextArea label={t("ai-prompts-text")} value={prompt.prompt ?? ""} rows={5} disabled={disabled} issues={issues("prompt")} hint={t("ai-prompts-text-hint")} inputRef={textRef} onChange={(v) => patch({ prompt: v })} />
      <Select className="os-ai-prompt-insert" label={t("ai-prompts-insert")} value={NONE} isDisabled={disabled} onChange={(p) => p !== NONE && insert(p)}
        options={[{ value: NONE, label: t("ai-prompts-insert-choose") }, ...lists.placeholders.map((p) => ({ value: p, label: p }))]} />

      <details className="os-ai-prompt-more" open={moreOpen}>
        <summary>{t("ai-prompts-more")}</summary>
        <div className="os-ai-prompt-editor">
          <div className="os-cfg-inline">
            <Checkbox isSelected={limit} isDisabled={disabled} onChange={(limitContent) => patch({ limitContent })}>{t("ai-prompts-limit-content")}</Checkbox>
            {limit && (
              <TextField label={t("ai-prompts-limit-chars")} value={chars > 0 ? String(chars) : ""} inputMode="numeric" isDisabled={disabled}
                onChange={(v) => /^\d{0,9}$/.test(v) && patch({ limitContent: true, maxContentChars: Number(v) })} />
            )}
          </div>
          <IssueList issues={issues("maxContentChars")} />
          {prompt.category === "chat" && (
            <TextArea label={t("ai-prompts-system")} value={prompt.systemPrompt ?? ""} rows={3} disabled={disabled} hint={t("ai-prompts-system-hint")} onChange={(systemPrompt) => patch({ systemPrompt })} />
          )}
          {prompt.category !== "moderation" || parameters.length > 0 ? (
            <div>
              <ParameterRows parameters={prompt.parameters ?? []} hidden={(p) => embeds && isDimensions(p)} disabled={disabled} onChange={(next) => patch({ parameters: next })} />
              <IssueList issues={issues("parameters")} />
            </div>
          ) : null}
          <div>
            <Select label={t("ai-prompts-segment")} value={prompt.segment || NONE} isDisabled={disabled}
              onChange={(v) => { const { segment: _old, ...rest } = prompt; onChange(v === NONE ? rest : { ...rest, segment: v }); }}
              options={[{ value: NONE, label: t("ai-prompts-segment-none") }, ...(prompt.segment ? withCurrent(lists.segments, prompt.segment) : lists.segments).map((v) => ({ value: v, label: v }))]} />
            {!!prompt.segment && <p className="os-hint">{t("ai-prompts-segment-hint")}</p>}
            <IssueList issues={issues("segment")} />
          </div>
          <Select label={t("ai-prompts-empty")} value={prompt.sendEmptyInput ?? "inherit"} isDisabled={disabled}
            onChange={(v) => patch({ sendEmptyInput: v as SendEmptyInput })}
            options={EMPTY.map((v) => ({ value: v, label: t(`ai-prompts-empty-${v}`) }))} />
        </div>
      </details>
    </div>
  );
}
