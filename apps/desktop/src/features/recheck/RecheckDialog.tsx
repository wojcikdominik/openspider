// Auswahl vor der Prüfung (UI-114): Gruppen mit Anzahl, verlinkende Seiten je Fehler, Zahl der URLs, die abgerufen werden.
import { useEffect, useRef, useState } from "react";
import { useFormat, useT } from "../../i18n";
import { crawl } from "../../ipc/crawl";
import { toCmdError } from "../../ipc/errors";
import type { CmdError } from "../../ipc/gen/CmdError";
import type { ErrorRecheckPreview } from "../../ipc/gen/ErrorRecheckPreview";
import type { LinkingPages } from "../../ipc/gen/LinkingPages";
import { useSession } from "../../state/session";
import { Banner, Checkbox, Dialog, DialogFooter, Select } from "../../ui/primitives";
import { closeRecheckDialog, recheckBlocker, useRecheck } from "./store";

const GROUPS = ["clientErrors", "serverErrors", "noResponse"] as const;
const LINKING: readonly LinkingPages[] = ["none", "ten", "fifty", "all"];

export function RecheckDialog({ crawlId }: { crawlId: string }) {
  const t = useT();
  const f = useFormat();
  const [chosen, setChosen] = useState({ clientErrors: true, serverErrors: true, noResponse: true });
  const [linkingPages, setLinkingPages] = useState<LinkingPages>("ten");
  const [preview, setPreview] = useState<ErrorRecheckPreview | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<CmdError | null>(null);
  const [starting, setStarting] = useState(false);
  const startingRef = useRef(false);
  // Während der Dialog offen ist, kann der Crawl weiterlaufen oder ein anderer geöffnet werden (z. B. über MCP).
  const blocker = useSession((s) => (s.crawl?.crawlId === crawlId ? recheckBlocker(s.crawl, s.ops) : "recheck-blocked-other-crawl"));
  const { clientErrors, serverErrors, noResponse } = chosen;

  // Die Zahl folgt der Auswahl; nur die Antwort auf die letzte Auswahl zählt, ältere Abfragen bricht der Kern ab.
  useEffect(() => {
    if (blocker) { setLoading(false); return; }
    const request = new AbortController();
    setLoading(true);
    crawl.errorRecheckPreview({ crawlId, clientErrors, serverErrors, noResponse, linkingPages }, request.signal).then(
      (next) => { if (!request.signal.aborted) { setPreview(next); setError(null); setLoading(false); } },
      (e: unknown) => { if (!request.signal.aborted) { setError(toCmdError(e)); setLoading(false); } },
    );
    return () => request.abort();
  }, [crawlId, clientErrors, serverErrors, noResponse, linkingPages, blocker]);

  const found = preview ? preview.clientErrors + preview.serverErrors + preview.noResponse : null;
  const ready = !blocker && !loading && !error && !starting && preview !== null && preview.urls > 0;
  const start = async () => {
    if (!ready || startingRef.current) return;
    startingRef.current = true;
    setStarting(true);
    try {
      const op = await crawl.errorRecheck({ crawlId, clientErrors, serverErrors, noResponse, linkingPages });
      useRecheck.setState({ dialog: null, operation: { id: op.opId, total: preview.urls, linkingPages }, stale: true });
    } catch (e) {
      setError(toCmdError(e));
      startingRef.current = false;
      setStarting(false);
    }
  };

  return (
    <Dialog title={t("recheck-title")} isOpen onOpenChange={(open) => !open && closeRecheckDialog()}
      footer={<DialogFooter okLabel={t("recheck-start")} cancelLabel={t("ui-dialog-cancel")} okDisabled={!ready} onOk={() => void start()} onCancel={closeRecheckDialog} />}>
      <div className="os-recheck">
        {blocker && <Banner kind="warning">{t(blocker)}</Banner>}
        {error && <Banner kind="error">{t(error.messageKey, error.args)}</Banner>}
        {found === 0
          ? <p role="status">{t("recheck-none")}</p>
          : <>
            <p>{t("recheck-intro")}</p>
            <div role="group" aria-label={t("recheck-groups")} className="os-recheck-groups">
              {GROUPS.map((group) => (
                <Checkbox key={group} isSelected={chosen[group]} onChange={(on) => setChosen((old) => ({ ...old, [group]: on }))}>
                  {t(`recheck-group-${group}`, { count: preview ? f.integer(preview[group]) : "–" })}
                </Checkbox>
              ))}
            </div>
            <Select label={t("recheck-linking")} value={linkingPages} onChange={(v) => setLinkingPages(v as LinkingPages)}
              options={LINKING.map((value) => ({ value, label: t(`recheck-linking-${value}`) }))} />
            <p className="os-hint">{t("recheck-linking-hint")}</p>
            <p role="status" aria-busy={loading} data-testid="recheck-urls">
              {loading ? t("recheck-counting") : preview && !error && !blocker ? t("recheck-urls", { count: preview.urls, shown: f.integer(preview.urls) }) : ""}
            </p>
          </>}
      </div>
    </Dialog>
  );
}
