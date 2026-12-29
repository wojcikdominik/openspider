// Banner über der Tabelle, solange Hosts nicht antworten (CRAWL-149): prüfen, fortsetzen oder aufgeben.
import { useState } from "react";
import { useT } from "../../i18n";
import { crawl } from "../../ipc/crawl";
import { toCmdError } from "../../ipc/errors";
import type { CmdError } from "../../ipc/gen/CmdError";
import type { HostActionDto } from "../../ipc/gen/HostActionDto";
import type { PausedHostDto } from "../../ipc/gen/PausedHostDto";
import { useSession } from "../../state/session";
import { Banner, Button, Menu } from "../../ui/primitives";
import "./host-pause.css";

const ACTIONS: readonly HostActionDto[] = ["check", "resume", "giveUp"];

export function HostPauseBar() {
  const status = useSession((s) => s.crawl);
  const hosts = status?.pausedHosts;
  if (!hosts?.length) return null;
  return <Bar key={status!.crawlId} hosts={hosts} all={!!status!.waitingForHosts} />;
}

function Bar({ hosts, all }: { hosts: readonly PausedHostDto[]; all: boolean }) {
  const t = useT();
  const [error, setError] = useState<CmdError | null>(null);
  const run = (host: string, action: HostActionDto) => {
    setError(null);
    crawl.hostAction({ host, action }).catch((e: unknown) => setError(toCmdError(e)));
  };
  const only = hosts.length === 1 ? hosts[0]! : null;
  const actions = only
    ? <div className="os-host-pause-actions">{ACTIONS.map((a) =>
        <Button key={a} onPress={() => run(only.host, a)} isDisabled={a === "check" && only.checking}>{t(`host-pause-${a}`)}</Button>)}</div>
    : <Menu label={t("host-pause-menu")} trigger={<Button>{t("host-pause-menu")}</Button>} entries={hosts.flatMap((h, i) => ACTIONS.map((a, j) => ({
        id: `${h.host}|${a}`,
        label: t(`host-pause-${a}-host`, { host: h.host }),
        isDisabled: a === "check" && h.checking,
        separatorBefore: i > 0 && j === 0,
        onAction: () => run(h.host, a),
      })))} />;
  return <div className="os-host-pause" data-testid="host-pause-bar">
    <Banner kind="warning" action={actions}>
      {only ? t("host-pause-banner", { host: only.host, count: only.waiting }) : t("host-pause-banner-many", { count: hosts.length })}
      {all && <> {t("host-pause-banner-all")}</>}
    </Banner>
    {error && <Banner kind="error">{t(error.messageKey, error.args)}</Banner>}
  </div>;
}
