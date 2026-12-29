// „Bild anzeigen“ im Prüfbereich der Alt-Text-Vorschläge (08 AI-026, „Vorschau im Prüfbereich“; AI-073): lädt genau dieses
// eine Bild auf Klick über den Kern (robots.txt, Zielschutz, Anmeldung und Tempo des Crawls) in den Arbeitsspeicher. Ohne
// Klick kein Abruf; „Bild ausblenden“, eine andere Zeile oder ein anderer Tab verwerfen es.
import { useEffect, useRef, useState } from "react";
import { useT } from "../../../i18n";
import { isSilentError, toCmdError } from "../../../ipc/errors";
import { Button } from "../../../ui/primitives/Button";
import { imageReason, suggestApi, type ImageResult } from "./model";

export function ImagePreview({ urlId }: { urlId: number }) {
  const t = useT();
  const [shown, setShown] = useState<ImageResult>();
  const [error, setError] = useState<string>();
  const [loading, setLoading] = useState(false);
  const request = useRef<AbortController | null>(null);
  useEffect(() => () => request.current?.abort(), []);

  const load = async () => {
    const controller = new AbortController();
    request.current = controller;
    setLoading(true); setError(undefined); setShown(undefined);
    try {
      const result = await suggestApi.image(urlId, controller.signal);
      if (!controller.signal.aborted) setShown(result);
    } catch (e) {
      const cmd = toCmdError(e);
      if (!controller.signal.aborted && !isSilentError(e)) {
        setError(cmd.messageKey === "err-ai-run-crawl-running" ? t("ai-suggestions-image-crawl-running") : cmd.detail ?? t(cmd.messageKey));
      }
    } finally {
      if (!controller.signal.aborted) setLoading(false);
    }
  };

  const visible = !!shown?.dataUrl;
  return <div className="os-ai-sugg-image">
    <Button onPress={() => { if (loading) return; if (visible) setShown(undefined); else void load(); }} data-ai-suggest="image">
      {t(visible ? "ai-suggestions-image-hide" : "ai-suggestions-image-show")}
    </Button>
    <div role="status" className="os-hint" data-testid="ai-sugg-image-status">
      {loading ? t("ai-suggestions-image-loading")
        : error ?? (shown && !shown.dataUrl ? imageReason(t, shown.status, shown.detail) : null)}
    </div>
    {visible && <img src={shown.dataUrl} width={shown.width} height={shown.height} alt={t("ai-suggestions-image-alt")} />}
  </div>;
}
