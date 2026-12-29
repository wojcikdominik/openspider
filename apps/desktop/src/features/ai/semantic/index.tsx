import { AiPlaceholder } from "../AiPlaceholder";
import type { AiArea } from "../areas";

export { CONTENT_TAB, SemanticBar } from "./SemanticBar";

/**
 * Bereich „Semantische Analysen“ im Gerüst (Plan M4 3.3). Bedient werden die Embeddings an ihren Fundorten: Leiste am Tab
 * „Content“ ({@link SemanticBar}), Konfigurationsseite „KI“ (`EmbeddingsSettings`), Seitenleiste (`sidebar/semantic-search`).
 */
function AiSemantic() {
  return <AiPlaceholder area="semantic" titleKey="ai-semantic-title" state={{ code: "NO_DATA_YET" }} />;
}

export const area: AiArea = { id: "semantic", titleKey: "ai-semantic-title", Component: AiSemantic };
