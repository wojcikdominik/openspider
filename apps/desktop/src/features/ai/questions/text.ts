// Texte der Fragen-Oberfläche, die aus Kernantworten entstehen (Feldfehler, Hinweise, Warnungen).
import type { TFn } from "../../../i18n";
import type { QuestionFieldError, QuestionNotice, QuestionWarning } from "./api";

/** Text eines Feldfehlers mit Feldangabe; bekannte Arten übersetzt, sonst der Text des Kerns (de, falls vorhanden). */
export function fieldErrorText(t: TFn, lang: string, e: QuestionFieldError): string {
  const message = e.code ? t(`ai-q-err-${e.code}`) : lang === "de" && e.messageDe ? e.messageDe : e.message;
  return e.field ? t("ai-q-field", { field: e.field, message }) : t("ai-q-field-root", { message });
}

/** Hinweis an einer Frage in der UI-Sprache (Texte wie die `notices` von `ai.decisionsRun`). */
export const noticeText = (lang: string, n: QuestionNotice): string => (lang === "de" ? n.de : n.en);

export function warningText(t: TFn, w: QuestionWarning): string {
  return w.similar ? t("ai-q-warn-segment-similar", { segment: w.segment, similar: w.similar }) : t("ai-q-warn-segment", { segment: w.segment });
}

/** Typ einer Frage (`predicate`, `choice`, `score`) als Anzeigetext. */
export function typeText(t: TFn, type: string): string {
  return type === "predicate" || type === "choice" || type === "score" ? t(`ai-q-type-${type}`) : type;
}

/** Wert einer Feldänderung im Versionsvergleich (kompaktes JSON). */
export function valueText(v: unknown): string {
  if (v === null || v === undefined) return "–";
  return typeof v === "string" ? v : JSON.stringify(v);
}
