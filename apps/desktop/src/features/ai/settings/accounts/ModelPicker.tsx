// Modellwahl je Aufgabe mit Suche und Preisspalten (AI-005 „Eingaben“/„Ausgabe“, K4-59 (a)): `Model`, `Context`, `Input $/1M`,
// `Output $/1M`, `Per Request $`, `Per Image $`, `Long Context From` (Nachtrag 24.11.2026), `Structured Output`, `Vision`.
// Modelle ohne benötigte Fähigkeit sind ausgegraut mit Hinweis (Zuweisbarkeit rechnet der Kern, `ai.settingsSet`); Modelle
// ohne Preis sind wählbar und zeigen „Preis unbekannt“ (AI-010). Dazu die Meldung „nicht mehr verfügbar“ für gewählte Modelle,
// die in der Live-Liste fehlen (AI-010, Format INTEG-160).
import "../ai.css";
import "./accounts.css";
import { useEffect, useMemo, useState } from "react";
import { useT } from "../../../../i18n";
import { Button, Dialog, DialogFooter, SearchField, Select } from "../../../../ui/primitives";
import { useAiPreview } from "../../preview";
import { CLOUD_MARK, type ModelOption, type ModelRef, type TaskRow } from "../api";
import { modelKey, reloadAccounts, useAccounts, type AccountsView, type ModelView } from "./api";
import { PROVIDER_NAME, unavailableModels } from "./status";

/** Kanonische Spalten der Modellauswahl (AI-005, Nachtrag 24.11.2026). */
export const PICKER_COLUMNS = [
  "Model",
  "Context",
  "Input $/1M",
  "Output $/1M",
  "Per Request $",
  "Per Image $",
  "Long Context From",
  "Structured Output",
  "Vision",
] as const;

/** Stand der Konten für die Modellwahl (nur mit Schalter „KI (Vorschau)“; ohne Konten `null`). */
export function useAccountsView(): AccountsView | null {
  const on = useAiPreview();
  const view = useAccounts((s) => s.view);
  useEffect(() => {
    if (on && !useAccounts.getState().view) void reloadAccounts();
  }, [on]);
  return on ? view : null;
}

interface PickerRow {
  option: ModelOption;
  info: ModelView | null;
}

function yesNo(t: (k: string) => string, v: boolean | undefined, known: boolean): string {
  if (!known) return t("ai-acc-unknown");
  return v ? t("ai-acc-yes") : t("ai-acc-no");
}

/** Auswahlliste mit Suche und Preisspalten für die Aufgabe `row`. */
export function ModelPicker({ row, view, onPick }: { row: TaskRow; view: AccountsView | null; onPick: (ref: ModelRef) => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const rows: PickerRow[] = useMemo(() => {
    const byKey = new Map((view?.models ?? []).map((m) => [modelKey(m), m]));
    const q = query.trim().toLowerCase();
    return row.models
      .filter((m) => q === "" || `${m.provider} ${m.model} ${byKey.get(modelKey(m))?.name ?? ""}`.toLowerCase().includes(q))
      .map((option) => ({ option, info: byKey.get(modelKey(option)) ?? null }));
  }, [row.models, view, query]);
  const close = () => setOpen(false);
  return (
    <>
      <Button variant="tool" onPress={() => setOpen(true)} data-ai-picker-open={row.task}>
        {t("ai-acc-picker-open", { task: row.task })}
      </Button>
      <Dialog
        title={t("ai-acc-picker-title", { task: row.task })}
        isOpen={open}
        onOpenChange={(o) => !o && close()}
        size="large"
        footer={<DialogFooter okLabel={t("ui-dialog-close")} cancelLabel={t("ui-dialog-cancel")} onOk={close} onCancel={close} />}
      >
        <div data-ai-picker={row.task}>
          <SearchField label={t("ai-acc-search")} value={query} onChange={setQuery} clearLabel={t("ai-acc-search-clear")} placeholder={t("ai-acc-search")} />
          <div className="os-ai-scroll" role="region" aria-label={t("ai-acc-picker-title", { task: row.task })} tabIndex={0}>
            <table className="os-ai-table" data-ai-picker-table>
              <thead>
                <tr>
                  <th scope="col">Provider</th>
                  {PICKER_COLUMNS.map((c) => <th key={c} scope="col">{c}</th>)}
                  <th scope="col"><span className="os-visually-hidden">{t("ai-acc-actions")}</span></th>
                </tr>
              </thead>
              <tbody>
                {rows.map(({ option: m, info }) => {
                  const p = info?.price ?? null;
                  const known = info?.capabilitiesKnown ?? m.capabilitiesKnown;
                  return (
                    <tr
                      key={modelKey(m)}
                      data-model={modelKey(m)}
                      aria-disabled={m.assignable ? undefined : true}
                      className={m.assignable ? undefined : "os-ai-acc-disabled"}
                    >
                      <td>{PROVIDER_NAME[m.provider] ?? m.provider}</td>
                      <th scope="row">
                        {m.model} <span className="os-ai-acc-group">{m.endpoint}</span>
                        {m.cloud && <span className="os-ai-acc-group" data-ai-cloud> {CLOUD_MARK}</span>}
                        {!m.assignable && (
                          <span className="os-ai-acc-group" data-ai-picker-blocked>
                            {t("ai-acc-picker-blocked", { missing: m.missing.join(", ") })}
                          </span>
                        )}
                      </th>
                      <td className="os-ai-acc-num" data-col="Context">{info?.context ?? "–"}</td>
                      {p ? (
                        <>
                          <td className="os-ai-acc-num" data-col="Input $/1M">{p.inputPerMillion}</td>
                          <td className="os-ai-acc-num" data-col="Output $/1M">{p.outputPerMillion}</td>
                          <td className="os-ai-acc-num" data-col="Per Request $">{p.perRequest}</td>
                          <td className="os-ai-acc-num" data-col="Per Image $">{p.perImage}</td>
                          <td className="os-ai-acc-num" data-col="Long Context From">{p.longContextFrom ?? "–"}</td>
                        </>
                      ) : (
                        <td colSpan={5} data-ai-price-unknown>{t(m.cloud ? "ai-acc-price-ollama-cloud" : "ai-acc-price-unknown")}</td>
                      )}
                      <td data-col="Structured Output">{yesNo(t, info?.capabilities.structuredOutput, known && !!info)}</td>
                      <td data-col="Vision">{yesNo(t, info?.capabilities.vision, known && !!info)}</td>
                      <td>
                        <Button
                          variant="tool"
                          isDisabled={!m.assignable}
                          onPress={() => {
                            onPick({ provider: m.provider, model: m.model, endpoint: m.endpoint });
                            close();
                          }}
                        >
                          {t("ai-acc-picker-choose", { model: m.model })}
                        </Button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      </Dialog>
    </>
  );
}

const refLabel = (r: ModelRef): string => `${r.provider} · ${r.model} (${r.endpoint})`;
const refKey = (r: ModelRef): string => `${r.provider}|${r.model}|${r.endpoint}`;

/**
 * Meldung je gewähltem Modell, das beim Anbieter nicht mehr verfügbar ist (INTEG-160: „Modell <name> ist beim Anbieter nicht
 * mehr verfügbar“ mit Auswahlliste der verfügbaren Modelle; ohne Auswahl bleibt die Aufgabe unverändert).
 */
export function UnavailableNotice({ row, view, onReplace }: { row: TaskRow; view: AccountsView | null; onReplace: (role: "model" | "fallback", from: ModelRef, to: ModelRef) => void }) {
  const t = useT();
  const items = unavailableModels(row, view);
  if (items.length === 0) return null;
  return (
    <div data-ai-unavailable>
      {items.map((u) => (
        <div key={`${u.role}|${refKey(u.ref)}`} className="os-ai-fieldset" data-ai-unavailable-model={refKey(u.ref)}>
          <p className="os-field-error" role="alert">{t("ai-acc-model-unavailable", { model: u.ref.model })}</p>
          {u.available.length > 0 && (
            <Select
              label={t("ai-acc-model-replace", { model: u.ref.model })}
              value="__keep"
              options={[{ value: "__keep", label: t("ai-acc-model-keep") }, ...u.available.map((r) => ({ value: refKey(r), label: refLabel(r) }))]}
              onChange={(k) => {
                const to = u.available.find((r) => refKey(r) === k);
                if (to) onReplace(u.role, u.ref, to);
              }}
            />
          )}
        </div>
      ))}
    </div>
  );
}
