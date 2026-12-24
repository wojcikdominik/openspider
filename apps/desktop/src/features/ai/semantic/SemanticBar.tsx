// Leiste über der Tabelle des Tabs „Content“: Embedding-Satz, Stand der Anfragen, Lauf starten (INTEG-180, INTEG-188). Nur bei
// eingeschalteter Funktion und offenem Crawl.
import { useState } from "react";
import { useT } from "../../../i18n";
import { useSession } from "../../../state/session";
import { useTabs } from "../../../state/tabs";
import { Button } from "../../../ui/primitives/Button";
import { availability } from "../decisions/run/model";
import { openVisualisation } from "../../viz/open";
import { statusSummary } from "./api";
import { SetSelect } from "./SetSelect";
import { startEmbeddings } from "./SemanticGuide";
import { errorText, runProblems, useSemanticStatus } from "./state";
import "./semantic.css";

export const CONTENT_TAB = "Content";

export function SemanticBar() {
  const t = useT();
  const active = useTabs((s) => s.active);
  const crawl = useSession((s) => s.crawl);
  const ops = useSession((s) => s.ops);
  const { status, running, reload } = useSemanticStatus();
  const [error, setError] = useState<string | null>(null);
  if (active !== CONTENT_TAB || !crawl || !status?.enabled) return null;
  const avail = availability(crawl, t);
  const blocked = running || !avail.enabled;
  const summary = statusSummary(status.statuses);
  const start = (selection: "open" | "failed") => void startEmbeddings(selection).then((e) => { setError(e); reload(); });
  return <section className="os-semantic-bar" aria-label={t("ai-semantic-title")}>
    <SetSelect status={status} disabled={blocked} onDone={(e) => { setError(e === null ? null : errorText(e)); reload(); }} />
    <Button variant="secondary" isDisabled={blocked} onPress={() => start("open")}>{t(running ? "semantic-running" : "semantic-start")}</Button>
    {summary.failed > 0 && <Button variant="secondary" isDisabled={blocked} onPress={() => start("failed")}>{t("semantic-retry", { count: summary.failed })}</Button>}
    {status.sets.length > 0 && <Button variant="secondary" onPress={() => void openVisualisation("contentCluster").then(() => setError(null), (e: unknown) => setError(errorText(e)))}>{t("semantic-open-cluster")}</Button>}
    <p className="os-hint" role="status">
      {!avail.enabled ? avail.reason
        : status.addressChanged ? t("semantic-address-changed")
        : summary.failed > 0 ? t("semantic-failed", { count: summary.failed, reason: summary.reason ?? "" })
        : summary.open > 0 ? t("semantic-open", { count: summary.open })
        : status.similarState === "stale" || status.relevanceState === "stale" ? t("semantic-stale") : ""}
    </p>
    {status.approximateAbove !== null && <p className="os-hint">{t("semantic-approximate", { limit: status.approximateAbove })}</p>}
    {!running && runProblems(ops).map((p) => <p key={p} className="os-error" role="alert">{p}</p>)}
    {error && <p className="os-error" role="alert">{error}</p>}
  </section>;
}
