// „Für alle Aufgaben verwenden“ (08 AI-011, Nachtrag 22.12.2026): ein Modell eines eigenen Endpunkts für jede Aufgabe, deren
// Fähigkeiten es hat; ihre Ersatzlisten werden geleert. Der Kern rechnet den neuen Entwurf, gespeichert wird mit dem Dialog.
import { useMemo, useState } from "react";
import { useT } from "../../../i18n";
import { toCmdError } from "../../../ipc/errors";
import { Button, Dialog, DialogFooter, Select } from "../../../ui/primitives";
import { aiApi, type UseForAllResult } from "./api";
import { isCustom, type AccountsView } from "./accounts/api";

export function UseForAll({ draftAi, accounts, onApply }: { draftAi: unknown; accounts: AccountsView | null; onApply: (tasks: unknown) => void }) {
  const t = useT();
  const models = useMemo(() => {
    const names = new Map(accounts?.accounts.map((a) => [a.provider as string, a.custom?.definition.name ?? a.provider]));
    const seen = new Map<string, { value: string; label: string; provider: string; model: string }>();
    for (const m of accounts?.models ?? []) {
      const value = `${m.provider}|${m.model}`;
      if (isCustom(m.provider)) seen.set(value, { value, label: `${names.get(m.provider) ?? m.provider} · ${m.model}`, provider: m.provider, model: m.model });
    }
    return [...seen.values()];
  }, [accounts]);
  const [chosen, setChosen] = useState<string | null>(null);
  const [result, setResult] = useState<UseForAllResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  if (models.length === 0) return null;
  const current = models.find((m) => m.value === chosen) ?? models[0];
  const plan = async () => {
    try {
      setResult(await aiApi.useForAll(draftAi, { provider: current.provider, model: current.model }));
      setError(null);
    } catch (e) {
      setError(t(toCmdError(e).messageKey, {}));
    }
  };
  return (
    <div className="os-ai-row" data-ai-use-for-all>
      <Select label={t("ai-ep-use-model")} value={current.value} options={models.map(({ value, label }) => ({ value, label }))} onChange={setChosen} />
      <Button onPress={() => void plan()}>{t("ai-ep-use-all")}</Button>
      {error && <p className="os-field-error" role="alert">{error}</p>}
      <Dialog
        title={t("ai-ep-use-all")}
        isOpen={result !== null}
        onOpenChange={(o) => !o && setResult(null)}
        footer={
          <DialogFooter
            okLabel={t("ui-dialog-apply")}
            cancelLabel={t("ui-dialog-cancel")}
            okDisabled={result?.changed.length === 0}
            onOk={() => {
              if (result) onApply(result.ai.tasks);
              setResult(null);
            }}
            onCancel={() => setResult(null)}
          />
        }
      >
        {result && (
          <>
            <p>{t("ai-ep-use-all-text", { model: current.label })}</p>
            <p data-ai-use-changed>{t("ai-ep-use-changed", { tasks: result.changed.join(", ") || "–" })}</p>
            {result.unchanged.length > 0 && <p data-ai-use-unchanged>{t("ai-ep-use-unchanged", { tasks: result.unchanged.join(", ") })}</p>}
          </>
        )}
      </Dialog>
    </div>
  );
}
