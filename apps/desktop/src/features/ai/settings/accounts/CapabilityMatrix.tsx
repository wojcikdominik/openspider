// Fähigkeitsmatrix im Dialog „KI-Anbieter“ (AI-001): Zeilen Anbieter/Modell, Spalten `Text`, `Structured Output`, `Vision`,
// `Embeddings`, `Decisions`, `Batch`, `Prices via API`, `Local`. Nur Anzeige der Quellen (Anthropic und OpenRouter live aus der
// Modellliste, OpenAI und Ollama aus dem Modellkatalog), keine Pflege.
import "../ai.css";
import "./accounts.css";
import { useT } from "../../../../i18n";
import { CLOUD_MARK } from "../api";
import type { CapabilitiesView, ModelView } from "./api";
import { PROVIDER_NAME } from "./status";

/** Spalten der Fähigkeitsmatrix (kanonische Namen aus AI-001). */
export const CAPABILITY_COLUMNS: readonly [string, keyof CapabilitiesView][] = [
  ["Text", "text"],
  ["Structured Output", "structuredOutput"],
  ["Vision", "vision"],
  ["Embeddings", "embeddings"],
  ["Decisions", "decisions"],
  ["Batch", "batch"],
  ["Prices via API", "pricesViaApi"],
  ["Local", "local"],
];

export function CapabilityMatrix({ models }: { models: ModelView[] }) {
  const t = useT();
  if (models.length === 0) return <p className="os-hint" data-ai-capabilities-empty>{t("ai-acc-capabilities-empty")}</p>;
  return (
    <div className="os-ai-scroll" role="region" aria-label={t("ai-acc-capabilities")} tabIndex={0}>
      <table className="os-ai-table" data-ai-capabilities>
        <thead>
          <tr>
            <th scope="col">Provider</th>
            <th scope="col">Model</th>
            {CAPABILITY_COLUMNS.map(([c]) => <th key={c} scope="col">{c}</th>)}
            <th scope="col">{t("ai-acc-source")}</th>
          </tr>
        </thead>
        <tbody>
          {models.map((m) => (
            <tr key={`${m.provider}|${m.model}|${m.endpoint}`} data-model={`${m.provider}|${m.model}|${m.endpoint}`}>
              <td>{PROVIDER_NAME[m.provider] ?? m.provider}</td>
              <th scope="row">{m.model} <span className="os-ai-acc-group">{m.endpoint}</span>{m.cloud && <span className="os-ai-acc-group" data-ai-cloud> {CLOUD_MARK}</span>}</th>
              {CAPABILITY_COLUMNS.map(([c, k]) => (
                <td key={c} data-col={c}>
                  {k === "structuredOutput" && m.structuredMode && m.structuredMode !== "schema" ? t("ai-ep-checked-json") : m.capabilitiesKnown ? (m.capabilities[k] ? t("ai-acc-yes") : t("ai-acc-no")) : t("ai-acc-unknown")}
                </td>
              ))}
              <td data-col="Source">{t(m.capabilitySource === "live" ? "ai-acc-source-live" : m.capabilitySource === "custom" ? "ai-ep-source" : "ai-acc-source-catalog")}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
