// Zusammenfassung nach der Prüfung (CRAWL-131 Punkt 4 und 5, UI-114).
import { useFormat, useT } from "../../i18n";
import type { ErrorRecheckResult } from "../../ipc/gen/ErrorRecheckResult";
import { useSession } from "../../state/session";
import { Banner, Button, Dialog } from "../../ui/primitives";
import { closeRecheckSummary, useRecheck } from "./store";

const RESULTS = ["fixed", "unlinked", "failing"] as const;

export function RecheckSummary() {
  const t = useT();
  const f = useFormat();
  const id = useRecheck((s) => s.operation?.id);
  const linkingPages = useRecheck((s) => s.operation?.linkingPages);
  const status = useSession((s) => (id === undefined ? undefined : s.ops[id]));
  if (!status || status.state === "running") return null;
  // Ohne Ergebnis endete die Prüfung, bevor etwas abgerufen war (Abbruch bei der Auswahl), oder mit einem Fehler.
  const result = status.state === "done" ? (status.result as ErrorRecheckResult) : null;
  return (
    <Dialog title={t("recheck-summary-title")} isOpen onOpenChange={(open) => !open && closeRecheckSummary()}
      footer={(close) => <div className="os-dialog-footer"><div className="os-dialog-footer-actions"><Button variant="primary" autoFocus onPress={close}>{t("ui-dialog-close")}</Button></div></div>}>
      <div className="os-recheck">
        {status.state === "cancelled" && <Banner kind="warning">{t("recheck-cancelled-early")}</Banner>}
        {status.state === "failed" && <Banner kind="error">
          <p>{t("recheck-failed")}</p>
          {status.error && <p>{t(status.error.messageKey, status.error.args)}</p>}
        </Banner>}
        {result && <>
          <p>{t("recheck-summary-checked", { count: result.checked, shown: f.integer(result.checked) })}</p>
          <dl className="os-recheck-results">
            {RESULTS.map((key) => <div key={key}><dt>{t(`recheck-result-${key}`)}</dt><dd data-testid={`recheck-${key}`}>{f.integer(result[key])}</dd></div>)}
          </dl>
          {linkingPages === "none" && <p className="os-hint">{t("recheck-linking-unchecked")}</p>}
          {result.incompleteLinks > 0 && <Banner>{t("recheck-incomplete", { count: result.incompleteLinks, shown: f.integer(result.incompleteLinks) })}</Banner>}
          {result.cancelled && <Banner kind="warning">{t("recheck-cancelled", { count: result.unchecked, shown: f.integer(result.unchecked) })}</Banner>}
        </>}
      </div>
    </Dialog>
  );
}
