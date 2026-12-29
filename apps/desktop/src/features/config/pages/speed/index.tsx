// Geschwindigkeit (CRAWL-112/113/149/151): Threads (wirken live, auch während „Läuft“), Verbindungen je Host, Rate, Drosselung,
// nicht antwortende Hosts.
import { useT } from "../../../../i18n";
import { Banner } from "../../../../ui/primitives";
import { useConfig } from "../../frame/context";
import { definePage, f } from "../../frame/definePage";
import type { FieldDef } from "../../frame/types";

/** Ab so vielen Threads erscheint ein Hinweis auf die Last für den Zielserver (CRAWL-112). */
export const HIGH_THREADS = 20;

const pausesHosts = { path: "speed.unresponsive.enabled", equals: true };

const fields: FieldDef[] = [
  f("speed.threads", { sectionKey: "config-sec-speed-parallel" }),
  f("speed.max_per_host"),
  f("speed.connections_per_host", { hintKey: "config-hint-connections-per-host" }),
  f("speed.auto"),
  f("speed.max_urls_per_sec", { sectionKey: "config-sec-speed-rate", nullLabelKey: "config-unlimited-rate", hintKey: "config-hint-rate" }),
  f("speed.adaptive_throttle"),
  f("speed.unresponsive.enabled", { sectionKey: "config-sec-speed-unresponsive", hintKey: "config-hint-unresponsive-enabled" }),
  f("speed.unresponsive.after_s", { enabledWhen: pausesHosts }),
  f("speed.unresponsive.min_failures", { enabledWhen: pausesHosts }),
  f("speed.unresponsive.auto_resume", { enabledWhen: pausesHosts }),
  f("speed.unresponsive.probe_interval_s", { enabledWhen: { path: "speed.unresponsive.auto_resume", equals: true }, hintKey: "config-hint-unresponsive-probe-interval" }),
  f("speed.unresponsive.max_pause_min", { enabledWhen: pausesHosts, hintKey: "config-hint-unresponsive-max-pause" }),
];

function ThreadsNote() {
  const t = useT();
  const { draft } = useConfig();
  const threads = draft.get<number | undefined>("speed.threads");
  if (typeof threads !== "number" || threads < HIGH_THREADS) return null;
  return (
    <Banner kind="warning">
      <span data-testid="threads-warning">{t("config-threads-high", { threads })}</span>
    </Banner>
  );
}

export const page = definePage({
  id: "speed",
  order: 95,
  fields,
  anchors: ["speed"],
  descriptionKey: "config-speed-desc",
  After: ThreadsNote,
});
