// Fortschritt eines Vorgangs (CLOUD-012): Schritte, Bytes, warum es gerade nicht weitergeht und was man tun kann.
import { useRef, type ReactNode, type RefObject } from "react";
import { useFormat, useT, type TFn } from "../../i18n";
import type { Formatters } from "../../i18n/format";
import { evnxt } from "../../ipc/evnxt";
import type { EvnxtSendDto } from "../../ipc/gen/EvnxtSendDto";
import { Button, Dialog, ProgressBar } from "../../ui/primitives";
import { byUrgency, findingText, percent, PHASES, soonOf } from "./model";
import { ErrorNote, OpenAccess, useCommand, useCrawlName, useKeepFocus, useWebsiteDomain } from "./parts";
import { closeSend, noteAlreadyTransferred, openProgress, useEvnxt } from "./store";

/** Was gerade gilt, in einem Wort; steuert Text und Schaltflächen. */
export type SendMode = "question" | "retrying" | "halted" | "waiting" | "running" | "sent" | "alreadyThere" | "cancelled" | "failed";
export function sendMode(s: EvnxtSendDto): SendMode {
  if (s.state !== "running") return s.state;
  if (s.question.length > 0) return "question";
  if (s.halted) return "retrying";
  return s.waiting ? "waiting" : "running";
}

function Steps({ send }: { send: EvnxtSendDto }) {
  const t = useT();
  const at = PHASES.indexOf(send.phase);
  const finished = send.state === "sent" || send.state === "alreadyThere";
  return (
    <ol className="os-evnxt-steps" aria-label={t("evnxt-progress-steps")}>
      {PHASES.map((phase, i) => {
        const done = finished || i < at;
        const current = !finished && i === at;
        return (
          <li key={phase} data-done={done || undefined} data-current={current || undefined} aria-current={current ? "step" : undefined}>
            <span className="os-evnxt-step-mark" aria-hidden>{done ? "✓" : i + 1}</span>
            <span>{t(`evnxt-phase-${phase}`)}{(done || current) && <span className="os-visually-hidden"> ({t(done ? "evnxt-step-done" : "evnxt-step-current")})</span>}</span>
          </li>
        );
      })}
    </ol>
  );
}

/** Dialog zum Fortschritt: Inhalt oben, alle Schaltflächen in der Fußzeile. Links steht, was das Senden beendet. */
export function ProgressDialog({ crawlId }: { crawlId: string }) {
  const t = useT();
  const send = useEvnxt((s) => s.sends.find((x) => x.crawlId === crawlId));
  const upload = useEvnxt((s) => s.uploads.find((u) => u.crawlId === crawlId && u.websiteId === send?.websiteId));
  const act = useCommand();
  const cancel = useCommand();
  const mode = send ? sendMode(send) : null;
  const websiteId = send?.websiteId ?? "";
  const button = (key: string, onPress: () => void, primary = false) => <Button key={key} {...(primary ? { variant: "primary" as const } : {})} isDisabled={act.busy} onPress={onPress}>{t(key)}</Button>;
  const discard = () => void act.run(async () => {
    const { alreadyTransferred } = await evnxt.discard({ crawlId, websiteId });
    if (alreadyTransferred) noteAlreadyTransferred(crawlId);
    closeSend();
  });
  const ends = mode === "running" || mode === "waiting"
    ? <Button isDisabled={cancel.busy} onPress={() => void cancel.run(() => evnxt.cancel({ crawlId }))}>{t(cancel.busy ? "evnxt-cancelling" : "evnxt-cancel")}</Button>
    : mode === "retrying" || mode === "halted" ? button("evnxt-discard", discard)
    : mode === "question" ? button("evnxt-question-no", () => void act.run(() => evnxt.answer({ crawlId, send: false }))) : null;
  const goesOn = mode === "retrying" ? button("evnxt-resume-now", () => void act.run(() => evnxt.retryNow({ crawlId })), true)
    : mode === "halted" ? button("evnxt-resume", () => void act.run(() => evnxt.resume({ crawlId, websiteId })), true)
    : mode === "question" ? button("evnxt-question-yes", () => void act.run(() => evnxt.answer({ crawlId, send: true })))
    : (mode === "sent" || mode === "alreadyThere") && upload?.hasReport ? button("evnxt-open-report", () => void act.run(() => evnxt.openReport({ crawlId, websiteId })), true)
    : mode === "failed" || mode === "cancelled" ? button("evnxt-send-again", () => useEvnxt.setState({ send: { crawlId, view: "form", websiteId } })) : null;
  return (
    <Dialog title={t("evnxt-progress-title")} isOpen onOpenChange={(open) => !open && closeSend()} footer={
      <div className="os-dialog-footer os-evnxt-footer">
        {ends && <div className="os-dialog-footer-extra">{ends}</div>}
        <div className="os-dialog-footer-actions"><Button onPress={closeSend}>{t(send?.state === "running" ? "evnxt-hide" : "ui-dialog-close")}</Button>{goesOn}</div>
      </div>}>
      <ProgressView crawlId={crawlId} errors={<>
        {act.error && <ErrorNote error={act.error} onDismiss={act.clear} />}
        {cancel.error && <ErrorNote error={cancel.error} onDismiss={cancel.clear} />}
      </>} />
    </Dialog>
  );
}

function ProgressView({ crawlId, errors }: { crawlId: string; errors: ReactNode }) {
  const t = useT();
  const send = useEvnxt((s) => s.sends.find((x) => x.crawlId === crawlId));
  const all = useEvnxt((s) => s.sends);
  const others = byUrgency(all).filter((x) => x.crawlId !== crawlId);
  const mode = send ? sendMode(send) : null;
  const head = useRef<HTMLParagraphElement>(null);
  useKeepFocus(head, `${crawlId}:${mode}`);
  return (
    <div className="os-evnxt-progress" data-mode={mode ?? "none"}>
      {send ? <Current key={crawlId} send={send} mode={mode as SendMode} head={head} errors={errors} /> : <p ref={head} tabIndex={-1}>{t("evnxt-nothing-running")}</p>}
      {others.length > 0 && (
        <section className="os-evnxt-section">
          <h3>{t("evnxt-other-sends")}</h3>
          <ul className="os-evnxt-others">{others.map((x) => <Other key={`${x.crawlId}:${x.websiteId}`} send={x} />)}</ul>
        </section>
      )}
      <span className="os-visually-hidden" aria-live="polite">{send && mode === "running" ? t(`evnxt-phase-${send.phase}`) : ""}</span>
    </div>
  );
}

function Other({ send }: { send: EvnxtSendDto }) {
  const t = useT();
  const f = useFormat();
  const name = useCrawlName(send.crawlId);
  return <li><span>{name}: {statusText(t, f, send)}</span> <Button onPress={() => openProgress(send.crawlId)}>{t("evnxt-show-progress")}</Button></li>;
}

/** Kurztext eines Vorgangs für Statusleiste und Liste. */
export function statusText(t: TFn, f: Formatters, send: EvnxtSendDto): string {
  const mode = sendMode(send);
  if (mode === "question" || mode === "waiting") return t(`evnxt-status-${mode}`);
  if (mode === "retrying" || mode === "halted") return t("evnxt-status-halted");
  const share = send.phase === "transfer" ? percent(send) : null;
  return t(`evnxt-phase-${send.phase}`) + (share === null ? "" : `, ${f.percent(share / 100)}`);
}

function Current({ send, mode, head, errors }: { send: EvnxtSendDto; mode: SendMode; head: RefObject<HTMLParagraphElement | null>; errors: ReactNode }) {
  const t = useT();
  const f = useFormat();
  const { crawlId, websiteId } = send;
  const crawl = useCrawlName(crawlId);
  const website = useWebsiteDomain(crawlId, websiteId);
  const upload = useEvnxt((s) => s.uploads.find((u) => u.crawlId === crawlId && u.websiteId === websiteId));
  const share = percent(send);
  const until = soonOf(f, send.halted?.until);
  const text: Record<SendMode, string> = {
    question: t(send.question.every((x) => x.kind === "siteCookie") ? "evnxt-question" : "evnxt-question-values"),
    retrying: send.halted ? t(`evnxt-halt-${send.halted.reason}`) : "",
    halted: send.halted ? t(`evnxt-halt-${send.halted.reason}`) : t("evnxt-standing-halted"),
    waiting: t("evnxt-waiting"),
    running: t("evnxt-running"),
    sent: t(upload?.hasReport ? "evnxt-sent-ready" : "evnxt-sent"),
    alreadyThere: t("evnxt-already-there"),
    cancelled: t("evnxt-cancelled"),
    failed: t("evnxt-failed"),
  };
  const attention = mode === "question" || mode === "retrying" || mode === "halted";
  return <>
    <p className="os-evnxt-what">{t("evnxt-progress-what", { crawl, website })}</p>
    {mode !== "cancelled" && mode !== "failed" && <Steps send={send} />}
    {(mode === "running" || mode === "retrying" || mode === "halted") && share !== null && (
      <div className="os-evnxt-bar">
        <ProgressBar label={t(`evnxt-phase-${send.phase}`)} value={share} />
        <span data-testid="evnxt-bytes">{t("evnxt-progress-bytes", { done: f.bytes(send.doneBytes), total: f.bytes(send.totalBytes ?? 0), percent: share })}</span>
      </div>
    )}
    {mode === "running" && share === null && <ProgressBar label={t(`evnxt-phase-${send.phase}`)} />}
    <div className={attention ? "os-evnxt-attention" : undefined}>
      <p ref={head} tabIndex={-1} role="status" data-testid="evnxt-send-state">{text[mode]}</p>
      {mode === "sent" && !upload?.hasReport && <p className="os-hint">{t("evnxt-long-processing")}</p>}
      {mode === "question" && <ul>{send.question.map((x, i) => <li key={i}>{findingText(t, f, x)}</li>)}</ul>}
      {mode === "retrying" && until && <p>{t("evnxt-halt-until", { time: until })}</p>}
      {(mode === "retrying" || mode === "halted") && <p className="os-hint">{t("evnxt-halt-kept")} {t("evnxt-discard-hint")}</p>}
    </div>
    {mode === "failed" && send.error && <ErrorNote error={send.error} crawlId={crawlId} />}
    {mode === "halted" && (send.halted?.reason === "keyInvalid" || send.halted?.reason === "scopeMissing") && <div className="os-integ-actions"><OpenAccess /></div>}
    {errors}
  </>;
}
