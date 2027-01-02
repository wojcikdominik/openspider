// Konfigurationsseite „KI-Prompts“ (04 INTEG-162 bis -166, -172, -173, -190): Liste der Prompts im Entwurf (`ai.prompts`) mit Editor je
// Prompt. Der Kern prüft den Entwurf (`ai.promptsCheck`); Befunde stehen am Feld, ein Prompt mit offenem Befund lässt sich
// speichern, läuft aber nicht.
import { useEffect, useId, useRef, useState } from "react";
import { ArrowDown, ArrowUp, ChevronDown, ChevronRight, Trash2 } from "lucide-react";
import { useT } from "../../../i18n";
import { toCmdError } from "../../../ipc/errors";
import { Button, Checkbox, IconButton, Switch } from "../../../ui/primitives";
import { useConfig, useConfigValue } from "../../config/frame/context";
import { PageHeading } from "../../config/frame/fields";
import { useDebouncedValue } from "../../config/frame/hooks";
import type { ConfigPage } from "../../config/frame/types";
import { aiApi, type SettingsView } from "../settings/api";
import { promptsApi, type DraftCheck, type PromptsView, type PromptView } from "./api";
import { asPrompt, newPrompt, type PromptDraft, type PromptProviders } from "./model";
import type { ProviderParts } from "./library/api";
import { PromptLibraryDialog, SaveToLibrary } from "./library/LibraryDialog";
import { IssueList, PromptEditor, type EditorLists } from "./PromptEditor";
import { PromptTestButton } from "./tester/PromptTester";
import "./prompts.css";

const CHECK_DELAY_MS = 200;

/** Befunde des Entwurfs. Ist ein anderes Feld der Konfiguration gerade ungültig, prüft der Kern gegen die gespeicherte. */
function useDraftCheck(prompts: unknown[], config: unknown): DraftCheck | null {
  const [check, setCheck] = useState<DraftCheck | null>(null);
  const settled = useDebouncedValue({ prompts, config }, CHECK_DELAY_MS);
  useEffect(() => {
    const abort = new AbortController();
    const { signal } = abort;
    promptsApi
      .check(settled.prompts, settled.config, signal)
      .catch(() => promptsApi.check(settled.prompts, undefined, signal))
      .then((r) => !signal.aborted && setCheck(r), () => undefined);
    return () => abort.abort();
  }, [settled]);
  return check;
}

/** Modelle eines Anbieters aus der Modellwahl, passend zur Kategorie. */
function modelsFor(settings: SettingsView | null, provider: string, category: string): string[] {
  if (category === "moderation") return ["omni-moderation-latest"];
  const fits = (endpoint: string) => (category === "embeddings" ? endpoint === "embeddings" : endpoint !== "embeddings" && endpoint !== "decisions");
  const all = (settings?.tasks ?? []).flatMap((r) => r.models).filter((m) => m.provider === provider && fits(m.endpoint));
  return [...new Set(all.map((m) => m.model))].sort();
}

/** Rechnet das Modell in Ollamas Cloud (08 AI-006)? */
const isCloud = (settings: SettingsView | null, provider: string, model: string): boolean =>
  (settings?.tasks ?? []).some((r) => r.models.some((m) => m.cloud && m.provider === provider && m.model === model));

/** Anbieter und Modell eines neuen Prompts: das Modell, das für Vorschläge gilt. */
function defaultModel(settings: SettingsView | null): { provider: string; model: string } {
  const row = settings?.tasks.find((r) => r.task === "suggest-title");
  const { provider = "openai", model = "" } = row?.effectiveModel ?? {};
  // Ein Modell in der Cloud wählt nur der Nutzer selbst.
  return { provider, model: isCloud(settings, provider, model) ? "" : model };
}

function PromptCard({ raw, providers, view, open, lists, index, count, disabled, onToggle, onChange, onMove, onRemove }: {
  raw: unknown;
  providers: PromptProviders;
  view: PromptView | undefined;
  open: boolean;
  lists: EditorLists;
  index: number;
  count: number;
  disabled: boolean;
  onToggle: () => void;
  onChange: (next: PromptDraft) => void;
  onMove: (to: number) => void;
  onRemove: () => void;
}) {
  const t = useT();
  const bodyId = useId();
  const prompt = asPrompt(raw);
  const name = view?.displayName ?? prompt?.name ?? `#${index + 1}`;
  const state = view?.issues.some((i) => i.blocking) ? "blocked" : prompt?.enabled === false ? "off" : view?.issues.length ? "warning" : null;
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <li className="os-ai-prompt" data-prompt={view?.id ?? prompt?.id ?? index}>
      <div className="os-ai-prompt-head">
        <button type="button" className="os-ai-prompt-toggle" aria-expanded={open} aria-controls={open ? bodyId : undefined} onClick={onToggle}>
          <Chevron size={16} aria-hidden />
          <span className="os-ai-prompt-name">{name}</span>
          {prompt && <span className="os-ai-prompt-model">{lists.providerNames[prompt.provider] ?? prompt.provider}{prompt.model ? ` · ${prompt.model}` : ""}</span>}
          {state && <span className="os-ai-prompt-state" data-state={state}>{t(`ai-prompts-state-${state}`)}</span>}
        </button>
        {prompt && <PromptTestButton prompt={prompt} name={name} providers={providers} />}
        {prompt && (
          <Switch isSelected={prompt.enabled !== false} isDisabled={disabled} onChange={(enabled) => onChange({ ...prompt, enabled })}>
            <span className="os-sr-only">{t("ai-prompts-enabled", { name })}</span>
          </Switch>
        )}
        <IconButton label={t("ai-prompts-up", { name })} icon={<ArrowUp size={16} aria-hidden />} isDisabled={disabled || index === 0} onPress={() => onMove(index - 1)} />
        <IconButton label={t("ai-prompts-down", { name })} icon={<ArrowDown size={16} aria-hidden />} isDisabled={disabled || index === count - 1} onPress={() => onMove(index + 1)} />
        <IconButton label={t("ai-prompts-remove", { name })} icon={<Trash2 size={16} aria-hidden />} isDisabled={disabled} onPress={onRemove} />
      </div>
      {open && (
        <div id={bodyId} className="os-ai-prompt-body">
          {prompt ? (
            <>
              <PromptEditor prompt={prompt} view={view} lists={lists} disabled={disabled} onChange={onChange} />
              <div className="os-cfg-inline"><SaveToLibrary prompt={prompt} /></div>
            </>
          ) : <IssueList issues={view?.issues ?? []} />}
        </div>
      )}
    </li>
  );
}

export function PromptsPage() {
  const t = useT();
  const { draft } = useConfig();
  const { value, set, lock } = useConfigValue<unknown[] | undefined>("ai.prompts");
  const prompts = value ?? [];
  const providers = draft.get<PromptProviders | undefined>("ai.prompt_providers") ?? {};
  const [lists, setLists] = useState<PromptsView | null>(null);
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<unknown>(null);
  const [libraryOpen, setLibraryOpen] = useState(false);
  const list = useRef<HTMLUListElement>(null);
  const check = useDraftCheck(prompts, draft.cfg);
  useEffect(() => {
    promptsApi.list().then(setLists, (e: unknown) => setError(toCmdError(e).messageKey));
    aiApi.settings().then(setSettings, () => undefined);
  }, []);

  const max = lists?.maxPrompts ?? 100;
  const disabled = !!lock;
  const keyOf = (raw: unknown, i: number) => asPrompt(raw)?.id ?? `#${i}`;
  const editorLists: EditorLists = {
    categories: lists?.categories ?? {},
    providerNames: lists?.providerNames ?? {},
    urlDetails: lists?.urlDetails ?? [],
    placeholders: check?.placeholders ?? lists?.placeholders ?? [],
    extractors: check?.extractors ?? lists?.extractors ?? [],
    segments: (draft.get<{ name: string }[] | undefined>("segments.list") ?? []).map((s) => s.name),
    defaultContentChars: lists?.defaultContentChars ?? 5000,
    modelsFor: (provider, category) => modelsFor(settings, provider, category),
    isCloud: (provider, model) => isCloud(settings, provider, model),
  };

  /** Anbieter der Prompts und solche, für die schon etwas eingestellt ist. */
  const used = [...new Set([...prompts.map((raw) => asPrompt(raw)?.provider).filter((p) => p !== undefined), ...Object.keys(providers).filter((p) => providers[p]!.send_empty_input)])].sort();
  const sendEmpty = (values: Record<string, boolean>) =>
    draft.set("ai.prompt_providers", { ...providers, ...Object.fromEntries(Object.entries(values).map(([p, on]) => [p, { ...providers[p], send_empty_input: on }])) });
  const useParts = (parts: ProviderParts) =>
    sendEmpty(Object.fromEntries(Object.entries(parts).flatMap(([p, part]) => (part.providerSendEmptyInput === undefined ? [] : [[p, part.providerSendEmptyInput]]))));

  const append = (prompt: PromptDraft) => {
    set([...prompts, prompt]);
    // Wie beim Aktivieren einer Frage (08 AI-031, K4-98): Der erste Prompt schaltet die KI-Aufgaben des Profils ein.
    if (draft.get("ai.enabled") !== true) draft.set("ai.enabled", true);
  };
  const add = () => {
    const { provider, model } = defaultModel(settings);
    const prompt = newPrompt(prompts, provider, model);
    append(prompt);
    setOpen(prompt.id);
    requestAnimationFrame(() => list.current?.querySelector<HTMLElement>("li:last-child .os-ai-prompt-body input")?.focus());
  };
  const move = (from: number, to: number) => {
    const next = [...prompts];
    next.splice(to, 0, ...next.splice(from, 1));
    set(next);
  };
  const remove = (index: number) => {
    set(prompts.filter((_, i) => i !== index));
    requestAnimationFrame(() => {
      const toggles = list.current?.querySelectorAll<HTMLElement>(".os-ai-prompt-toggle");
      (toggles?.[Math.min(index, toggles.length - 1)] ?? document.querySelector<HTMLElement>("[data-ai-prompts-add]"))?.focus();
    });
  };

  return (
    <section className="os-cfg-page" aria-label={t("config-page-ai-prompts")} data-page-id="ai-prompts">
      <PageHeading titleKey="config-page-ai-prompts" descriptionKey="ai-prompts-intro" />
      {error && <p className="os-error" role="alert">{t("ai-prompts-load-failed", { detail: error })}</p>}
      {prompts.length > 0 && draft.get("ai.enabled") !== true && (
        <div className="os-cfg-inline" role="note" data-ai-prompts-off>
          <p className="os-hint">{t("ai-prompts-ai-off")}</p>
          <Button isDisabled={disabled} onPress={() => draft.set("ai.enabled", true)}>{t("ai-prompts-ai-on")}</Button>
        </div>
      )}
      <Checkbox isSelected={draft.get<boolean>("ai.auto_run") ?? true} isDisabled={disabled} onChange={(on) => draft.set("ai.auto_run", on)}>
        {t("ai-prompts-auto")}
      </Checkbox>
      {prompts.length === 0 && <p className="os-hint" data-ai-prompts-none>{t("ai-prompts-none")}</p>}
      <ul className="os-ai-prompts" ref={list} aria-label={t("config-page-ai-prompts")}>
        {prompts.map((raw, i) => (
          <PromptCard
            key={keyOf(raw, i)}
            raw={raw}
            providers={providers}
            view={check?.prompts[i]}
            open={open === keyOf(raw, i)}
            lists={editorLists}
            index={i}
            count={prompts.length}
            disabled={disabled}
            onToggle={() => setOpen(open === keyOf(raw, i) ? null : keyOf(raw, i))}
            onChange={(next) => set(prompts.map((p, n) => (n === i ? next : p)))}
            onMove={(to) => move(i, to)}
            onRemove={() => remove(i)}
          />
        ))}
      </ul>
      {used.length > 0 && (
        <fieldset className="os-ai-prompt-fields" data-ai-prompts-empty>
          <legend className="os-label">{t("ai-prompts-provider-empty")}</legend>
          {used.map((p) => (
            <Checkbox key={p} isSelected={providers[p]?.send_empty_input === true} isDisabled={disabled} onChange={(on) => sendEmpty({ [p]: on })}>{editorLists.providerNames[p] ?? p}</Checkbox>
          ))}
          <p className="os-hint">{t("ai-prompts-provider-empty-hint")}</p>
        </fieldset>
      )}
      <div className="os-cfg-inline" data-setting-anchor="ai.prompts">
        <Button data-ai-prompts-add isDisabled={disabled || lists === null || prompts.length >= max} onPress={add}>{t("ai-prompts-add")}</Button>
        <Button isDisabled={disabled || lists === null} onPress={() => setLibraryOpen(true)}>{t("ai-prompt-lib-open")}</Button>
        <span className="os-hint" role="status">{t(prompts.length >= max ? "ai-prompts-limit" : "ai-prompts-count", { count: prompts.length, max })}</span>
      </div>
      <PromptLibraryDialog
        isOpen={libraryOpen}
        taken={prompts.map((raw) => asPrompt(raw)?.id).filter((id) => id !== undefined)}
        room={prompts.length < max}
        providerNames={editorLists.providerNames}
        providers={Object.fromEntries(Object.entries(providers).map(([p, v]) => [p, { providerSendEmptyInput: v.send_empty_input }]))}
        onAdd={append}
        onProviders={useParts}
        onClose={() => setLibraryOpen(false)}
      />
    </section>
  );
}

export const promptsConfigPage: ConfigPage = {
  id: "ai-prompts",
  order: 176,
  titleKey: "config-page-ai-prompts",
  anchors: ["ai.prompts"],
  fields: [],
  Component: PromptsPage,
};
