// Ein KI-Konto (M4-U03): Status nach INTEG-001, Schlüssel hinterlegen/ändern/entfernen mit maskierter Anzeige und Herkunft
// „aus Umgebungsvariable“ (AI-009, INTEG-002), Server-URL von Ollama (AI-006, gemeinsames Feld mit 04), „Verbinden“/„Trennen“,
// Anzahl der Modelle und – nur OpenRouter – Kontostand (AI-005). Dieselbe Komponente steht im Dialog „API-Zugriff“ unter „KI“
// und im Reiter „Konten“ der KI-Einstellungen (Klärung K4-58).
import "../ai.css";
import "./accounts.css";
import { useEffect, useState } from "react";
import { useT } from "../../../../i18n";
import { usePrefs } from "../../../../state/prefs";
import { Banner, Button, Checkbox, TextField } from "../../../../ui/primitives";
import type { CmdError } from "../../../../ipc/gen/CmdError";
import { reloadAccounts, runAccountAction, useAccounts, type AccountId, type AccountView, type BalanceView } from "./api";
import { CustomEndpointEditor } from "./CustomEndpoint";
import { accountName, allowedActions, PROVIDER_NAME, statusText } from "./status";

export function useFailure(): [string | null, (e: CmdError | null) => void] {
  const t = useT();
  const [text, setText] = useState<string | null>(null);
  return [
    text,
    (e) => {
      if (!e) return setText(null);
      const args = { ...(e.args as Record<string, unknown>), code: e.code };
      setText(e.messageKey.startsWith("err-ai-") ? t(e.messageKey, args) : (e.detail ?? t(e.messageKey, args)));
    },
  ];
}

/** Kontostand von OpenRouter (Spaltennamen aus AI-005, Beträge in USD). */
export function Balance({ balance }: { balance: BalanceView }) {
  const t = useT();
  if (balance.error) return <p className="os-hint" data-ai-balance-error>{t("ai-acc-balance-error", { message: balance.error })}</p>;
  const rows: [string, string | null][] = [
    ["Limit", balance.unlimited ? t("ai-acc-unlimited") : balance.limit],
    ["Limit Remaining", balance.unlimited ? t("ai-acc-unlimited") : balance.limitRemaining],
    ["Limit Reset", balance.limitReset],
    ["Usage (Total)", balance.usageTotal],
    ["Usage (Day)", balance.usageDay],
    ["Usage (Week)", balance.usageWeek],
    ["Usage (Month)", balance.usageMonth],
  ];
  return (
    <section aria-label={t("ai-acc-balance")} data-ai-balance>
      <h5 className="os-settings-heading">{t("ai-acc-balance")}</h5>
      <dl className="os-ai-acc-balance">
        {rows.map(([label, value]) => (
          <div key={label} data-col={label}>
            <dt>{label}</dt>
            <dd>{value ?? "–"}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

function KeySection({ account }: { account: AccountView }) {
  const t = useT();
  const [key, setKey] = useState("");
  const [remember, setRemember] = useState(true);
  const [failure, setFailure] = useFailure();
  const [busy, setBusy] = useState(false);
  const k = account.key;
  const save = async () => {
    setBusy(true);
    const err = await runAccountAction({ action: "saveKey", provider: account.provider, key, remember });
    setBusy(false);
    setFailure(err);
    if (!err || err.messageKey === "err-ai-keychain-session") setKey("");
  };
  const remove = async () => {
    setBusy(true);
    setFailure(await runAccountAction({ action: "removeKey", provider: account.provider }));
    setBusy(false);
  };
  const stored = k.status === "present" && k.source !== "environment";
  return (
    <div className="os-ai-fieldset" data-ai-key>
      <p data-ai-key-state={k.status} data-ai-key-source={k.source ?? undefined}>
        {k.status === "present" && k.source === "environment" && t("ai-acc-key-env", { masked: k.masked ?? "", variable: k.envVar ?? "" })}
        {k.status === "present" && k.source === "keychain" && t("ai-acc-key-keychain", { masked: k.masked ?? "" })}
        {k.status === "present" && k.source === "session" && t("ai-acc-key-session", { masked: k.masked ?? "" })}
        {k.status === "missing" && t("ai-acc-key-missing")}
        {k.status === "keychain-unavailable" && t("ai-acc-key-keychain-unavailable", { message: k.message ?? "" })}
      </p>
      {k.source === "environment" && <p className="os-hint">{t("ai-acc-key-env-hint", { variable: k.envVar ?? "" })}</p>}
      <div className="os-ai-row">
        <TextField
          label={t("ai-acc-key-label", { provider: PROVIDER_NAME[account.provider] ?? account.provider })}
          type="password"
          value={key}
          onChange={setKey}
          description={t("ai-acc-key-hint")}
        />
        <Button onPress={() => void save()} isDisabled={busy}>{stored ? t("ai-acc-key-change") : t("ai-acc-key-save")}</Button>
      </div>
      <Checkbox isSelected={remember} onChange={setRemember}>{t("ai-acc-key-remember")}</Checkbox>
      {stored && (
        <div className="os-ai-actions">
          <Button variant="danger" onPress={() => void remove()} isDisabled={busy}>{t("ai-acc-key-remove")}</Button>
        </div>
      )}
      {failure && <Banner kind="warning" onDismiss={() => setFailure(null)} dismissLabel={t("ui-dialog-close")}>{failure}</Banner>}
    </div>
  );
}

function ServerUrl({ account }: { account: AccountView }) {
  const t = useT();
  const current = account.serverUrl ?? account.defaultServerUrl ?? "";
  const [url, setUrl] = useState(current);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [edited, setEdited] = useState(false);
  // Neuer Stand aus dem Kern übernimmt das Feld nur, solange der Nutzer nichts eingegeben hat.
  useEffect(() => {
    if (!edited) setUrl(current);
  }, [current, edited]);
  const apply = async () => {
    const trimmed = url.trim();
    const value = trimmed === "" || trimmed === account.defaultServerUrl ? null : trimmed;
    try {
      // JSON-Merge-Patch auf das gemeinsame Feld (`settings.set`, AI-006); `null` = Standard-URL.
      await usePrefs.getState().patch({ aiApp: { providerEndpoints: { ollama: { baseUrl: value } } } });
      setError(null);
      setSaved(true);
      setEdited(false);
      await reloadAccounts();
    } catch {
      setSaved(false);
      setError(t("ai-acc-server-url-invalid"));
    }
  };
  return (
    <div className="os-ai-row" data-ai-server-url>
      <TextField
        label={t("ai-acc-server-url")}
        value={url}
        onChange={(v) => {
          setUrl(v);
          setEdited(true);
          setSaved(false);
        }}
        type="url"
        inputMode="url"
        error={error}
        description={t("ai-acc-server-url-hint", { url: account.defaultServerUrl ?? "" })}
      />
      <Button onPress={() => void apply()}>{t("ui-dialog-apply")}</Button>
      {saved && <span role="status">{t("ai-acc-saved")}</span>}
    </div>
  );
}

/** Ein Konto mit Status, Schlüssel bzw. Server-URL, Verbinden/Trennen, Modellanzahl und Kontostand. */
export function AccountPanel({ provider }: { provider: AccountId }) {
  const t = useT();
  const account = useAccounts((s) => s.view?.accounts.find((a) => a.provider === provider) ?? null);
  const pending = useAccounts((s) => s.pending[provider] === true);
  const [failure, setFailure] = useFailure();
  useEffect(() => {
    if (!useAccounts.getState().view) void reloadAccounts();
  }, []);
  if (!account) return <p className="os-hint">{t("integ-status-connecting")}</p>;
  const actions = allowedActions(account.state, pending);
  const name = accountName(account);
  return (
    <section className="os-ai-account" aria-label={name} data-ai-account={provider}>
      <p className="os-ai-acc-status" data-testid={`ai-account-status-${provider}`} data-state={pending ? "connecting" : account.state} role="status">
        {statusText(t, account, pending)}
      </p>
      {account.custom ? <CustomEndpointEditor account={account} /> : provider === "ollama" ? <ServerUrl account={account} /> : <KeySection account={account} />}
      {account.custom?.definition.modelsPath === "" && <p className="os-hint">{t("ai-ep-connect-cost")}</p>}
      <div className="os-ai-actions">
        <Button variant="primary" isDisabled={!actions.connect} onPress={() => void runAccountAction({ action: "connect", provider }).then(setFailure)}>
          {t("integ-connect")}
        </Button>
        <Button isDisabled={!actions.disconnect} onPress={() => void runAccountAction({ action: "disconnect", provider }).then(setFailure)}>
          {t("integ-disconnect")}
        </Button>
      </div>
      {failure && <Banner kind="error" onDismiss={() => setFailure(null)} dismissLabel={t("ui-dialog-close")}>{failure}</Banner>}
      {account.state === "connected" && account.modelCount !== null && (
        <p data-ai-model-count={account.modelCount}>{t("ai-acc-models-available", { count: account.modelCount })}</p>
      )}
      {account.state === "connected" && account.custom && <p className="os-hint" data-ai-ep-use-hint>{t("ai-ep-use-hint")}</p>}
      {account.state === "connected" && account.balance && <Balance balance={account.balance} />}
    </section>
  );
}
