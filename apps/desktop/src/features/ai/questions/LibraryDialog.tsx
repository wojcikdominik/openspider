// Bibliotheksdialog (08 AI-031, M4-D06 Etappe a): Reiter „System“ / „Benutzer“, „Aktivieren“, „Kopieren“, „Bearbeiten“,
// Import/Export (JSON), Löschen eigener Fragen, Versionsvergleich. Jede Bedienung schreibt sofort über die Fragen-Commands
// (`config.set` im Kern); der Dialog zeigt den neuen Stand erst nach der Bestätigung des Kerns. Schließen wartet höchstens 3 s
// auf laufende Bedienungen (05 UI-125, Nachtrag 29.11.2026). Nur mit Schalter „KI (Vorschau)“ sichtbar (05 UI-004, K4-89).
import "./questions.css";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { create } from "zustand";
import { useLanguageStore, useT, type TFn } from "../../../i18n";
import { toCmdError } from "../../../ipc/errors";
import { Banner, Button, Checkbox, Dialog, DialogFooter, Select, Tabs, TextField } from "../../../ui/primitives";
import { useAiPreview } from "../preview";
import type { TaskRow } from "../settings/api";
import { definitionText, pickQuestionFile, questionsApi, type DiffResult, type ImportResult, type QuestionFieldError, type QuestionRouting, type QuestionRow, type QuestionsView } from "./api";
import { QuestionEditor, type EditorTarget } from "./QuestionEditor";
import { AUTOMATIC, RoutingSelect, useRoutingTasks } from "./RoutingSelect";
import { fieldErrorText, noticeText, typeText, valueText } from "./text";

/** Höchste Wartezeit beim Schließen auf laufende Bedienungen (05 UI-125, Nachtrag 29.11.2026). */
export const CLOSE_WAIT_MS = 3000;

interface LibraryState {
  open: boolean;
  /** Nach jeder bestätigten Änderung (z. B. Abgleich des Konfigurationsentwurfs). */
  onChanged: (() => void) | null;
}

export const useQuestionLibrary = create<LibraryState>(() => ({ open: false, onChanged: null }));

export function openQuestionLibrary(onChanged: (() => void) | null = null): void {
  useQuestionLibrary.setState({ open: true, onChanged });
}

const pending = new Set<Promise<unknown>>();

/** Laufende Bedienung anmelden; Schließen wartet darauf. */
export function track<T>(p: Promise<T>): Promise<T> {
  pending.add(p);
  const done = () => pending.delete(p);
  p.then(done, done);
  return p;
}

/** Wartet auf alle laufenden Bedienungen, höchstens `limit` ms. */
export async function settle(limit = CLOSE_WAIT_MS): Promise<void> {
  if (pending.size === 0) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  await Promise.race([
    Promise.allSettled([...pending]),
    new Promise<void>((resolve) => {
      timer = setTimeout(resolve, limit);
    }),
  ]);
  if (timer) clearTimeout(timer);
}

type Message = { kind: "info" | "error"; text: string; errors?: QuestionFieldError[] } | null;

function errorMessage(t: TFn, e: unknown): string {
  const err = toCmdError(e);
  switch (err.messageKey) {
    case "err-ai-preview-off":
      return t("ai-q-preview-off");
    case "err-ai-question-read-only":
      return t("ai-q-read-only-error");
    case "err-ai-question-unknown":
      return t("ai-q-unknown", { id: String((err.args as Record<string, unknown> | undefined)?.id ?? "") });
    default:
      return t("ai-q-error", { detail: err.detail ?? err.messageKey });
  }
}

/** Der Bibliotheksdialog; ohne Schalter „KI (Vorschau)“ ist nichts von ihm sichtbar. */
export function QuestionLibraryDialog() {
  const preview = useAiPreview();
  const open = useQuestionLibrary((s) => s.open);
  if (!preview || !open) return null;
  return <LibraryBody />;
}

function LibraryBody() {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const tasks = useRoutingTasks();
  const [view, setView] = useState<QuestionsView | null>(null);
  const [tab, setTab] = useState<"system" | "user">("system");
  const [message, setMessage] = useState<Message>(null);
  const [editor, setEditor] = useState<EditorTarget | null>(null);
  const [importing, setImporting] = useState(false);
  const [exporting, setExporting] = useState<QuestionRow | null>(null);
  const [comparing, setComparing] = useState<QuestionRow | null>(null);
  const [deleting, setDeleting] = useState<QuestionRow | null>(null);
  const [closing, setClosing] = useState(false);
  const alive = useRef(true);
  // StrictMode bindet Effekte zweimal: erst beim echten Abbau gilt der Dialog als geschlossen.
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const reload = useCallback(async () => {
    try {
      const v = await questionsApi.list();
      if (alive.current) setView(v);
    } catch (e) {
      if (alive.current) setMessage({ kind: "error", text: errorMessage(t, e) });
    }
  }, [t]);
  useEffect(() => {
    void reload();
  }, [reload]);

  /** Nach einer bestätigten Änderung: Liste neu lesen, Beobachter (Konfigurationsentwurf) informieren. */
  const changed = useCallback(async (info?: Message) => {
    useQuestionLibrary.getState().onChanged?.();
    if (info !== undefined && alive.current) setMessage(info);
    await reload();
  }, [reload]);

  const run = useCallback(async <T,>(p: Promise<T>, after: (r: T) => Message | undefined) => {
    try {
      const r = await track(p);
      await changed(after(r));
    } catch (e) {
      if (alive.current) setMessage({ kind: "error", text: errorMessage(t, e) });
    }
  }, [changed, t]);

  const close = async () => {
    setClosing(true);
    await settle();
    useQuestionLibrary.setState({ open: false, onChanged: null });
  };

  const activate = (row: QuestionRow, on: boolean) =>
    void run(questionsApi.activate(row.id, on), (r) => (r.ok ? null : { kind: "error", text: row.name, errors: r.errors }));
  const route = (row: QuestionRow, routing: QuestionRouting) =>
    void run(questionsApi.routing(row.id, routing), (r) => (r.ok ? null : { kind: "error", text: row.name, errors: r.errors }));
  const copy = (row: QuestionRow) =>
    void run(questionsApi.copy(row.id), (r) => (r.ok ? { kind: "info", text: t("ai-q-copied", { id: r.id ?? "" }) } : { kind: "error", text: row.name, errors: r.errors }));
  const edit = async (row: QuestionRow) => {
    if (row.origin === "system") {
      try {
        const r = await track(questionsApi.editCopy(row.id));
        // Namensregel (AI-030): eine Kopie, die zwei aktive Fragen gleichen Namens ergäbe, legt der Kern nicht an.
        if (r.ok === false) {
          setMessage({ kind: "error", text: row.name, errors: r.errors ?? [] });
          return;
        }
        await changed(r.created ? { kind: "info", text: t("ai-q-custom-created", { id: r.id }) } : null);
        const v = await questionsApi.list();
        if (!alive.current) return;
        setView(v);
        setTab("user");
        const copyRow = v.user.find((u) => u.id === r.id);
        if (copyRow) setEditor({ previousId: copyRow.id, name: copyRow.name, text: definitionText(copyRow.definition), routing: v.routing?.[copyRow.id] });
      } catch (e) {
        setMessage({ kind: "error", text: errorMessage(t, e) });
      }
      return;
    }
    setEditor({ previousId: row.id, name: row.name, text: definitionText(row.definition), routing: view?.routing?.[row.id] });
  };

  const table = (rows: QuestionRow[]) => (
    <QuestionTable rows={rows} routing={view?.routing ?? {}} tasks={tasks} onRouting={route} t={t} lang={lang} onActivate={activate} onCopy={copy} onEdit={(r) => void edit(r)} onExport={setExporting} onCompare={setComparing} onDelete={setDeleting} />
  );
  const tabs = [
    {
      id: "system",
      label: t("ai-q-tab-system"),
      content: (
        <>
          <p className="os-hint">{t("ai-q-routing-library-hint")}</p>
          {table(view?.system ?? [])}
        </>
      ),
    },
    {
      id: "user",
      label: t("ai-q-tab-user"),
      content: view && view.user.length === 0 ? <p className="os-hint" data-ai-questions-empty>{t("ai-q-empty-user")}</p> : table(view?.user ?? []),
    },
  ];

  return (
    <>
      <Dialog
        title={t("ai-q-library-title")}
        isOpen
        onOpenChange={(o) => {
          if (!o) void close();
        }}
        size="large"
        isDismissable={false}
        footer={
          <div className="os-ai-q-footer">
            <Button onPress={() => setEditor({ previousId: null, name: "", text: NEW_QUESTION })}>{t("ai-q-new")}</Button>
            <Button onPress={() => setImporting(true)}>{t("ai-q-import")}</Button>
            <span className="os-ai-q-spacer" />
            <Button variant="primary" onPress={() => void close()} isDisabled={closing}>
              {t("ai-q-close")}
            </Button>
          </div>
        }
      >
        <div className="os-ai-q-library" data-ai-question-library>
          {message && (
            <Banner kind={message.kind === "error" ? "error" : "info"}>
              <span>{message.text}</span>
              {message.errors && message.errors.length > 0 && (
                <ul className="os-ai-q-errors">
                  {message.errors.map((e, i) => (
                    <li key={`${e.field}-${i}`} data-field={e.field}>{fieldErrorText(t, lang, e)}</li>
                  ))}
                </ul>
              )}
            </Banner>
          )}
          <Tabs tabs={tabs} selected={tab} onSelect={(id) => setTab(id === "user" ? "user" : "system")} label={t("ai-q-tabs-label")} />
        </div>
      </Dialog>
      {editor && (
        <QuestionEditor
          target={editor}
          segments={view?.segments ?? []}
          track={track}
          onClose={() => setEditor(null)}
          onSaved={(r) => {
            setEditor(null);
            setTab("user");
            void changed({ kind: "info", text: t("ai-q-saved", { id: r.id ?? "", version: r.version ?? "" }) });
          }}
        />
      )}
      {importing && <ImportDialog onClose={() => setImporting(false)} onDone={(m) => { setImporting(false); setTab("user"); void changed(m); }} />}
      {exporting && <ExportDialog row={exporting} onClose={() => setExporting(null)} />}
      {comparing && view && <DiffDialog row={comparing} view={view} onClose={() => setComparing(null)} />}
      {deleting && (
        <Dialog
          title={t("ai-q-delete-title")}
          isOpen
          onOpenChange={(o) => {
            if (!o) setDeleting(null);
          }}
          footer={
            <DialogFooter
              okLabel={t("ai-q-delete-confirm")}
              cancelLabel={t("ai-q-cancel")}
              okVariant="danger"
              onCancel={() => setDeleting(null)}
              onOk={() => {
                const row = deleting;
                setDeleting(null);
                void run(questionsApi.remove(row.id), () => ({ kind: "info", text: t("ai-q-deleted", { id: row.id }) }));
              }}
            />
          }
        >
          <p>{t("ai-q-delete-text", { name: deleting.name, id: deleting.id })}</p>
        </Dialog>
      )}
    </>
  );
}

/** Vorlage einer neuen Frage in der JSON-Ansicht. */
export const NEW_QUESTION = definitionText({
  id: "my-question",
  version: "1.0.0",
  name: "My question",
  type: "predicate",
  instructions: "",
  subject: "page",
  inputs: ["url", "title"],
});

function QuestionTable({ rows, routing, tasks, onRouting, t, lang, onActivate, onCopy, onEdit, onExport, onCompare, onDelete }: {
  rows: QuestionRow[];
  routing: Record<string, QuestionRouting>;
  tasks: TaskRow[] | null;
  onRouting: (row: QuestionRow, routing: QuestionRouting) => void;
  t: TFn;
  lang: string;
  onActivate: (row: QuestionRow, on: boolean) => void;
  onCopy: (row: QuestionRow) => void;
  onEdit: (row: QuestionRow) => void;
  onExport: (row: QuestionRow) => void;
  onCompare: (row: QuestionRow) => void;
  onDelete: (row: QuestionRow) => void;
}) {
  return (
    <table className="os-ai-q-table">
      <thead>
        <tr>
          <th scope="col">{t("ai-q-col-name")}</th>
          <th scope="col">{t("ai-q-col-id")}</th>
          <th scope="col">{t("ai-q-col-version")}</th>
          <th scope="col">{t("ai-q-col-type")}</th>
          <th scope="col">{t("ai-q-col-active")}</th>
          <th scope="col">{t("ai-q-col-actions")}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => {
          // Bildfragen sind in 1.1 nicht wählbar (08 AI-030, Nachtrag 28.11.2026); ungültige und nicht verwendete Profileinträge
          // ebenso (aktiviert würde die Systemfrage).
          const selectable = row.state === "ok";
          return (
            <tr key={`${row.origin}-${row.id}`} data-question-id={row.id} data-origin={row.origin} data-state={row.state}>
              <td>
                <span className="os-ai-q-name">{row.name || row.id}</span>
                {row.origin === "system" && <span className="os-hint"> · {t("ai-q-read-only")}</span>}
                {/* Systemfragen haben keinen Editor (Bearbeiten legt eine Kopie an); ihre Ausführung (AI-035) steht deshalb hier. */}
                {row.origin === "system" && (
                  <RoutingSelect
                    compact
                    label={t("ai-q-routing-of", { name: row.name || row.id })}
                    value={routing[row.id] ?? AUTOMATIC}
                    subject={row.subject}
                    tasks={tasks}
                    onChange={(next) => onRouting(row, next)}
                  />
                )}
                {row.segment !== null && (
                  <p className="os-hint" role="note" data-ai-segment-hint>
                    {t("ai-q-segment-label", { segment: row.segment })} – {t("ai-q-segment-hint")}
                  </p>
                )}
                {row.state === "invalid" && <p className="os-field-error">{t("ai-q-state-invalid")}</p>}
                {row.state === "image" && <p className="os-hint">{t("ai-q-state-image")}</p>}
                {row.notices.map((n) => (
                  <p key={n.kind} className="os-hint" role="note" data-ai-notice={n.kind}>
                    {noticeText(lang, n)}
                  </p>
                ))}
                {row.state === "invalid" &&
                  row.errors.map((e, i) => (
                    <p key={`${e.field}-${i}`} className="os-field-error" data-field={e.field}>
                      {fieldErrorText(t, lang, e)}
                    </p>
                  ))}
              </td>
              <td><code>{row.id}</code></td>
              <td>{row.version}</td>
              <td>{typeText(t, row.type)}</td>
              <td>
                <Checkbox isSelected={row.active && row.state !== "shadowed"} isDisabled={!selectable && !row.active} onChange={(on) => onActivate(row, on)}>
                  <span className="os-visually-hidden">{t("ai-q-active-label", { name: row.name || row.id })}</span>
                </Checkbox>
              </td>
              <td className="os-ai-q-actions">
                {row.state === "ok" && <Button onPress={() => onCopy(row)}>{t("ai-q-copy")}</Button>}
                {(row.state === "ok" || row.state === "invalid") && <Button onPress={() => onEdit(row)}>{t("ai-q-edit")}</Button>}
                <Button onPress={() => onExport(row)}>{t("ai-q-export")}</Button>
                {row.state !== "invalid" && <Button onPress={() => onCompare(row)}>{t("ai-q-compare")}</Button>}
                {row.origin === "user" && (
                  <Button variant="danger" onPress={() => onDelete(row)}>
                    {t("ai-q-delete")}
                  </Button>
                )}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function ImportDialog({ onClose, onDone }: { onClose: () => void; onDone: (m: Message) => void }) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const [text, setText] = useState("");
  const [path, setPath] = useState("");
  const [result, setResult] = useState<ImportResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const textId = useId();
  const source = () => (text.trim() !== "" ? { text } : { path: path.trim() });
  const submit = async (choice?: "replace" | "copy") => {
    setError(null);
    try {
      const r = await track(questionsApi.import({ ...source(), ...(choice ? { choice } : {}) }));
      switch (r.state) {
        case "conflict":
        case "invalid":
          setResult(r);
          return;
        case "identical":
          onDone({ kind: "info", text: t("ai-q-import-identical", { id: r.id ?? "" }) });
          return;
        default:
          onDone({ kind: "info", text: t(`ai-q-import-${r.state}`, { id: r.id ?? "" }) });
      }
    } catch (e) {
      setError(errorMessage(t, e));
    }
  };
  const browse = async () => {
    const picked = await pickQuestionFile(false, t("ai-q-import-title"));
    if (typeof picked === "string") setPath(picked);
  };
  if (result?.state === "conflict") {
    return (
      <Dialog
        title={t("ai-q-conflict-title")}
        isOpen
        onOpenChange={(o) => {
          if (!o) onClose();
        }}
        footer={
          <div className="os-ai-q-footer">
            <Button onPress={onClose}>{t("ai-q-cancel")}</Button>
            <span className="os-ai-q-spacer" />
            {result.canReplace && <Button onPress={() => void submit("replace")}>{t("ai-q-replace")}</Button>}
            <Button variant="primary" onPress={() => void submit("copy")}>{t("ai-q-save-copy")}</Button>
          </div>
        }
      >
        <div data-ai-import-conflict>
          <p>{t("ai-q-conflict-text", { id: result.id ?? "" })}</p>
          <ul>
            {result.changes.map((c) => (
              <li key={c.field} data-field={c.field}><code>{c.field}</code></li>
            ))}
          </ul>
          {!result.canReplace && <p className="os-hint" role="note">{t("ai-q-conflict-system")}</p>}
          {error && <p className="os-field-error" role="alert">{error}</p>}
        </div>
      </Dialog>
    );
  }
  return (
    <Dialog
      title={t("ai-q-import-title")}
      isOpen
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      size="large"
      footer={<DialogFooter okLabel={t("ai-q-import-run")} cancelLabel={t("ai-q-cancel")} onOk={() => void submit()} onCancel={onClose} okDisabled={text.trim() === "" && path.trim() === ""} />}
    >
      <div className="os-ai-q-import" data-ai-import>
        <label htmlFor={textId} className="os-ai-q-label">{t("ai-q-import-text")}</label>
        <textarea id={textId} className="os-input os-ai-q-json" rows={10} spellCheck={false} value={text} onChange={(e) => setText(e.target.value)} />
        <div className="os-ai-q-path">
          <TextField label={t("ai-q-import-path")} value={path} onChange={setPath} />
          <Button onPress={() => void browse()}>{t("ai-q-browse")}</Button>
        </div>
        {result?.state === "invalid" && (
          <div role="alert" data-ai-import-invalid>
            <p className="os-field-error">{t("ai-q-import-invalid")}</p>
            <ul className="os-ai-q-errors">
              {result.errors.map((e, i) => (
                <li key={`${e.field}-${i}`} className="os-field-error" data-field={e.field}>{fieldErrorText(t, lang, e)}</li>
              ))}
            </ul>
          </div>
        )}
        {error && <p className="os-field-error" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

function ExportDialog({ row, onClose }: { row: QuestionRow; onClose: () => void }) {
  const t = useT();
  const [path, setPath] = useState("");
  const [text, setText] = useState("");
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const contentId = useId();
  useEffect(() => {
    questionsApi.export(row.id).then((r) => setText(r.text), (e) => setError(errorMessage(t, e)));
  }, [row.id, t]);
  const submit = async () => {
    setError(null);
    try {
      const r = await track(questionsApi.export(row.id, path.trim()));
      setDone(t("ai-q-export-done", { path: r.path ?? "" }));
    } catch (e) {
      setError(errorMessage(t, e));
    }
  };
  const browse = async () => {
    const picked = await pickQuestionFile(true, t("ai-q-export-title", { name: row.name }), `${row.id}.question.json`);
    if (typeof picked === "string") setPath(picked);
  };
  return (
    <Dialog
      title={t("ai-q-export-title", { name: row.name || row.id })}
      isOpen
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      size="large"
      footer={<DialogFooter okLabel={t("ai-q-export-run")} cancelLabel={t("ai-q-close")} onOk={() => void submit()} onCancel={onClose} okDisabled={path.trim() === ""} />}
    >
      <div className="os-ai-q-export" data-ai-export>
        <div className="os-ai-q-path">
          <TextField label={t("ai-q-export-path")} value={path} onChange={setPath} placeholder={`${row.id}.question.json`} />
          <Button onPress={() => void browse()}>{t("ai-q-browse")}</Button>
        </div>
        <label htmlFor={contentId} className="os-ai-q-label">{t("ai-q-export-content")}</label>
        <textarea id={contentId} className="os-input os-ai-q-json" rows={10} readOnly value={text} />
        {done && <p className="os-hint" role="status">{done}</p>}
        {error && <p className="os-field-error" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

function DiffDialog({ row, view, onClose }: { row: QuestionRow; view: QuestionsView; onClose: () => void }) {
  const t = useT();
  const options = [
    ...(view.storedVersions[row.id] ?? []).map((v) => ({ value: `stored:${row.id}:${v}`, label: t("ai-q-diff-stored", { name: row.name, version: v }) })),
    ...[...view.system, ...view.user]
      .filter((r) => !(r.id === row.id && r.origin === row.origin) && r.state !== "invalid")
      .map((r) => ({ value: `current:${r.id}`, label: t("ai-q-diff-current", { name: `${r.name} (${r.id})`, version: r.version }) })),
  ];
  const [against, setAgainst] = useState(options[0]?.value ?? "");
  const [result, setResult] = useState<DiffResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const compare = useCallback(async (value: string) => {
    setError(null);
    const [kind, id, version] = value.split(":");
    if (!id) return;
    try {
      const old = kind === "stored" ? { id, version } : { id };
      setResult(await questionsApi.diff(old, { id: row.id }));
    } catch (e) {
      setError(errorMessage(t, e));
    }
  }, [row.id, t]);
  useEffect(() => {
    if (against) void compare(against);
  }, [against, compare]);
  return (
    <Dialog
      title={t("ai-q-diff-title", { name: row.name || row.id })}
      isOpen
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
      size="large"
      footer={<DialogFooter okLabel={t("ai-q-close")} cancelLabel={t("ai-q-cancel")} onOk={onClose} onCancel={onClose} />}
    >
      <div className="os-ai-q-diff" data-ai-diff>
        <Select label={t("ai-q-diff-against")} value={against} onChange={setAgainst} options={options} />
        {result && result.changes.length === 0 && <p className="os-hint">{t("ai-q-diff-none")}</p>}
        {result && result.changes.length > 0 && (
          <table className="os-ai-q-table">
            <thead>
              <tr>
                <th scope="col">{t("ai-q-diff-field")}</th>
                <th scope="col">{t("ai-q-diff-old", { version: result.a.version })}</th>
                <th scope="col">{t("ai-q-diff-new", { version: result.b.version })}</th>
              </tr>
            </thead>
            <tbody>
              {result.changes.map((c) => (
                <tr key={c.field} data-field={c.field}>
                  <th scope="row"><code>{c.field}</code></th>
                  <td className="os-ai-q-value">{valueText(c.old)}</td>
                  <td className="os-ai-q-value">{valueText(c.new)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {error && <p className="os-field-error" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}
