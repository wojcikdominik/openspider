// Fortschritt und Abbruch der laufenden Prüfung über der Tabelle, wie bei „Erneut crawlen“ (UI-114). Nicht modal.
import { useState } from "react";
import { useFormat, useT } from "../../i18n";
import { toCmdError } from "../../ipc/errors";
import type { CmdError } from "../../ipc/gen/CmdError";
import { op } from "../../ipc/op";
import { useSession } from "../../state/session";
import { Banner, Button } from "../../ui/primitives";
import { useRecheck } from "./store";

export function RecheckBar() {
  const operation = useRecheck((s) => s.operation);
  return operation && <Bar key={operation.id} id={operation.id} total={operation.total} />;
}

function Bar({ id, total }: { id: string; total: number }) {
  const t = useT();
  const f = useFormat();
  const status = useSession((s) => s.ops[id]);
  const [cancelling, setCancelling] = useState(false);
  const [error, setError] = useState<CmdError | null>(null);
  if (status && status.state !== "running") return null;
  const max = status?.total ?? total;
  const done = status?.done ?? 0;
  const cancel = () => {
    setCancelling(true);
    op.cancel({ opId: id }).catch((e: unknown) => { setCancelling(false); setError(toCmdError(e)); });
  };
  return <>
    <div role="status" className="os-recheck-bar">
      <span>{t(cancelling ? "recheck-cancelling" : "recheck-running")}</span>
      <progress aria-label={t("recheck-running")} max={max} value={done} />
      <span>{f.integer(done)} / {f.integer(max)}</span>
      <Button onPress={cancel} isDisabled={cancelling}>{t("ui-dialog-cancel")}</Button>
    </div>
    {error && <Banner kind="error">{t(error.messageKey, error.args)}</Banner>}
  </>;
}
