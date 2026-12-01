// KI-Bereich „Fragen“ (M4-D06): Bibliotheksdialog und Fragen-Editor (08 AI-030, AI-031). Einstieg ist der Abschnitt „KI-Fragen“
// der Konfigurationsseite „KI“, die `aiConfigPages` nur mit Schalter „KI (Vorschau)“ registriert.
import type { AiArea } from "../areas";
import { QuestionsSection } from "./QuestionsSection";

export const area: AiArea = { id: "questions", titleKey: "config-page-ai-questions", Component: QuestionsSection };

export { QuestionsSection } from "./QuestionsSection";
export { openQuestionLibrary, QuestionLibraryDialog } from "./LibraryDialog";
