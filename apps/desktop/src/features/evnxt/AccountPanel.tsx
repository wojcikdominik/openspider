// Eintrag „evnxt“ im Dialog „API-Zugriff“ (CLOUD-001 bis CLOUD-003, CLOUD-017): verbinden, trennen, Rechte, Websites mit Kontingent,
// Einwilligung. Der Schlüssel steht nur im Eingabefeld und wird beim Verbinden sofort daraus entfernt.
import "./evnxt.css";
import { useEffect, useRef, useState } from "react";
import { useFormat, useT, type TFn } from "../../i18n";
import type { Formatters } from "../../i18n/format";
import { evnxt } from "../../ipc/evnxt";
import type { EvnxtStatus } from "../../ipc/gen/EvnxtStatus";
import { Banner, Button, Checkbox, Dialog, DialogFooter, TextField } from "../../ui/primitives";
import { DataFlow } from "./DataFlow";
import { errorText, isActive, quotaText, websiteLabel } from "./model";
import { ErrorNote, OpenService, useCommand } from "./parts";
import { reloadEvnxt, useEvnxt } from "./store";

/** Genau einer der vier Status (INTEG-001). */
export function connectionText(t: TFn, f: Formatters, status: EvnxtStatus | null): string {
  switch (status?.state) {
    case "connecting": return t("integ-status-connecting");
    case "connected": return t("integ-status-connected-as", { account: status.account?.name ?? "" });
    case "error": {
      const http = typeof status.error?.args.status === "number" ? `${status.error.args.status} ` : "";
      return t("integ-status-error", { message: status.error ? http + errorText(t, f, status.error) : t("err-evnxt-unknown") });
    }
    default: return t("integ-status-disconnected");
  }
}

/** Beschriftung in der Liste der Einträge, Gruppe „Konto“. */
export function EvnxtEntryLabel() {
  const t = useT();
  const f = useFormat();
  const status = useEvnxt((s) => s.status);
  return (
    <span className="os-integ-entry" data-integ-group="account">
      <span className="os-integ-entry-name"><span className="os-evnxt-group">{t("evnxt-group")}</span>evnxt</span>
      <span className="os-integ-entry-status" data-state={status?.state ?? "disconnected"} data-testid="integ-status-entry-evnxt">{connectionText(t, f, status)}</span>
    </span>
  );
}

const KNOWN_SCOPES: Record<string, string> = { "crawl:read": "evnxt-scope-read", "crawl:write": "evnxt-scope-write" };

export function EvnxtAccountPanel() {
  const t = useT();
  const f = useFormat();
  const status = useEvnxt((s) => s.status);
  const consent = useEvnxt((s) => s.consent);
  const active = useEvnxt((s) => s.sends.some(isActive));
  const [key, setKey] = useState("");
  const [remember, setRemember] = useState(true);
  const [replace, setReplace] = useState(false);
  const [flow, setFlow] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [withdrawing, setWithdrawing] = useState(false);
  const connecting = useCommand();
  const leaving = useCommand();
  const other = useCommand();
  const statusRef = useRef<HTMLParagraphElement>(null);
  const state = connecting.busy ? "connecting" : (status?.state ?? "disconnected");
  const account = status?.account ?? null;
  const websites = status?.websites ?? null;
  const busy = state === "connecting" || leaving.busy;
  const keepFocus = () => statusRef.current?.focus();

  useEffect(() => { void reloadEvnxt(); }, []);
  // Den Eintrag zu öffnen ist die Aktion, nach der ein Fehler gezeigt werden darf (CLOUD-002). Nach dem Verbinden sind die Websites schon da.
  const asked = useRef(false);
  const { run: runOther } = other;
  useEffect(() => {
    if (asked.current || !account || websites || status?.state !== "connected") return;
    asked.current = true;
    void runOther(async () => { useEvnxt.setState({ status: await evnxt.refresh() }); });
  }, [account, websites, status?.state, runOther]);

  const connect = () => {
    const entered = key.trim();
    if (!entered || busy) return;
    setKey("");
    keepFocus();
    void connecting.run(async () => {
      try {
        const next = await evnxt.connect({ key: entered, remember });
        useEvnxt.setState({ status: next });
        setReplace(false);
      } finally {
        await reloadEvnxt();
      }
    });
  };
  const disconnect = () => {
    setConfirm(false);
    setReplace(false);
    keepFocus();
    void leaving.run(async () => {
      try { await evnxt.disconnect(); } finally { await reloadEvnxt(); }
    });
  };
  // CLOUD-015: Aufgaben mit eigener Einwilligung (Rechner ohne App) senden nach dem Zurücknehmen weiter; das sagt die App vorher.
  const ownConsentTasks = consent?.ownConsentTasks ?? [];
  const withdraw = () => {
    setWithdrawing(false);
    keepFocus();
    void other.run(async () => {
      try { await evnxt.consentWithdraw(); } finally { await reloadEvnxt(); }
    });
  };
  // Geänderte Aufgaben melden sich nicht von selbst, deshalb hier neu lesen. Der Dialog nennt sie vor dem Zurücknehmen.
  const askWithdraw = () => void other.run(async () => {
    const latest = await evnxt.consentStatus();
    useEvnxt.setState({ consent: latest });
    if (latest.ownConsentTasks.length > 0) { setWithdrawing(true); return; }
    keepFocus();
    try { await evnxt.consentWithdraw(); } finally { await reloadEvnxt(); }
  });
  const askKey = !account || state === "error" || replace;
  const shown = connecting.busy && status ? { ...status, state: "connecting" as const } : connecting.busy ? { state: "connecting" as const, sessionOnly: false } : status;

  return (
    <div className="os-integ-account os-evnxt-account">
      <p ref={statusRef} tabIndex={-1} className="os-integ-status" data-state={state} data-testid="integ-status-evnxt" role="status">
        {leaving.busy ? t("evnxt-disconnecting") : connectionText(t, f, shown)}
      </p>
      {!account && <p>{t("evnxt-intro")}</p>}
      {leaving.error && <ErrorNote error={leaving.error} onDismiss={leaving.clear} />}
      {account && !account.canSend && <Banner kind="warning">{t("err-evnxt-insufficient-scope")}</Banner>}
      {account && status?.sessionOnly && <p className="os-hint">{t("evnxt-session-only")}</p>}
      {account && (
        <div>
          <p className="os-evnxt-text">{t("evnxt-scopes")} {account.scopes.length > 0 ? account.scopes.map((s) => (KNOWN_SCOPES[s] ? t(KNOWN_SCOPES[s]) : s)).join(", ") : t("evnxt-scope-none")}</p>
        </div>
      )}
      {askKey && (
        <form className="os-evnxt-key" onSubmit={(e) => { e.preventDefault(); connect(); }}>
          <TextField label={t("evnxt-key")} type="password" value={key} onChange={setKey} description={t("evnxt-key-hint")} isDisabled={busy} />
          <Checkbox isSelected={remember} onChange={setRemember} isDisabled={busy}>{t("evnxt-remember")}</Checkbox>
        </form>
      )}
      <p className="os-hint">{t("evnxt-workspace-note")}</p>
      <div className="os-integ-actions">
        {askKey && <Button variant="primary" isDisabled={busy || key.trim() === ""} onPress={connect}>{t(account ? "evnxt-reconnect" : "evnxt-connect")}</Button>}
        {account && !askKey && <Button isDisabled={busy} onPress={() => setReplace(true)}>{t("evnxt-new-key")}</Button>}
        {(account || state === "error") && <Button isDisabled={busy} onPress={() => (active ? setConfirm(true) : disconnect())}>{t("evnxt-disconnect")}</Button>}
        <OpenService />
      </div>
      {account && (
        <section className="os-evnxt-section">
          <h3>{t("evnxt-websites")}</h3>
          {websites?.length === 0 && <p>{t("evnxt-websites-none")}</p>}
          {websites && websites.length > 0 && (
            <ul className="os-evnxt-websites" data-testid="evnxt-websites">
              {websites.map((w) => (
                <li key={w.id}>
                  <strong>{websiteLabel(w)}</strong>
                  <span>{quotaText(t, f, w.quota)}</span>
                  {!w.uploadsAllowed && <span className="os-hint">{t("evnxt-website-locked")}</span>}
                </li>
              ))}
            </ul>
          )}
          {!websites && other.busy && <p>{t("evnxt-loading")}</p>}
          {other.error && status?.state !== "error" && <ErrorNote error={other.error} onDismiss={other.clear} />}
          <div className="os-integ-actions">
            <Button isDisabled={busy || other.busy} onPress={() => void other.run(async () => {
              try { useEvnxt.setState({ status: await evnxt.refresh() }); } finally { await reloadEvnxt(); }
            })}>{t("evnxt-refresh")}</Button>
          </div>
        </section>
      )}
      {account && consent && (
        <section className="os-evnxt-section">
          <h3>{t("evnxt-consent-section")}</h3>
          <p data-testid="evnxt-consent">{t(consent.granted ? "evnxt-consent-given" : "evnxt-consent-missing")}</p>
          <div className="os-integ-actions">
            <Button onPress={() => setFlow(true)}>{t("evnxt-flow-show")}</Button>
            {consent.granted && <Button isDisabled={other.busy} onPress={askWithdraw}>{t("evnxt-consent-withdraw")}</Button>}
          </div>
          {consent.granted && <p className="os-hint">{t("evnxt-consent-withdraw-hint")}</p>}
        </section>
      )}
      <Dialog title={t("evnxt-flow-show")} isOpen={flow && !!consent && !!account} onOpenChange={setFlow} size="large"
        footer={<div className="os-dialog-footer"><div className="os-dialog-footer-actions"><Button onPress={() => setFlow(false)}>{t("ui-dialog-close")}</Button></div></div>}>
        {consent && account && <DataFlow kinds={consent.dataKinds} account={account.name} />}
      </Dialog>
      <Dialog title={t("evnxt-consent-withdraw")} isOpen={withdrawing} onOpenChange={setWithdrawing} size="medium"
        footer={<DialogFooter okLabel={t("evnxt-consent-withdraw")} cancelLabel={t("ui-dialog-cancel")} onOk={withdraw} onCancel={() => setWithdrawing(false)} />}>
        <div className="os-evnxt-send">
          <p>{t("evnxt-consent-withdraw-hint")}</p>
          <p>{t("evnxt-withdraw-tasks")}</p>
          <ul>{ownConsentTasks.map((name, i) => <li key={i}>{name}</li>)}</ul>
          <p>{t("evnxt-withdraw-tasks-hint")}</p>
        </div>
      </Dialog>
      <Dialog title={t("evnxt-disconnect-title")} isOpen={confirm} onOpenChange={setConfirm} size="small"
        footer={<DialogFooter okLabel={t("evnxt-disconnect")} cancelLabel={t("ui-dialog-cancel")} okVariant="danger" onOk={disconnect} onCancel={() => setConfirm(false)} />}>
        <p>{t("evnxt-disconnect-body")}</p>
      </Dialog>
    </div>
  );
}
