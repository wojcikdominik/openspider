// Modellparameter eines Prompts (04 INTEG-175): Name, Typ und Wert.
import { useState } from "react";
import { useT } from "../../../i18n";
import { Button, Select, TextField } from "../../../ui/primitives";
import { textOf, typeOf, valueOf, type ParameterType, type PromptParameter } from "./model";

const TYPES: readonly ParameterType[] = ["text", "number", "boolean", "json"];

function Row({ parameter, disabled, onChange, onRemove }: { parameter: PromptParameter; disabled: boolean; onChange: (p: PromptParameter) => void; onRemove: () => void }) {
  const t = useT();
  // Eine angefangene Zahl oder ein angefangenes JSON steht nur hier; gilt nicht mehr, sobald der Wert von außen wechselt.
  const [typed, setTyped] = useState<{ type: ParameterType; text: string } | null>(null);
  const { value } = parameter;
  const kept = typed && JSON.stringify(valueOf(typed.type, typed.text)) === JSON.stringify(value) ? typed : null;
  const { type, text } = kept ?? { type: typeOf(value), text: textOf(value) };
  const edit = (next: { type: ParameterType; text: string }) => {
    setTyped(next);
    onChange({ ...parameter, value: valueOf(next.type, next.text) });
  };
  return (
    <li>
      <TextField label={t("ai-prompts-parameter-name")} value={parameter.name} isDisabled={disabled} onChange={(name) => onChange({ ...parameter, name })} />
      <Select label={t("ai-prompts-parameter-type")} value={type} isDisabled={disabled} onChange={(v) => edit({ type: v as ParameterType, text: v === "boolean" ? "true" : text })}
        options={TYPES.map((v) => ({ value: v, label: t(`ai-prompts-parameter-type-${v}`) }))} />
      {type === "boolean" ? (
        <Select label={t("ai-prompts-parameter-value")} value={text} isDisabled={disabled} onChange={(v) => edit({ type, text: v })}
          options={["true", "false"].map((v) => ({ value: v, label: v }))} />
      ) : (
        <TextField label={t("ai-prompts-parameter-value")} value={text} isDisabled={disabled} onChange={(v) => edit({ type, text: v })} />
      )}
      <Button isDisabled={disabled} aria-label={t("ai-prompts-drop", { value: parameter.name || t("ai-prompts-parameter-new") })} onPress={onRemove}>{t("ai-prompts-drop-label")}</Button>
    </li>
  );
}

/** `hidden` sind Parameter mit eigenem Feld (INTEG-187); sie bleiben erhalten. */
export function ParameterRows({ parameters, hidden, disabled, onChange }: {
  parameters: readonly PromptParameter[];
  hidden: (p: PromptParameter) => boolean;
  disabled: boolean;
  onChange: (next: PromptParameter[]) => void;
}) {
  const t = useT();
  return (
    <>
      <p className="os-label">{t("ai-prompts-parameters")}</p>
      <p className="os-hint">{t("ai-prompts-parameters-hint")}</p>
      <ul className="os-ai-prompt-params" aria-label={t("ai-prompts-parameters")}>
        {parameters.map((p, i) => !hidden(p) && (
          <Row key={i} parameter={p} disabled={disabled} onChange={(next) => onChange(parameters.map((x, n) => (n === i ? next : x)))} onRemove={() => onChange(parameters.filter((_, n) => n !== i))} />
        ))}
      </ul>
      <Button isDisabled={disabled} onPress={() => onChange([...parameters, { name: "", value: "" }])}>{t("ai-prompts-parameter-add")}</Button>
    </>
  );
}
