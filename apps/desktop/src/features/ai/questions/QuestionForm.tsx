// Formular des Fragen-Editors (08 AI-030, AI-032; M4-D06b): Feldauswahl mit Pflichtfeld und Höchstlänge, Typ mit Werten bzw.
// Stufen, Geltungsbereich. Jede Bedienung ändert den Text der JSON-Ansicht (`definition.ts`); Fehler liefert die Live-Prüfung
// des Kerns und stehen zusätzlich am Feld.
import { useEffect, useId, useRef, useState } from "react";
import { useT, type TFn } from "../../../i18n";
import { Button, Checkbox, Select, TextField } from "../../../ui/primitives";
import type { QuestionFieldError } from "./api";
import {
  editInput, fieldOf, fieldsOf, inputOf, inputsOf, isRequired, jsonOnlyKeys, maxChars, numberInput, selectInput, withKey, withScope, withSubject, withType,
  type InputItem, type Json, type Stash, type Subject,
} from "./definition";

const NO_SEGMENT = "\u0000none";
const STANDARD = "standard";
const MAX_INSTRUCTIONS = 2000;
const MAX_ENTRIES = { choices: 20, levels: 10 } as const;

const str = (v: unknown): string => (typeof v === "string" ? v : "");

export function QuestionForm({ def, segments, errors, errorText, onChange }: {
  def: Json;
  /** Segmentnamen des Profils. */
  segments: readonly string[];
  errors: readonly QuestionFieldError[];
  errorText: (e: QuestionFieldError) => string;
  onChange: (next: Json) => void;
}) {
  const t = useT();
  const instructionsId = useId();
  const instructionsHint = useId();
  const stash = useRef<Stash>({ inputs: {} });
  /** Fehler genau an `path` (bzw. darunter), als ein Text. */
  const errorAt = (path: string, below = false): string | undefined => {
    const own = errors.filter((e) => e.field === path || (below && e.field.startsWith(`${path}/`)));
    return own.length > 0 ? own.map(errorText).join(" ") : undefined;
  };
  const text = (key: string, label: string) => (
    <TextField label={label} value={str(def[key])} onChange={(v) => onChange(withKey(def, key, v))} error={errorAt(`/${key}`)} />
  );
  const type = str(def.type);
  const subject = str(def.subject);
  const instructions = str(def.instructions);
  const instructionsError = errorAt("/instructions");
  const others = jsonOnlyKeys(def);
  const typeError = errorAt("/type");
  return (
    <div className="os-ai-q-form" data-ai-question-form>
      <div className="os-ai-q-row">
        {text("name", t("ai-q-col-name"))}
        {text("id", t("ai-q-col-id"))}
        {text("version", t("ai-q-col-version"))}
      </div>
      <div className="os-ai-q-row">
        <Select
          label={t("ai-q-col-type")}
          value={type}
          options={(["predicate", "choice", "score"] as const).map((value) => ({ value, label: t(`ai-q-type-${value}`) }))}
          onChange={(v) => v !== type && onChange(withType(def, v, stash.current))}
        />
        <Select
          label={t("ai-q-form-subject")}
          value={subject}
          options={(["page", "image"] as const).map((value) => ({ value, label: t(`ai-q-form-subject-${value}`) }))}
          onChange={(v) => onChange(withSubject(def, v as Subject, stash.current))}
        />
      </div>
      {typeError && <p className="os-field-error">{typeError}</p>}
      <div className="os-field">
        <label htmlFor={instructionsId} className="os-label">{t("ai-q-form-instructions")}</label>
        <textarea
          id={instructionsId}
          className="os-input os-ai-q-instructions"
          rows={4}
          value={instructions}
          aria-invalid={instructionsError !== undefined}
          aria-describedby={instructionsHint}
          onChange={(e) => onChange(withKey(def, "instructions", e.target.value))}
        />
        <p id={instructionsHint} className={instructionsError ? "os-field-error" : "os-hint"}>
          {instructionsError ?? t("ai-q-form-instructions-hint", { count: [...instructions].length, max: MAX_INSTRUCTIONS })}
        </p>
      </div>
      {type === "choice" && <Entries kind="choices" def={def} error={errorAt("/choices", true)} onChange={onChange} />}
      {type === "score" && <Entries kind="levels" def={def} error={errorAt("/levels", true)} onChange={onChange} />}
      <Inputs def={def} error={errorAt("/inputs", true)} onChange={onChange} />
      <ScopeFields t={t} def={def} segments={segments} error={errorAt("/scope", true)} onChange={onChange} />
      {others.length > 0 && (
        <p className="os-hint" role="note" data-ai-question-json-only>
          {t("ai-q-form-json-only", { keys: others.join(", ") })}
        </p>
      )}
    </div>
  );
}

/** Werte (`choice`) bzw. Stufen (`score`, aufsteigend geordnet). */
function Entries({ kind, def, error, onChange }: { kind: "choices" | "levels"; def: Json; error?: string; onChange: (next: Json) => void }) {
  const t = useT();
  const key = kind === "choices" ? "value" : "label";
  const list = (def[kind] as Json[] | undefined) ?? [];
  const set = (next: Json[]) => onChange(withKey(def, kind, next));
  const move = (from: number, to: number) => {
    const next = [...list];
    const [item] = next.splice(from, 1);
    next.splice(to, 0, item!);
    set(next);
  };
  return (
    <fieldset className="os-ai-q-group" data-ai-question-entries={kind}>
      <legend>{t(`ai-q-form-${kind}`)}</legend>
      {list.map((entry, i) => {
        const n = i + 1;
        return (
          <div key={i} className="os-ai-q-entry">
            <TextField label={t(`ai-q-form-${kind}-key`, { n })} value={str(entry[key])} onChange={(v) => set(list.map((e, j) => (j === i ? { ...e, [key]: v } : e)))} />
            <TextField
              label={t("ai-q-form-description", { n })}
              value={str(entry.description)}
              onChange={(v) => set(list.map((e, j) => (j === i ? { ...e, description: v } : e)))}
            />
            <Button variant="tool" aria-label={t("ai-q-form-up", { n })} isDisabled={i === 0} onPress={() => move(i, i - 1)}>↑</Button>
            <Button variant="tool" aria-label={t("ai-q-form-down", { n })} isDisabled={i === list.length - 1} onPress={() => move(i, i + 1)}>↓</Button>
            <Button variant="tool" aria-label={t("ai-q-form-remove", { n })} onPress={() => set(list.filter((_, j) => j !== i))}>×</Button>
          </div>
        );
      })}
      <div>
        <Button isDisabled={list.length >= MAX_ENTRIES[kind]} onPress={() => set([...list, { [key]: "", description: "" }])}>{t(`ai-q-form-${kind}-add`)}</Button>
      </div>
      {error && <p className="os-field-error">{error}</p>}
    </fieldset>
  );
}

/** Feldauswahl (AI-032): ein Kästchen je Feld, ein Feld ist also nie doppelt wählbar (K4-92). */
function Inputs({ def, error, onChange }: { def: Json; error?: string; onChange: (next: Json) => void }) {
  const t = useT();
  const inputs = inputsOf(def);
  const set = (next: InputItem[]) => onChange(withKey(def, "inputs", next));
  const image = def.subject === "image";
  const allowed = fieldsOf(def.subject);
  // Über die JSON-Ansicht gewählte, hier unzulässige Felder bleiben sichtbar, damit sie sich abwählen lassen.
  const foreign = [...new Set(inputs.map(fieldOf))].filter((f) => !allowed.includes(f));
  const pageText = inputOf(inputs, "page_text");
  const limit = maxChars(pageText);
  return (
    <fieldset className="os-ai-q-group" data-ai-question-inputs>
      <legend>{t("ai-q-form-inputs")}</legend>
      <table className="os-ai-q-table">
        <thead>
          <tr>
            <th scope="col">{t("ai-q-form-field")}</th>
            <th scope="col">{t("ai-q-form-required")}</th>
          </tr>
        </thead>
        <tbody>
          {[...allowed, ...foreign].map((field) => {
            const item = inputOf(inputs, field);
            // Bei einer Bildfrage ist `image` immer Pflichtfeld (K4-62).
            const always = image && field === "image";
            return (
              <tr key={field} data-ai-input={field}>
                <td>
                  <Checkbox isSelected={item !== undefined} isDisabled={always && item !== undefined} onChange={(on) => set(selectInput(inputs, field, on))}>
                    <code>{field}</code>
                  </Checkbox>
                </td>
                <td>
                  <Checkbox
                    isSelected={item !== undefined && (always || isRequired(item))}
                    isDisabled={item === undefined || always}
                    onChange={(required) => set(editInput(inputs, field, { required }))}
                  >
                    <span className="os-visually-hidden">{t("ai-q-form-required-label", { field })}</span>
                  </Checkbox>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <p className="os-hint">{t("ai-q-form-required-hint")}</p>
      {pageText !== undefined && (
        <TextField
          label={t("ai-q-form-max-chars")}
          value={limit === undefined ? "" : String(limit)}
          inputMode="numeric"
          description={t("ai-q-form-max-chars-hint")}
          onChange={(v) => set(editInput(inputs, "page_text", { max_chars: numberInput(v) }))}
        />
      )}
      {error && <p className="os-field-error">{error}</p>}
    </fieldset>
  );
}

function ScopeFields({ t, def, segments, error, onChange }: { t: TFn; def: Json; segments: readonly string[]; error?: string; onChange: (next: Json) => void }) {
  const scope = (def.scope as Json | undefined) ?? {};
  const segment = str(scope.segment);
  const names = segment !== "" && !segments.includes(segment) ? [...segments, segment] : segments;
  const indexable = typeof scope.indexable_only === "boolean" ? String(scope.indexable_only) : STANDARD;
  return (
    <fieldset className="os-ai-q-group" data-ai-question-scope-fields>
      <legend>{t("ai-q-form-scope")}</legend>
      <div className="os-ai-q-row">
        <ListField
          label={t("ai-q-form-content-types")}
          placeholder={def.subject === "image" ? "image" : "html"}
          value={scope.content_types as unknown[] | undefined}
          parse={(v) => v}
          onChange={(v) => onChange(withScope(def, "content_types", v))}
        />
        <ListField
          label={t("ai-q-form-status-codes")}
          placeholder="200"
          value={scope.status_codes as unknown[] | undefined}
          parse={numberInput}
          onChange={(v) => onChange(withScope(def, "status_codes", v))}
        />
        <Select
          label={t("ai-q-form-indexable")}
          value={indexable}
          options={[
            { value: STANDARD, label: t("ai-q-form-indexable-standard") },
            { value: "true", label: t("ai-q-form-yes") },
            { value: "false", label: t("ai-q-form-no") },
          ]}
          onChange={(v) => onChange(withScope(def, "indexable_only", v === STANDARD ? undefined : v === "true"))}
        />
        <Select
          label={t("ai-q-form-segment")}
          value={segment === "" ? NO_SEGMENT : segment}
          options={[{ value: NO_SEGMENT, label: t("ai-q-form-segment-none") }, ...names.map((value) => ({ value, label: value }))]}
          onChange={(v) => onChange(withScope(def, "segment", v === NO_SEGMENT ? undefined : v))}
        />
      </div>
      <p className="os-hint">{t("ai-q-form-scope-hint")}</p>
      {error && <p className="os-field-error">{error}</p>}
    </fieldset>
  );
}

/** Liste als Text mit Kommas. Der getippte Text bleibt stehen, solange er denselben Wert ergibt (z. B. „200, “). */
function ListField({ label, placeholder, value, parse, onChange }: {
  label: string;
  placeholder: string;
  value: unknown[] | undefined;
  parse: (text: string) => unknown;
  onChange: (value: unknown[] | undefined) => void;
}) {
  const shown = (value ?? []).join(", ");
  const [text, setText] = useState(shown);
  const read = (v: string): unknown[] | undefined => {
    const list = v.split(/[,\s]+/).filter((x) => x !== "").map(parse);
    return list.length > 0 ? list : undefined;
  };
  useEffect(() => {
    setText((cur) => ((read(cur) ?? []).join(", ") === shown ? cur : shown));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- nur eine Änderung von außen setzt den Text neu
  }, [shown]);
  return (
    <TextField
      label={label}
      value={text}
      placeholder={placeholder}
      onChange={(v) => {
        setText(v);
        onChange(read(v));
      }}
    />
  );
}
