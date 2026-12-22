// Startdialog des Cloud Crawls (CLOUD-018). Er sagt, was sich nur für diesen Crawl ändert; gestartet wird erst auf Klick, und zwar über
// den Start der Kopfzeile (`onStart`), damit Verlauf der Start-URLs und Rückfragen dieselben bleiben.
import "./evnxt.css";
import { useEffect, useState } from "react";
import { useT, type TFn } from "../../i18n";
import { toCmdError } from "../../ipc/errors";
import { evnxt } from "../../ipc/evnxt";
import type { CmdError } from "../../ipc/gen/CmdError";
import type { CrawlStartArgs } from "../../ipc/gen/CrawlStartArgs";
import type { EvnxtCloudCrawlPreview } from "../../ipc/gen/EvnxtCloudCrawlPreview";
import type { EvnxtSettingChange } from "../../ipc/gen/EvnxtSettingChange";
import { useSession } from "../../state/session";
import { Banner, Dialog, DialogFooter, ProgressBar } from "../../ui/primitives";
import { ErrorNote } from "./parts";
import { closeCloudStart, useEvnxt, type CloudStartRequest } from "./store";

export function changeText(t: TFn, change: EvnxtSettingChange): string {
  const name = t(`evnxt-setting-${change.path.replace(/[._]/g, "-")}`, {}, { fallback: change.path });
  if (typeof change.to === "boolean") return t(change.to ? "evnxt-setting-on" : "evnxt-setting-off", { name });
  return t("evnxt-setting-value", { name, from: String(change.from), to: String(change.to) });
}

export function CloudStartDialog({ onStart }: { onStart: (args: CrawlStartArgs) => void }) {
  const request = useEvnxt((s) => s.start);
  return request ? <Body key={JSON.stringify(request)} request={request} onStart={onStart} /> : null;
}

function Body({ request, onStart }: { request: CloudStartRequest; onStart: (args: CrawlStartArgs) => void }) {
  const t = useT();
  const [preview, setPreview] = useState<EvnxtCloudCrawlPreview | null>(null);
  const [error, setError] = useState<CmdError | null>(null);
  const phase = useSession((s) => s.crawl?.phase ?? "idle");
  const foreign = useSession((s) => s.crawl?.owner.controllable === false && s.crawl.phase === "running");
  const source = "configFromCrawl" in request ? request.configFromCrawl : null;
  useEffect(() => {
    const abort = new AbortController();
    evnxt.cloudCrawlPreview(source ? { configFromCrawl: source } : {}, abort.signal)
      .then((p) => { if (!abort.signal.aborted) setPreview(p); }, (e) => { if (!abort.signal.aborted) setError(toCmdError(e)); });
    return () => abort.abort();
  }, [source]);
  const url = "url" in request ? request.url : (preview?.startUrl ?? null);
  const scope = "scope" in request ? request.scope : preview?.scope;
  const busy = phase === "running" || foreign;
  const start = () => {
    if (!preview || !url || !scope || busy) return;
    closeCloudStart();
    onStart({ source: { kind: "spider", url }, scope, cloudCrawl: true, ...(source ? { configFromCrawl: source } : {}) });
  };
  return (
    <Dialog title={t("evnxt-start-title")} isOpen onOpenChange={(open) => !open && closeCloudStart()}
      footer={<DialogFooter okLabel={t("evnxt-start")} cancelLabel={t("ui-dialog-cancel")} okDisabled={!preview || !url || busy} onOk={start} onCancel={closeCloudStart} />}>
      <div className="os-evnxt-send">
        {error && <ErrorNote error={error} />}
        {url && <dl className="os-evnxt-facts"><dt>{t("evnxt-crawl-start")}</dt><dd>{url}</dd></dl>}
        {source && <p>{t("evnxt-start-from-crawl")}</p>}
        <p><strong>{t("evnxt-start-here")}</strong> {t("evnxt-start-larger")}</p>
        <p>{t("evnxt-start-not-sent")}</p>
        {!preview && !error && <ProgressBar label={t("evnxt-loading")} />}
        {preview && preview.changes.length > 0 && <section>
          <h3>{t("evnxt-start-changes")}</h3>
          <ul data-testid="evnxt-changes">{preview.changes.map((c) => <li key={c.path} data-setting={c.path}>{changeText(t, c)}</li>)}</ul>
          <p className="os-hint">{t("evnxt-start-profile")}</p>
        </section>}
        {preview && preview.changes.length === 0 && <p>{t("evnxt-start-no-changes")}</p>}
        {preview?.robotsNotRespected && <Banner kind="warning">{t("evnxt-start-robots")}</Banner>}
        {preview && !url && <Banner kind="warning">{t("evnxt-not-noStartUrl")}</Banner>}
        {busy ? <Banner kind="warning">{t("evnxt-start-busy")}</Banner> : /* UI-003: der Hinweis der Rückfrage „Bisherige Ansicht ersetzen?“, die dieser Dialog ersetzt. */ phase !== "idle" && <Banner kind="warning">{t("header-confirm-body")}</Banner>}
      </div>
    </Dialog>
  );
}
