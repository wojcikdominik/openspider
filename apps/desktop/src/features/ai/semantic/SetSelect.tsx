// Auswahl des Embedding-Satzes (INTEG-188): Der Kern rechnet mit den Vektoren des gewählten Satzes neu, ohne Anfrage.
import { useId } from "react";
import { useT } from "../../../i18n";
import { semanticApi, setKey, type SemanticStatus } from "./api";

export function SetSelect({ status, disabled, onDone }: { status: SemanticStatus; disabled: boolean; onDone: (error: unknown) => void }) {
  const t = useT();
  const id = useId();
  const selected = status.sets.find((s) => s.selected);
  if (status.sets.length === 0) return null;
  return <label className="os-label os-semantic-set" htmlFor={id}>{t("semantic-set")}
    <select id={id} className="os-input" disabled={disabled} value={selected ? setKey(selected) : ""} onChange={(e) => {
      const next = status.sets.find((s) => setKey(s) === e.target.value);
      if (next) void semanticApi.select(next).then(() => onDone(null), onDone);
    }}>
      {!selected && <option value="">{t("semantic-set-none")}</option>}
      {status.sets.map((s) => <option key={setKey(s)} value={setKey(s)}>{t("semantic-set-option", { provider: s.provider, model: s.model, dimensions: s.dimensions, vectors: s.vectors })}</option>)}
    </select>
  </label>;
}
