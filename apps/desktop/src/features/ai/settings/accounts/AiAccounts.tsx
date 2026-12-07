// KI-Konten (M4-U03): die vier Anbieter mit derselben Konto-Komponente wie im Dialog „API-Zugriff“ unter „KI“ (Klärung K4-58),
// dazu die Dialoge „KI-Anbieter › Fähigkeiten“ (AI-001) und „KI-Anbieter › Preise“ (AI-010). Nur mit Schalter „KI (Vorschau)“.
import "../ai.css";
// Anbieterliste mit den Klassen `os-integ-entry*`/`os-integ-layout` des Dialogs „API-Zugriff“: Das Einstellungsfenster ist ein
// eigener Einstiegspunkt und lädt das Stylesheet der Integrationen sonst nicht (A4-03).
import "../../../integrations/integrations.css";
import "./accounts.css";
import { useEffect, useState } from "react";
import { useT } from "../../../../i18n";
import { Button, Dialog, DialogFooter, Tabs } from "../../../../ui/primitives";
import { useAiPreview } from "../../preview";
import { AccountPanel } from "./AccountPanel";
import { PROVIDERS, reloadAccounts, useAccounts, type ModelView, type Provider } from "./api";
import { CapabilityMatrix } from "./CapabilityMatrix";
import { PricesTable } from "./PricesTable";
import { PROVIDER_NAME, statusText } from "./status";

const NO_MODELS: ModelView[] = [];

/** Schaltflächen und Dialoge „Fähigkeiten“ und „Preise“. */
export function ProviderTools() {
  const t = useT();
  const models = useAccounts((s) => s.view?.models ?? NO_MODELS);
  const [open, setOpen] = useState<"capabilities" | "prices" | null>(null);
  const close = () => setOpen(null);
  return (
    <div className="os-ai-acc-tools" data-ai-provider-tools>
      <Button onPress={() => setOpen("capabilities")}>{t("ai-acc-capabilities-open")}</Button>
      <Button onPress={() => setOpen("prices")}>{t("ai-acc-prices-open")}</Button>
      <Dialog
        title={t("ai-acc-capabilities-title")}
        isOpen={open === "capabilities"}
        onOpenChange={(o) => !o && close()}
        size="large"
        footer={<DialogFooter okLabel={t("ui-dialog-close")} cancelLabel={t("ui-dialog-cancel")} onOk={close} onCancel={close} />}
      >
        <CapabilityMatrix models={models} />
      </Dialog>
      <Dialog
        title={t("ai-acc-prices-title")}
        isOpen={open === "prices"}
        onOpenChange={(o) => !o && close()}
        size="large"
        footer={<DialogFooter okLabel={t("ui-dialog-close")} cancelLabel={t("ui-dialog-cancel")} onOk={close} onCancel={close} />}
      >
        <PricesTable models={models} />
      </Dialog>
    </div>
  );
}

/** Inhalt eines KI-Eintrags im Dialog „API-Zugriff“: Konto und Werkzeuge. */
export function AiAccountEntry({ provider }: { provider: Provider }) {
  return (
    <div data-ai-account-entry={provider}>
      <AccountPanel provider={provider} />
      <ProviderTools />
    </div>
  );
}

/** Statustext eines KI-Eintrags für die Liste des Dialogs „API-Zugriff“. */
export function useAccountStatus(provider: Provider): string {
  const t = useT();
  const account = useAccounts((s) => s.view?.accounts.find((a) => a.provider === provider) ?? null);
  const pending = useAccounts((s) => s.pending[provider] === true);
  return account ? statusText(t, account, pending) : t("integ-status-disconnected");
}

function ProviderLabel({ provider }: { provider: Provider }) {
  const status = useAccountStatus(provider);
  return (
    <span className="os-integ-entry">
      <span className="os-integ-entry-name">{PROVIDER_NAME[provider]}</span>
      <span className="os-integ-entry-status" data-testid={`ai-account-entry-${provider}`}>{status}</span>
    </span>
  );
}

/** Reiter „Konten“ der KI-Einstellungen. */
export function AiAccounts() {
  const t = useT();
  const on = useAiPreview();
  const [provider, setProvider] = useState<Provider>("anthropic");
  useEffect(() => {
    if (on) void reloadAccounts();
  }, [on]);
  if (!on) return null;
  return (
    <div data-ai-accounts>
      <p className="os-hint">{t("ai-acc-intro")}</p>
      <Tabs
        orientation="vertical"
        label={t("ai-acc-list")}
        selected={provider}
        onSelect={(id) => setProvider(id as Provider)}
        className="os-integ-layout"
        tabs={PROVIDERS.map((p) => ({
          id: p,
          label: <ProviderLabel provider={p} />,
          content: p === provider ? <AccountPanel provider={p} /> : null,
        }))}
      />
      <ProviderTools />
    </div>
  );
}
