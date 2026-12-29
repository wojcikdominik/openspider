// KI-Bereich „Fragentester“ (M4-D04, 08 AI-042). Einstieg ist „Frage testen…“ am Tab „AI Decisions“.
import { useT } from "../../../i18n";
import type { AiArea } from "../areas";
import { QuestionTester } from "./QuestionTester";

export { TesterButton } from "./TesterButton";

function AiTester() {
  const t = useT();
  return <div data-ai-area="tester">
    <h3 className="os-settings-heading">{t("ai-tester-title")}</h3>
    <QuestionTester />
  </div>;
}

export const area: AiArea = { id: "tester", titleKey: "ai-tester-title", Component: AiTester };
