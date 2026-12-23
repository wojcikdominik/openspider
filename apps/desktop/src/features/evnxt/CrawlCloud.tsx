// Stand in der Crawl-Verwaltung (CLOUD-013, CLOUD-014, OUT-228): Zelle der Spalte „Cloud“ und Bereich zum gewählten Crawl. Derselbe Crawl
// an zwei Websites ergibt zwei Zeilen.
import "./evnxt.css";
import { useMemo, useRef } from "react";
import { useFormat, useT } from "../../i18n";
import { evnxt } from "../../ipc/evnxt";
import type { CrawlListing } from "../../ipc/gen/CrawlListing";
import type { EvnxtUploadDto } from "../../ipc/gen/EvnxtUploadDto";
import { Button } from "../../ui/primitives";
import type { MenuEntry } from "../../ui/primitives/Menu";
import { dateOf, dateTimeOf, inService, selectionReason, standingText, uploadReason } from "./model";
import { ErrorNote, useCommand, useKeepFocus } from "./parts";
import { noteAlreadyTransferred, openProgress, openSend, rememberName, useConnected, useEvnxt } from "./store";

const useUploads = (crawlId: string): EvnxtUploadDto[] => {
  const all = useEvnxt((s) => s.uploads);
  return useMemo(() => all.filter((u) => u.crawlId === crawlId), [all, crawlId]);
};
const siteOf = (u: EvnxtUploadDto) => u.websiteDomain ?? u.websiteId;

/** Aktion „An die Cloud senden…“ für die Auswahl; ohne verbundenes Konto keine. */
export function useSendAction(chosen: readonly CrawlListing[], disabled: boolean): MenuEntry[] {
  const t = useT();
  const connected = useConnected();
  const canSend = useEvnxt((s) => s.status?.account?.canSend === true);
  if (!connected) return [];
  const reason = selectionReason(chosen, canSend);
  return [{
    id: "evnxt-send", label: t("evnxt-send-action"), isDisabled: disabled || reason !== null, ...(reason ? { disabledReason: t(reason) } : {}),
    onAction: () => {
      const row = chosen[0];
      if (disabled || reason !== null || !row) return;
      rememberName(row.crawl.crawlId, row.crawl.name);
      openSend(row.crawl.crawlId);
    },
  }];
}

/** Zelle der Spalte „Cloud“. */
export function CloudCell({ crawlId }: { crawlId: string }) {
  const t = useT();
  const f = useFormat();
  const uploads = useUploads(crawlId);
  if (uploads.length === 0) return null;
  return <ul className="os-evnxt-cell">{uploads.map((u) => <li key={u.websiteId} data-standing={u.standing}>
    {[standingText(t, u), siteOf(u), dateOf(f, u.sentAt)].filter(Boolean).join(" · ")}
    {u.pending && u.standing !== "pending" && ` · ${t("evnxt-standing-pending")}`}
  </li>)}</ul>;
}

/** Bereich zum gewählten Crawl: Stand je Website mit allem, was man tun kann. */
export function CloudPanel({ row }: { row: CrawlListing }) {
  const t = useT();
  const connected = useConnected();
  const canSend = useEvnxt((s) => s.status?.account?.canSend === true);
  const uploads = useUploads(row.crawl.crawlId);
  if (!connected) return null;
  const reason = selectionReason([row], canSend);
  return (
    <section className="os-evnxt-panel" aria-label={t("evnxt-panel")} data-testid="evnxt-panel">
      <h3>{t("evnxt-panel")}</h3>
      {uploads.length === 0 && <p className="os-evnxt-text">{t("evnxt-panel-none")}</p>}
      {reason && <p className="os-hint">{t(reason)}</p>}
      {uploads.length > 0 && <ul>{uploads.map((u) => <UploadRow key={u.websiteId} upload={u} name={row.crawl.name} sendable={reason === null} />)}</ul>}
    </section>
  );
}

function UploadRow({ upload: u, name, sendable }: { upload: EvnxtUploadDto; name: string; sendable: boolean }) {
  const t = useT();
  const f = useFormat();
  const { crawlId, websiteId } = u;
  const act = useCommand();
  const live = useEvnxt((s) => s.sends.some((x) => x.crawlId === crawlId && x.websiteId === websiteId && x.state === "running"));
  const head = useRef<HTMLParagraphElement>(null);
  useKeepFocus(head, `${u.standing}:${u.canResume}:${u.canDiscard}`);
  const reason = uploadReason(t, f, u);
  const again = !u.canResume && !live && (!!u.pending || ["failed", "aborted", "expired", "gone"].includes(u.standing));
  const resume = () => void act.run(async () => {
    rememberName(crawlId, name);
    const started = await evnxt.resume({ crawlId, websiteId });
    useEvnxt.setState((s) => ({ sends: [...s.sends.filter((x) => x.crawlId !== crawlId), started] }));
    openProgress(crawlId);
  });
  const discard = () => void act.run(async () => {
    rememberName(crawlId, name);
    if ((await evnxt.discard({ crawlId, websiteId })).alreadyTransferred) noteAlreadyTransferred(crawlId);
  });
  return (
    <li data-website={websiteId} data-standing={u.standing}>
      <p ref={head} tabIndex={-1} className="os-evnxt-text"><strong>{siteOf(u)}</strong>: {standingText(t, u)}</p>
      <p className="os-hint">
        {[u.sentAt && t("evnxt-sent-at", { date: dateTimeOf(f, u.sentAt) }), u.accountName && t(u.ownAccount ? "evnxt-account" : "evnxt-account-other", { account: u.accountName })].filter(Boolean).join(" · ")}
      </p>
      {u.pending && u.standing !== "pending" && <p className="os-evnxt-text">{t("evnxt-pending-since", { date: dateTimeOf(f, u.pending.requestedAt) })}</p>}
      {reason && <p className="os-evnxt-text">{reason}</p>}
      {(u.standing === "transferred" || u.standing === "processing") && <p className="os-hint">{t("evnxt-long-processing")}</p>}
      {act.error && <ErrorNote error={act.error} crawlId={crawlId} onDismiss={act.clear} />}
      <div className="os-integ-actions">
        {live && <Button onPress={() => { rememberName(crawlId, name); openProgress(crawlId); }}>{t("evnxt-show-progress")}</Button>}
        {u.hasReport && <Button isDisabled={act.busy} onPress={() => void act.run(() => evnxt.openReport({ crawlId, websiteId }))}>{t("evnxt-open-report")}</Button>}
        {u.hasPreviousReport && <Button isDisabled={act.busy} onPress={() => void act.run(() => evnxt.openReport({ crawlId, websiteId, previous: true }))}>{t("evnxt-open-previous")}</Button>}
        {u.canResume && <Button isDisabled={act.busy} onPress={resume}>{t("evnxt-resume")}</Button>}
        {again && <Button isDisabled={!sendable} onPress={() => { rememberName(crawlId, name); openSend(crawlId, websiteId); }}>{t("evnxt-send-again")}</Button>}
        {u.canDiscard && <Button isDisabled={act.busy} onPress={discard}>{t("evnxt-discard")}</Button>}
      </div>
    </li>
  );
}

/** Satz im Löschdialog, wenn zu einem der Crawls etwas in evnxt liegt (CLOUD-013). */
export function DeleteNote({ rows }: { rows: readonly CrawlListing[] }) {
  const t = useT();
  const connected = useConnected();
  const kept = useEvnxt((s) => s.uploads.some((u) => inService(u) && rows.some((r) => r.crawl.crawlId === u.crawlId)));
  return connected && kept ? <p>{t("evnxt-delete-note")}</p> : null;
}
