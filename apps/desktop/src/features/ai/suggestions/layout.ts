// AI-076, Nachtrag 09.12.2026 (Befund A4-19): Der Zustand des Prüfbereichs (ein-/ausgeklappt) gilt je Installation und
// nach einem Neustart weiter. Er steht wie die Bereiche des Hauptfensters (UI-001: Seitenleiste und Detailbereich samt
// „eingeklappt“, `useLayout`) in der gemeinsamen UI-Zustandsdatei (`ui-state.json`, UI-125), als eigener Abschnitt; das
// Schreiben übernimmt `persistLayout` der Shell (gebündelt, beim Verlassen der Seite sofort).
import type { JsonValue } from "../../../ipc/gen/serde_json/JsonValue";
import { useLayout } from "../../../state/layout";

/** Abschnitt in `ui-state.json`. */
export const REVIEW_LAYOUT_KEY = "aiSuggestionsReview";

/** Ausgeklappt, solange nichts anderes gespeichert ist (bisheriges Verhalten). */
export function reviewOpen(sections: { [key: string]: JsonValue }): boolean {
  const value = sections[REVIEW_LAYOUT_KEY];
  if (value === null || typeof value !== "object" || Array.isArray(value)) return true;
  return (value as { open?: JsonValue }).open !== false;
}

/** Ein-/ausgeklappt des Prüfbereichs aus dem gemeinsamen UI-Zustand. */
export function useReviewOpen(): boolean {
  return useLayout((s) => reviewOpen(s.sections));
}

/** Merkt den Zustand (unverändert: kein Schreiben). */
export function setReviewOpen(open: boolean): void {
  const layout = useLayout.getState();
  if (reviewOpen(layout.sections) === open) return;
  layout.setSection(REVIEW_LAYOUT_KEY, { open });
}
