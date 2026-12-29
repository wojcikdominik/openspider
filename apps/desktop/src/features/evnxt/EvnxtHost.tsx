// Einbindung ins Hauptfenster: Verbindung zum Kern, Menüpunkt und Aktion für den geöffneten Crawl, Sendedialog, Meldungen.
import "./evnxt.css";
import { useEffect } from "react";
import { useT } from "../../i18n";
import { useSession } from "../../state/session";
import { useAction } from "../../ui/actions";
import { registerMenuContributions } from "../../ui/menu/registry";
import { Banner, Button } from "../../ui/primitives";
import { crawlBlocker } from "./model";
import { useCrawlName } from "./parts";
import { SendDialog } from "./SendDialog";
import { attachEvnxt, dismissToast, openProgress, openSend, useConnected, useEvnxt, type EvnxtToast } from "./store";

/** So lange bleibt die Meldung über einen gelungenen Upload stehen. */
const SUCCESS_MS = 10_000;

export function EvnxtHost() {
  const t = useT();
  const connected = useConnected();
  const canSend = useEvnxt((s) => s.status?.account?.canSend === true);
  const crawlId = useSession((s) => s.crawl?.crawlId ?? null);
  const blocker = useSession((s) => crawlBlocker(s.crawl));
  const phase = useSession((s) => s.crawl?.phase);
  const reason = blocker ? `evnxt-not-${blocker}` : canSend ? null : "err-evnxt-insufficient-scope";
  useEffect(() => attachEvnxt(), []);
  useAction("evnxt.send", () => {
    if (!connected || reason || !crawlId) return false;
    openSend(crawlId);
  });
  useEffect(() => {
    if (!connected) return;
    return registerMenuContributions("features/evnxt", [{ menu: "file", group: "management", order: 21, items: [
      { id: "evnxt.send", labelKey: "evnxt-send-action", action: "evnxt.send", enabled: () => reason === null, ...(reason ? { disabledReasonKey: reason } : {}) },
    ] }]);
  }, [connected, reason]);
  // Ein fertiger Cloud Crawl bietet das Senden an; gesendet wird nie von selbst (CLOUD-018).
  useEffect(() => {
    if (!crawlId || phase !== "completed") return;
    useEvnxt.setState((s) => (s.cloudCrawls.includes(crawlId)
      ? { cloudCrawls: s.cloudCrawls.filter((id) => id !== crawlId), toasts: [...s.toasts, { id: `ready:${crawlId}`, kind: "crawlReady", crawlId }] }
      : s));
  }, [crawlId, phase]);
  if (!connected) return null;
  return <><SendDialog /><Toasts label={t("evnxt-toasts")} /></>;
}

function Toasts({ label }: { label: string }) {
  const toasts = useEvnxt((s) => s.toasts);
  const send = useEvnxt((s) => s.send);
  const asking = useEvnxt((s) => s.sends).filter((x) => x.state === "running" && x.question.length > 0 && !(send?.view === "progress" && send.crawlId === x.crawlId));
  return (
    <div className="os-evnxt-toasts" role="region" aria-label={label} aria-live="polite">
      {asking.map((x) => <Question key={x.crawlId} crawlId={x.crawlId} />)}
      {toasts.map((toast) => <Toast key={toast.id} toast={toast} />)}
    </div>
  );
}

function Question({ crawlId }: { crawlId: string }) {
  const t = useT();
  const crawl = useCrawlName(crawlId);
  return <Banner kind="warning" action={<Button onPress={() => openProgress(crawlId)}>{t("evnxt-toast-answer")}</Button>}>{t("evnxt-toast-question", { crawl })}</Banner>;
}

function Toast({ toast }: { toast: EvnxtToast }) {
  const t = useT();
  const crawlId = toast.kind === "ended" ? toast.send.crawlId : toast.crawlId;
  const crawl = useCrawlName(crawlId);
  const close = () => dismissToast(toast.id);
  const base = { onDismiss: close, dismissLabel: t("ui-dialog-close") };
  if (toast.kind === "crawlReady") return <Banner {...base} action={<Button variant="primary" onPress={() => { close(); openSend(crawlId); }}>{t("evnxt-send-action")}</Button>}>{t("evnxt-toast-crawl-ready")}</Banner>;
  if (toast.kind === "alreadyTransferred") return <Banner {...base}>{t("evnxt-already-transferred")}</Banner>;
  const { state } = toast.send;
  const details = <Button onPress={() => openProgress(crawlId)}>{t("evnxt-details")}</Button>;
  if (state === "sent") return <Banner {...base} autoDismissMs={SUCCESS_MS}>{t("evnxt-toast-sent", { crawl })}</Banner>;
  if (state === "alreadyThere") return <Banner {...base} autoDismissMs={SUCCESS_MS}>{t("evnxt-toast-already", { crawl })}</Banner>;
  if (state === "halted") return <Banner {...base} kind="warning" action={details}>{t("evnxt-toast-halted", { crawl })}</Banner>;
  return <Banner {...base} kind="error" action={details}>{t("evnxt-toast-failed", { crawl })}</Banner>;
}
