//! Antworten der Fragen-Commands (M4-D06, 08 AI-030, AI-031): Bibliotheksdialog und Fragen-Editor.
//!
//! Die Commands sind im Katalog als `JsonValue → JsonValue` eingetragen (wie `ai.suggest*`); die Formen hier sind die
//! JSON-Antworten (`camelCase`). Die Oberfläche (`apps/desktop/src/features/ai/questions/api.ts`) beschreibt dieselben
//! Formen von Hand; Prüfregeln, Versionen und Kopien rechnet ausschließlich der Kern (`os_ai::decisions`).
use std::collections::BTreeMap;

use os_model::config::QuestionRouting;
use serde::Serialize;
use serde_json::Value;

/// Ein Fehler mit Feldangabe (JSON-Pointer wie im Kern, z. B. `/id`, `/inputs/1`, `/subject`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionFieldError {
    pub field: String,
    /// Text des Kerns (englisch).
    pub message: String,
    /// Deutscher Text, wenn der Kern einen hat (Bildfragen, 08 AI-030, Nachtrag 28.11.2026).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_de: Option<String>,
    /// Art des Fehlers, wenn die Oberfläche ihn eigens übersetzt (`image`, `read-only`, `template`, `name-taken`,
    /// `id-taken`, `duplicate`, `routing-model`); sonst der Text des Kerns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
}

/// Ein Hinweis an einer Frage mit Text de/en (gleiche Texte wie die `notices` von `ai.decisionsRun`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionNotice {
    /// `profile-entry-shadowed` (08 AI-031, Nachtrag 29.11.2026) oder `image-unsupported` (08 AI-030, Nachtrag 28.11.2026).
    pub kind: &'static str,
    pub de: String,
    pub en: String,
}

/// Zustand eines Eintrags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RowState {
    /// Gültige Frage.
    Ok,
    /// Profileintrag, der nicht gegen Schema und Regeln besteht.
    Invalid,
    /// Bildfrage im Profil (in 1.1 in keinem Lauf aktiv).
    Image,
    /// Profileintrag mit der `id` einer Systemfrage (nicht verwendet, K4-63).
    Shadowed,
}

/// Zeile des Bibliotheksdialogs (Reiter „System“ bzw. „Benutzer“).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionRow {
    pub id: String,
    pub name: String,
    pub version: String,
    /// `predicate`, `choice`, `score` (leer bei ungültigen Einträgen ohne Typ).
    #[serde(rename = "type")]
    pub kind: String,
    pub subject: String,
    /// `system` oder `user`.
    pub origin: &'static str,
    /// Steht die `id` in `ai.active_questions`?
    pub active: bool,
    pub state: RowState,
    /// `scope.segment`, falls gesetzt (Hinweis „laufen erst nach dem Crawl“, 08 AI-020, Nachtrag 28.11.2026).
    pub segment: Option<String>,
    /// Parametrisierte Vorlage (AI-030).
    pub template: bool,
    pub notices: Vec<QuestionNotice>,
    pub errors: Vec<QuestionFieldError>,
    /// Definition in Dateiform (`*.question.json`, Pflichtfelder als `{"field", "required"}`, K4-86).
    pub definition: Value,
}

/// Antwort von `ai.questionsList`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionsView {
    pub system: Vec<QuestionRow>,
    pub user: Vec<QuestionRow>,
    /// `ai.active_questions` in Profilreihenfolge.
    pub active: Vec<String>,
    /// Segmentnamen des Profils (für die Warnung beim Speichern, exakter Vergleich).
    pub segments: Vec<String>,
    /// In der geöffneten Crawl-Datei gespeicherte Versionen je Frage (`ai_questions`, AI-031).
    pub stored_versions: BTreeMap<String, Vec<String>>,
    /// Ausführung je Frage-`id` (`ai.routing`, AI-035; M4-D06b); ohne Eintrag „automatisch“.
    pub routing: BTreeMap<String, QuestionRouting>,
}

/// Warnung beim Speichern (Speichern bleibt möglich).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionWarning {
    pub field: String,
    /// `segment-unknown`: `scope.segment` entspricht keinem Segment des Profils exakt.
    pub kind: &'static str,
    pub segment: String,
    /// Ein Segment, das nur in Groß-/Kleinschreibung abweicht.
    pub similar: Option<String>,
}

/// Antwort von `ai.questionsSave` (auch Live-Prüfung mit `dryRun`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    /// Keine Fehler.
    pub ok: bool,
    /// Geschrieben (nicht bei `dryRun` oder Fehlern).
    pub saved: bool,
    pub id: Option<String>,
    /// Version nach der Versionsregel (AI-031).
    pub version: Option<String>,
    pub errors: Vec<QuestionFieldError>,
    pub warnings: Vec<QuestionWarning>,
}

/// Eine Feldänderung im Versionsvergleich.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldChangeDto {
    pub field: String,
    pub old: Value,
    pub new: Value,
}

/// Antwort von `ai.questionsImport`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    /// `added`, `identical`, `conflict`, `replaced`, `copied`, `invalid`.
    pub state: &'static str,
    pub id: Option<String>,
    /// Herkunft der vorhandenen Frage bei `conflict` (`system`/`user`).
    pub origin: Option<&'static str>,
    /// „Ersetzen“ möglich (nur bei Benutzerfragen; Systemfragen sind schreibgeschützt).
    pub can_replace: bool,
    /// Geänderte Felder vorhanden → eingelesen bei `conflict`.
    pub changes: Vec<FieldChangeDto>,
    pub errors: Vec<QuestionFieldError>,
}

/// Antwort von `ai.questionsExport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub file_name: String,
    pub text: String,
    /// Geschriebene Datei, falls ein Pfad übergeben wurde.
    pub path: Option<String>,
}

/// Eine Fassung im Versionsvergleich.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionRef {
    pub id: String,
    pub version: String,
    /// `current` (Bibliothek bzw. Profil) oder `stored` (Kopie in der Crawl-Datei).
    pub source: &'static str,
}

/// Antwort von `ai.questionsDiff`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffResult {
    pub a: VersionRef,
    pub b: VersionRef,
    pub changes: Vec<FieldChangeDto>,
}
