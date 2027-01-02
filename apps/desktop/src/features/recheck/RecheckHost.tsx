// Einbindung ins Hauptfenster: Aktion und Menüeintrag, Auswahldialog, danach die Zusammenfassung.
import "./recheck.css";
import { useEffect } from "react";
import { useSession } from "../../state/session";
import { useAction } from "../../ui/actions";
import { registerMenuContributions } from "../../ui/menu/registry";
import { RecheckDialog } from "./RecheckDialog";
import { RecheckSummary } from "./RecheckSummary";
import { recheckBlocker, useRecheck } from "./store";

export function RecheckHost() {
  const blocker = useSession((s) => recheckBlocker(s.crawl, s.ops));
  const crawlId = useSession((s) => s.crawl?.crawlId ?? null);
  const dialog = useRecheck((s) => s.dialog);
  const started = useRecheck((s) => s.operation?.id);
  // Zwischen Start und erstem Tick kennt die Sitzung den Vorgang noch nicht.
  const pending = useSession((s) => started !== undefined && s.ops[started] === undefined);
  const reason = blocker ?? (pending ? "recheck-blocked-busy" : null);
  const analysis = useSession((s) => s.analysis);
  useEffect(() => { if (analysis && !analysis.running && analysis.steps.length && analysis.steps.every((step) => !step.stale)) useRecheck.setState({ stale: false }); }, [analysis]);
  useEffect(() => useRecheck.setState({ stale: false }), [crawlId]);
  useAction("crawl.errorRecheck", () => {
    if (reason || !crawlId) return false;
    useRecheck.setState({ dialog: crawlId });
  });
  // Ein eigenes Hauptmenü „Crawl“ gibt es nicht (UI-002, feste Reihenfolge); der Eintrag steht unter „Crawl-Analyse“.
  useEffect(() => registerMenuContributions("features/recheck", [{ menu: "crawlAnalysis", group: "errors", order: 20, items: [
    { id: "crawl.errorRecheck", labelKey: "recheck-action", action: "crawl.errorRecheck", enabled: () => reason === null, ...(reason ? { disabledReasonKey: reason } : {}) },
  ] }]), [reason]);
  return <>
    {dialog && <RecheckDialog key={dialog} crawlId={dialog} />}
    <RecheckSummary />
  </>;
}
