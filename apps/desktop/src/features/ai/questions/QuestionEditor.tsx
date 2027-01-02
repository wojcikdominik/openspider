// Fragen-Editor (08 AI-030 „Fragen-Editor (Formular + JSON-Ansicht) mit Live-Validierung“; M4-D06, Formular und Dropdown
// „Ausführung“ M4-D06b). Formular und JSON-Ansicht zeigen denselben Text; die Ausführung (AI-035) steht im Profil.
// Die Prüfung läuft während der Eingabe über `ai.questionsSave` mit `dryRun` (dieselbe Prüfung wie beim Speichern, nichts wird
// geschrieben); Fehler zeigen die Feldangabe des Kerns. „Speichern“ schreibt nur ohne Fehler. Am Geltungsbereich steht bei einem
// Segment der Hinweis, dass die Frage erst nach dem Crawl läuft (08 AI-020, Nachtrag 28.11.2026, N01 E19).
import { useEffect, useId, useRef, useState } from "react";
import { useLanguageStore, useT } from "../../../i18n";
import { toCmdError } from "../../../ipc/errors";
import { Dialog, DialogFooter, Tabs } from "../../../ui/primitives";
import { TesterButton } from "../tester/TesterButton";
import { questionsApi, segmentOf, type QuestionRouting, type SaveResult } from "./api";
import { readDefinition, toText } from "./definition";
import { QuestionForm } from "./QuestionForm";
import { AUTOMATIC, RoutingSelect, useRoutingTasks } from "./RoutingSelect";
import { fieldErrorText, warningText } from "./text";

/** Verzögerung der Live-Prüfung nach der letzten Eingabe. */
export const LIVE_CHECK_DELAY_MS = 250;

export interface EditorTarget {
  /** Kennung der bearbeiteten Frage; `null` = neue Frage. */
  previousId: string | null;
  name: string;
  text: string;
  /** Gespeicherte Ausführung der Frage; fehlt sie, „automatisch“. */
  routing?: QuestionRouting;
}


export function QuestionEditor({ target, segments, onClose, onSaved, track }: {
  target: EditorTarget;
  /** Segmentnamen des Profils (Auswahl im Formular). */
  segments: readonly string[];
  onClose: () => void;
  onSaved: (result: SaveResult) => void;
  /** Meldet einen laufenden Schreibvorgang an den Bibliotheksdialog (Schließen wartet darauf, UI-125). */
  track: <T>(p: Promise<T>) => Promise<T>;
}) {
  const t = useT();
  const lang = useLanguageStore((s) => s.lang);
  const [text, setText] = useState(target.text);
  // Startet mit dem Formular; was es nicht darstellen kann, öffnet in der JSON-Ansicht mit den Fehlern der Live-Prüfung.
  const [view, setView] = useState<"json" | "form">(() => (readDefinition(target.text) ? "form" : "json"));
  // Nur eine im Dialog geänderte Ausführung wird mitgesendet; sonst bleibt der Profileintrag, wie er ist.
  const [routing, setRouting] = useState<QuestionRouting | null>(null);
  const tasks = useRoutingTasks();
  const [check, setCheck] = useState<SaveResult | null>(null);
  const [checking, setChecking] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const seq = useRef(0);
  const areaId = useId();
  const errorsId = useId();

  useEffect(() => {
    const mine = ++seq.current;
    setChecking(true);
    const timer = setTimeout(() => {
      questionsApi
        .save({ text, previousId: target.previousId, dryRun: true, ...(routing ? { routing } : {}) })
        .then((r) => {
          if (mine === seq.current) setCheck(r);
        })
        .catch((e) => {
          if (mine === seq.current) setFailure(toCmdError(e).messageKey);
        })
        .finally(() => {
          if (mine === seq.current) setChecking(false);
        });
    }, LIVE_CHECK_DELAY_MS);
    return () => clearTimeout(timer);
  }, [text, routing, target.previousId]);

  const save = async () => {
    setSaving(true);
    setFailure(null);
    try {
      const r = await track(questionsApi.save({ text, previousId: target.previousId, ...(routing ? { routing } : {}) }));
      seq.current++;
      setCheck(r);
      setChecking(false);
      if (r.saved) onSaved(r);
    } catch (e) {
      const err = toCmdError(e);
      setFailure(err.messageKey === "err-ai-preview-off" ? t("ai-q-preview-off") : t("ai-q-error", { detail: err.detail ?? err.messageKey }));
    } finally {
      setSaving(false);
    }
  };

  const errors = check?.errors ?? [];
  const routingError = errors.find((e) => e.code === "routing-model");
  const def = readDefinition(text);
  const segment = segmentOf(text);
  const title = target.previousId ? t("ai-q-editor-edit", { name: target.name }) : t("ai-q-editor-new");
  return (
    <Dialog
      title={title}
      isOpen
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="large"
      isDismissable={false}
      footer={<DialogFooter okLabel={t("ai-q-editor-save")} cancelLabel={t("ai-q-cancel")} onOk={() => void save()} onCancel={onClose} okDisabled={saving} />}
    >
      <div className="os-ai-q-editor" data-ai-question-editor>
        <Tabs
          label={t("ai-q-editor-views")}
          selected={view}
          onSelect={(id) => setView(id === "form" ? "form" : "json")}
          tabs={[
            {
              id: "form",
              label: t("ai-q-editor-view-form"),
              content: def ? (
                <QuestionForm def={def} segments={segments} errors={errors} errorText={(e) => fieldErrorText(t, lang, e)} onChange={(next) => setText(toText(next))} />
              ) : (
                <p className="os-hint" role="note" data-ai-question-form-unavailable>
                  {t("ai-q-form-unavailable")}
                </p>
              ),
            },
            {
              id: "json",
              label: t("ai-q-editor-view-json"),
              content: (
                <div className="os-ai-q-editor">
                  <label htmlFor={areaId} className="os-ai-q-label">
                    {t("ai-q-editor-json")}
                  </label>
                  <textarea
                    id={areaId}
                    className="os-input os-ai-q-json"
                    value={text}
                    spellCheck={false}
                    rows={18}
                    aria-invalid={errors.length > 0}
                    aria-describedby={errorsId}
                    onChange={(e) => setText(e.target.value)}
                  />
                </div>
              ),
            },
          ]}
        />
        <p className="os-hint">{t("ai-q-editor-hint")}</p>
        <RoutingSelect
          value={routing ?? target.routing ?? AUTOMATIC}
          subject={typeof def?.subject === "string" ? def.subject : "page"}
          tasks={tasks}
          error={routingError && fieldErrorText(t, lang, routingError)}
          onChange={setRouting}
        />
        {/* 08 AI-042: testet die Frage, wie sie gerade im Editor steht; dafür muss sie gültig sein. */}
        <div data-ai-question-test>
          <TesterButton draft={{ text, subject: typeof def?.subject === "string" ? def.subject : "page" }} isDisabled={checking || !check?.ok} />
        </div>
        <section aria-label={t("ai-q-editor-scope")} data-ai-question-scope>
          <h4 className="os-ai-q-subhead">{t("ai-q-editor-scope")}</h4>
          {segment !== null ? (
            <>
              <p className="os-hint">{t("ai-q-segment-label", { segment })}</p>
              <p className="os-hint" role="note" data-ai-segment-hint>
                {t("ai-q-segment-hint")}
              </p>
            </>
          ) : null}
        </section>
        <div id={errorsId} role="status" aria-live="polite" data-ai-question-check>
          {checking ? (
            <p className="os-hint">{t("ai-q-editor-checking")}</p>
          ) : errors.length > 0 ? (
            <>
              <p className="os-ai-q-error-head">{t("ai-q-editor-errors")}</p>
              <ul className="os-ai-q-errors">
                {errors.map((e, i) => (
                  <li key={`${e.field}-${i}`} className="os-field-error" data-field={e.field}>
                    {fieldErrorText(t, lang, e)}
                  </li>
                ))}
              </ul>
            </>
          ) : check?.ok ? (
            <p className="os-hint" data-ai-question-valid>
              {t("ai-q-editor-valid", { version: check.version ?? "" })}
            </p>
          ) : null}
          {(check?.warnings ?? []).map((w) => (
            <p key={w.field} className="os-hint" role="note" data-ai-question-warning={w.kind}>
              {warningText(t, w)}
            </p>
          ))}
        </div>
        {failure && (
          <p className="os-field-error" role="alert">
            {failure}
          </p>
        )}
      </div>
    </Dialog>
  );
}
