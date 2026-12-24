// Abschnitt „An die Cloud senden“ im Aufgabendialog, Reiter „Exporte“ › „Lokale Dateien“ (CLOUD-015, OUT-160). Nur mit verbundenem Konto;
// ohne Verbindung bleibt eine vorhandene Angabe der Aufgabe unverändert, weil der Dialog sie dann nicht anfasst.
import "./evnxt.css";
import { useEffect, useRef, useState } from "react";
import { useFormat, useT } from "../../i18n";
import { evnxt } from "../../ipc/evnxt";
import type { TaskEvnxt } from "../../ipc/gen/TaskEvnxt";
import type { TaskEvnxtRun } from "../../ipc/gen/TaskEvnxtRun";
import { Banner, Button, Checkbox, Dialog, DialogFooter } from "../../ui/primitives";
import { DataFlow } from "./DataFlow";
import { bestWebsite, codeText, matchesDomain, quotaText, websiteLabel } from "./model";
import { ErrorNote, OpenService, useCommand } from "./parts";
import { reloadEvnxt, useConnected, useEvnxt } from "./store";

export function TaskSection({ value, saved = null, startUrl, onChange }: {
  value: TaskEvnxt | null;
  /** Gespeicherter Stand: Aus- und wieder Einschalten vor dem Speichern lässt die eigene Einwilligung der Aufgabe stehen. */
  saved?: TaskEvnxt | null;
  /** Start-URL der Aufgabe; `null` = Listenmodus. */
  startUrl: string | null;
  onChange: (value: TaskEvnxt | null) => void;
}) {
  const t = useT();
  const f = useFormat();
  const connected = useConnected();
  const status = useEvnxt((s) => s.status);
  const consent = useEvnxt((s) => s.consent);
  const { busy, error, run, clear } = useCommand();
  const [flow, setFlow] = useState(false);
  const asked = useRef(false);
  const websites = status?.websites ?? null;
  const load = () => void run(async () => { useEvnxt.setState({ status: await evnxt.refresh() }); });
  const wanted = value !== null;
  useEffect(() => {
    if (!connected || !wanted || websites || asked.current) return;
    asked.current = true;
    void run(async () => { useEvnxt.setState({ status: await evnxt.refresh() }); });
  }, [connected, wanted, websites, run]);
  if (!connected || !status?.account) return null;
  const list = startUrl === null;
  const allowed = (websites ?? []).filter((w) => w.uploadsAllowed);
  const chosen = websites?.find((w) => w.id === value?.website || w.domain === value?.website);
  const own = value?.consent ?? null;
  // Die eigene Einwilligung gilt wie die der App je Konto und Version der Inhaltsliste (CLOUD-017).
  const ownValid = !!own && !!consent && own.accountId === consent.accountId && own.contentVersion === consent.contentVersion;
  return (
    <fieldset className="os-evnxt-task" data-testid="evnxt-task">
      <legend>{t("evnxt-send-title")}</legend>
      <Checkbox isSelected={value !== null} isDisabled={list && value === null}
        onChange={(on) => onChange(on ? { website: bestWebsite(allowed, startUrl) ?? "", acceptPublishWarning: false, ...(saved?.consent ? { consent: saved.consent } : {}) } : null)}>{t("evnxt-task-send")}</Checkbox>
      {list && <p className="os-hint">{t("tasks-issue-evnxt-list-mode")}</p>}
      {value && <>
        <p className="os-hint">{t("evnxt-recipient", { account: status.account.name })}. {t("evnxt-task-note")}</p>
        {!status.account.canSend && <Banner kind="warning">{t("err-evnxt-insufficient-scope")}</Banner>}
        <label className="os-field">{t("evnxt-task-website")}<select value={chosen?.id ?? value.website} onChange={(e) => onChange({ ...value, website: e.target.value })}>
          <option value="">{t("evnxt-block-chooseWebsite")}</option>
          {value.website && !chosen && <option value={value.website}>{value.website}</option>}
          {(websites ?? []).map((w) => <option key={w.id} value={w.id} disabled={!w.uploadsAllowed}>{websiteLabel(w)}{w.uploadsAllowed ? "" : ` – ${t("evnxt-website-locked")}`}</option>)}
        </select></label>
        {chosen && <p className="os-hint">{quotaText(t, f, chosen.quota)}</p>}
        {chosen && startUrl && !matchesDomain(startUrl, chosen.domain) && <Banner kind="warning">{t("evnxt-task-mismatch", { domain: chosen.domain })}</Banner>}
        {busy && !websites && <p role="status">{t("evnxt-loading")}</p>}
        {error && <ErrorNote error={error} onDismiss={clear} />}
        {websites?.length === 0 && <><p>{t("evnxt-websites-none")}</p><div className="os-integ-actions"><OpenService /></div></>}
        <div className="os-integ-actions"><Button isDisabled={busy} onPress={load}>{t("evnxt-refresh")}</Button></div>
        <Checkbox isSelected={value.acceptPublishWarning} onChange={(acceptPublishWarning) => onChange({ ...value, acceptPublishWarning })}>{t("evnxt-task-accept")}</Checkbox>
        {own && consent && <p data-testid="evnxt-task-own-consent">{t(ownValid ? "evnxt-task-own-consent" : "evnxt-task-own-consent-invalid", { account: status.account.name })}</p>}
        {consent && !consent.granted && !ownValid && <Banner kind="warning"><p className="os-evnxt-text">{t("evnxt-task-consent")}</p><Button onPress={() => setFlow(true)}>{t("evnxt-task-consent-open")}</Button></Banner>}
      </>}
      <Dialog title={t("evnxt-flow-title")} description={t("evnxt-flow-lead")} isOpen={flow && !!consent} onOpenChange={setFlow} size="large"
        footer={<DialogFooter okLabel={t("evnxt-task-agree")} cancelLabel={t("ui-dialog-cancel")} okDisabled={busy} onCancel={() => setFlow(false)} onOk={() => void run(async () => {
          if (!consent?.accountId) return;
          setFlow(false);
          try { await evnxt.consentGrant({ accountId: consent.accountId, contentVersion: consent.contentVersion }); } finally { await reloadEvnxt(); }
        })} />}>
        {consent && <DataFlow kinds={consent.dataKinds} account={status.account.name} />}
      </Dialog>
    </fieldset>
  );
}

/** Ergebnis des Sendens im Verlauf einer Aufgabe. */
export function TaskRunNote({ run }: { run: TaskEvnxtRun | null | undefined }) {
  const t = useT();
  const f = useFormat();
  const connected = useConnected();
  if (!run || !connected) return null;
  return <div>{t(`evnxt-run-${run.state}`)}{run.state === "failed" && ` ${codeText(t, f, run.error ?? "processing_failed", { message: run.message })}`}</div>;
}
