// Leerzustand ohne Seitenvektoren (INTEG-180): sagt, was zu tun ist, statt nur „keine Daten“ zu melden.
import { useState } from "react";
import { openSettingsWindow } from "../../../app/windows";
import { useT } from "../../../i18n";
import { Button } from "../../../ui/primitives/Button";
import { EmptyState } from "../../../ui/primitives/EmptyState";
import { openConfig } from "../../config/frame/store";
import { VECTORS_MISSING, semanticApi } from "./api";
import { errorText, useSemanticStatus } from "./state";

/** Startet den Lauf; liefert die Meldung, wenn er nicht begonnen hat. */
export async function startEmbeddings(selection: "open" | "failed"): Promise<string | null> {
  const started = await semanticApi.run(selection);
  return started.state === "failed" ? errorText(started.error) : null;
}

/** Einstellungen aus einer Voraussetzung (`a + b | c`): die erste ist das Sprungziel. */
export const firstSetting = (missing: string): string => missing.split(/[|+]/)[0]!.trim();

export function SemanticGuide({ missing }: { missing: string }) {
  const t = useT();
  const { running } = useSemanticStatus();
  const [error, setError] = useState<string | null>(null);
  if (missing !== VECTORS_MISSING) {
    const text = missing.includes("|") || missing.includes("+");
    return <EmptyState state={{ code: missing.startsWith("extraction.store_rendered_html") ? "RENDERED_HTML_NOT_STORED" : text ? "HTML_NOT_STORED" : "FEATURE_DISABLED", arg: missing }}>
      <p className="os-hint">{t(text ? (missing.includes("rendered") ? "semantic-guide-text-rendered" : "semantic-guide-text") : "semantic-guide-disabled")}</p>
      <Button variant="secondary" onPress={() => openConfig({ anchor: text ? "ai.store_inputs" : firstSetting(missing) })}>{t("empty-action-open-setting")}</Button>
    </EmptyState>;
  }
  return <EmptyState state={{ code: "API_NOT_CONNECTED", arg: "embeddings" }}>
    <ol className="os-semantic-steps">
      <li>{t("semantic-guide-connect")}</li>
      <li>{t("semantic-guide-model")}</li>
      <li>{t("semantic-guide-start")}</li>
    </ol>
    <div className="os-semantic-actions">
      <Button variant="secondary" onPress={() => void openSettingsWindow("ai")}>{t("semantic-open-accounts")}</Button>
      <Button variant="secondary" onPress={() => openConfig({ anchor: "ai" })}>{t("semantic-open-model")}</Button>
      <Button variant="primary" isDisabled={running} onPress={() => void startEmbeddings("open").then(setError)}>{t(running ? "semantic-running" : "semantic-start")}</Button>
    </div>
    {error && <p className="os-error" role="alert">{error}</p>}
  </EmptyState>;
}
