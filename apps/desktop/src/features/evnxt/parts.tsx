// Gemeinsame Bausteine der evnxt-Oberfläche.
import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { useFormat, useT } from "../../i18n";
import { crawls } from "../../ipc/crawls";
import { toCmdError } from "../../ipc/errors";
import { evnxt } from "../../ipc/evnxt";
import type { CmdError } from "../../ipc/gen/CmdError";
import { Banner, Button } from "../../ui/primitives";
import { openApiAccess } from "../integrations/store";
import { errorDetail, errorText, findingsOf, findingText, needsAccount } from "./model";
import { closeSend, rememberName, useEvnxt } from "./store";

/** Fehler mit eigenem Text, Fundstellen (nie Werten) und dem nächsten Schritt. */
export function ErrorNote({ error: raw, crawlId, onDismiss }: { error: CmdError; /** Nennt bei `already_sending` die Website, an die gerade gesendet wird. */ crawlId?: string; onDismiss?: () => void }) {
  const t = useT();
  const f = useFormat();
  const target = useEvnxt((s) => s.sends.find((x) => x.crawlId === crawlId && x.state === "running")?.websiteId);
  const website = useWebsiteDomain(crawlId ?? "", target ?? "");
  const error: CmdError = raw.args.code === "already_sending" && website ? { ...raw, args: { ...raw.args, website } } : raw;
  const detail = errorDetail(error);
  return (
    <Banner kind="error" {...(onDismiss ? { onDismiss, dismissLabel: t("ui-dialog-close") } : {})}>
      <p className="os-evnxt-text">{errorText(t, f, error)}</p>
      {findingsOf(error).length > 0 && <ul>{findingsOf(error).map((x, i) => <li key={i}>{findingText(t, f, x)}</li>)}</ul>}
      {detail && <details><summary>{t("evnxt-details")}</summary><p>{detail}</p></details>}
      {needsAccount(error) && <OpenAccess />}
      {error.args.code === "quota_exhausted" && <OpenService />}
    </Banner>
  );
}

/** Führt zum Eintrag „evnxt“ und schließt den Sendedialog, damit immer nur einer der beiden offen ist. */
export function OpenAccess() {
  const t = useT();
  return <Button onPress={() => { closeSend(); openApiAccess("evnxt"); }}>{t("evnxt-open-access")}</Button>;
}

/** Öffnet evnxt im Browser. */
export function OpenService() {
  const t = useT();
  const { busy, error, run, clear } = useCommand();
  return <>
    <Button isDisabled={busy} onPress={() => void run(() => evnxt.openService())}>{t("evnxt-open-service")}</Button>
    {error && <ErrorNote error={error} onDismiss={clear} />}
  </>;
}

/** Führt einen Befehl aus; ein zweiter Druck während der Antwort bleibt ohne Wirkung. */
export function useCommand() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CmdError | null>(null);
  const lock = useRef(false);
  const live = useRef(true);
  useEffect(() => { live.current = true; return () => { live.current = false; }; }, []);
  const run = useCallback(async <T,>(work: () => Promise<T>): Promise<T | undefined> => {
    if (lock.current) return undefined;
    lock.current = true;
    setBusy(true);
    setError(null);
    try {
      return await work();
    } catch (e) {
      const error = toCmdError(e);
      if (live.current && error.code !== "Cancelled") setError(error);
      return undefined;
    } finally {
      lock.current = false;
      if (live.current) setBusy(false);
    }
  }, []);
  const clear = useCallback(() => setError(null), []);
  return { busy, error, run, clear };
}

/**
 * Verschwindet die gedrückte Schaltfläche mit dem Zustandswechsel, geht der Fokus an `target` statt ins Leere. So bleiben Tab, Escape
 * und Screenreader im Dialog.
 */
export function useKeepFocus(target: RefObject<HTMLElement | null>, key: string): void {
  const first = useRef(true);
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    const active = document.activeElement;
    if (!active || active === document.body || !active.isConnected || active.matches(":disabled")) target.current?.focus();
  }, [key, target]);
}

/** Name eines Crawls; fehlt er (Vorgang aus einer früheren Sitzung), wird er einmal nachgelesen. */
export function useCrawlName(crawlId: string): string {
  const t = useT();
  const name = useEvnxt((s) => s.names[crawlId]);
  useEffect(() => {
    if (name) return;
    void crawls.list({ show: "all" }).then((rows) => {
      const row = rows.find((r) => r.crawl.crawlId === crawlId);
      if (row) rememberName(crawlId, row.crawl.name);
    }).catch(() => undefined);
  }, [crawlId, name]);
  return name ?? t("evnxt-this-crawl");
}

/** Domain einer Website, aus der geladenen Liste oder dem Verlauf. Der Name in evnxt gleicht oft dem des Crawls. */
export function useWebsiteDomain(crawlId: string, websiteId: string): string {
  const site = useEvnxt((s) => s.status?.websites?.find((w) => w.id === websiteId));
  const domain = useEvnxt((s) => s.uploads.find((u) => u.crawlId === crawlId && u.websiteId === websiteId)?.websiteDomain);
  return site?.domain ?? domain ?? websiteId;
}
