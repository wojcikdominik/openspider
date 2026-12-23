// Anzeige in der Statusleiste (CLOUD-012): nur, solange gesendet wird oder das Senden angehalten ist.
import { useFormat, useT } from "../../i18n";
import { byUrgency } from "./model";
import { statusText } from "./ProgressView";
import { openProgress, useConnected, useEvnxt } from "./store";

export function EvnxtStatusItem() {
  const t = useT();
  const f = useFormat();
  const connected = useConnected();
  const sends = byUrgency(useEvnxt((s) => s.sends));
  const first = sends[0];
  if (!connected || !first) return null;
  const text = `evnxt: ${statusText(t, f, first)}`;
  return (
    <button type="button" className="os-mcp-status" data-testid="evnxt-status" onClick={() => openProgress(first.crawlId)}>
      {sends.length > 1 ? t("evnxt-status-more", { text, count: sends.length - 1 }) : text}
    </button>
  );
}
