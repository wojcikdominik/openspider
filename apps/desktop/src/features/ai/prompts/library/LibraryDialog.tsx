// „Aus Bibliothek hinzufügen“ (04 INTEG-168, INTEG-169): mitgelieferte und eigene Vorlagen. Ein Prompt kommt als Kopie in den Entwurf der
// Konfiguration; die Bibliothek selbst ändert sich nur durch Speichern, Entfernen und Importieren.
import { useEffect, useId, useState } from "react";
import { useLanguageStore, useT, type TFn } from "../../../../i18n";
import { toCmdError, type CmdError } from "../../../../ipc/errors";
import { Banner, Button, Dialog, Select, Tabs } from "../../../../ui/primitives";
import { pickQuestionFile } from "../../questions/api";
import { runMessage } from "../../run";
import type { PromptDraft } from "../model";
import { libraryApi, type LibrarySource, type LibraryView, type ProviderParts, type Taken } from "./api";

const FILE_NAME = "openspider-prompts.json";

/** Text einer Ablehnung; die Gründe zu Datei und Prompt nennt der Kern in beiden Sprachen. */
export function libraryMessage(error: CmdError, t: TFn, lang: string): string {
  const args = (error.args ?? {}) as Record<string, unknown>;
  if (error.messageKey === "err-ai-prompts-file") return t("ai-prompt-lib-err-file", { detail: error.detail ?? "" });
  if (error.messageKey === "err-ai-prompts-library") return String((lang === "de" ? args.de : args.en) ?? error.detail ?? error.messageKey);
  return runMessage(error, t);
}

type Note = { kind: "info" | "error"; text: string } | null;

function Rows({ prompts, providerNames, disabled, onAdd, onRemove }: {
  prompts: PromptDraft[];
  providerNames: Record<string, string>;
  disabled: boolean;
  onAdd: (p: PromptDraft) => void;
  onRemove?: (p: PromptDraft) => void;
}) {
  const t = useT();
  return (
    <ul className="os-ai-prompt-lib">
      {prompts.map((p) => {
        const provider = providerNames[p.provider] ?? p.provider;
        const name = t("ai-prompt-lib-of", { name: p.name || p.id, provider });
        return (
          <li key={`${p.provider}/${p.id}`} data-library-prompt={`${p.provider}/${p.id}`}>
            <span className="os-ai-prompt-name">{p.name || p.id}</span>
            <span className="os-ai-prompt-model">{provider}{p.model ? ` · ${p.model}` : ""}</span>
            <Button isDisabled={disabled} aria-label={t("ai-prompt-lib-add-named", { name })} onPress={() => onAdd(p)}>{t("ai-prompt-lib-add")}</Button>
            {onRemove && <Button isDisabled={disabled} aria-label={t("ai-prompt-lib-remove-named", { name })} onPress={() => onRemove(p)}>{t("ai-prompt-lib-remove")}</Button>}
          </li>
        );
      })}
    </ul>
  );
}

/** Das Modell der Vorlage gibt es beim verbundenen Anbieter nicht: ein anderes wählen oder es behalten. */
function ModelChoice({ taken, onAdd, onCancel }: { taken: Taken; onAdd: (p: PromptDraft) => void; onCancel: () => void }) {
  const t = useT();
  const [model, setModel] = useState(taken.models[0] ?? "");
  return (
    <div role="group" aria-label={t("ai-prompt-lib-model-missing")} className="os-ai-prompt-editor" data-model-missing>
      <Banner kind="warning">{t("ai-prompt-lib-model-missing")}</Banner>
      <p>{t("ai-prompt-lib-model-text", { model: taken.prompt.model ?? "" })}</p>
      {taken.models.length > 0 && <Select label={t("ai-prompt-lib-model")} value={model} onChange={setModel} options={taken.models.map((m) => ({ value: m, label: m }))} />}
      <div className="os-cfg-inline">
        {model && <Button variant="primary" onPress={() => onAdd({ ...taken.prompt, model })}>{t("ai-prompt-lib-model-use")}</Button>}
        <Button onPress={() => onAdd(taken.prompt)}>{t("ai-prompt-lib-model-keep")}</Button>
        <Button onPress={onCancel}>{t("ai-prompt-lib-cancel")}</Button>
      </div>
    </div>
  );
}

function Transfer({ count, providers, onImported, onNote }: { count: number; providers: ProviderParts; onImported: (parts: ProviderParts) => void; onNote: (n: Note) => void }) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const textId = useId();
  const [text, setText] = useState("");
  const [exported, setExported] = useState<string | null>(null);
  const failed = (e: unknown) => onNote({ kind: "error", text: libraryMessage(toCmdError(e), t, lang) });
  const load = async (from: { text: string } | { path: string }) => {
    onNote(null);
    try {
      const r = await libraryApi.import(from);
      setText("");
      onNote({ kind: "info", text: t("ai-prompt-lib-imported", { added: r.added, known: r.known }) });
      onImported(r.providers);
    } catch (e) {
      failed(e);
    }
  };
  const browse = async () => {
    const path = await pickQuestionFile(false, t("ai-prompt-lib-import"));
    if (path) await load({ path });
  };
  const save = async () => {
    onNote(null);
    try {
      const path = await pickQuestionFile(true, t("ai-prompt-lib-export"), FILE_NAME);
      const r = await libraryApi.export(path, providers);
      if (r.path) onNote({ kind: "info", text: t("ai-prompt-lib-exported", { count: r.prompts, path: r.path }) });
      else setExported(r.text);
    } catch (e) {
      failed(e);
    }
  };
  return (
    <details className="os-ai-prompt-more">
      <summary>{t("ai-prompt-lib-transfer")}</summary>
      <div className="os-ai-prompt-editor">
        <p className="os-hint">{t("ai-prompt-lib-transfer-hint")}</p>
        <div className="os-cfg-inline">
          <Button isDisabled={count === 0} onPress={() => void save()}>{t("ai-prompt-lib-export")}</Button>
          <Button onPress={() => void browse()}>{t("ai-prompt-lib-import-file")}</Button>
        </div>
        {exported !== null && (
          <div className="os-field">
            <label className="os-label" htmlFor={`${textId}-out`}>{t("ai-prompt-lib-exported-text")}</label>
            <textarea id={`${textId}-out`} className="os-input os-ai-prompt-text" rows={8} readOnly value={exported} />
          </div>
        )}
        <div className="os-field">
          <label className="os-label" htmlFor={textId}>{t("ai-prompt-lib-import-text")}</label>
          <textarea id={textId} className="os-input os-ai-prompt-text" rows={4} value={text} onChange={(e) => setText(e.target.value)} />
        </div>
        <Button isDisabled={!text.trim()} onPress={() => void load({ text })}>{t("ai-prompt-lib-import")}</Button>
      </div>
    </details>
  );
}

export function PromptLibraryDialog({ isOpen, taken, room, providerNames, providers, onAdd, onProviders, onClose }: {
  isOpen: boolean;
  /** Kennungen, die im Entwurf schon vergeben sind. */
  taken: string[];
  /** `false`, wenn die Höchstzahl der Prompts erreicht ist. */
  room: boolean;
  providerNames: Record<string, string>;
  /** Anbietereinstellungen des Entwurfs für den Export. */
  providers: ProviderParts;
  onAdd: (p: PromptDraft) => void;
  /** Anbietereinstellungen einer importierten Datei übernehmen; erst auf Knopfdruck. */
  onProviders: (parts: ProviderParts) => void;
  onClose: () => void;
}) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const [view, setView] = useState<LibraryView | null>(null);
  const [tab, setTab] = useState<LibrarySource>("system");
  const [note, setNote] = useState<Note>(null);
  const [busy, setBusy] = useState(false);
  const [choice, setChoice] = useState<Taken | null>(null);
  const [parts, setParts] = useState<ProviderParts>({});

  const failed = (e: unknown) => setNote({ kind: "error", text: libraryMessage(toCmdError(e), t, lang) });
  const reload = () => libraryApi.list().then(setView, failed);
  useEffect(() => {
    if (!isOpen) return;
    setNote(null);
    setChoice(null);
    setParts({});
    void reload();
  }, [isOpen]);

  const added = (p: PromptDraft) => {
    setChoice(null);
    onAdd(p);
    setNote({ kind: "info", text: t("ai-prompt-lib-added", { name: p.name || p.id }) });
  };
  const take = async (source: LibrarySource, p: PromptDraft) => {
    setNote(null);
    setBusy(true);
    try {
      const r = await libraryApi.take(source, p, taken);
      if (r.available === false) setChoice(r);
      else added(r.prompt);
    } catch (e) {
      failed(e);
    } finally {
      setBusy(false);
    }
  };
  const remove = async (p: PromptDraft) => {
    setNote(null);
    try {
      await libraryApi.remove(p);
      await reload();
    } catch (e) {
      failed(e);
    }
  };

  const list = (source: LibrarySource) => (
    <Rows prompts={view?.[source] ?? []} providerNames={providerNames} disabled={busy || !room} onAdd={(p) => void take(source, p)} onRemove={source === "user" ? (p) => void remove(p) : undefined} />
  );
  return (
    <Dialog title={t("ai-prompt-lib-title")} isOpen={isOpen} onOpenChange={(o) => !o && onClose()} size="large" isDismissable={false}
      footer={<Button onPress={onClose}>{t("ai-prompt-lib-close")}</Button>}>
      <div className="os-ai-prompt-editor" data-prompt-library>
        {note && <Banner kind={note.kind}>{note.text}</Banner>}
        {!room && <p className="os-hint">{t("ai-prompt-lib-full")}</p>}
        {choice ? <ModelChoice taken={choice} onAdd={added} onCancel={() => setChoice(null)} /> : (
          <Tabs label={t("ai-prompt-lib-title")} selected={tab} onSelect={(id) => setTab(id === "user" ? "user" : "system")} tabs={[
            { id: "system", label: t("ai-prompt-lib-system"), content: list("system") },
            {
              id: "user",
              label: t("ai-prompt-lib-user"),
              content: (
                <div className="os-ai-prompt-editor">
                  {view?.user.length === 0 && <p className="os-hint">{t("ai-prompt-lib-user-none")}</p>}
                  {list("user")}
                  {Object.keys(parts).length > 0 && (
                    <div className="os-cfg-inline" role="note" data-library-providers>
                      <p className="os-hint">{t("ai-prompt-lib-providers", { names: Object.keys(parts).map((p) => providerNames[p] ?? p).join(", ") })}</p>
                      <Button onPress={() => { onProviders(parts); setParts({}); }}>{t("ai-prompt-lib-providers-use")}</Button>
                    </div>
                  )}
                  <Transfer count={view?.user.length ?? 0} providers={providers} onNote={setNote} onImported={(p) => {
                    setParts(Object.fromEntries(Object.entries(p).filter(([, v]) => v.providerSendEmptyInput !== undefined)));
                    void reload();
                  }} />
                </div>
              ),
            },
          ]} />
        )}
      </div>
    </Dialog>
  );
}

/** Speichert einen Prompt des Entwurfs in der Benutzerbibliothek (INTEG-169). */
export function SaveToLibrary({ prompt, isDisabled }: { prompt: PromptDraft; isDisabled?: boolean }) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const [note, setNote] = useState<Note>(null);
  const save = () => {
    libraryApi.save(prompt).then(
      (r) => setNote({ kind: "info", text: t(r.added ? "ai-prompt-lib-saved" : "ai-prompt-lib-known") }),
      (e: unknown) => setNote({ kind: "error", text: libraryMessage(toCmdError(e), t, lang) }),
    );
  };
  return (
    <>
      <Button isDisabled={isDisabled} onPress={save}>{t("ai-prompt-lib-save")}</Button>
      {note && <span role={note.kind === "error" ? "alert" : "status"}>{note.text}</span>}
    </>
  );
}
