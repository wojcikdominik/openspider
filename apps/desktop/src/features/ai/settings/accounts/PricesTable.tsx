// Dialog „KI-Anbieter › Preise“ (AI-010, Nachtrag 28.11.2026: Pflicht in 1.1): Preistabelle mit `Provider`, `Model`, `Endpoint`,
// `Input $/1M`, `Output $/1M`, `Cache Read $/1M`, `Batch Discount`, `Long Context From`, `Regional Uplift %`, `Per Request $`,
// `Per Image $`, `Price Source` (`api` | `table` | `user`), `Verified At`; Überschreibungen je (Modell, Endpunkt) und
// „Preise zurücksetzen“. Modelle ohne Preis („Preis unbekannt“) erhalten hier ihren Preis.
import "../ai.css";
import "./accounts.css";
import { useMemo, useState } from "react";
import { useT } from "../../../../i18n";
import { Banner, Button, SearchField, TextField } from "../../../../ui/primitives";
import { modelKey, runAccountAction, type ModelView, type PriceInput } from "./api";
import { PROVIDER_NAME } from "./status";

/** Kanonische Spalten der Preistabelle (AI-010). */
export const PRICE_COLUMNS = [
  "Provider",
  "Model",
  "Endpoint",
  "Input $/1M",
  "Output $/1M",
  "Cache Read $/1M",
  "Batch Discount",
  "Long Context From",
  "Regional Uplift %",
  "Per Request $",
  "Per Image $",
  "Price Source",
  "Verified At",
] as const;

const FIELDS: readonly [keyof PriceInput, string][] = [
  ["inputPerMillion", "Input $/1M"],
  ["outputPerMillion", "Output $/1M"],
  ["cacheReadPerMillion", "Cache Read $/1M"],
  ["cacheWritePerMillion", "Cache Write $/1M"],
  ["perRequest", "Per Request $"],
  ["perImage", "Per Image $"],
];

function Editor({ model, onDone }: { model: ModelView; onDone: () => void }) {
  const t = useT();
  const p = model.price;
  const [values, setValues] = useState<Record<string, string>>(() => ({
    inputPerMillion: p?.inputPerMillion ?? "",
    outputPerMillion: p?.outputPerMillion ?? "",
    cacheReadPerMillion: p?.cacheReadPerMillion ?? "",
    cacheWritePerMillion: p?.cacheWritePerMillion ?? "",
    perRequest: p?.perRequest ?? "",
    perImage: p?.perImage ?? "",
  }));
  const [error, setError] = useState<string | null>(null);
  const save = async () => {
    const price: PriceInput = {};
    for (const [k] of FIELDS) {
      const v = (values[k] ?? "").trim();
      if (v !== "") price[k] = v;
    }
    const err = await runAccountAction({ action: "setPrice", provider: model.provider, model: model.model, endpoint: model.endpoint, price });
    if (err) return setError(t("ai-acc-price-invalid"));
    setError(null);
    onDone();
  };
  const remove = async () => {
    await runAccountAction({ action: "removePrice", provider: model.provider, model: model.model, endpoint: model.endpoint });
    onDone();
  };
  return (
    <fieldset className="os-ai-fieldset" data-ai-price-editor={modelKey(model)}>
      <legend>{t("ai-acc-price-edit-title", { model: model.model, endpoint: model.endpoint })}</legend>
      <div className="os-ai-acc-edit">
        {FIELDS.map(([k, label]) => (
          <TextField key={k} label={label} value={values[k] ?? ""} inputMode="decimal" onChange={(v) => setValues((s) => ({ ...s, [k]: v }))} />
        ))}
      </div>
      {error && <p className="os-field-error" role="alert">{error}</p>}
      <div className="os-ai-actions">
        <Button variant="primary" onPress={() => void save()}>{t("ai-acc-price-save")}</Button>
        {model.overridden && <Button onPress={() => void remove()}>{t("ai-acc-price-remove")}</Button>}
        <Button onPress={onDone}>{t("ui-dialog-cancel")}</Button>
      </div>
    </fieldset>
  );
}

export function PricesTable({ models }: { models: ModelView[] }) {
  const t = useT();
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [resetDone, setResetDone] = useState(false);
  const rows = useMemo(() => {
    const q = query.trim().toLowerCase();
    return q === "" ? models : models.filter((m) => `${m.provider} ${m.model} ${m.endpoint}`.toLowerCase().includes(q));
  }, [models, query]);
  const current = editing ? models.find((m) => modelKey(m) === editing) ?? null : null;
  const anyOverride = models.some((m) => m.overridden);
  const reset = async () => {
    const err = await runAccountAction({ action: "resetPrices" });
    setEditing(null);
    setResetDone(!err);
  };
  return (
    <div data-ai-prices>
      <p className="os-hint">{t("ai-acc-prices-hint")}</p>
      <div className="os-ai-acc-tools">
        <SearchField label={t("ai-acc-search")} value={query} onChange={setQuery} clearLabel={t("ai-acc-search-clear")} placeholder={t("ai-acc-search")} />
        <Button variant="danger" isDisabled={!anyOverride} onPress={() => void reset()}>{t("ai-acc-prices-reset")}</Button>
      </div>
      {resetDone && <Banner kind="info" onDismiss={() => setResetDone(false)} dismissLabel={t("ui-dialog-close")}>{t("ai-acc-prices-reset-done")}</Banner>}
      {current && <Editor key={editing ?? ""} model={current} onDone={() => setEditing(null)} />}
      <div className="os-ai-scroll" role="region" aria-label={t("ai-acc-prices")} tabIndex={0}>
        <table className="os-ai-table" data-ai-price-table>
          <thead>
            <tr>
              {PRICE_COLUMNS.map((c) => <th key={c} scope="col">{c}</th>)}
              <th scope="col"><span className="os-visually-hidden">{t("ai-acc-actions")}</span></th>
            </tr>
          </thead>
          <tbody>
            {rows.map((m) => {
              const p = m.price;
              return (
                <tr key={modelKey(m)} data-model={modelKey(m)} data-source={p?.source ?? "unknown"}>
                  <td>{PROVIDER_NAME[m.provider] ?? m.provider}</td>
                  <th scope="row">{m.model}</th>
                  <td>{m.endpoint}</td>
                  {p ? (
                    <>
                      <td className="os-ai-acc-num" data-col="Input $/1M">{p.inputPerMillion}</td>
                      <td className="os-ai-acc-num" data-col="Output $/1M">{p.outputPerMillion}</td>
                      <td className="os-ai-acc-num">{p.cacheReadPerMillion}</td>
                      <td className="os-ai-acc-num">{p.batchDiscountPercent ? `${p.batchDiscountPercent} %` : "–"}</td>
                      <td className="os-ai-acc-num" data-col="Long Context From">{p.longContextFrom ?? "–"}</td>
                      <td className="os-ai-acc-num">{p.regionalUpliftPercent ?? "–"}</td>
                      <td className="os-ai-acc-num">{p.perRequest}</td>
                      <td className="os-ai-acc-num">{p.perImage}</td>
                      <td data-col="Price Source">{p.source}</td>
                      <td data-col="Verified At">
                        {p.verifiedAt ?? "–"}
                        {p.stale && <span className="os-ai-warning" data-ai-price-stale> {t("ai-acc-price-stale")}</span>}
                      </td>
                    </>
                  ) : (
                    <td colSpan={10} data-ai-price-unknown>{t("ai-acc-price-unknown")}</td>
                  )}
                  <td>
                    {m.capabilitySource === "custom" ? <span className="os-hint">{t("ai-ep-price-elsewhere")}</span> : <Button variant="tool" onPress={() => setEditing(modelKey(m))}>
                      {p ? t("ai-acc-price-edit", { model: m.model }) : t("ai-acc-price-enter", { model: m.model })}
                    </Button>}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}
