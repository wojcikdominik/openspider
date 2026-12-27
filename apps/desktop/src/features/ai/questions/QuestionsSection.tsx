// Abschnitt „KI-Fragen“ der Konfigurationsseite „KI“ (M4-D06): Einstieg in den Bibliotheksdialog (08 AI-031) mit den aktiven
// Fragen des Profils. Die Seite „KI“ ist nur mit Schalter „KI (Vorschau)“ registriert (`aiConfigPages`, M4-F02); ohne Schalter
// zeichnet der Abschnitt zusätzlich selbst nichts (05 UI-004, K4-89).
//
// Der Dialog schreibt sofort über die Fragen-Commands (Kern: `config.set`). Damit „OK“ des Konfigurationsdialogs die bestätigten
// Änderungen nicht mit dem älteren Entwurf überschreibt, gleicht die Seite danach `ai.questions`, `ai.active_questions`,
// `ai.enabled` (K4-98) und `ai.routing` (AI-035) des Entwurfs mit dem gespeicherten Stand ab.
import { useCallback, useEffect, useRef, useState } from "react";
import { useT } from "../../../i18n";
import { config as configApi } from "../../../ipc/config";
import { Button } from "../../../ui/primitives";
import { useConfig } from "../../config/frame/context";
import { useAiPreview } from "../preview";
import { questionsApi, type QuestionRow } from "./api";
import { openQuestionLibrary, QuestionLibraryDialog, useQuestionLibrary } from "./LibraryDialog";

type Json = Record<string, unknown>;
const obj = (v: unknown): Json => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Json) : {});

export function QuestionsSection() {
  const preview = useAiPreview();
  if (!preview) return null;
  return <QuestionsSectionBody />;
}

function QuestionsSectionBody() {
  const t = useT();
  const { draft } = useConfig();
  const [active, setActive] = useState<QuestionRow[] | null>(null);
  const open = useQuestionLibrary((s) => s.open);
  const draftRef = useRef(draft);
  draftRef.current = draft;

  const load = useCallback(async () => {
    try {
      const v = await questionsApi.list();
      setActive(v.active.map((id) => v.system.find((r) => r.id === id) ?? v.user.find((r) => r.id === id)).filter((r): r is QuestionRow => !!r));
    } catch {
      setActive([]);
    }
  }, []);
  useEffect(() => {
    if (!open) void load();
  }, [open, load]);

  /** Entwurf an den gespeicherten Stand der Fragen angleichen (`ai.questions`, `ai.active_questions`, `ai.enabled`, `ai.routing`). */
  const sync = useCallback(async () => {
    try {
      const ai = obj(obj((await configApi.get()).config).ai);
      const d = draftRef.current;
      // `ai.enabled` mit: Aktivieren schaltet die KI-Aufgaben des Profils ein (08 AI-031, Nachtrag 30.11.2026, K4-98).
      for (const [path, empty] of [["ai.questions", []], ["ai.active_questions", []], ["ai.enabled", false], ["ai.routing", {}]] as const) {
        const value = ai[path.slice(3)] ?? empty;
        if (JSON.stringify(d.get(path) ?? empty) !== JSON.stringify(value)) d.set(path, value);
      }
    } catch {
      // Ohne Lesezugriff bleibt der Entwurf; „OK“ prüft im Kern.
    }
  }, []);

  return (
    <section className="os-ai-q-section" aria-label={t("config-page-ai-questions")} data-ai-questions-section>
      <h4 className="os-settings-heading">{t("config-page-ai-questions")}</h4>
      <p className="os-hint">{t("ai-q-page-intro")}</p>
      <p data-ai-active-count>{active && active.length > 0 ? t("ai-q-page-active", { count: active.length }) : t("ai-q-page-none-active")}</p>
      {active && active.length > 0 && (
        <ul className="os-ai-q-active-list">
          {active.map((r) => (
            <li key={r.id}>
              {r.name} <code>{r.id}</code> {r.version}
            </li>
          ))}
        </ul>
      )}
      <div>
        <Button data-setting-anchor="ai.questions" onPress={() => openQuestionLibrary(() => void sync())}>
          {t("ai-q-open-library")}
        </Button>
      </div>
      <QuestionLibraryDialog />
    </section>
  );
}
