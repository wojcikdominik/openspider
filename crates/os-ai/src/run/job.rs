//! Ein KI-Lauf über die Decision-Fragen auf einer Crawl-Datei (08 AI-020 [M4], AI-012, AI-013, AI-039; M4-D05).
//!
//! Ablauf ([`run_decisions`]):
//! 1. Besitz übernehmen ([`RunOwner::start`], M4-K11) – **vor** jedem Schreibzugriff: Ein unterbrochener Crawl
//!    ([`StoreError::Interrupted`]) bzw. ein fremder aktiver Besitzer ([`StoreError::Occupied`]) lehnt ab, ohne Request
//!    und ohne die Datei zu verändern („Kein KI-Lauf auf einem unterbrochenen Crawl“, „Crawl in einem fremden
//!    Writer-Prozess“).
//! 2. Budget: Die Crawl-Datei ohne gespeicherte Grenzen erhält `ai.budget` (`save_limits`); der Ledger ist der
//!    gemeinsame der Datei ([`super::controls`]).
//! 3. Laufzeile (`ai_runs`, K4-27): neuer Lauf = neue Zeile; mit Bestätigung `confirmed_at` = jetzt und
//!    [`Confirmation::Granted`], ohne Bestätigung [`Confirmation::AskAbove`] (Einträge `Pending (confirmation)`, nichts
//!    gesendet). Fortsetzen = dieselbe (nicht beendete) Zeile, deren Bestätigung fortgilt – auch nach Neustart.
//! 4. Segmente (08 AI-020, Nachtrag 28.11.2026, N01 E19, mit K4-56 (b)): Die Segmentzuordnung der Crawl-Datei
//!    (`url_segments`, CRAWL-134) wird beim Start gelesen und füllt `RunItem::segments`; danach gilt AI-030
//!    (`Skipped (segment)` bzw. `Skipped (scope)`). Ein neuer Lauf öffnet vorhandene `Skipped (segment)`-Einträge wieder,
//!    deren URL jetzt im Segment liegt. Ausnahme: Ist die Crawl-Analyse (CRAWL-141) nicht abgeschlossen und hat ein
//!    verwendetes Segment ausstehende Bedingungen ([`set_segment_gate`]), entstehen für diese Frage in diesem Lauf keine
//!    Einträge; der Lauf meldet sie ([`RunNotice::SegmentPending`]).
//! 5. `Skipped (input unavailable)` für Einträge ohne gespeicherte bzw. ableitbare Eingabe (AI-032, Punkt 3).
//! 6. [`DecisionRun`] mit eigenen Adapter-Instanzen (Auflage E8) und dem Besitz als [`OwnerLease`] (`finish` in jedem
//!    Ende-Pfad); Pause, Stopp und Abbruch über das Register ([`super::controls`]).
//! 7. Ende: fertig bzw. gestoppt → `finish_run` (die Zeile ist abgeschlossen); Pause, Abbruch und ausstehende
//!    Bestätigung lassen sie offen (Fortsetzen).
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use os_model::ai::hook::{PageAiFields, RunImages};
use os_model::budget::{BudgetLedger, BudgetLimits, MicroUsd};
use os_model::CrawlConfig;
use os_store::ai::answers::{self, AnswerRow};
use os_store::ai::cache::Connection;
use os_store::{CrawlFile, OpenMode, StoreError};

use super::env::{AdapterSet, RunEnv};
use super::{images, items};
use crate::decisions::exec::{
    ActiveQuestion, Confirmation, DecisionRun, ImageRun, ImageStats, OwnerLease, OwnerStart,
    RunControl, RunEnd, RunEstimate, RunItem, RunOptions, RunReport, Selection,
};
use crate::decisions::format::Subject;
use crate::limits::Limiter;
use crate::policy::Redactor;
use crate::run_owner::RunOwner;

/// Meldung bei einem unterbrochenen Crawl (08 AI-020, „Kein KI-Lauf auf einem unterbrochenen Crawl“), deutsch.
pub const INTERRUPTED_DE: &str = "Crawl ist unterbrochen – zuerst fortsetzen oder stoppen";
/// Dieselbe Meldung, englisch.
pub const INTERRUPTED_EN: &str = "Crawl was interrupted – resume or stop it first";

/// Hinweis zu Fragen mit Segment-Bereich, deutsch (08 AI-020, Nachtrag 28.11.2026, N01 E19).
pub const SEGMENT_AFTER_CRAWL_DE: &str =
    "Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten).";
/// Derselbe Hinweis, englisch.
pub const SEGMENT_AFTER_CRAWL_EN: &str =
    "Questions limited to a segment run after the crawl (Start AI analysis).";

/// Meldung nach [`RunEnd::SaveFailed`], deutsch (AI-020, Klarstellung 23.12.2026).
pub const SAVE_FAILED_DE: &str = "Lauf beendet: Drei Antworten hintereinander ließen sich nicht in der Crawl-Datei speichern. Prüfe den freien Speicherplatz und die Schreibrechte der Datei.";
/// Dieselbe Meldung, englisch.
pub const SAVE_FAILED_EN: &str = "Run ended: three answers in a row could not be saved to the crawl file. Check the free disk space and the write permissions of the file.";

/// Meldung zum Start eines Laufs: eine aktive Frage, die in diesem Lauf keine Einträge erhält, bzw. ein nicht
/// verwendeter Profileintrag einer Systemfrage ([`RunNotice::ProfileEntryShadowed`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunNotice {
    /// Bildfrage in einem Lauf, dessen Aufrufer keine Bilder laden kann (kein [`RunImages`]): keine Einträge.
    ImageUnsupported { question: String },
    /// Zusammenfassung der Bildabrufe am Ende des Laufs (08 AI-026, „Ausgabe“).
    ImagesLoaded { stats: ImageStats },
    /// Frage mit Segment-Bereich, deren Segment ausstehende Bedingungen hat, solange die Crawl-Analyse nicht
    /// abgeschlossen ist (08 AI-020, Nachtrag 28.11.2026, N01 E19, Ausnahme).
    SegmentPending { question: String, segment: String },
    /// Profileintrag in `ai.questions` mit der `id` einer aktiven Systemfrage (08 AI-031, Nachtrag 29.11.2026, K4-63):
    /// nicht verwendet, die Systemfrage läuft. Text: [`items::PROFILE_ENTRY_SHADOWED_DE`] bzw. `_EN`.
    ProfileEntryShadowed { question: String },
    /// Sonst nicht ausführbar (nicht im Profil, ungültig): Meldung von [`items::active_questions`].
    Invalid { message: String },
    /// Der Anbieter hat den Schlüssel abgelehnt (HTTP 401, K4-54 (a)); weitere Einträge dieses Anbieters gingen in diesem
    /// Lauf nicht hinaus. Die Meldung nennt den Anbieter, nie den Schlüssel.
    ProviderRejected { provider: String, http_status: u16 },
    /// Der Lauf endete vorzeitig ([`RunEnd::SaveFailed`]).
    SaveFailed,
}

/// Anzeigename eines KI-Anbieters für Meldungen.
pub fn provider_name(id: &str) -> &str {
    match id {
        "anthropic" => "Anthropic",
        "openai" => "OpenAI",
        "openrouter" => "OpenRouter",
        "ollama" => "Ollama",
        "gemini" => "Gemini",
        other => other,
    }
}

impl RunNotice {
    /// Kennung der Frage (bei [`RunNotice::Invalid`] leer).
    pub fn question(&self) -> &str {
        match self {
            Self::ImageUnsupported { question }
            | Self::SegmentPending { question, .. }
            | Self::ProfileEntryShadowed { question } => question,
            Self::Invalid { .. }
            | Self::ProviderRejected { .. }
            | Self::ImagesLoaded { .. }
            | Self::SaveFailed => "",
        }
    }

    /// Text der Meldung, deutsch – ohne Frage-ID (die steht in [`RunNotice::question`]; 08 AI-020, Nachtrag
    /// 28.11.2026, Punkt (d) „je Meldung die Frage und der Text de/en“): für Segment-Fragen wörtlich der Hinweis
    /// [`SEGMENT_AFTER_CRAWL_DE`], für Bildfragen [`items::IMAGE_QUESTIONS_UNSUPPORTED_DE`].
    pub fn message_de(&self) -> String {
        match self {
            Self::ImageUnsupported { .. } => items::IMAGE_QUESTIONS_UNSUPPORTED_DE.to_string(),
            Self::SaveFailed => SAVE_FAILED_DE.to_string(),
            Self::ImagesLoaded { stats } => images::summary_de(stats),
            Self::SegmentPending { .. } => SEGMENT_AFTER_CRAWL_DE.to_string(),
            Self::ProfileEntryShadowed { .. } => items::PROFILE_ENTRY_SHADOWED_DE.to_string(),
            Self::Invalid { message } => message.clone(),
            Self::ProviderRejected {
                provider,
                http_status,
            } => format!(
                "{} hat den API-Schlüssel abgelehnt (HTTP {http_status}); weitere Einträge dieses Anbieters wurden in diesem Lauf nicht gesendet.",
                provider_name(provider)
            ),
        }
    }

    /// Text der Meldung, englisch (ohne Frage-ID, siehe [`RunNotice::message_de`]).
    pub fn message_en(&self) -> String {
        match self {
            Self::ImageUnsupported { .. } => items::IMAGE_QUESTIONS_UNSUPPORTED_EN.to_string(),
            Self::SaveFailed => SAVE_FAILED_EN.to_string(),
            Self::ImagesLoaded { stats } => images::summary_en(stats),
            Self::SegmentPending { .. } => SEGMENT_AFTER_CRAWL_EN.to_string(),
            Self::ProfileEntryShadowed { .. } => items::PROFILE_ENTRY_SHADOWED_EN.to_string(),
            Self::Invalid { message } => message.clone(),
            Self::ProviderRejected {
                provider,
                http_status,
            } => format!(
                "{} rejected the API key (HTTP {http_status}); further entries for this provider were not sent in this run.",
                provider_name(provider)
            ),
        }
    }

    /// Diagnosezeile (deutsch) mit Frage-ID, z. B. für die Diagnose der KI-Warteschlange.
    pub fn diagnostic_de(&self) -> String {
        match self.question() {
            "" => self.message_de(),
            question => format!("{question}: {}", self.message_de()),
        }
    }

    fn from_error(message: &str) -> Self {
        Self::Invalid {
            message: message.to_string(),
        }
    }
}

/// Ohne Bilder ([`RunImages`]) laufen Bildfragen nicht: entfernt und als Meldung geliefert.
fn hold_images(questions: &mut Vec<ActiveQuestion>, images: Option<&RunImages>) -> Vec<RunNotice> {
    let mut held = Vec::new();
    if images.is_none() {
        questions.retain(|q| {
            let image = q.def.subject == Subject::Image;
            if image {
                held.push(RunNotice::ImageUnsupported {
                    question: q.def.id.clone(),
                });
            }
            !image
        });
    }
    held
}

/// Meldungen zurückgehaltener Bildfragen für [`JobError::NoQuestions`].
fn no_questions(mut errors: Vec<String>, held: &[RunNotice]) -> JobError {
    errors.extend(held.iter().map(RunNotice::diagnostic_de));
    JobError::NoQuestions(errors)
}

/// Liefert die Namen der Segmente mit ausstehenden Bedingungen (Analyse- oder API-Werte, CRAWL-134) einer Crawl-Datei
/// unter der Konfiguration des Laufs. Die Spalten und ihre Abhängigkeiten kennt `os-analyze`
/// (`segments::pending_conditions`); `os-ai` hängt nicht daran, deshalb meldet der Aufrufer (App) den Leser an.
pub type SegmentGateFn =
    Arc<dyn Fn(&CrawlFile, &CrawlConfig) -> Result<Vec<String>, String> + Send + Sync>;

fn gate_slot() -> &'static RwLock<Option<SegmentGateFn>> {
    static GATE: std::sync::OnceLock<RwLock<Option<SegmentGateFn>>> = std::sync::OnceLock::new();
    GATE.get_or_init(Default::default)
}

/// Meldet den Leser der ausstehenden Segmentbedingungen an (einmal je Prozess; `None` meldet ab). Ohne Leser gilt die
/// Ausnahme aus 08 AI-020 (Nachtrag 28.11.2026, N01 E19) nicht: Kein Segment gilt als ausstehend.
pub fn set_segment_gate(gate: Option<SegmentGateFn>) {
    *gate_slot().write().unwrap_or_else(|p| p.into_inner()) = gate;
}

/// Ist die Crawl-Analyse (CRAWL-141) abgeschlossen? Gelesen aus `crawl_meta.analysis_state` (`completed`, geschrieben
/// vom Runner der Crawl-Analyse in `os-analyze`, `analysis::persist::RunState::Completed`).
fn analysis_completed(file: &CrawlFile) -> Result<bool, StoreError> {
    Ok(file.get_meta("analysis_state")?.as_deref() == Some("completed"))
}

/// Segment aus `scope.segment` einer Frage.
fn segment_of(q: &ActiveQuestion) -> Option<String> {
    q.def.scope().segment
}

/// Fragen mit Segment-Bereich, die in diesem Lauf keine Einträge erhalten (Ausnahme „Analyse nicht abgeschlossen,
/// ausstehende Bedingungen“), entfernt und als Meldung geliefert.
fn hold_pending(
    file: &CrawlFile,
    config: &CrawlConfig,
    questions: &mut Vec<ActiveQuestion>,
) -> Result<Vec<RunNotice>, StoreError> {
    let used: BTreeSet<String> = questions.iter().filter_map(segment_of).collect();
    let pending = pending_segments(file, config, &used)?;
    let mut notices = Vec::new();
    questions.retain(|q| match segment_of(q) {
        Some(segment) if pending.contains(&segment) => {
            notices.push(RunNotice::SegmentPending {
                question: q.def.id.clone(),
                segment,
            });
            false
        }
        _ => true,
    });
    Ok(notices)
}

/// Segmente aus `used`, deren Zuordnung noch nicht feststeht.
pub(crate) fn pending_segments(
    file: &CrawlFile,
    config: &CrawlConfig,
    used: &BTreeSet<String>,
) -> Result<BTreeSet<String>, StoreError> {
    if used.is_empty() || analysis_completed(file)? {
        return Ok(BTreeSet::new());
    }
    let gate = gate_slot()
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let Some(gate) = gate else {
        return Ok(BTreeSet::new());
    };
    let pending = gate(file, config).map_err(StoreError::InvalidInput)?;
    Ok(pending.into_iter().filter(|s| used.contains(s)).collect())
}

/// Namen der Segmente in der Reihenfolge der gespeicherten Zuordnung (`segment_id` = Position): die Definitionen,
/// mit denen `url_segments` zuletzt geschrieben wurde (`crawl_meta.segments.definitions`), sonst die des Laufs.
pub(crate) fn segment_names(
    file: &CrawlFile,
    config: &CrawlConfig,
) -> Result<Vec<String>, StoreError> {
    let list = match file.get_meta("segments.definitions")? {
        Some(json) => {
            serde_json::from_str::<os_model::config::SegmentsConfig>(&json)
                .map_err(|e| StoreError::InvalidInput(format!("segments.definitions: {e}")))?
                .list
        }
        None => config.segments.list.clone(),
    };
    Ok(list.into_iter().map(|s| s.name).collect())
}

/// Segmentzuordnung beim Start des Laufs (CRAWL-134, Tabelle `url_segments`): URL-Kennung → Namen der von den Fragen
/// verwendeten Segmente.
fn load_segments(
    file: &CrawlFile,
    config: &CrawlConfig,
    questions: &[ActiveQuestion],
) -> Result<BTreeMap<i64, Vec<String>>, StoreError> {
    let used: BTreeSet<String> = questions.iter().filter_map(segment_of).collect();
    let mut out: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    if used.is_empty() {
        return Ok(out);
    }
    for (index, name) in segment_names(file, config)?.into_iter().enumerate() {
        if !used.contains(&name) {
            continue;
        }
        let index = i64::try_from(index).map_err(|e| StoreError::InvalidInput(e.to_string()))?;
        for id in os_store::ai::suggestions::segment_url_ids(file.conn(), index)? {
            out.entry(id).or_default().push(name.clone());
        }
    }
    Ok(out)
}

fn in_segment(segments: &BTreeMap<i64, Vec<String>>, url_id: i64, segment: &str) -> bool {
    segments
        .get(&url_id)
        .is_some_and(|s| s.iter().any(|n| n == segment))
}

/// K4-56 (b): Ein neuer Lauf bewertet `Skipped (segment)` gegen die Zuordnung bei seinem Start neu – liegt die URL
/// jetzt im Segment, wird der Eintrag offen (`Pending`) und gesendet; alle anderen `Skipped (…)` bleiben fertig.
fn reopen_segment_skips(
    conn: &Connection,
    questions: &[ActiveQuestion],
    pages: &[PageAiFields],
    segments: &BTreeMap<i64, Vec<String>>,
    write: bool,
) -> Result<Vec<AnswerRow>, StoreError> {
    let skipped = os_model::ai::AiStatus::SkippedSegment.to_string();
    let pending = os_model::ai::AiStatus::Pending.to_string();
    let mut rows = Vec::new();
    for q in questions {
        let Some(segment) = segment_of(q) else {
            continue;
        };
        let version = q.def.version.to_string();
        for page in pages {
            if !in_segment(segments, page.url_id, &segment) {
                continue;
            }
            let Some((hash, json)) = items::row_key(&q.def, page) else {
                continue;
            };
            let existing = answers::get(conn, page.url_id, &q.def.id, &version, &hash)?;
            if existing.is_some_and(|r| r.status == skipped) {
                rows.push(AnswerRow::status_only(
                    page.url_id,
                    &q.def.id,
                    &version,
                    &hash,
                    &json,
                    &pending,
                ));
            }
        }
    }
    if write && !rows.is_empty() {
        answers::upsert_all(conn, &rows)?;
    }
    Ok(rows)
}

/// Status eines Eintrags mit den noch nicht geschriebenen Zeilen `pending` (Voranschlag, M4-D02b-N1).
fn status_with(
    conn: &Connection,
    pending: &[AnswerRow],
    url_id: i64,
    id: &str,
    version: &str,
    params_hash: &str,
) -> Result<Option<String>, StoreError> {
    if let Some(r) = pending.iter().rev().find(|r| {
        r.url_id == url_id
            && r.question_id == id
            && r.question_version == version
            && r.params_hash == params_hash
    }) {
        return Ok(Some(r.status.clone()));
    }
    Ok(answers::get(conn, url_id, id, version, params_hash)?.map(|r| r.status))
}

fn is_open_status(status: &str) -> bool {
    matches!(
        status,
        "Pending" | "Pending (confirmation)" | "Pending (consent)"
    )
}

/// `Skipped (input unavailable)` (AI-032, Punkt 3) für Fragen mit Segment-Bereich: [`items::mark_unavailable`] prüft den
/// Geltungsbereich ohne Segment und lässt diese Fragen aus; hier gelten die Seiten im Segment, die die übrigen
/// Bedingungen erfüllen. Nur über offene bzw. fehlende Einträge.
fn mark_unavailable_in_segments(
    conn: &Connection,
    questions: &[ActiveQuestion],
    pages: &[PageAiFields],
    segments: &BTreeMap<i64, Vec<String>>,
    pending: &[AnswerRow],
    write: bool,
) -> Result<Vec<AnswerRow>, StoreError> {
    let status = os_model::ai::AiStatus::SkippedInputUnavailable.to_string();
    let mut rows = Vec::new();
    let mut used = Vec::new();
    for q in questions {
        let Some(segment) = segment_of(q) else {
            continue;
        };
        let scope = q.def.scope();
        let version = q.def.version.to_string();
        let before = rows.len();
        for page in pages {
            if !in_segment(segments, page.url_id, &segment)
                || !items::input_unavailable(&q.def, page)
            {
                continue;
            }
            let in_type = scope.content_types.contains(&page.content_class)
                && page
                    .status_code
                    .is_some_and(|c| scope.status_codes.contains(&c))
                && (!scope.indexable_only || page.indexable);
            if !in_type {
                continue;
            }
            let Some((hash, json)) = items::row_key(&q.def, page) else {
                continue;
            };
            let existing = status_with(conn, pending, page.url_id, &q.def.id, &version, &hash)?;
            let open = existing.as_deref().is_none_or(is_open_status);
            if open {
                rows.push(AnswerRow::status_only(
                    page.url_id,
                    &q.def.id,
                    &version,
                    &hash,
                    &json,
                    &status,
                ));
            }
        }
        if rows.len() > before {
            used.push(q);
        }
    }
    if write && !rows.is_empty() {
        for q in used {
            crate::decisions::library::record_used(conn, &q.def)?;
        }
        answers::upsert_all(conn, &rows)?;
    }
    Ok(rows)
}

/// `Skipped (input unavailable)` ohne Segment-Bereich wie [`items::mark_unavailable`], aber nur berechnet (Voranschlag,
/// M4-D02b-N1, Befund B5): Paare im Geltungsbereich ohne Eingabefeld, deren Eintrag offen ist bzw. fehlt.
fn unavailable_rows(
    conn: &Connection,
    questions: &[ActiveQuestion],
    pages: &[PageAiFields],
    pending: &[AnswerRow],
) -> Result<Vec<AnswerRow>, StoreError> {
    let status = os_model::ai::AiStatus::SkippedInputUnavailable.to_string();
    let mut rows = Vec::new();
    for q in questions {
        let version = q.def.version.to_string();
        for page in pages {
            if !items::input_unavailable(&q.def, page)
                || !items::in_scope(&q.def, &items::run_item(page))
            {
                continue;
            }
            let Some((hash, json)) = items::row_key(&q.def, page) else {
                continue;
            };
            let existing = status_with(conn, pending, page.url_id, &q.def.id, &version, &hash)?;
            if existing.as_deref().is_some_and(|s| !is_open_status(s)) {
                continue;
            }
            rows.push(AnswerRow::status_only(
                page.url_id,
                &q.def.id,
                &version,
                &hash,
                &json,
                &status,
            ));
        }
    }
    Ok(rows)
}

/// Einträge des Laufs: Seiten der Grundmenge G mit den Segmenten beim Start.
fn items_with_segments(
    pages: &[PageAiFields],
    segments: &BTreeMap<i64, Vec<String>>,
) -> Vec<RunItem> {
    pages
        .iter()
        .map(|p| {
            let mut item = items::run_item(p);
            if let Some(s) = segments.get(&p.url_id) {
                item.segments = s.clone();
            }
            item
        })
        .collect()
}

/// Segmentzuordnung beim Start: URL-Kennung → Namen der verwendeten Segmente.
type Segments = BTreeMap<i64, Vec<String>>;

/// Vorbereitung der Segmente beim Start eines Laufs (siehe Moduldokumentation, Schritt 4): hält Fragen der Ausnahme
/// zurück, liest die Zuordnung, öffnet bei einem neuen Lauf `Skipped (segment)` im Segment wieder und schreibt
/// `Skipped (input unavailable)` im Segment.
/// `write = false` (Voranschlag, M4-D02b-N1): nichts schreiben, die Zeilen, die der Lauf schriebe, als vierter Wert.
fn prepare_segments(
    file: &CrawlFile,
    job: &DecisionsJob,
    questions: &mut Vec<ActiveQuestion>,
    write: bool,
) -> Result<(Segments, Vec<RunNotice>, usize, Vec<AnswerRow>), StoreError> {
    let notices = hold_pending(file, &job.config, questions)?;
    let segments = load_segments(file, &job.config, questions)?;
    let mut rows = Vec::new();
    // „Jeder neue KI-Lauf“: nicht beim Fortsetzen derselben Laufzeile und nicht für „Fehlgeschlagene erneut anfragen“,
    // „Budget erhöhen und fortsetzen“ und „Refusals erneut versuchen“ (diese Auswahlen senden keine offenen Einträge;
    // M4-D02b).
    if job.confirmation != JobConfirmation::Resume && job.selection.sends_open() {
        rows = reopen_segment_skips(file.conn(), questions, &job.pages, &segments, write)?;
    }
    let unavailable =
        mark_unavailable_in_segments(file.conn(), questions, &job.pages, &segments, &rows, write)?;
    let count = unavailable.len();
    rows.extend(unavailable);
    Ok((segments, notices, count, rows))
}

/// Kostenbestätigung eines Laufs (AI-012, AI-020 Nachtrag 27.11.2026).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobConfirmation {
    /// Neuer Lauf, „Starten“ im Kostenvoranschlag geklickt (bzw. keine Bestätigung nötig laut Dialog).
    Confirmed,
    /// Neuer Lauf ohne Bestätigung: über der Schwelle warten die Einträge mit `Pending (confirmation)`.
    Unconfirmed,
    /// Wie [`Self::Unconfirmed`] als Teil eines Crawls: Die Schwelle gilt für dessen Summe ([`Confirmation::AskAboveInCrawl`]).
    UnconfirmedInCrawl { earlier: MicroUsd },
    /// Fortsetzen: dieselbe Laufzeile, deren Bestätigung fortgilt; kein neuer Voranschlag.
    Resume,
}

/// Auftrag eines KI-Laufs.
#[derive(Debug, Clone)]
pub struct DecisionsJob {
    pub crawl_path: PathBuf,
    /// Konfiguration des Crawls (aktive Fragen, `ai.budget`, `ai.tasks`).
    pub config: CrawlConfig,
    /// Fragen-IDs; leer = alle aktiven.
    pub questions: Vec<String>,
    /// Seiten-URLs der Grundmenge G mit ihren Eingabefeldern (Engine: `os_engine::ai_input::load_pages`).
    pub pages: Vec<PageAiFields>,
    pub confirmation: JobConfirmation,
    pub selection: Selection,
}

/// Ergebnis eines KI-Laufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobOutcome {
    pub run_id: i64,
    pub end: RunEnd,
    /// Gesendete Requests mit Protokollzeile (ohne Cache-Treffer).
    pub requests: u64,
    pub estimate: Option<RunEstimate>,
    /// Statuszählung je Frage (Kennung → Status → Zahl).
    pub statuses: BTreeMap<String, BTreeMap<String, u64>>,
    /// Einträge mit `Skipped (input unavailable)` aus diesem Lauf.
    pub unavailable: usize,
    pub commit_errors: Vec<String>,
    /// Aktive Fragen ohne Einträge in diesem Lauf: Bildfragen (C16 (b)), Fragen mit Segment-Bereich der Ausnahme
    /// „Analyse nicht abgeschlossen“ (N01 E19) und sonst nicht ausführbare Fragen; dazu nicht verwendete Profileinträge
    /// mit der `id` einer Systemfrage (K4-63).
    pub notices: Vec<RunNotice>,
    /// Bildabrufe des Laufs (AI-026).
    pub images: ImageStats,
}

/// Ablehnung bzw. Fehler eines KI-Laufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    /// Unterbrochener Crawl: [`INTERRUPTED_DE`] bzw. [`INTERRUPTED_EN`].
    Interrupted,
    /// Ein anderer Prozess führt den Crawl (AGENT-020: „gestartet von <kind> (PID <n>) – Steuerung nur dort“).
    Occupied { kind: String, pid: String },
    /// Keine aktiven Fragen bzw. ungültige Fragen.
    NoQuestions(Vec<String>),
    /// Sonstiger Fehler der Crawl-Datei.
    Store(String),
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Interrupted => f.write_str(INTERRUPTED_DE),
            Self::Occupied { kind, pid } => {
                write!(f, "gestartet von {kind} (PID {pid}) – Steuerung nur dort")
            }
            Self::NoQuestions(e) if e.is_empty() => f.write_str("keine aktiven Fragen"),
            Self::NoQuestions(e) => write!(f, "keine ausführbaren Fragen: {}", e.join("; ")),
            Self::Store(e) => f.write_str(e),
        }
    }
}

impl From<StoreError> for JobError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Interrupted => Self::Interrupted,
            StoreError::Occupied { kind, pid } => Self::Occupied { kind, pid },
            other => Self::Store(other.to_string()),
        }
    }
}

/// Besitz eines KI-Laufs als `OwnerLease` des Decision-Laufs (Anbindung M4-K11 an M4-D01): `finish` in jedem Ende-Pfad
/// von `DecisionRun::run`, nie beim Verwerfen (= Absturz).
impl OwnerLease for RunOwner {
    fn finish(self: Box<Self>) -> Result<(), StoreError> {
        RunOwner::finish(*self)
    }
}

/// `DecisionRun::owner` für einen bereits übernommenen Besitz.
pub fn owner_of<'a>(owner: RunOwner) -> OwnerStart<'a> {
    Box::new(move || Ok(Box::new(owner) as Box<dyn OwnerLease>))
}

/// `DecisionRun::owner`, der den Besitz erst beim Start des Laufs übernimmt (`RunOwner::start`, synchron; aufgerufen
/// auf dem eigenen Thread des Laufs, nie auf einem Arbeitsthread der App).
pub fn owner_start<'a>(
    path: PathBuf,
    kind: &'static str,
    clock: std::sync::Arc<dyn os_model::Clock>,
) -> OwnerStart<'a> {
    Box::new(move || {
        RunOwner::start(&path, kind, clock).map(|o| Box::new(o) as Box<dyn OwnerLease>)
    })
}

/// Werkzeuge eines Laufs (je Lauf neu).
pub(crate) struct Tools {
    pub adapters: AdapterSet,
    /// Geteilt mit dem Register der Laufsteuerung (Pausen für die Anzeige, M4-D02b).
    pub limiter: Arc<Limiter>,
    pub redactor: Redactor,
}

impl Tools {
    pub fn new(env: &RunEnv) -> Self {
        Self {
            adapters: env.adapters(),
            limiter: Arc::new(env.limiter()),
            redactor: env.redactor(),
        }
    }
}

/// Cache-Optionen eines Laufs: „Refusals erneut versuchen“ umgeht den Cache nur für Refusals (08 AI-015), in Lauf und
/// Voranschlag gleich (M4-D02b).
pub(crate) fn cache_options(selection: Selection) -> crate::cache::CacheOptions {
    crate::cache::CacheOptions {
        retry_refusals: selection == Selection::Refusals,
        ..crate::cache::CacheOptions::default()
    }
}

/// Ein Decision-Lauf über `items` (gemeinsam für App, CLI, MCP und die Warteschlange während des Crawls).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_chunk(
    env: &RunEnv,
    tools: &Tools,
    conn: &Connection,
    ledger: &dyn BudgetLedger,
    run_id: i64,
    questions: &[ActiveQuestion],
    items: &[RunItem],
    selection: Selection,
    confirmation: Confirmation,
    control: RunControl,
    owner: Option<OwnerStart<'_>>,
    keep_latches: bool,
    images: Option<ImageRun>,
) -> Result<RunReport, StoreError> {
    let cache = cache_options(selection);
    run_chunk_with_cache(
        env,
        tools,
        conn,
        ledger,
        run_id,
        questions,
        items,
        selection,
        cache,
        confirmation,
        control,
        owner,
        keep_latches,
        images,
    )
    .await
}

/// Wie [`run_chunk`] mit eigenen Cache-Optionen (Redirect-Mapping: „Refusals erneut versuchen“ ohne gespeicherte Antworten).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_chunk_with_cache(
    env: &RunEnv,
    tools: &Tools,
    conn: &Connection,
    ledger: &dyn BudgetLedger,
    run_id: i64,
    questions: &[ActiveQuestion],
    items: &[RunItem],
    selection: Selection,
    cache: crate::cache::CacheOptions,
    confirmation: Confirmation,
    control: RunControl,
    owner: Option<OwnerStart<'_>>,
    keep_latches: bool,
    images: Option<ImageRun>,
) -> Result<RunReport, StoreError> {
    let now = || env.clock.now();
    let run = DecisionRun {
        conn,
        run_id,
        questions,
        items,
        routing: env.routing(),
        adapters: tools.adapters.view(),
        limiter: &tools.limiter,
        ledger,
        consent: &env.consent,
        switch: env.switch,
        redactor: &tools.redactor,
        prices: &*env.prices,
        control,
        options: RunOptions {
            concurrency: env.concurrency.max(1),
            cache,
            selection,
            confirmation,
            keep_latches,
            images,
            local_language: env.language_check,
            ..RunOptions::default()
        },
        now: &now,
        owner,
        before_commit: None,
    };
    run.run().await
}

/// Laufzeile zum Fortsetzen: die jüngste nicht beendete Zeile (K4-27).
pub fn open_run(conn: &Connection) -> Result<Option<i64>, StoreError> {
    Ok(conn.query_row(
        "SELECT MAX(id) FROM ai_runs WHERE ended_at IS NULL",
        [],
        |r| r.get::<_, Option<i64>>(0),
    )?)
}

/// Neue Laufzeile mit Konfigurations-Snapshot und Budgetstand.
pub fn begin_run(
    conn: &Connection,
    env: &RunEnv,
    config: &CrawlConfig,
    ledger: &dyn BudgetLedger,
) -> Result<i64, StoreError> {
    let snapshot = serde_json::json!({
        "active_questions": config.ai.active_questions,
        "auto_run": config.ai.auto_run.get(),
        "owner_kind": env.owner_kind,
    });
    let budget = ledger
        .snapshot()
        .ok()
        .and_then(|s| s.remaining)
        .map(|m| m.0);
    answers::begin_run(
        conn,
        &env.clock.now().to_db(),
        budget,
        &snapshot.to_string(),
    )
}

/// Ledger der Datei: Grenzen aus der Datei bzw. – ohne gespeicherte Grenzen – aus `ai.budget`, das dabei gespeichert
/// wird (U01, „Benötigte Änderungen“ 4).
pub fn shared_ledger(
    path: &std::path::Path,
    conn: &Connection,
    fallback: &BudgetLimits,
) -> Result<super::control::LedgerGuard, StoreError> {
    if os_store::ai::budget::load_limits(conn)?.is_none() {
        os_store::ai::budget::save_limits(conn, fallback)?;
    }
    super::controls().ledger(path, || {
        os_store::ai::budget::open_ledger(conn, fallback.clone(), &[])
    })
}

/// Bestätigung eines Laufs aus der Laufzeile bzw. dem Auftrag.
pub fn confirmation_for(
    conn: &Connection,
    env: &RunEnv,
    run_id: i64,
    job: JobConfirmation,
) -> Result<Confirmation, StoreError> {
    match job {
        JobConfirmation::Confirmed => {
            answers::set_confirmed_at(conn, run_id, &env.clock.now().to_db())?;
            Ok(Confirmation::Granted)
        }
        JobConfirmation::Unconfirmed => Ok(Confirmation::AskAbove(env.threshold)),
        JobConfirmation::UnconfirmedInCrawl { earlier } => Ok(Confirmation::AskAboveInCrawl {
            threshold: env.threshold,
            earlier,
        }),
        JobConfirmation::Resume => Ok(match answers::confirmed_at(conn, run_id)? {
            Some(_) => Confirmation::Granted,
            None => Confirmation::AskAbove(env.threshold),
        }),
    }
}

/// Statuszählung je Frage.
pub fn status_counts(
    conn: &Connection,
    questions: &[ActiveQuestion],
) -> Result<BTreeMap<String, BTreeMap<String, u64>>, StoreError> {
    let mut out = BTreeMap::new();
    for q in questions {
        out.insert(
            q.def.id.clone(),
            answers::status_counts(conn, &q.def.id, &q.def.version.to_string())?,
        );
    }
    Ok(out)
}

/// Führt einen KI-Lauf aus (siehe Moduldokumentation). Braucht eine tokio-Laufzeit (Heartbeat des Besitzes); die
/// Zukunft ist nicht `Send` (SQLite-Verbindung) – App, CLI und MCP rufen [`run_decisions_blocking`].
///
/// Ohne Bilder: Bildfragen laufen nicht und werden gemeldet. Mit Bildern: [`run_decisions_with`].
pub async fn run_decisions(env: &RunEnv, job: DecisionsJob) -> Result<JobOutcome, JobError> {
    run_decisions_with(env, job, None).await
}

/// Wie [`run_decisions`] mit den Bildern der Crawl-Datei und ihrem Lader (AI-026).
pub async fn run_decisions_with(
    env: &RunEnv,
    job: DecisionsJob,
    images: Option<RunImages>,
) -> Result<JobOutcome, JobError> {
    let resolved = items::resolve_active_questions(&job.config, &job.questions);
    let mut questions = resolved.questions;
    let held_images = hold_images(&mut questions, images.as_ref());
    if questions.is_empty() {
        return Err(no_questions(resolved.errors, &held_images));
    }
    let mut notices: Vec<RunNotice> = resolved
        .errors
        .iter()
        .map(|e| RunNotice::from_error(e))
        .chain(held_images)
        .collect();
    // Nicht verwendete Profileinträge mit der `id` einer Systemfrage (08 AI-031, Nachtrag 29.11.2026, K4-63).
    notices.extend(
        resolved
            .shadowed
            .into_iter()
            .map(|question| RunNotice::ProfileEntryShadowed { question }),
    );
    // (1) Besitz vor jedem Schreibzugriff: unterbrochen bzw. fremd geführt → ablehnen, Datei unverändert.
    let owner = RunOwner::start(&job.crawl_path, env.owner_kind, env.clock.clone())?;
    let prepared = (|| -> Result<_, StoreError> {
        let file = CrawlFile::open(&job.crawl_path, OpenMode::ReadWrite)?;
        Ok(file)
    })();
    let file = match prepared {
        Ok(f) => f,
        Err(e) => {
            let _ = owner.finish();
            return Err(e.into());
        }
    };
    let conn = file.conn();
    let control = RunControl::new();
    let _registered = super::controls().register(&job.crawl_path, control.clone());
    // Ein sendender Decision-Lauf je Datei (siehe `queue::file_lock`).
    let lock = super::queue::file_lock(&job.crawl_path);
    let _turn = lock.lock().await;
    let started = async {
        let ledger = shared_ledger(&job.crawl_path, conn, &job.config.ai.budget)?;
        let run_id = match job.confirmation {
            JobConfirmation::Resume => match open_run(conn)? {
                Some(id) => id,
                None => begin_run(conn, env, &job.config, &*ledger)?,
            },
            _ => begin_run(conn, env, &job.config, &*ledger)?,
        };
        let confirmation = confirmation_for(conn, env, run_id, job.confirmation)?;
        let (segments, held, in_segments, _) = prepare_segments(&file, &job, &mut questions, true)?;
        let stored: Vec<ActiveQuestion> = questions
            .iter()
            .filter(|q| items::language_is_stored(&q.def, &job.config))
            .cloned()
            .collect();
        items::forget_superseded(conn, &stored, &job.pages)?;
        let unavailable = items::mark_unavailable(conn, &questions, &job.pages)? + in_segments;
        Ok::<_, StoreError>((ledger, run_id, confirmation, unavailable, segments, held))
    }
    .await;
    let (ledger, run_id, confirmation, unavailable, segments, held) = match started {
        Ok(v) => v,
        Err(e) => {
            let _ = owner.finish();
            return Err(e.into());
        }
    };
    notices.extend(held);
    for n in &notices {
        match n {
            // Die Frage läuft als Systemfrage; nur ihr Profileintrag ist ungenutzt (K4-63).
            RunNotice::ProfileEntryShadowed { .. } => super::note(n.diagnostic_de()),
            _ => super::note(format!("KI-Lauf ohne Einträge für {}", n.diagnostic_de())),
        }
    }
    let mut run_items = items_with_segments(&job.pages, &segments);
    let image_questions = questions.iter().any(|q| q.def.subject == Subject::Image);
    if let Some(images) = images.as_ref().filter(|_| image_questions) {
        run_items.extend(images::run_items(images, &segments));
    }
    let tools = Tools::new(env);
    let _limiter = super::controls().register_limiter(&job.crawl_path, tools.limiter.clone());
    let report = run_chunk(
        env,
        &tools,
        conn,
        &*ledger,
        run_id,
        &questions,
        &run_items,
        job.selection,
        confirmation,
        control,
        Some(owner_of(owner)),
        false,
        images.as_ref().map(|i| images::image_run(i, true)),
    )
    .await?;
    match report.end {
        RunEnd::Completed | RunEnd::Stopped => {
            answers::finish_run(conn, run_id, &env.clock.now().to_db())?;
        }
        RunEnd::SaveFailed => {
            // Die Datei nimmt vermutlich auch diese Zeile nicht an; die Meldung zählt.
            let _ = answers::finish_run(conn, run_id, &env.clock.now().to_db());
            notices.push(RunNotice::SaveFailed);
        }
        _ => {}
    }
    if report.images != ImageStats::default() {
        notices.push(RunNotice::ImagesLoaded {
            stats: report.images,
        });
    }
    // K4-54 (a): Kontoablehnung je Anbieter als Meldung (nennt den Anbieter, nicht den Schlüssel).
    for (provider, rejection) in tools.adapters.rejections() {
        let notice = RunNotice::ProviderRejected {
            provider,
            http_status: rejection.http_status,
        };
        super::note(notice.diagnostic_de());
        notices.push(notice);
    }
    Ok(JobOutcome {
        run_id,
        end: report.end,
        requests: report.requests_logged,
        estimate: report.estimate,
        statuses: status_counts(conn, &questions)?,
        unavailable,
        commit_errors: report.commit_errors,
        notices,
        images: report.images,
    })
}

/// Wie [`run_decisions`] auf einem eigenen Thread mit eigener (einfädiger) tokio-Laufzeit; blockiert bis zum Ende.
/// Aufruf aus `spawn_blocking` bzw. einem Thread außerhalb der Arbeitsthreads.
pub fn run_decisions_blocking(env: RunEnv, job: DecisionsJob) -> Result<JobOutcome, JobError> {
    run_decisions_blocking_with(env, job, None)
}

/// [`run_decisions_with`] wie [`run_decisions_blocking`].
pub fn run_decisions_blocking_with(
    env: RunEnv,
    job: DecisionsJob,
    images: Option<RunImages>,
) -> Result<JobOutcome, JobError> {
    std::thread::Builder::new()
        .name("os-ai-run".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| JobError::Store(e.to_string()))?;
            rt.block_on(run_decisions_with(&env, job, images))
        })
        .map_err(|e| JobError::Store(e.to_string()))?
        .join()
        .map_err(|_| JobError::Store("KI-Lauf abgestürzt".into()))?
}

/// Kostenvoranschlag eines neuen Laufs (AI-012) über dieselben Einträge, ohne Request und ohne Besitz. Schreibt nichts
/// in die Crawl-Datei (M4-D02b-N1, B1): Statuszeilen, die der Lauf vor dem Senden setzt, gelten nur im Voranschlag
/// ([`crate::decisions::exec::with_status_overlay`]); bei einem fremd geführten bzw. unterbrochenen Crawl lehnt er wie ein
/// Lauf ab.
pub fn estimate_decisions(env: &RunEnv, job: &DecisionsJob) -> Result<RunEstimate, JobError> {
    estimate_decisions_with(env, job, None)
}

/// Wie [`estimate_decisions`] mit den Bildern der Crawl-Datei; lädt kein Bild (AI-012, Nachtrag 22.12.2026).
pub fn estimate_decisions_with(
    env: &RunEnv,
    job: &DecisionsJob,
    images: Option<&RunImages>,
) -> Result<RunEstimate, JobError> {
    let (mut questions, errors) = items::active_questions(&job.config, &job.questions);
    let held = hold_images(&mut questions, images);
    if questions.is_empty() {
        return Err(no_questions(errors, &held));
    }
    let probe = CrawlFile::open(&job.crawl_path, OpenMode::ReadOnly)?;
    let occupancy = probe.occupancy(&*env.clock)?;
    if occupancy.foreign_led(std::process::id()) {
        return Err(JobError::Occupied {
            kind: occupancy.owner_kind.clone().unwrap_or_default(),
            pid: occupancy.owner_pid.clone().unwrap_or_default(),
        });
    }
    if probe.effective_state(&*env.clock)? == os_model::CrawlState::Incomplete {
        return Err(JobError::Interrupted);
    }
    // Nur lesend (M4-D02b-N1, B1): der Voranschlag schreibt nichts.
    let file = probe;
    let conn = file.conn();
    let ledger = os_store::ai::budget::open_ledger(conn, job.config.ai.budget.clone(), &[])?;
    // Dieselben Einträge wie der Lauf: Segmente beim Start, Ausnahme und Neubewertung (N01 E19, K4-56 (b)).
    let (segments, _, _, mut overlay) = prepare_segments(&file, job, &mut questions, false)?;
    // Wie der Lauf vor dem Senden (`items::mark_unavailable`), aber ohne zu schreiben (M4-D02b-N1, B5): `Skipped (input
    // unavailable)` steht vor der Planung fest, sonst bekäme der Eintrag dort einen anderen Status (z. B. `Skipped (empty
    // input)` bei einem Pflichtfeld, AI-032 Nachtrag K4-73), den der Lauf nicht vergibt.
    let unavailable = unavailable_rows(conn, &questions, &job.pages, &overlay)?;
    overlay.extend(unavailable);
    let mut run_items = items_with_segments(&job.pages, &segments);
    if let Some(images) = images {
        run_items.extend(images::run_items(images, &segments));
    }
    let tools = Tools::new(env);
    let now = || env.clock.now();
    let run = DecisionRun {
        conn,
        run_id: 0,
        questions: &questions,
        items: &run_items,
        routing: env.routing(),
        adapters: tools.adapters.view(),
        limiter: &tools.limiter,
        ledger: &ledger,
        consent: &env.consent,
        switch: env.switch,
        redactor: &tools.redactor,
        prices: &*env.prices,
        control: RunControl::new(),
        options: RunOptions {
            cache: cache_options(job.selection),
            selection: job.selection,
            confirmation: Confirmation::AskAbove(MicroUsd(u64::MAX)),
            images: images.map(|i| images::image_run(i, false)),
            local_language: env.language_check,
            ..RunOptions::default()
        },
        now: &now,
        owner: None,
        before_commit: None,
    };
    let overlay = overlay
        .into_iter()
        .map(|r| {
            (
                (r.url_id, r.question_id, r.question_version, r.params_hash),
                r.status,
            )
        })
        .collect();
    Ok(crate::decisions::exec::with_status_overlay(
        overlay,
        || run.estimate(),
    )?)
}
