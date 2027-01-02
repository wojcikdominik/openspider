// Eigener, OpenAI-kompatibler Endpunkt (04 INTEG-161): Adresse, Schlüssel, Header, Modelle mit Fähigkeiten und Preiswahl,
// „Fähigkeiten prüfen“ und Löschen. Geprüft und gespeichert wird im Kern (`ai.accountsTest`); Schlüssel und geheime Werte
// gehen nur hin und kommen nie zurück.
import "../ai.css";
import "./accounts.css";
import { useState } from "react";
import { useFormat, useT, type TFn } from "../../../../i18n";
import type { CmdError } from "../../../../ipc/gen/CmdError";
import { Banner, Button, Checkbox, Dialog, DialogFooter, Select, TextField } from "../../../../ui/primitives";
import { runAccountAction, useAccounts, type AccountView, type CustomDefinition, type CustomId, type CustomModel, type StructuredMode } from "./api";

/** Höchstzahl eigener Endpunkte und zusätzlicher Header (Kern: `os_ai::custom`). */
export const MAX_ENDPOINTS = 5;
const MAX_HEADERS = 10;

const NO_CAPS = { text: null, structured: null, vision: null, embeddings: null };
export const newModel = (name: string): CustomModel => ({
  name, stated: { ...NO_CAPS }, checked: { ...NO_CAPS }, checkedAt: null, maxOutputTokens: null, contextLength: null, limitParam: "max_tokens", billing: null, rpm: null,
});
export const newDefinition = (): CustomDefinition => ({
  id: "", name: "", baseUrl: "", modelsPath: "/models", chatPath: "/chat/completions", embeddingsPath: "/embeddings", usesKey: false, keyHeader: "",
  headers: [], models: [], concurrentRequests: null, timeoutSeconds: null, euStatement: false, unpricedRequestLimit: 1000,
});

/** Meldung zu einem abgelehnten Speichern: je Feld der Grund, sonst der Fehlertext des Kerns. */
export function saveErrors(t: TFn, e: CmdError): Record<string, string> {
  const issues = (e.args as { issues?: { path: string; message: string }[] } | null)?.issues;
  if (e.messageKey !== "err-ai-endpoint-invalid" || !issues) return { "": t(e.messageKey, { code: e.code }) };
  return Object.fromEntries(issues.map((i) => [i.path, t(`ai-ep-invalid-${i.message}`)]));
}

function NumberField({ label, value, onChange, hint, error }: { label: string; value: number | null; onChange: (v: number | null) => void; hint?: string; error?: string }) {
  const t = useT();
  const [text, setText] = useState(value === null ? "" : String(value));
  const bad = text.trim() !== "" && !/^\d+$/.test(text.trim());
  return (
    <TextField
      label={label}
      value={text}
      inputMode="numeric"
      description={hint}
      error={bad ? t("ai-ep-invalid-range") : error}
      onChange={(v) => {
        setText(v);
        if (v.trim() === "") onChange(null);
        // Eine unlesbare Eingabe wird nicht still verworfen: 0 lehnt der Kern beim Speichern ab.
        else onChange(/^\d+$/.test(v.trim()) ? Number(v) : 0);
      }}
    />
  );
}

const AUTO = "auto";
const triState = (v: boolean | null) => (v === null ? AUTO : v ? "yes" : "no");
const fromTri = (v: string): boolean | null => (v === AUTO ? null : v === "yes");

function ModelEditor({ model, account, saved, onChange, onRemove, error }: {
  model: CustomModel; account: AccountView | null; saved: boolean; onChange: (m: CustomModel) => void; onRemove: () => void; error?: string;
}) {
  const t = useT();
  const fmt = useFormat();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const c = model.checked;
  const known = (v: boolean | null | undefined, fallback: boolean) => t((v ?? fallback) ? "ai-acc-yes" : "ai-acc-no");
  const caps: { key: "text" | "vision" | "embeddings"; label: string; fallback: boolean }[] = [
    { key: "text", label: "Text", fallback: true },
    { key: "vision", label: "Vision", fallback: false },
    { key: "embeddings", label: "Embeddings", fallback: false },
  ];
  const modeLabel = (m: StructuredMode) => t(`ai-ep-structured-${m}`);
  const billing = model.billing?.mode ?? AUTO;
  const loopback = account?.custom?.loopback ?? false;
  const check = async () => {
    setBusy(true);
    const err = await runAccountAction({ action: "checkCapabilities", provider: account!.provider as CustomId, model: model.name });
    setBusy(false);
    setFailure(err ? t(err.messageKey, { detail: err.detail ?? "" }) : null);
  };
  return (
    <fieldset className="os-ai-fieldset" data-ai-ep-model={model.name}>
      <legend>{model.name}</legend>
      <div className="os-ai-acc-edit">
        {caps.map(({ key, label, fallback }) => (
          <Select
            key={key}
            label={model.stated[key] === null ? label : t("ai-ep-stated", { capability: label })}
            value={triState(model.stated[key])}
            options={[
              { value: AUTO, label: t(c[key] === null ? "ai-ep-cap-assumed" : "ai-ep-cap-checked", { value: known(c[key], fallback) }) },
              { value: "yes", label: t("ai-acc-yes") },
              { value: "no", label: t("ai-acc-no") },
            ]}
            onChange={(v) => onChange({ ...model, stated: { ...model.stated, [key]: fromTri(v) } })}
          />
        ))}
        <Select
          label={model.stated.structured === null ? "Structured Output" : t("ai-ep-stated", { capability: "Structured Output" })}
          value={model.stated.structured ?? AUTO}
          options={[
            { value: AUTO, label: t(c.structured === null ? "ai-ep-cap-assumed" : "ai-ep-cap-checked", { value: modeLabel(c.structured ?? "none") }) },
            ...(["schema", "json", "none"] as const).map((m) => ({ value: m, label: modeLabel(m) })),
          ]}
          onChange={(v) => onChange({ ...model, stated: { ...model.stated, structured: v === AUTO ? null : (v as StructuredMode) } })}
        />
        <Select
          label={t("ai-ep-billing")}
          value={billing}
          options={[
            { value: AUTO, label: t(loopback ? "ai-ep-billing-auto-free" : "ai-ep-billing-auto-unknown") },
            { value: "price", label: t("ai-ep-billing-price") },
            { value: "free", label: t("ai-ep-billing-free") },
            { value: "unpriced", label: t("ai-ep-billing-unpriced") },
          ]}
          onChange={(v) => onChange({ ...model, billing: v === AUTO ? null : v === "price" ? { mode: "price", inputPerMillion: "", outputPerMillion: "" } : { mode: v as "free" | "unpriced" } })}
        />
        {model.billing?.mode === "price" && (
          <>
            <TextField label="Input $/1M" value={model.billing.inputPerMillion} inputMode="decimal" onChange={(v) => onChange({ ...model, billing: { mode: "price", inputPerMillion: v, outputPerMillion: (model.billing as { outputPerMillion: string }).outputPerMillion } })} />
            <TextField label="Output $/1M" value={model.billing.outputPerMillion} inputMode="decimal" onChange={(v) => onChange({ ...model, billing: { mode: "price", inputPerMillion: (model.billing as { inputPerMillion: string }).inputPerMillion, outputPerMillion: v } })} />
          </>
        )}
        <NumberField label={t("ai-ep-max-output")} value={model.maxOutputTokens} onChange={(v) => onChange({ ...model, maxOutputTokens: v })} />
        <NumberField label={t("ai-ep-context")} value={model.contextLength} onChange={(v) => onChange({ ...model, contextLength: v })} />
        <NumberField label={t("ai-ep-rpm")} value={model.rpm} onChange={(v) => onChange({ ...model, rpm: v })} />
        <Select
          label={t("ai-ep-limit-param")}
          value={model.limitParam}
          options={[{ value: "max_tokens", label: "max_tokens" }, { value: "max_completion_tokens", label: "max_completion_tokens" }]}
          onChange={(v) => onChange({ ...model, limitParam: v as CustomModel["limitParam"] })}
        />
      </div>
      {model.billing?.mode === "unpriced" && <p className="os-hint os-ai-warning" role="note" data-ai-ep-unpriced>{t("ai-ep-unpriced-hint")}</p>}
      {error && <p className="os-field-error" role="alert">{error}</p>}
      {failure && <p className="os-field-error" role="alert">{failure}</p>}
      <p className="os-hint">{model.checkedAt ? t("ai-ep-checked-at", { date: fmt.dateTime(model.checkedAt) }) : t("ai-ep-unchecked")}</p>
      <div className="os-ai-actions">
        <Button isDisabled={!saved || busy} onPress={() => void check()}>{busy ? t("ai-ep-checking") : t("ai-ep-check")}</Button>
        <Button variant="danger" onPress={onRemove}>{t("ai-ep-model-remove", { model: model.name })}</Button>
      </div>
      <p className="os-hint">{saved ? t("ai-ep-check-cost") : t("ai-ep-check-save-first")}</p>
    </fieldset>
  );
}

/** Formular eines Endpunkts; `account = null` beim Anlegen. `onSaved` erhält die Anbieterkennung. */
function EndpointForm({ account, onSaved }: { account: AccountView | null; onSaved?: (id: CustomId) => void }) {
  const t = useT();
  const stored = account?.custom?.definition ?? null;
  const [d, setD] = useState<CustomDefinition>(stored ?? newDefinition());
  const [key, setKey] = useState("");
  const [remember, setRemember] = useState(true);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [modelName, setModelName] = useState("");
  const set = (change: Partial<CustomDefinition>) => setD((cur) => ({ ...cur, ...change }));
  const dirty = stored === null || JSON.stringify(stored) !== JSON.stringify(d) || key !== "";
  const setModel = (i: number, m: CustomModel) => set({ models: d.models.map((x, j) => (j === i ? m : x)) });
  const addModels = (names: string[]) => set({ models: [...d.models, ...names.filter((n) => !d.models.some((m) => m.name === n)).map(newModel)] });
  const discovered = (account?.custom?.discovered ?? []).filter((n) => !d.models.some((m) => m.name === n));
  const save = async () => {
    setBusy(true);
    // Geheime Werte gehen getrennt von der Definition an den Kern; der Name gilt erst beim Speichern.
    const secretHeaders = Object.fromEntries(d.headers.filter((h) => h.secret && h.value !== "").map((h) => [h.name, h.value]));
    const endpointDefinition = { ...d, headers: d.headers.map((h) => (h.secret ? { ...h, value: "" } : h)) };
    const err = await runAccountAction({ action: "saveEndpoint", create: stored === null, endpointDefinition, ...(key ? { key } : {}), secretHeaders, remember });
    setBusy(false);
    if (err && err.messageKey !== "err-ai-keychain-session") return setErrors(saveErrors(t, err));
    setErrors(err ? saveErrors(t, err) : {});
    setKey("");
    setD(endpointDefinition);
    onSaved?.(`custom:${d.id}`);
  };
  const k = account?.key;
  const https = !/^http:\/\//i.test(d.baseUrl.trim());
  return (
    <div className="os-ai-fieldset" data-ai-ep-form={stored?.id ?? "new"}>
      {errors[""] && <Banner kind="error" onDismiss={() => setErrors({})} dismissLabel={t("ui-dialog-close")}>{errors[""]}</Banner>}
      <TextField label={t("ai-ep-name")} value={d.name} error={errors.name} onChange={(name) => set({ name })} />
      {stored === null
        ? <TextField label={t("ai-ep-id")} value={d.id} error={errors.id} description={t("ai-ep-id-hint")} onChange={(id) => set({ id })} />
        : <p className="os-hint" data-ai-ep-id>{t("ai-ep-id-fixed", { id: `custom:${d.id}` })}</p>}
      <TextField label={t("ai-ep-url")} value={d.baseUrl} type="url" inputMode="url" error={errors.baseUrl} description={t("ai-ep-url-hint")} onChange={(baseUrl) => set({ baseUrl })} />
      {account?.custom?.unencrypted && !https && <p className="os-hint os-ai-warning" role="note" data-ai-ep-unencrypted>{t("ai-ep-unencrypted")}</p>}
      <Checkbox isSelected={d.usesKey} onChange={(usesKey) => set({ usesKey })}>{t("ai-ep-uses-key")}</Checkbox>
      {d.usesKey && (
        <>
          {k && (
            <p data-ai-ep-key-state={k.status}>
              {k.status === "present" && t(`ai-acc-key-${k.source === "environment" ? "env" : k.source === "session" ? "session" : "keychain"}`, { masked: k.masked ?? "", variable: k.envVar ?? "" })}
              {k.status === "origin-changed" && t("ai-ep-err-origin")}
              {(k.status === "missing" || k.status === "not-required") && t("ai-acc-key-missing")}
              {k.status === "keychain-unavailable" && t("ai-acc-key-keychain-unavailable", { message: k.message ?? "" })}
            </p>
          )}
          <TextField label={t("ai-ep-key")} type="password" value={key} onChange={setKey} description={t("ai-ep-key-hint")} />
          <TextField label={t("ai-ep-key-header")} value={d.keyHeader} error={errors.keyHeader} description={t("ai-ep-key-header-hint")} onChange={(keyHeader) => set({ keyHeader })} />
        </>
      )}
      <Checkbox isSelected={remember} onChange={setRemember}>{t("ai-acc-key-remember")}</Checkbox>

      <details>
        <summary>{t("ai-ep-advanced")}</summary>
        <TextField label={t("ai-ep-models-path")} value={d.modelsPath} error={errors.modelsPath} description={t("ai-ep-models-path-hint")} onChange={(modelsPath) => set({ modelsPath })} />
        <TextField label={t("ai-ep-chat-path")} value={d.chatPath} error={errors.chatPath} description={t("ai-ep-path-hint")} onChange={(chatPath) => set({ chatPath })} />
        <TextField label={t("ai-ep-embeddings-path")} value={d.embeddingsPath} error={errors.embeddingsPath} onChange={(embeddingsPath) => set({ embeddingsPath })} />
        <NumberField label={t("ai-ep-concurrency")} value={d.concurrentRequests} error={errors.concurrentRequests} hint={t("ai-ep-concurrency-hint")} onChange={(concurrentRequests) => set({ concurrentRequests })} />
        <NumberField label={t("ai-ep-timeout")} value={d.timeoutSeconds} error={errors.timeoutSeconds} hint={t("ai-ep-timeout-hint")} onChange={(timeoutSeconds) => set({ timeoutSeconds })} />
        <NumberField label={t("ai-ep-unpriced-limit")} value={d.unpricedRequestLimit} error={errors.unpricedRequestLimit} hint={t("ai-ep-unpriced-limit-hint")} onChange={(v) => set({ unpricedRequestLimit: v ?? 1000 })} />
        <Checkbox isSelected={d.euStatement} onChange={(euStatement) => set({ euStatement })}>{t("ai-ep-eu")}</Checkbox>
        <h5 className="os-settings-heading">{t("ai-ep-headers")}</h5>
        {d.headers.map((h, i) => {
          const change = (next: Partial<typeof h>) => set({ headers: d.headers.map((x, j) => (j === i ? { ...x, ...next } : x)) });
          return (
            <div key={i} className="os-ai-row" data-ai-ep-header={i}>
              <TextField label={t("ai-ep-header-name", { n: i + 1 })} value={h.name} error={errors[`headers.${i}`]} onChange={(name) => change({ name })} />
              <TextField
                label={t("ai-ep-header-value", { n: i + 1 })}
                type={h.secret ? "password" : "text"}
                value={h.value}
                description={h.secret ? t("ai-ep-header-secret-hint") : undefined}
                onChange={(value) => change({ value })}
              />
              <Checkbox isSelected={h.secret} onChange={(secret) => change({ secret, value: "" })}>{t("ai-ep-header-secret")}</Checkbox>
              <Button variant="tool" aria-label={t("ai-ep-header-remove", { n: i + 1 })} onPress={() => set({ headers: d.headers.filter((_, j) => j !== i) })}>×</Button>
            </div>
          );
        })}
        {errors.headers && <p className="os-field-error" role="alert">{errors.headers}</p>}
        <Button isDisabled={d.headers.length >= MAX_HEADERS} onPress={() => set({ headers: [...d.headers, { name: "", value: "", secret: true }] })}>{t("ai-ep-header-add")}</Button>
      </details>

      <h5 className="os-settings-heading">{t("ai-ep-models")}</h5>
      <p className="os-hint">{t("ai-ep-models-hint")}</p>
      {d.models.map((m, i) => (
        <ModelEditor
          key={`${m.name}|${m.checkedAt ?? ""}`}
          model={m}
          account={account}
          saved={!dirty}
          error={errors[`models.${i}`]}
          onChange={(next) => setModel(i, next)}
          onRemove={() => set({ models: d.models.filter((_, j) => j !== i) })}
        />
      ))}
      {discovered.length > 0 && (
        <Select
          label={t("ai-ep-model-from-list", { count: discovered.length })}
          value={AUTO}
          options={[{ value: AUTO, label: "–" }, ...discovered.map((n) => ({ value: `m:${n}`, label: n }))]}
          onChange={(v) => v !== AUTO && addModels([v.slice(2)])}
        />
      )}
      <div className="os-ai-row">
        <TextField label={t("ai-ep-model-name")} value={modelName} onChange={setModelName} />
        <Button
          isDisabled={modelName.trim() === ""}
          onPress={() => {
            addModels([modelName.trim()]);
            setModelName("");
          }}
        >
          {t("ai-ep-model-add")}
        </Button>
      </div>
      <div className="os-ai-actions">
        <Button variant="primary" isDisabled={busy || !dirty} onPress={() => void save()}>{t(stored === null ? "ai-ep-create" : "ai-ep-save")}</Button>
      </div>
      {Object.keys(errors).some((e) => e !== "") && <p className="os-field-error" role="alert">{t("err-ai-endpoint-invalid")}</p>}
    </div>
  );
}

/** Endpunkt ändern, löschen; das Formular beginnt nach jedem gespeicherten Stand neu. */
export function CustomEndpointEditor({ account }: { account: AccountView }) {
  const t = useT();
  const [confirm, setConfirm] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const custom = account.custom!;
  const remove = async () => {
    setConfirm(false);
    const err = await runAccountAction({ action: "removeEndpoint", provider: account.provider as CustomId });
    setFailure(err ? t(err.messageKey, { code: err.code }) : null);
  };
  return (
    <div data-ai-ep={account.provider}>
      <p className="os-hint">{t("ai-ep-recipient", { host: custom.host })} {t("ai-ep-unknown-terms")}</p>
      <EndpointForm key={JSON.stringify(custom.definition)} account={account} />
      {failure && <p className="os-field-error" role="alert">{failure}</p>}
      <Button variant="danger" onPress={() => setConfirm(true)}>{t("ai-ep-remove")}</Button>
      <Dialog
        title={t("ai-ep-remove-title", { name: custom.definition.name })}
        isOpen={confirm}
        onOpenChange={(o) => !o && setConfirm(false)}
        footer={<DialogFooter okLabel={t("ai-ep-remove")} cancelLabel={t("ui-dialog-cancel")} onOk={() => void remove()} onCancel={() => setConfirm(false)} />}
      >
        <p>{t("ai-ep-remove-text")}</p>
      </Dialog>
    </div>
  );
}

/** „Eigenen Endpunkt hinzufügen“ mit Dialog; höchstens fünf. */
export function AddCustomEndpoint({ count, onCreated }: { count: number; onCreated: (id: CustomId) => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const loaded = useAccounts((s) => s.view !== null);
  const close = () => setOpen(false);
  const full = count >= MAX_ENDPOINTS;
  return (
    <div className="os-ai-acc-tools" data-ai-ep-add>
      <Button isDisabled={!loaded || full} onPress={() => setOpen(true)}>{t("ai-ep-add")}</Button>
      {full && <span className="os-hint">{t("ai-ep-invalid-endpoint-count")}</span>}
      <Dialog title={t("ai-ep-add-title")} isOpen={open} onOpenChange={(o) => !o && close()} size="large" footer={<Button onPress={close}>{t("ui-dialog-cancel")}</Button>}>
        <p className="os-hint">{t("ai-ep-intro")}</p>
        <EndpointForm
          account={null}
          onSaved={(id) => {
            close();
            onCreated(id);
          }}
        />
      </Dialog>
    </div>
  );
}
