// Sendedialog (CLOUD-010, CLOUD-011, CLOUD-017): erst die Datenflussübersicht, wenn die Zustimmung fehlt, dann das Formular, danach der
// Fortschritt. Gesendet wird nur auf „Senden“; der Knopf ist erst aktiv, wenn nichts mehr fehlt, und der Dialog sagt sonst, was.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useFormat, useT } from "../../i18n";
import { toCmdError } from "../../ipc/errors";
import { evnxt } from "../../ipc/evnxt";
import type { CmdError } from "../../ipc/gen/CmdError";
import type { EvnxtConfirmation } from "../../ipc/gen/EvnxtConfirmation";
import type { EvnxtSendPreview } from "../../ipc/gen/EvnxtSendPreview";
import { Banner, Button, Checkbox, Dialog, DialogFooter, ProgressBar, RadioGroup } from "../../ui/primitives";
import { DataFlow } from "./DataFlow";
import { dateOf, dateTimeOf, initialWebsite, inService, quotaText, sendBlockers, websiteLabel } from "./model";
import { ErrorNote, OpenAccess, OpenService, useKeepFocus } from "./parts";
import { ProgressView } from "./ProgressView";
import { closeSend, openCloudStart, reloadEvnxt, rememberName, useEvnxt, type SendRequest } from "./store";

export function SendDialog() {
  const request = useEvnxt((s) => s.send);
  if (!request) return null;
  return request.view === "progress" ? <ProgressDialog crawlId={request.crawlId} /> : <FormDialog key={request.crawlId} request={request} />;
}

function ProgressDialog({ crawlId }: { crawlId: string }) {
  const t = useT();
  const running = useEvnxt((s) => s.sends.some((x) => x.crawlId === crawlId && x.state === "running"));
  return (
    <Dialog title={t("evnxt-progress-title")} isOpen onOpenChange={(open) => !open && closeSend()}
      footer={<div className="os-dialog-footer"><div className="os-dialog-footer-actions"><Button onPress={closeSend}>{t(running ? "evnxt-hide" : "ui-dialog-close")}</Button></div></div>}>
      <ProgressView crawlId={crawlId} />
    </Dialog>
  );
}

function FormDialog({ request }: { request: SendRequest }) {
  const t = useT();
  const { crawlId, websiteId: wanted } = request;
  const consent = useEvnxt((s) => s.consent);
  const [preview, setPreview] = useState<EvnxtSendPreview | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<CmdError | null>(null);
  const [websiteId, setWebsiteId] = useState<string | null>(null);
  const [confirmed, setConfirmed] = useState<ReadonlySet<EvnxtConfirmation>>(new Set());
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const run = useRef(0);
  const head = useRef<HTMLDivElement>(null);

  const load = useCallback(async () => {
    const mine = ++run.current;
    setLoading(true);
    try {
      const next = await evnxt.prepare({ crawlId });
      if (mine !== run.current) return;
      rememberName(crawlId, next.name);
      setPreview(next);
      setWebsiteId((old) => initialWebsite(next, old ?? wanted));
    } catch (e) {
      if (mine === run.current) setError(toCmdError(e));
    } finally {
      if (mine === run.current) setLoading(false);
    }
  }, [crawlId, wanted]);
  useEffect(() => {
    void load();
    return () => { run.current++; };
  }, [load]);

  /** Führt einen Schritt aus; nach einem Fehler zeigt der Dialog den aktuellen Stand des Dienstes. */
  const step = async (work: () => Promise<void>) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      const failed = toCmdError(e);
      await reloadEvnxt();
      await load();
      setError(failed);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  };
  const checkAgain = () => { setError(null); void load(); };

  const blockers = useMemo(() => (preview ? sendBlockers(preview, websiteId, confirmed) : []), [preview, websiteId, confirmed]);
  // Zustimmen ergibt nur Sinn, wenn danach auch gesendet werden kann.
  const asking = !!preview && !!preview.account && !!consent && blockers.includes("consent") && !blockers.some((b) => ["notSendable", "noAccount", "cannotSend", "noWebsite", "websiteLocked"].includes(b));
  useKeepFocus(head, !preview ? "load" : asking ? "consent" : "form");

  const agree = () => void step(async () => {
    if (!preview?.account || !consent) return;
    await evnxt.consentGrant({ accountId: preview.account.id, contentVersion: consent.contentVersion });
    setPreview((p) => p && { ...p, consentGranted: true });
    void reloadEvnxt();
  });
  const send = () => void step(async () => {
    if (!preview?.account || !websiteId || blockers.length > 0) return;
    const started = await evnxt.send({ crawlId, accountId: preview.account.id, websiteId, confirmed: preview.confirmations.filter((c) => confirmed.has(c)) });
    useEvnxt.setState((s) => ({ sends: [...s.sends.filter((x) => x.crawlId !== crawlId), started], send: { crawlId, view: "progress" } }));
  });

  const footer = asking
    ? <DialogFooter okLabel={t("evnxt-flow-agree")} cancelLabel={t("ui-dialog-cancel")} okDisabled={busy} onOk={agree} onCancel={closeSend} />
    : <DialogFooter okLabel={t("evnxt-send")} cancelLabel={t("ui-dialog-cancel")} okDisabled={busy || loading || !preview || blockers.length > 0} onOk={send} onCancel={closeSend} />;
  return (
    <Dialog title={t(asking ? "evnxt-flow-title" : "evnxt-send-title")} isOpen onOpenChange={(open) => !open && closeSend()} size={asking ? "large" : "medium"} footer={footer}>
      <div ref={head} tabIndex={-1} className="os-evnxt-send" aria-busy={loading}>
        {error && <ErrorNote error={error} onDismiss={() => setError(null)} />}
        {!preview && loading && <div role="status"><p>{t("evnxt-preparing")}</p><ProgressBar label={t("evnxt-preparing")} /></div>}
        {!preview && !loading && <Button onPress={checkAgain}>{t("evnxt-check-again")}</Button>}
        {preview && asking && <>
          <p>{t("evnxt-flow-lead")}</p>
          <DataFlow kinds={consent!.dataKinds} account={preview.account!.name} />
        </>}
        {preview && !asking && <Form preview={preview} websiteId={websiteId} onWebsite={setWebsiteId} confirmed={confirmed} loading={loading} onCheck={checkAgain}
          onConfirm={(c, on) => setConfirmed((old) => { const next = new Set(old); if (on) next.add(c); else next.delete(c); return next; })} blockers={blockers} />}
      </div>
    </Dialog>
  );
}

function Form({ preview, websiteId, onWebsite, confirmed, onConfirm, onCheck, loading, blockers }: {
  preview: EvnxtSendPreview;
  websiteId: string | null;
  onWebsite: (id: string) => void;
  confirmed: ReadonlySet<EvnxtConfirmation>;
  onConfirm: (c: EvnxtConfirmation, on: boolean) => void;
  onCheck: () => void;
  loading: boolean;
  blockers: ReturnType<typeof sendBlockers>;
}) {
  const t = useT();
  const f = useFormat();
  const earlier = useEvnxt((s) => s.uploads.find((u) => u.crawlId === preview.crawlId && u.websiteId === websiteId && u.ownAccount && inService(u)));
  const from = dateTimeOf(f, preview.startedAt);
  const to = dateTimeOf(f, preview.endedAt);
  const period = from && to ? t("evnxt-crawl-period-value", { from, to }) : from || to;
  const reachable = !preview.notSendable && !preview.accountError && !!preview.account;
  const tooLarge = preview.maxBytes != null && preview.estimatedBytes > preview.maxBytes;
  return <>
    {preview.account && <p className="os-evnxt-recipient" data-testid="evnxt-recipient">{t("evnxt-recipient", { account: preview.account.name })}</p>}
    <section>
      <h3>{t("evnxt-crawl")}</h3>
      <p className="os-evnxt-text"><strong>{preview.name}</strong></p>
      <dl className="os-evnxt-facts">
        {preview.startUrl && <><dt>{t("evnxt-crawl-start")}</dt><dd>{preview.startUrl}</dd></>}
        {period && <><dt>{t("evnxt-crawl-period")}</dt><dd>{period}</dd></>}
        <dt>{t("evnxt-crawl-urls")}</dt><dd>{f.integer(preview.urls)}</dd>
        {!preview.notSendable && <><dt>{t("evnxt-crawl-size")}</dt><dd>{t("evnxt-size-about", { size: f.bytes(preview.estimatedBytes) })}</dd></>}
      </dl>
    </section>
    {preview.notSendable && <Banner kind="warning">
      <p className="os-evnxt-text">{t(`evnxt-not-${preview.notSendable}`)}</p>
      {preview.offersRestart && <Button onPress={() => { closeSend(); openCloudStart({ configFromCrawl: preview.crawlId }); }}>{t("evnxt-restart")}</Button>}
      {preview.notSendable === "occupied" && <Button isDisabled={loading} onPress={onCheck}>{t("evnxt-check-again")}</Button>}
    </Banner>}
    {preview.accountError && <><ErrorNote error={preview.accountError} /><Button isDisabled={loading} onPress={onCheck}>{t("evnxt-check-again")}</Button></>}
    {reachable && !preview.account!.canSend && <Banner kind="warning"><p className="os-evnxt-text">{t("err-evnxt-insufficient-scope")}</p><OpenAccess /></Banner>}
    {reachable && preview.websites.length === 0 && <Banner kind="warning">
      <p className="os-evnxt-text">{t("evnxt-no-website", { url: preview.startUrl ?? "" })}</p>
      <div className="os-integ-actions"><OpenService /><Button isDisabled={loading} onPress={onCheck}>{t("evnxt-check-again")}</Button></div>
    </Banner>}
    {reachable && preview.websites.length > 0 && <section>
      <RadioGroup label={t("evnxt-website")} value={websiteId ?? ""} onChange={onWebsite} options={preview.websites.map(({ website }) => ({
        value: website.id, label: websiteLabel(website), isDisabled: !website.uploadsAllowed,
        description: website.uploadsAllowed ? quotaText(t, f, website.quota) : t("evnxt-website-locked"),
      }))} />
      {blockers.includes("quota")
        ? <ErrorNote error={{ code: "Permission", messageKey: "err-evnxt-quota-exhausted", args: { code: "quota_exhausted", renewsAt: preview.websites.find((w) => w.website.id === websiteId)?.website.quota?.renewsAt ?? null }, retryable: false }} />
        : <p className="os-evnxt-text">{earlier ? t("evnxt-counted-before", { date: dateOf(f, earlier.sentAt) }) : t("evnxt-counts")}</p>}
    </section>}
    {!preview.notSendable && <section>
      <p className="os-evnxt-text">{t("evnxt-sent-summary")}</p>
      <p className="os-hint">{t("evnxt-retention")}</p>
    </section>}
    {!preview.notSendable && preview.incomplete && <Banner kind="warning">{t("evnxt-hint-incomplete")}</Banner>}
    {!preview.notSendable && tooLarge && <Banner kind="warning">{t("evnxt-hint-too-large", { size: f.bytes(preview.estimatedBytes), limit: f.bytes(preview.maxBytes ?? 0) })}</Banner>}
    {!preview.notSendable && preview.sensitiveUrls > 0 && <Banner>{t("evnxt-hint-sensitive", { count: preview.sensitiveUrls })}</Banner>}
    {!preview.notSendable && preview.confirmations.length > 0 && <div className="os-evnxt-attention">
      {preview.confirmations.map((c) => <Checkbox key={c} isSelected={confirmed.has(c)} onChange={(on) => onConfirm(c, on)}>{t(`evnxt-confirm-${c}`)}</Checkbox>)}
    </div>}
    <div role="status" className="os-evnxt-ready" data-testid="evnxt-ready">
      {blockers.length === 0 ? t("evnxt-ready-to-send") : preview.notSendable ? <span data-blocker="notSendable">{t("evnxt-block-notSendable")}</span> : <>{t("evnxt-still-missing")}<ul>{blockers.map((b) => <li key={b} data-blocker={b}>{t(`evnxt-block-${b}`)}</li>)}</ul></>}
    </div>
  </>;
}
