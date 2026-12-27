// Formen der Fragen-Commands (M4-D06, 08 AI-030/AI-031); der Kern liefert JSON nach `crates/os-app/src/dto/ai_questions.rs`.
// Prüfregeln, Versionen, Kopien und Hinweise rechnet ausschließlich der Kern (`os_ai::decisions`); die Oberfläche zeigt nur an.
import { client } from "../../../ipc/client";

export interface QuestionFieldError {
  field: string;
  message: string;
  messageDe?: string;
  code?: "image" | "read-only" | "template" | "name-taken" | "id-taken" | "duplicate" | "routing-model";
}

export interface QuestionNotice {
  kind: "profile-entry-shadowed" | "image-unsupported";
  de: string;
  en: string;
}

export type RowState = "ok" | "invalid" | "image" | "shadowed";

export interface QuestionRow {
  id: string;
  name: string;
  version: string;
  type: string;
  subject: string;
  origin: "system" | "user";
  active: boolean;
  state: RowState;
  segment: string | null;
  template: boolean;
  notices: QuestionNotice[];
  errors: QuestionFieldError[];
  /** Dateiform (`*.question.json`). */
  definition: unknown;
}

/** Ausführung einer Frage (08 AI-035), Profil `ai.routing.<id>`. */
export interface QuestionRouting {
  mode: "automatic" | "decisions-api" | "structured-output";
  model?: { provider: string; model: string; endpoint: string } | null;
}

export interface QuestionsView {
  system: QuestionRow[];
  user: QuestionRow[];
  active: string[];
  segments: string[];
  storedVersions: Record<string, string[]>;
  /** Ausführung je Frage; ohne Eintrag „automatisch“. */
  routing?: Record<string, QuestionRouting>;
}

export interface QuestionWarning {
  field: string;
  kind: "segment-unknown";
  segment: string;
  similar: string | null;
}

export interface SaveResult {
  ok: boolean;
  saved: boolean;
  id: string | null;
  version: string | null;
  errors: QuestionFieldError[];
  warnings: QuestionWarning[];
}

export interface FieldChange {
  field: string;
  old: unknown;
  new: unknown;
}

export interface ImportResult {
  state: "added" | "identical" | "conflict" | "replaced" | "copied" | "invalid";
  id: string | null;
  origin: "system" | "user" | null;
  canReplace: boolean;
  changes: FieldChange[];
  errors: QuestionFieldError[];
}

export interface ExportResult {
  fileName: string;
  text: string;
  path: string | null;
}

export interface VersionRef {
  id: string;
  version: string;
  source: "current" | "stored";
}

export interface DiffResult {
  a: VersionRef;
  b: VersionRef;
  changes: FieldChange[];
}

export interface ActivateResult {
  ok: boolean;
  errors: QuestionFieldError[];
  active: string[];
}

export interface RoutingResult {
  ok: boolean;
  errors: QuestionFieldError[];
  routing: Record<string, QuestionRouting>;
}

export interface DiffSide {
  id: string;
  version?: string | null;
}

/** Die Fragen-Commands. Kein Abbruchsignal: eine bestätigte Bedienung läuft auch nach dem Schließen zu Ende (UI-125). */
export const questionsApi = {
  list: () => client.invoke<QuestionsView>("ai.questionsList"),
  /** `routing` fehlt = Ausführung unverändert. */
  save: (args: { text: string; previousId?: string | null; dryRun?: boolean; routing?: QuestionRouting }) => client.invoke<SaveResult>("ai.questionsSave", args),
  activate: (id: string, active: boolean) => client.invoke<ActivateResult>("ai.questionsActivate", { id, active }),
  /** Ausführung einer Frage ohne ihre Definition (auch Systemfragen); „automatic“ entfernt den Eintrag. */
  routing: (id: string, routing: QuestionRouting) => client.invoke<RoutingResult>("ai.questionsRouting", { id, routing }),
  copy: (id: string) => client.invoke<{ ok: boolean; id?: string; errors: QuestionFieldError[] }>("ai.questionsCopy", { id }),
  editCopy: (id: string) => client.invoke<{ ok?: boolean; id: string; created: boolean; errors?: QuestionFieldError[] }>("ai.questionsEditCopy", { id }),
  remove: (id: string) => client.invoke<{ ok: boolean; id: string }>("ai.questionsDelete", { id }),
  import: (args: { text?: string; path?: string; choice?: "replace" | "copy" }) => client.invoke<ImportResult>("ai.questionsImport", args),
  export: (id: string, path?: string | null) => client.invoke<ExportResult>("ai.questionsExport", { id, path: path ?? null }),
  diff: (a: DiffSide, b: DiffSide) => client.invoke<DiffResult>("ai.questionsDiff", { a, b }),
};

/** Nativer Dateidialog (nur im Tauri-Fenster); sonst gibt der Nutzer den Pfad ein. */
export async function pickQuestionFile(save: boolean, title: string, defaultPath?: string): Promise<string | null> {
  if (client.transportName !== "tauri") return null;
  const filters = [{ name: "OpenSpider", extensions: ["json"] }];
  const options = save ? { title, filters, defaultPath } : { title, multiple: false, filters };
  return client.invoke<string | null>(save ? "dialog.save" : "dialog.open", { options });
}

/** Segment aus dem Text der JSON-Ansicht (für den Hinweis am Geltungsbereich), sonst `null`. */
export function segmentOf(text: string): string | null {
  try {
    const value = JSON.parse(text) as { scope?: { segment?: unknown } } | null;
    const segment = value?.scope?.segment;
    return typeof segment === "string" && segment !== "" ? segment : null;
  } catch {
    return null;
  }
}

/** Datei-Text einer Definition wie im Kern (`library::export`: eingerücktes JSON). */
export const definitionText = (definition: unknown): string => JSON.stringify(definition, null, 2);
