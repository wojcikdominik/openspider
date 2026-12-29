// Optionen der Vorschläge im Konfigurationsdialog, Seite „KI“ (M4-N01 C15; 08 AI-070, Nachtrag 28.11.2026, K4-35, „Eingabe in
// der App“): Kandidatenzahl 1–5, Reparaturrunden 0–3 (AI-075) und je Regel (1)–(6) aus AI-075 ein Schalter; Regel (2) ist
// sichtbar, eingeschaltet und nicht bedienbar. Entwurf `ai.suggestions` (`candidates`, `repair_rounds`, `rules`, Felder aus B16);
// Werte außerhalb des Bereichs zeigt das Feld als Fehler und schreibt sie nicht in den Entwurf.
import { useEffect, useState } from "react";
import { useT } from "../../../i18n";
import { Checkbox, Switch, TextField } from "../../../ui/primitives";
import { useConfig } from "../../config/frame/context";

/** Regeln aus 08 AI-075 in der Reihenfolge (1)–(6), Schlüssel wie `SuggestionRules` im Profil. */
export const SUGGESTION_RULES = ["length", "pixel_width", "duplicates", "format", "language", "style"] as const;
export type SuggestionRule = (typeof SUGGESTION_RULES)[number];
/**
 * In Release 1.1 nicht angeboten (05 UI-004, Nachtrag K4-106 – keine Platzhalter): Regel (6) „Stil- und Markenregeln“ (AI-077,
 * 1.2). Ein gespeicherter Wert bleibt im Profil; mit dem Bau der Regel fällt sie hier weg.
 */
export const HIDDEN_SUGGESTION_RULES: readonly SuggestionRule[] = ["style"];

export const CANDIDATES_RANGE = [1, 5] as const;
export const REPAIR_ROUNDS_RANGE = [0, 3] as const;
const DEFAULTS = { candidates: 3, repair_rounds: 2 };

type Suggestions = Record<string, unknown> & { candidates?: number; repair_rounds?: number; h1_may_equal_title?: boolean; rules?: Partial<Record<SuggestionRule, boolean>> };

function IntField({ label, value, range, anchor, onChange }: { label: string; value: number; range: readonly [number, number]; anchor: string; onChange: (v: number) => void }) {
  const t = useT();
  const [text, setText] = useState(String(value));
  const [error, setError] = useState<string | null>(null);
  useEffect(() => setText(String(value)), [value]);
  return (
    <TextField
      label={label}
      value={text}
      inputMode="numeric"
      anchor={anchor}
      error={error}
      onChange={(v) => {
        setText(v);
        const n = Number(v);
        if (/^\d+$/.test(v.trim()) && n >= range[0] && n <= range[1]) {
          setError(null);
          onChange(n);
        } else setError(t("ai-sugg-options-range", { min: range[0], max: range[1] }));
      }}
    />
  );
}

export function SuggestionOptions() {
  const t = useT();
  const { draft } = useConfig();
  const current = (draft.get<Suggestions>("ai.suggestions") ?? {}) as Suggestions;
  // Immer auf dem aktuellen Stand des Entwurfs aufsetzen (mehrere Änderungen vor dem nächsten Rendern).
  const latest = () => (draft.get<Suggestions>("ai.suggestions") ?? {}) as Suggestions;
  const set = (change: Partial<Suggestions>) => draft.set("ai.suggestions", { ...latest(), ...change });
  const rules = current.rules ?? {};
  return (
    <section aria-labelledby="ai-sugg-options-heading" data-ai-suggestion-options data-setting-anchor="ai.suggestions">
      <h4 id="ai-sugg-options-heading" className="os-settings-heading">{t("ai-sugg-options-title")}</h4>
      <IntField
        label={t("ai-sugg-options-candidates")}
        value={current.candidates ?? DEFAULTS.candidates}
        range={CANDIDATES_RANGE}
        anchor="ai.suggestions.candidates"
        onChange={(candidates) => set({ candidates })}
      />
      <IntField
        label={t("ai-sugg-options-repair-rounds")}
        value={current.repair_rounds ?? DEFAULTS.repair_rounds}
        range={REPAIR_ROUNDS_RANGE}
        anchor="ai.suggestions.repair_rounds"
        onChange={(repair_rounds) => set({ repair_rounds })}
      />
      {/* AI-074: Standard an, der Standardwert steht nicht im Profil. */}
      <Checkbox
        anchor="ai.suggestions.h1_may_equal_title"
        isSelected={current.h1_may_equal_title !== false}
        onChange={(on) => set({ h1_may_equal_title: on })}
      >
        {t("ai-sugg-options-h1-may-equal-title")}
      </Checkbox>
      <fieldset className="os-ai-fieldset" data-ai-suggestion-rules>
        <legend>{t("ai-sugg-options-rules")}</legend>
        {SUGGESTION_RULES.map((rule, i) => {
          if (HIDDEN_SUGGESTION_RULES.includes(rule)) return null;
          const fixed = rule === "pixel_width";
          return (
            <Switch
              key={rule}
              anchor={`ai.suggestions.rules.${rule}`}
              isSelected={fixed || rules[rule] !== false}
              isDisabled={fixed}
              onChange={(on) => !fixed && set({ rules: { ...(latest().rules ?? {}), [rule]: on } })}
            >
              {t("ai-sugg-options-rule", { n: i + 1, name: t(`ai-sugg-options-rule-${rule.replace("_", "-")}`) })}
            </Switch>
          );
        })}
        <p className="os-hint">{t("ai-sugg-options-rule-fixed")}</p>
      </fieldset>
    </section>
  );
}
