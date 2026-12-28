//! Von den Eingabefeldern einer Seite ([`PageAiFields`], gelesen bzw. geparst von der Engine) zu den Einträgen eines
//! Decision-Laufs ([`RunItem`]); aktive Fragen aus dem Profil; `Skipped (input unavailable)` nach 08 AI-032, Nachtrag
//! „Quelle der Eingabefelder“ (Punkt 3, K4-26), für `structured_data_types` nach Nachtrag 01.12.2026 (K4-73).
use std::collections::BTreeMap;

use os_model::ai::hook::{PageAiFields, IMAGE_CONTEXT_MAX_CHARS};
use os_model::ai::AiStatus;
use os_model::CrawlConfig;
use os_store::ai::answers::{self, AnswerRow};
use os_store::ai::cache::Connection;
use os_store::StoreError;

use crate::decisions::exec::{ActiveQuestion, RunItem};
use crate::decisions::format::{self, QuestionDef, Subject};
use crate::decisions::input::SubjectData;
use crate::decisions::library;
use crate::decisions::routing::RoutingSetting;
use crate::policy::InputField;

/// Hinweis zu einer Bildfrage (`subject = image`), deutsch: Der Aufrufer des Laufs kann keine Bilder laden (kein
/// `RunImages`); die Frage erhält in diesem Lauf keine Einträge. Text aus 08 AI-030, Nachtrag 28.11.2026.
pub const IMAGE_QUESTIONS_UNSUPPORTED_DE: &str =
    "Bildfragen werden in dieser Version nicht unterstützt";
/// Derselbe Hinweis, englisch.
pub const IMAGE_QUESTIONS_UNSUPPORTED_EN: &str =
    "Image questions are not supported in this version";

/// Hinweis zu Bildfragen während des Crawls, deutsch (08 AI-026, „Wann“): Erst danach sind alle Einbindungen bekannt.
pub const IMAGE_AFTER_CRAWL_DE: &str =
    "Bildfragen laufen erst nach dem Crawl (KI-Analyse starten).";
/// Derselbe Hinweis, englisch.
pub const IMAGE_AFTER_CRAWL_EN: &str = "Image questions run after the crawl (Start AI analysis).";

/// Hinweis zu einem Profileintrag (`ai.questions`) mit der `id` einer Systemfrage, deutsch (08 AI-031, Nachtrag
/// 29.11.2026, K4-63): Der Eintrag wird nicht verwendet, es gilt die mitgelieferte Systemfrage. Wortlaut: Auslegung
/// des Bauers (Bericht d01b), die Spec nennt keinen Text.
pub const PROFILE_ENTRY_SHADOWED_DE: &str =
    "Profileintrag mit der Kennung einer Systemfrage wird nicht verwendet; es gilt die Systemfrage";
/// Derselbe Hinweis, englisch.
pub const PROFILE_ENTRY_SHADOWED_EN: &str =
    "Profile entry with the id of a system question is not used; the system question applies";

/// Ergebnis der Auflösung aktiver Fragen ([`resolve_active_questions`]).
#[derive(Debug, Clone, Default)]
pub struct ActiveQuestions {
    /// Aktive Fragen in Reihenfolge von `ai.active_questions`.
    pub questions: Vec<ActiveQuestion>,
    /// Nicht auflösbare bzw. ungültige Fragen (`<id>: <Meldung>`).
    pub errors: Vec<String>,
    /// Kennungen aktiver Systemfragen, deren Profileintrag in `ai.questions` nicht verwendet wird (08 AI-031, Nachtrag
    /// 29.11.2026, K4-63); die Frage selbst läuft (als Systemfrage, in [`ActiveQuestions::questions`]).
    pub shadowed: Vec<String>,
}

/// Aktive Fragen in Reihenfolge von `ai.active_questions` (nur bei `ai.enabled`), eingeschränkt auf `only` (leer =
/// alle), mit typisierten Hinweisen.
///
/// Jede `id` wird zuerst gegen die eingebettete Systembibliothek aufgelöst (`library::bundled()`), dann gegen die
/// Fragen des Profils (`ai.questions`; 08 AI-031, Nachtrag 29.11.2026, K4-63). Bei gleicher `id` gewinnt die
/// Systemfrage: Ein Profileintrag mit der `id` einer aktiven Systemfrage wird nicht verwendet; seine Kennung steht in
/// [`ActiveQuestions::shadowed`], der Lauf meldet ihn in `notices` (08 AI-020, Nachtrag 28.11.2026 (d)).
///
/// Bildfragen (`subject = image`) sind seit 1.2 aktiv wie Seitenfragen (08 AI-030, Nachtrag 22.12.2026). Während des
/// Crawls und in einem Lauf ohne Bilder ([`super::images`]) hält der Laufrahmen sie zurück und meldet sie.
pub fn resolve_active_questions(cfg: &CrawlConfig, only: &[String]) -> ActiveQuestions {
    let mut out = ActiveQuestions::default();
    if !cfg.ai.enabled {
        return out;
    }
    let system = match library::bundled() {
        Ok(system) => system,
        Err(e) => {
            out.errors.push(format!("Systembibliothek: {e}"));
            Vec::new()
        }
    };
    for id in &cfg.ai.active_questions {
        if !only.is_empty() && !only.contains(id) {
            continue;
        }
        let profile_entry = cfg
            .ai
            .questions
            .iter()
            .find(|q| q.get("id").and_then(serde_json::Value::as_str) == Some(id.as_str()));
        let parsed = match system.iter().find(|q| q.id == *id) {
            Some(def) => {
                if profile_entry.is_some() {
                    out.shadowed.push(id.clone());
                }
                Ok(def.clone())
            }
            None => {
                let Some(json) = profile_entry else {
                    out.errors.push(format!("{id}: Frage nicht im Profil"));
                    continue;
                };
                format::parse(&json.to_string())
            }
        };
        match parsed {
            // Ausführung je Frage aus dem Profil (AI-035, `ai.routing.<id>`); ohne Eintrag „automatisch“.
            Ok(def) => match RoutingSetting::from_profile(cfg.ai.routing.get(id)) {
                Ok(routing) => out.questions.push(ActiveQuestion { def, routing }),
                Err(e) => out.errors.push(format!("{id}: {e}")),
            },
            Err(e) => out.errors.push(format!(
                "{id}: {}",
                e.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            )),
        }
    }
    out
}

/// Wie [`resolve_active_questions`], als Paar (aktive Fragen, Meldungen `<id>: <Meldung>`) für Aufrufer ohne
/// typisierte Hinweise: Die zweite Liste enthält [`ActiveQuestions::errors`] und je nicht verwendetem Profileintrag
/// `<id>: `[`PROFILE_ENTRY_SHADOWED_DE`].
pub fn active_questions(cfg: &CrawlConfig, only: &[String]) -> (Vec<ActiveQuestion>, Vec<String>) {
    let resolved = resolve_active_questions(cfg, only);
    let mut errors = resolved.errors;
    errors.extend(
        resolved
            .shadowed
            .iter()
            .map(|id| format!("{id}: {PROFILE_ENTRY_SHADOWED_DE}")),
    );
    (resolved.questions, errors)
}

fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((byte, _)) => text[..byte].to_string(),
        None => text.to_string(),
    }
}

/// Eintrag eines Decision-Laufs für eine Seiten-URL (Bilder: [`super::images`]).
pub fn run_item(page: &PageAiFields) -> RunItem {
    // Bildkontext einer Seitenfrage gibt es nicht (AI-030: `image_context` nur für Bildfragen); die Kontexte stehen in
    // den gespeicherten Eingaben für spätere Bildfragen bereit.
    let image_context = page
        .images
        .iter()
        .filter_map(|i| i.context.as_deref())
        .find(|c| !c.is_empty())
        .map(|c| truncate(c, IMAGE_CONTEXT_MAX_CHARS));
    RunItem {
        url_id: page.url_id,
        is_image: false,
        content_class: page.content_class.clone(),
        status_code: page.status_code,
        indexable: page.indexable,
        segments: Vec::new(),
        data: SubjectData {
            url: page.url.clone(),
            title: page.title.clone(),
            meta_description: page.meta_description.clone(),
            h1: page.h1.clone(),
            h2: page.h2.clone(),
            page_text: page.page_text.clone(),
            word_count: page.word_count,
            html_lang: page.html_lang.clone(),
            hreflang_self: page.hreflang_self.clone(),
            structured_data_types: page.structured_data_types.clone().unwrap_or_default(),
            image: None,
            alt: None,
            image_context,
        },
        params: BTreeMap::new(),
    }
}

/// Fehlt der Frage für diese Seite ein Eingabefeld, das weder gespeichert noch ableitbar ist (AI-032, Punkt 3)?
/// Titel, Meta Description, H1, URL, Status, Wortzahl und `hreflang_self` stehen immer in den Spalten der Crawl-Datei.
///
/// Einzige Stelle dieser Entscheidung: Lauf nach dem Crawl ([`mark_unavailable`] in `job`), Warteschlange während des
/// Crawls (`queue`) und Kostenvoranschlag (`job::estimate_decisions`) rufen sie gleich auf (AI-012).
pub fn input_unavailable(question: &QuestionDef, page: &PageAiFields) -> bool {
    question.inputs.iter().any(|i| match i.field {
        InputField::PageText | InputField::H2 | InputField::HtmlLang | InputField::ImageContext => {
            !page.has_page_inputs()
        }
        InputField::StructuredDataTypes => structured_data_types_unavailable(question, page),
        // Bildbytes speichert die Crawl-Datei nicht; ein KI-Lauf ruft keine Seiten bzw. Bilder neu ab (INTEG-008).
        InputField::Image => question.subject == Subject::Page,
        _ => false,
    }) || question.params.iter().any(|p| {
        InputField::from_id(&p.source) == Some(InputField::HtmlLang) && !page.has_page_inputs()
    })
}

/// `params_hash` und `params_json` des Eintrags (Seite, Frage); `None` bei Vorlagen, die der Aufrufer selbst füllt.
pub(crate) fn row_key(question: &QuestionDef, page: &PageAiFields) -> Option<(String, String)> {
    crate::decisions::params::row_key(question, page.html_lang.as_deref(), &page.hreflang_self)
}

/// `structured_data_types` nach 08 AI-032, Nachtrag 01.12.2026 (K4-73, Variante (b)): Die Erhebung ist eine
/// Opt-in-Einstellung des Crawls (Extraktion strukturierter Daten). War sie aus, wird das Feld weggelassen wie ein leeres
/// Feld – die Frage läuft mit ihren übrigen Feldern (sind alle leer: `Skipped (empty input)`, INTEG-173). Als Pflichtfeld
/// (`required`, K4-62) bleibt es bei `Skipped (input unavailable)`.
///
/// Woran „Erhebung war aus“ erkannt wird (engste Lesart, Bericht fix-k4-73): `None` bei einer Seite, deren Felder aus der
/// geparsten Seite, den gespeicherten KI-Eingaben oder dem gespeicherten HTML stammen – dort setzt die Engine das Feld
/// genau dann, wenn die Extraktion an war (leere Liste = extrahiert, nichts gefunden; K4-26). Bei einer Seite ohne
/// gespeicherte bzw. ableitbare Eingaben ([`os_model::ai::hook::InputSource::Unavailable`]) ist das nicht erkennbar; dort
/// gilt unverändert Punkt (3) des Nachtrags K4-24.
fn structured_data_types_unavailable(question: &QuestionDef, page: &PageAiFields) -> bool {
    page.structured_data_types.is_none()
        && (question.is_required(InputField::StructuredDataTypes) || !page.has_page_inputs())
}

/// Liegt die Seite im Geltungsbereich der Frage (08 Konventionen, `scope`, ohne Segment)?
pub fn in_scope(question: &QuestionDef, item: &RunItem) -> bool {
    if question.subject == Subject::Image {
        return false;
    }
    let scope = question.scope();
    scope.content_types.contains(&item.content_class)
        && item
            .status_code
            .is_some_and(|c| scope.status_codes.contains(&c))
        && (!scope.indexable_only || item.indexable)
        && scope.segment.is_none()
}

fn is_open(status: &str) -> bool {
    matches!(
        status,
        "Pending" | "Pending (confirmation)" | "Pending (consent)"
    )
}

/// Schreibt `Skipped (input unavailable)` für die Paare (Seite, Frage) im Geltungsbereich, denen ein Eingabefeld fehlt –
/// nur über offene bzw. fehlende Einträge, nie über fertige. Der Decision-Lauf wählt diese Einträge danach nicht mehr
/// (`Selection::Open`). Rückgabe: Zahl der Einträge.
pub fn mark_unavailable(
    conn: &Connection,
    questions: &[ActiveQuestion],
    pages: &[PageAiFields],
) -> Result<usize, StoreError> {
    let mut rows = Vec::new();
    let status = AiStatus::SkippedInputUnavailable.to_string();
    for q in questions {
        let version = q.def.version.to_string();
        for page in pages {
            if !input_unavailable(&q.def, page) || !in_scope(&q.def, &run_item(page)) {
                continue;
            }
            let Some((hash, json)) = row_key(&q.def, page) else {
                continue;
            };
            let existing = answers::get(conn, page.url_id, &q.def.id, &version, &hash)?;
            if existing.as_ref().is_some_and(|r| !is_open(&r.status)) {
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
    if !rows.is_empty() {
        for q in questions {
            crate::decisions::library::record_used(conn, &q.def)?;
        }
        answers::upsert_all(conn, &rows)?;
    }
    Ok(rows.len())
}

fn reads_hreflang(question: &QuestionDef) -> bool {
    question
        .params
        .iter()
        .any(|p| InputField::from_id(&p.source) == Some(InputField::HreflangSelf))
}

/// Lässt sich nach dem Crawl feststellen, dass eine Seite die Sprache dieser Frage nicht mehr deklariert? Nicht bei
/// hreflang-Fragen, wenn der Crawl hreflang-Angaben nicht speichert: Dann sagt ihr Fehlen nichts aus.
pub fn language_is_stored(question: &QuestionDef, config: &CrawlConfig) -> bool {
    config.spider.hreflang.store || !reads_hreflang(question)
}

/// Entfernt zu Beginn eines Laufs die Einträge zu einer früher deklarierten Sprache (08 AI-057, Nachtrag 27.12.2026): Es
/// gilt nur die Antwort zur aktuellen. Spalten und Export prüfen das selbst; der Lauf räumt auf, damit alte offene Einträge
/// nicht mitzählen und auch Seiten ohne gespeicherte KI-Eingaben (Sprache nur aus dem HTML ableitbar) stimmen. Vorlagen,
/// die der Aufrufer füllt, bleiben unberührt. Eine Seite ohne hreflang-Angabe hat keine mehr; speichert der Crawl sie nicht
/// (`spider.hreflang.store`), gehört die Frage deshalb nicht in `questions` ([`language_is_stored`]). Rückgabe: Zahl der
/// gelöschten Einträge.
pub fn forget_superseded(
    conn: &Connection,
    questions: &[ActiveQuestion],
    pages: &[PageAiFields],
) -> Result<usize, StoreError> {
    let mut deleted = 0;
    for q in questions.iter().filter(|q| q.def.is_template()) {
        // `<html lang>` ist nur mit den KI-Eingaben der Seite bekannt, hreflang steht in der Crawl-Datei.
        let hreflang = reads_hreflang(&q.def);
        let current: Vec<(i64, String)> = pages
            .iter()
            .filter(|p| hreflang || p.has_page_inputs())
            .filter_map(|p| Some((p.url_id, row_key(&q.def, p)?.0)))
            .collect();
        deleted += answers::delete_superseded(conn, &q.def.id, &current)?;
    }
    Ok(deleted)
}

/// Eine Zeile je Eintrag (08 AI-020, Nachtrag 28.11.2026 „Ein offener Eintrag ist eine Zeile“): Nach dem geordneten Ende
/// eines Crawl-Laufs hat jede gecrawlte Seite der Grundmenge G für jede aktive Frage ohne Segment-Bereich genau einen
/// Eintrag. Für die Paare ohne Zeile schreibt diese Funktion den Status, den ein Lauf vor dem Senden setzt:
/// `Skipped (scope)` außerhalb des Geltungsbereichs, `Skipped (input unavailable)` ohne Eingabe (siehe
/// [`mark_unavailable`]), sonst `Pending` (offen, ohne Request und ohne Reservierung). Vorhandene Zeilen bleiben
/// unverändert. Rückgabe: Zahl der neuen Zeilen.
///
/// Fragen mit Segment-Bereich (`scope.segment`) erhalten hier keine Zeile – auch kein `Skipped (segment)`: Während des
/// Crawls ist die Segmentzuordnung nicht endgültig; sie haben Einträge erst nach ihrem ersten KI-Lauf nach dem Crawl
/// (08 AI-020, Nachtrag 28.11.2026, N01 E19).
pub fn mark_open(
    conn: &Connection,
    questions: &[ActiveQuestion],
    pages: &[PageAiFields],
) -> Result<usize, StoreError> {
    let unavailable = mark_unavailable(conn, questions, pages)?;
    let mut rows = Vec::new();
    for q in questions
        .iter()
        .filter(|q| q.def.subject != Subject::Image && q.def.scope().segment.is_none())
    {
        let version = q.def.version.to_string();
        let scope = q.def.scope();
        for page in pages {
            let Some((hash, json)) = row_key(&q.def, page) else {
                continue;
            };
            if answers::get(conn, page.url_id, &q.def.id, &version, &hash)?.is_some() {
                continue;
            }
            let item = run_item(page);
            let in_type = scope.content_types.contains(&item.content_class)
                && item
                    .status_code
                    .is_some_and(|c| scope.status_codes.contains(&c))
                && (!scope.indexable_only || item.indexable);
            let status = if !in_type {
                AiStatus::SkippedScope
            } else {
                AiStatus::Pending
            };
            rows.push(AnswerRow::status_only(
                page.url_id,
                &q.def.id,
                &version,
                &hash,
                &json,
                &status.to_string(),
            ));
        }
    }
    if !rows.is_empty() {
        for q in questions {
            crate::decisions::library::record_used(conn, &q.def)?;
        }
        answers::upsert_all(conn, &rows)?;
    }
    Ok(unavailable + rows.len())
}
