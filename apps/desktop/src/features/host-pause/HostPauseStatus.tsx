// Hinweis der Statusleiste auf nicht antwortende Hosts (CRAWL-149, UI-013).
import { useId } from "react";
import { Focusable } from "react-aria-components";
import { useFormat, useT, type Formatters } from "../../i18n";
import type { PausedHostDto } from "../../ipc/gen/PausedHostDto";
import { Tooltip } from "../../ui/primitives";

type T = (key: string, args?: Record<string, unknown>) => string;

/** Dauer als `mm:ss`, ab einer Stunde `h:mm:ss`. */
const clock = (f: Formatters, seconds: number) => f.duration(seconds).padStart(5, "0");

export function pausedHostText(t: T, f: Formatters, host: PausedHostDto): string {
  const args = { host: host.host, since: clock(f, host.sinceS), next: host.nextCheckS ?? 0 };
  return t(host.checking ? "host-pause-checking" : host.nextCheckS === null ? "host-pause-manual" : "host-pause-next", args);
}

export function HostPauseStatus({ hosts }: { hosts: readonly PausedHostDto[] }) {
  const t = useT();
  const f = useFormat();
  const id = useId();
  const lines = hosts.map((h) => pausedHostText(t, f, h));
  if (hosts.length < 2) return lines[0] ? <span className="os-status-warning" data-testid="status-host-paused">{lines[0]}</span> : null;
  const label = t("host-pause-count", { count: hosts.length });
  return <span>
    <Tooltip text={lines.join("\n")}>
      <Focusable><span role="img" aria-label={label} aria-describedby={id} className="os-status-warning" data-testid="status-host-paused">{label}</span></Focusable>
    </Tooltip>
    <span id={id} className="os-visually-hidden">{lines.join(" ")}</span>
  </span>;
}
