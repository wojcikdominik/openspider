//! Fragen-Oberfläche in der Service-Schicht (M4-D06, 08 AI-030, AI-031): Bibliotheksdialog und Fragen-Editor.
//!
//! Systemfragen kommen aus der eingebetteten Bibliothek (`os_ai::decisions::library::bundled`, 08 AI-031, Nachtrag
//! 29.11.2026, K4-63), Benutzerfragen aus dem Konfigurationsprofil des Fensters (`ai.questions`, `ai.active_questions`;
//! `library::Origin::User`). Gelesen wird über `config.get`, geschrieben über `config.set` – dieselben Wege wie der
//! Konfigurationsdialog (geöffneter bzw. laufender Crawl, sonst Entwurf des Fensters, sonst Standardprofil).
//!
//! Alle Prüf- und Versionsregeln stehen im Kern und werden hier nur aufgerufen (`format::parse`, `Library::save_user`,
//! `edit_copy`, `remove_user`, `import`/`resolve`, `export`, `diff`, `format::validate_active`). Pflichtfelder liest und
//! schreibt dieses Modul nur in der Dateiform (`serde_json::to_value(QuestionDef)`, K4-86).
//!
//! Commands (alle nur mit Schalter „KI (Vorschau)“, sonst `err-ai-preview-off` wie die übrigen KI-Commands):
//! - `ai.questionsList` (void): System- und Benutzerfragen mit Herkunft, Version, aktiv ja/nein, Hinweisen.
//! - `ai.questionsSave` `{text, previousId?, dryRun?, routing?}`: Speichern aus dem Editor (Formular und JSON-Ansicht);
//!   `dryRun` = Live-Prüfung; `routing` = Ausführung der Frage (AI-035), steht im Profil unter `ai.routing.<id>` und nicht
//!   in der Fragendatei; ohne Angabe bleibt sie unverändert.
//! - `ai.questionsActivate` `{id, active}`: schreibt nur `ai.active_questions` (bei Systemfragen nur die `id`).
//! - `ai.questionsRouting` `{id, routing}`: Ausführung einer Frage (AI-035) ohne ihre Definition, auch für Systemfragen;
//!   schreibt nur `ai.routing.<id>`, „automatisch“ entfernt den Eintrag.
//! - `ai.questionsCopy` `{id}`: Kopie unter `<id>-copy` (bzw. `-copy-2` …).
//! - `ai.questionsEditCopy` `{id}`: „Bearbeiten“ einer Systemfrage → Benutzerkopie `<id>-custom`, „<Name> (custom)“.
//! - `ai.questionsDelete` `{id}`: Löschen einer eigenen Frage (Systemfragen sind schreibgeschützt).
//! - `ai.questionsImport` `{text | path, choice?}`: Import mit Rückfrage „Ersetzen / als Kopie speichern“.
//! - `ai.questionsExport` `{id, path?}`: Fragendatei als Text bzw. in eine Datei.
//! - `ai.questionsDiff` `{a: {id, version?}, b: {id, version?}}`: Versionsvergleich (`version` = Kopie in der Crawl-Datei).
use std::collections::{BTreeMap, BTreeSet};

use futures_util::future::BoxFuture;
use os_ai::decisions::format::{self, FieldError, QuestionDef, Version};
use os_ai::decisions::library::{self, Import, ImportChoice, Library, LibraryError, Origin};
use os_ai::decisions::routing::RoutingSetting;
use os_ai::run::job::RunNotice;
use os_model::config::{QuestionRouting, QuestionRoutingMode};
use os_model::CrawlConfig;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::commands::ai_preview;
use crate::dto::ai_questions::{
    DiffResult, ExportResult, FieldChangeDto, ImportResult, QuestionFieldError, QuestionNotice,
    QuestionRow, QuestionWarning, QuestionsView, RowState, SaveResult, VersionRef,
};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, to_json};
use crate::{App, CallCtx};

/// Weitere Commands dieses Moduls (`ai.questionsList` steht im KI-Katalog von M4-F02, Handler über [`handler`]).
pub const COMMANDS: &[(&str, &str, &str)] = &[
    ("ai.questionsSave", "JsonValue", "JsonValue"),
    ("ai.questionsActivate", "JsonValue", "JsonValue"),
    ("ai.questionsRouting", "JsonValue", "JsonValue"),
    ("ai.questionsCopy", "JsonValue", "JsonValue"),
    ("ai.questionsEditCopy", "JsonValue", "JsonValue"),
    ("ai.questionsDelete", "JsonValue", "JsonValue"),
    ("ai.questionsImport", "JsonValue", "JsonValue"),
    ("ai.questionsExport", "JsonValue", "JsonValue"),
    ("ai.questionsDiff", "JsonValue", "JsonValue"),
];

/// Lese-Ändere-Schreibe der Fragen-Commands nacheinander (zwei schnelle Bedienungen verlieren nichts).
#[derive(Default)]
struct QuestionsLock(tokio::sync::Mutex<()>);

fn preview_required(app: &App) -> Result<(), CmdError> {
    if ai_preview::switch(app).is_on() {
        Ok(())
    } else {
        Err(CmdError::new(ErrorCode::Unsupported, "err-ai-preview-off"))
    }
}

// --- Profil ---------------------------------------------------------------------------------------------------------

/// Der Fragen-Teil der Konfiguration des Fensters.
struct Profile {
    /// Antwort von `config.get` (Grundlage für `config.set`).
    dto: Value,
    questions: Vec<Value>,
    active: Vec<String>,
    segments: Vec<String>,
}

impl Profile {
    async fn load(app: &App, ctx: &CallCtx) -> Result<Self, CmdError> {
        let dto = app.dispatch(ctx.clone(), "config.get", Value::Null).await?;
        let ai = &dto["config"]["ai"];
        let questions = ai["questions"].as_array().cloned().unwrap_or_default();
        let active = ai["active_questions"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let segments = dto["config"]["segments"]["list"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|s| s["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            dto,
            questions,
            active,
            segments,
        })
    }

    fn config(&self) -> Result<CrawlConfig, CmdError> {
        serde_json::from_value(self.dto["config"].clone())
            .map_err(|e| internal("ai.questions", e.to_string()))
    }

    /// Ausführung je Frage (`ai.routing`, AI-035).
    fn routing(&self) -> BTreeMap<String, QuestionRouting> {
        serde_json::from_value(self.dto["config"]["ai"]["routing"].clone()).unwrap_or_default()
    }

    /// Ändert `ai.routing` für das nächste [`Profile::store`].
    fn edit_routing(&mut self, f: impl FnOnce(&mut BTreeMap<String, QuestionRouting>)) {
        let mut routing = self.routing();
        f(&mut routing);
        self.dto["config"]["ai"]["routing"] = json!(routing);
    }

    /// Schreibt geänderte Listen über `config.set` (dieselbe Prüfung und dieselben Zustandsregeln wie der Dialog).
    async fn store(
        &self,
        app: &App,
        ctx: &CallCtx,
        questions: Option<Vec<Value>>,
        active: Option<Vec<String>>,
    ) -> Result<(), CmdError> {
        let mut dto = self.dto.clone();
        if let Some(q) = questions {
            dto["config"]["ai"]["questions"] = Value::Array(q);
        }
        if let Some(a) = active {
            dto["config"]["ai"]["active_questions"] = json!(a);
        }
        app.dispatch(ctx.clone(), "config.set", dto).await?;
        Ok(())
    }
}

/// Ein Eintrag aus `ai.questions` mit seinem Befund.
enum Entry {
    /// In der Benutzerbibliothek (gültig).
    Ok,
    Invalid(Vec<QuestionFieldError>),
    /// `id` einer Systemfrage; Definition, falls lesbar.
    Shadowed(Option<Box<QuestionDef>>),
}

struct Raw {
    id: String,
    value: Value,
    entry: Entry,
}

/// System- und Benutzerbibliothek aus Einbettung und Profil.
struct Lib {
    library: Library,
    system_ids: BTreeSet<String>,
    raw: Vec<Raw>,
}

fn library_error(e: &LibraryError) -> CmdError {
    internal("ai.questions library", e.to_string())
}

impl Lib {
    fn build(questions: &[Value]) -> Result<Self, CmdError> {
        let system = library::bundled().map_err(|e| library_error(&e))?;
        let system_ids = system.iter().map(|q| q.id.clone()).collect::<BTreeSet<_>>();
        let mut library = Library::new(system, Vec::new()).map_err(|e| library_error(&e))?;
        let mut raw = Vec::new();
        for value in questions {
            let id = value["id"].as_str().unwrap_or_default().to_string();
            let entry = if system_ids.contains(&id) {
                Entry::Shadowed(format::parse_value(value).ok().map(Box::new))
            } else if raw.iter().any(|r: &Raw| r.id == id) {
                Entry::Invalid(vec![QuestionFieldError {
                    field: "/id".into(),
                    message: format!("duplicate id {id:?} in ai.questions"),
                    message_de: None,
                    code: Some("duplicate"),
                }])
            } else {
                match format::parse_value(value) {
                    Err(errors) => Entry::Invalid(parse_errors(&value.to_string(), &errors)),
                    Ok(def) => match library.save_user(def) {
                        Ok(_) => Entry::Ok,
                        Err(e) => Entry::Invalid(lib_errors(&e)),
                    },
                }
            };
            raw.push(Raw {
                id,
                value: value.clone(),
                entry,
            });
        }
        Ok(Self {
            library,
            system_ids,
            raw,
        })
    }

    fn is_system(&self, id: &str) -> bool {
        self.system_ids.contains(id)
    }

    fn user_ok(&self, id: &str) -> bool {
        matches!(self.library.get(id), Some((Origin::User, _)))
    }

    /// Aktuelle Definition einer Frage (Systemfrage vor Profil; sonst lesbarer Profileintrag).
    fn definition(&self, id: &str) -> Option<QuestionDef> {
        if let Some((_, q)) = self.library.get(id) {
            return Some(q.clone());
        }
        self.raw
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| match &r.entry {
                Entry::Shadowed(Some(d)) => Some((**d).clone()),
                _ => None,
            })
    }

    /// Definitionen der aktiven Fragen in Reihenfolge, soweit auflösbar (wie der Lauf: Systemfrage vor Profil).
    fn active_defs(&self, active: &[String]) -> Vec<QuestionDef> {
        active
            .iter()
            .filter_map(|id| self.library.get(id).map(|(_, q)| q.clone()))
            .collect()
    }
}

fn field_error(e: &FieldError) -> QuestionFieldError {
    QuestionFieldError {
        field: e.field.clone(),
        message: e.message.clone(),
        message_de: None,
        code: None,
    }
}

fn field_errors(errors: &[FieldError]) -> Vec<QuestionFieldError> {
    errors.iter().map(field_error).collect()
}

/// Fehler von `format::parse` mit Feldangabe: Meldet das Schema einen Verstoß ohne Feld (z. B. `predicate` mit
/// `choices`, eine Regel über das ganze Dokument), ergänzt die Regelprüfung des Kerns (`format::validate`) die Felder,
/// soweit sich das Dokument ins Datenmodell lesen lässt (Kriterium „Speicherfehler mit Feldangabe“, AI-030).
fn parse_errors(text: &str, errors: &[FieldError]) -> Vec<QuestionFieldError> {
    let mut out = field_errors(errors);
    if errors.iter().all(|e| !e.field.is_empty()) {
        return out;
    }
    let rules = serde_json::from_str::<QuestionDef>(text)
        .ok()
        .and_then(|def| format::validate(&def).err())
        .unwrap_or_default();
    for e in rules.iter().filter(|e| !e.field.is_empty()) {
        if !out.iter().any(|o| o.field == e.field) {
            out.push(field_error(e));
        }
    }
    out
}

fn coded(field: &str, message: String, code: &'static str) -> QuestionFieldError {
    QuestionFieldError {
        field: field.into(),
        message,
        message_de: None,
        code: Some(code),
    }
}

fn lib_errors(e: &LibraryError) -> Vec<QuestionFieldError> {
    match e {
        LibraryError::Invalid { errors, .. } => field_errors(errors),
        LibraryError::ReadOnly(id) => vec![coded(
            "/id",
            format!("library question {id} is read-only"),
            "read-only",
        )],
        LibraryError::TemplateNotAllowed(id) => vec![coded(
            "/params",
            format!("question {id}: templates are only allowed as system questions"),
            "template",
        )],
        other => vec![QuestionFieldError {
            field: String::new(),
            message: other.to_string(),
            message_de: None,
            code: None,
        }],
    }
}

/// Fehler der Menge aktiver Fragen (`format::validate_active`), die die Frage `id` betreffen: Namensgleichheit (an
/// welcher Stelle der Kern sie meldet) und Reihenfolge bei `page_type`; Feldangabe ohne den Index der Liste.
fn active_errors(defs: &[QuestionDef], id: &str) -> Vec<QuestionFieldError> {
    let Some(at) = defs.iter().position(|q| q.id == id) else {
        return Vec::new();
    };
    let name = defs[at].name.clone();
    let Err(errors) = format::validate_active(defs) else {
        return Vec::new();
    };
    errors
        .iter()
        .filter_map(|e| {
            let rest = e.field.strip_prefix('/')?;
            let (index, field) = rest.split_once('/')?;
            let index: usize = index.parse().ok()?;
            let field = format!("/{field}");
            let ours = index == at || (field == "/name" && defs.get(index)?.name == name);
            ours.then(|| QuestionFieldError {
                code: (field == "/name").then_some("name-taken"),
                field,
                message: e.message.clone(),
                message_de: None,
            })
        })
        .collect()
}

/// Namensregel (AI-030: `name` eindeutig unter allen aktiven Fragen) für eine Frage, die in die Benutzerbibliothek
/// geschrieben werden soll (`lib` enthält sie schon): Fehler mit Feldangabe `/name`, wenn sie aktiv ist bzw. ihre `id`
/// schon in `ai.active_questions` steht und eine andere aktive Frage denselben Namen trägt. Gilt für jeden schreibenden
/// Weg (Speichern, Import „Ersetzen“/„als Kopie“, „Kopieren“, „Bearbeiten“), nicht nur für den Editor (Abnahme D06, B-1).
/// Der Kern prüft das bei `Library::save_user` nicht (er kennt die aktiven Fragen nicht).
fn name_errors(lib: &Lib, active: &[String], id: &str) -> Vec<QuestionFieldError> {
    if !active.iter().any(|a| a == id) {
        return Vec::new();
    }
    active_errors(&lib.active_defs(active), id)
        .into_iter()
        .filter(|e| e.field == "/name")
        .collect()
}

/// Warnung, wenn `scope.segment` keinem Segment des Profils exakt entspricht (Planhinweis M4.md 4.5, exakter
/// Vergleich nach 08 AI-020, Nachtrag 28.11.2026, Auslegung 3).
fn segment_warnings(def: &QuestionDef, segments: &[String]) -> Vec<QuestionWarning> {
    match &def.scope.segment {
        Some(segment) if !segments.iter().any(|s| s == segment) => vec![QuestionWarning {
            field: "/scope/segment".into(),
            kind: "segment-unknown",
            segment: segment.clone(),
            similar: segments
                .iter()
                .find(|s| s.to_lowercase() == segment.to_lowercase())
                .cloned(),
        }],
        _ => Vec::new(),
    }
}

fn file_form(def: &QuestionDef) -> Value {
    serde_json::to_value(def).unwrap_or(Value::Null)
}

/// Ersetzt den Profileintrag mit derselben `id` (an seiner Stelle) bzw. hängt ihn an.
fn upsert(questions: &mut Vec<Value>, def: &QuestionDef) {
    let value = file_form(def);
    match questions
        .iter()
        .position(|q| q["id"].as_str() == Some(&def.id))
    {
        Some(i) => {
            questions[i] = value;
            let mut seen = false;
            questions.retain(|q| {
                if q["id"].as_str() != Some(&def.id) {
                    return true;
                }
                let keep = !seen;
                seen = true;
                keep
            });
        }
        None => questions.push(value),
    }
}

fn shadowed_notice() -> QuestionNotice {
    let n = RunNotice::ProfileEntryShadowed {
        question: String::new(),
    };
    QuestionNotice {
        kind: "profile-entry-shadowed",
        de: n.message_de(),
        en: n.message_en(),
    }
}

fn row(def: &QuestionDef, origin: Origin, active: &[String]) -> QuestionRow {
    QuestionRow {
        id: def.id.clone(),
        name: def.name.clone(),
        version: def.version.to_string(),
        kind: def.kind.as_str().to_string(),
        subject: serde_json::to_value(def.subject)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
        origin: match origin {
            Origin::System => "system",
            Origin::User => "user",
        },
        active: active.contains(&def.id),
        state: RowState::Ok,
        segment: def.scope.segment.clone(),
        template: def.is_template(),
        notices: Vec::new(),
        errors: Vec::new(),
        definition: file_form(def),
    }
}

fn raw_row(r: &Raw, active: &[String]) -> QuestionRow {
    let text = |key: &str| r.value[key].as_str().unwrap_or_default().to_string();
    let segment = r.value["scope"]["segment"].as_str().map(str::to_string);
    QuestionRow {
        id: r.id.clone(),
        name: text("name"),
        version: text("version"),
        kind: text("type"),
        subject: text("subject"),
        origin: "user",
        active: active.contains(&r.id),
        state: RowState::Invalid,
        segment,
        template: r.value.get("params").is_some(),
        notices: Vec::new(),
        errors: Vec::new(),
        definition: r.value.clone(),
    }
}

// --- Commands ---------------------------------------------------------------------------------------------------------

async fn view(app: &App, ctx: &CallCtx) -> Result<QuestionsView, CmdError> {
    let p = Profile::load(app, ctx).await?;
    let lib = Lib::build(&p.questions)?;
    // Hinweis „Profileintrag nicht verwendet“ aus derselben Auflösung wie im KI-Lauf (`resolve_active_questions`,
    // Quelle der `notices` von `ai.decisionsRun`, K4-63/K4-95); ohne Auswahl des Laufs (`tasks`/`only`), als liefe er.
    let mut cfg = p.config()?;
    cfg.ai.enabled = true;
    let shadowed: BTreeSet<String> = os_ai::run::items::resolve_active_questions(&cfg, &[])
        .shadowed
        .into_iter()
        .collect();
    let system = lib
        .library
        .system()
        .map(|q| {
            let mut r = row(q, Origin::System, &p.active);
            if shadowed.contains(&q.id) {
                r.notices.push(shadowed_notice());
            }
            r
        })
        .collect();
    let user = lib
        .raw
        .iter()
        .map(|r| match &r.entry {
            Entry::Ok => match lib.library.get(&r.id) {
                Some((origin, q)) => row(q, origin, &p.active),
                None => raw_row(r, &p.active),
            },
            Entry::Invalid(errors) => QuestionRow {
                errors: errors.clone(),
                ..raw_row(r, &p.active)
            },
            Entry::Shadowed(def) => {
                let mut row = match def {
                    Some(d) => row(d, Origin::User, &p.active),
                    None => raw_row(r, &p.active),
                };
                row.state = RowState::Shadowed;
                if shadowed.contains(&r.id) {
                    row.notices.push(shadowed_notice());
                }
                row
            }
        })
        .collect();
    let stored_versions = stored_versions(app, ctx).await;
    Ok(QuestionsView {
        system,
        user,
        routing: p.routing(),
        active: p.active,
        segments: p.segments,
        stored_versions,
    })
}

/// Versionen in `ai_questions` der geöffneten Crawl-Datei (leer ohne Crawl oder ohne Tabelle).
async fn stored_versions(app: &App, ctx: &CallCtx) -> BTreeMap<String, Vec<String>> {
    let Some(session) = app.sessions().current(&ctx.window) else {
        return BTreeMap::new();
    };
    let rows = app
        .read_pool()
        .run(session.key.clone(), |file, _| {
            os_store::ai::questions::list(file.conn())
        })
        .await
        .unwrap_or_default();
    let mut out: BTreeMap<String, Vec<Version>> = BTreeMap::new();
    for r in rows {
        if let Ok(v) = r.version.parse::<Version>() {
            out.entry(r.id).or_default().push(v);
        }
    }
    out.into_iter()
        .map(|(id, mut versions)| {
            versions.sort();
            (id, versions.iter().map(ToString::to_string).collect())
        })
        .collect()
}

fn questions_list<'a>(app: &'a App, ctx: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        to_json(&view(app, &ctx).await?)
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveArgs {
    text: String,
    #[serde(default)]
    previous_id: Option<String>,
    #[serde(default)]
    dry_run: bool,
    /// Ausführung (AI-035); fehlt sie, bleibt der Eintrag des Profils.
    #[serde(default)]
    routing: Option<QuestionRouting>,
}

fn failed(errors: Vec<QuestionFieldError>, warnings: Vec<QuestionWarning>) -> SaveResult {
    SaveResult {
        ok: false,
        saved: false,
        id: None,
        version: None,
        errors,
        warnings,
    }
}

/// `ai.questionsSave`: Prüfung wie `library::save_user` (Schema, Regeln, Bildfragen, schreibgeschützte Systemfragen,
/// Vorlagen, Versionsregel) plus eindeutiger Name unter den aktiven Fragen (AI-030); bei Fehlern wird nichts geschrieben.
async fn save(app: &App, ctx: &CallCtx, args: SaveArgs) -> Result<SaveResult, CmdError> {
    let mut p = Profile::load(app, ctx).await?;
    let mut lib = Lib::build(&p.questions)?;
    let def = match format::parse(&args.text) {
        Ok(def) => def,
        Err(errors) => return Ok(failed(parse_errors(&args.text, &errors), Vec::new())),
    };
    let warnings = segment_warnings(&def, &p.segments);
    let previous = args.previous_id.filter(|prev| !prev.is_empty());
    let renamed = previous.as_ref().filter(|prev| **prev != def.id).cloned();
    // Eine andere vorhandene Benutzerfrage wird nicht stillschweigend überschrieben (neue Frage bzw. geänderte `id`).
    let editing_same = previous.as_deref() == Some(def.id.as_str());
    if !editing_same && !lib.is_system(&def.id) && lib.raw.iter().any(|r| r.id == def.id) {
        return Ok(failed(
            vec![coded(
                "/id",
                format!("id {:?} is already used by another question", def.id),
                "id-taken",
            )],
            warnings,
        ));
    }
    if let Some(prev) = &renamed {
        if lib.user_ok(prev) {
            lib.library
                .remove_user(prev)
                .map_err(|e| library_error(&e))?;
        }
    }
    let saved = match lib.library.save_user(def) {
        Ok(q) => q.clone(),
        Err(e) => return Ok(failed(lib_errors(&e), warnings)),
    };
    let mut active = p.active.clone();
    if let Some(prev) = &renamed {
        for id in &mut active {
            if id == prev {
                id.clone_from(&saved.id);
            }
        }
    }
    let mut errors = active_errors(&lib.active_defs(&active), &saved.id);
    errors.extend(routing_error(args.routing.as_ref()));
    if !errors.is_empty() {
        return Ok(failed(errors, warnings));
    }
    let version = Some(saved.version.to_string());
    if args.dry_run {
        return Ok(SaveResult {
            ok: true,
            saved: false,
            id: Some(saved.id),
            version,
            errors: Vec::new(),
            warnings,
        });
    }
    let mut questions = p.questions.clone();
    if let Some(prev) = &renamed {
        if let Some(i) = questions
            .iter()
            .position(|q| q["id"].as_str() == Some(prev))
        {
            questions[i] = file_form(&saved);
        }
    }
    upsert(&mut questions, &saved);
    // Die Ausführung zieht bei geänderter `id` mit um; der Eintrag einer gelöschten Frage gleicher `id` gilt nicht für eine
    // neue Frage. Die Ausführung einer Systemfrage bleibt bei der Systemfrage.
    let system_previous = previous.as_ref().is_some_and(|prev| lib.is_system(prev));
    p.edit_routing(|routing| {
        let kept = previous
            .as_ref()
            .filter(|_| !system_previous)
            .and_then(|prev| routing.remove(prev));
        routing.remove(&saved.id);
        if let Some(entry) = args
            .routing
            .or(kept)
            .filter(|r| r.mode != QuestionRoutingMode::Automatic)
        {
            routing.insert(saved.id.clone(), entry);
        }
    });
    let active_changed = active != p.active;
    p.store(app, ctx, Some(questions), active_changed.then_some(active))
        .await?;
    Ok(SaveResult {
        ok: true,
        saved: true,
        id: Some(saved.id),
        version,
        errors: Vec::new(),
        warnings,
    })
}

/// Entwurf des Fragen-Editors für den Fragentester (AI-042): geprüft wie beim Speichern, mit der Version, die er dabei
/// bekäme. `true`, wenn er von der gespeicherten Frage abweicht.
pub(super) fn draft(questions: &[Value], text: &str) -> Result<(QuestionDef, bool), CmdError> {
    let invalid = |errors: Vec<QuestionFieldError>| {
        let detail: Vec<String> = errors
            .iter()
            .map(|e| format!("{}: {}", e.field, e.message))
            .collect();
        CmdError::new(ErrorCode::InvalidInput, "err-ai-tester-question")
            .with_detail(detail.join("; "))
    };
    let mut lib = Lib::build(questions)?;
    let def = format::parse(text).map_err(|e| invalid(parse_errors(text, &e)))?;
    let old = lib.library.get(&def.id).map(|(_, q)| q.clone());
    let def = lib
        .library
        .save_user(def)
        .map_err(|e| invalid(lib_errors(&e)))?
        .clone();
    let changed = old.as_ref() != Some(&def);
    Ok((def, changed))
}

/// Modellprüfung der Ausführung (AI-035), gleich für `ai.questionsSave` und `ai.questionsRouting`.
fn routing_error(routing: Option<&QuestionRouting>) -> Option<QuestionFieldError> {
    let message = RoutingSetting::from_profile(routing).err()?;
    Some(coded("/routing/model", message, "routing-model"))
}

#[derive(Debug, Deserialize)]
struct RoutingArgs {
    id: String,
    routing: QuestionRouting,
}

/// `ai.questionsRouting`: Ausführung einer Frage der Bibliothek (AI-035 „je Frage“), auch einer schreibgeschützten
/// Systemfrage. Weder die Frage noch `ai.questions` ändert sich; es entsteht keine Kopie.
async fn set_routing(app: &App, ctx: &CallCtx, args: RoutingArgs) -> Result<Value, CmdError> {
    let mut p = Profile::load(app, ctx).await?;
    let lib = Lib::build(&p.questions)?;
    if lib.library.get(&args.id).is_none() && !lib.raw.iter().any(|r| r.id == args.id) {
        return Err(not_found(&args.id));
    }
    let before = p.routing();
    if let Some(error) = routing_error(Some(&args.routing)) {
        return Ok(json!({ "ok": false, "errors": [error], "routing": before }));
    }
    p.edit_routing(|routing| {
        if args.routing.mode == QuestionRoutingMode::Automatic {
            routing.remove(&args.id);
        } else {
            routing.insert(args.id.clone(), args.routing);
        }
    });
    let after = p.routing();
    if after != before {
        p.store(app, ctx, None, None).await?;
    }
    Ok(json!({ "ok": true, "errors": [], "routing": after }))
}

#[derive(Debug, Deserialize)]
struct IdArgs {
    id: String,
}

#[derive(Debug, Deserialize)]
struct ActivateArgs {
    id: String,
    active: bool,
}

fn not_found(id: &str) -> CmdError {
    CmdError::new(ErrorCode::NotFound, "err-ai-question-unknown").with_arg("id", id.to_string())
}

/// `ai.questionsActivate`: ändert `ai.active_questions` (08 AI-031, Nachtrag 29.11.2026: eine Systemfrage nur mit ihrer
/// `id`, keine Definition nach `ai.questions`). Aktivieren setzt im selben `config.set` `ai.enabled = true`, falls es aus
/// ist; Deaktivieren – auch der letzten Frage – lässt `ai.enabled` unverändert (08 AI-031, Nachtrag 30.11.2026, K4-98).
/// Bildfragen sind seit 1.2 wählbar (AI-030, Nachtrag 22.12.2026); ungültige Einträge nicht.
async fn activate(app: &App, ctx: &CallCtx, args: ActivateArgs) -> Result<Value, CmdError> {
    let mut p = Profile::load(app, ctx).await?;
    let lib = Lib::build(&p.questions)?;
    let mut active = p.active.clone();
    if args.active {
        if lib.library.get(&args.id).is_none() {
            let errors = match lib.raw.iter().find(|r| r.id == args.id).map(|r| &r.entry) {
                Some(Entry::Invalid(errors)) => errors.clone(),
                _ => return Err(not_found(&args.id)),
            };
            return Ok(json!({ "ok": false, "errors": errors, "active": p.active }));
        }
        if !active.contains(&args.id) {
            active.push(args.id.clone());
        }
        let errors = active_errors(&lib.active_defs(&active), &args.id);
        if !errors.is_empty() {
            return Ok(json!({ "ok": false, "errors": errors, "active": p.active }));
        }
    } else {
        active.retain(|id| id != &args.id);
    }
    // K4-98: Aktivieren schaltet die KI-Aufgaben des Profils ein (derselbe Speichervorgang).
    let enable = args.active && p.dto["config"]["ai"]["enabled"] != json!(true);
    if enable {
        p.dto["config"]["ai"]["enabled"] = json!(true);
    }
    if active != p.active || enable {
        p.store(app, ctx, None, Some(active.clone())).await?;
    }
    Ok(json!({ "ok": true, "errors": [], "active": active }))
}

/// `ai.questionsCopy`: Benutzerkopie unter `<id>-copy` (`-copy-2` …) mit derselben Definition (Kopierregel des
/// Imports, `Library::resolve` mit „als Kopie speichern“, 08 AI-031, Nachtrag 26.11.2026); nicht aktiv.
async fn copy(app: &App, ctx: &CallCtx, args: IdArgs) -> Result<Value, CmdError> {
    let p = Profile::load(app, ctx).await?;
    let mut lib = Lib::build(&p.questions)?;
    let source = lib
        .library
        .get(&args.id)
        .map(|(_, q)| q.clone())
        .ok_or_else(|| not_found(&args.id))?;
    let copy = match lib.library.resolve(source, ImportChoice::SaveAsCopy) {
        Ok(q) => q.clone(),
        Err(e) => return Ok(json!({ "ok": false, "errors": lib_errors(&e) })),
    };
    let errors = name_errors(&lib, &p.active, &copy.id);
    if !errors.is_empty() {
        return Ok(json!({ "ok": false, "errors": errors }));
    }
    let mut questions = p.questions.clone();
    upsert(&mut questions, &copy);
    p.store(app, ctx, Some(questions), None).await?;
    Ok(json!({ "ok": true, "id": copy.id, "errors": [] }))
}

/// `ai.questionsEditCopy`: „Bearbeiten“ einer Systemfrage (schreibgeschützt) legt die Benutzerkopie `<id>-custom` mit
/// dem Namen „<Name> (custom)“ an (`Library::edit_copy`); eine vorhandene Kopie bleibt unverändert. Für eine
/// Benutzerfrage gibt es nichts anzulegen (`created = false`).
async fn edit_copy(app: &App, ctx: &CallCtx, args: IdArgs) -> Result<Value, CmdError> {
    let p = Profile::load(app, ctx).await?;
    let mut lib = Lib::build(&p.questions)?;
    if !lib.is_system(&args.id) {
        if lib.raw.iter().any(|r| r.id == args.id) {
            return Ok(json!({ "ok": true, "id": args.id, "created": false, "errors": [] }));
        }
        return Err(not_found(&args.id));
    }
    let existed = lib.user_ok(&custom_id(&args.id));
    let copy = lib
        .library
        .edit_copy(&args.id)
        .map_err(|e| library_error(&e))?
        .clone();
    if !existed {
        let errors = name_errors(&lib, &p.active, &copy.id);
        if !errors.is_empty() {
            return Ok(json!({ "ok": false, "id": copy.id, "created": false, "errors": errors }));
        }
        let mut questions = p.questions.clone();
        upsert(&mut questions, &copy);
        p.store(app, ctx, Some(questions), None).await?;
    }
    Ok(json!({ "ok": true, "id": copy.id, "created": !existed, "errors": [] }))
}

/// Kennung der Kopie „Bearbeiten“ (nur zum Erkennen einer vorhandenen Kopie; die Kopie selbst legt der Kern an).
fn custom_id(system_id: &str) -> String {
    let keep = format::MAX_ID_CHARS.saturating_sub(library::CUSTOM_SUFFIX.len());
    let base: String = system_id.chars().take(keep).collect();
    format!("{}{}", base.trim_end_matches('-'), library::CUSTOM_SUFFIX)
}

/// `ai.questionsDelete`: entfernt eine eigene Frage aus `ai.questions`, `ai.active_questions` und `ai.routing`. Systemfragen sind
/// schreibgeschützt; ein nicht verwendeter Profileintrag mit der `id` einer Systemfrage wird nur aus `ai.questions`
/// entfernt (die Aktivierung gehört der Systemfrage).
async fn delete(app: &App, ctx: &CallCtx, args: IdArgs) -> Result<Value, CmdError> {
    let mut p = Profile::load(app, ctx).await?;
    let mut lib = Lib::build(&p.questions)?;
    let in_profile = lib.raw.iter().any(|r| r.id == args.id);
    if lib.is_system(&args.id) && !in_profile {
        return Err(
            CmdError::new(ErrorCode::Permission, "err-ai-question-read-only")
                .with_arg("id", args.id.clone()),
        );
    }
    if !in_profile {
        return Err(not_found(&args.id));
    }
    if lib.user_ok(&args.id) {
        lib.library
            .remove_user(&args.id)
            .map_err(|e| library_error(&e))?;
    }
    let mut questions = p.questions.clone();
    questions.retain(|q| q["id"].as_str() != Some(&args.id));
    let mut active = p.active.clone();
    if !lib.is_system(&args.id) {
        active.retain(|id| id != &args.id);
        p.edit_routing(|routing| {
            routing.remove(&args.id);
        });
    }
    let active_changed = active != p.active;
    p.store(app, ctx, Some(questions), active_changed.then_some(active))
        .await?;
    Ok(json!({ "ok": true, "id": args.id }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportArgs {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    path: Option<String>,
    /// `replace` oder `copy` (Antwort auf die Rückfrage).
    #[serde(default)]
    choice: Option<String>,
}

fn changes(a: &QuestionDef, b: &QuestionDef) -> Vec<FieldChangeDto> {
    library::diff(a, b)
        .into_iter()
        .map(|c| FieldChangeDto {
            field: c.field,
            old: c.old,
            new: c.new,
        })
        .collect()
}

fn import_result(state: &'static str, id: Option<String>) -> ImportResult {
    ImportResult {
        state,
        id,
        origin: None,
        can_replace: false,
        changes: Vec::new(),
        errors: Vec::new(),
    }
}

/// `ai.questionsImport` (AI-031): neue `id` → gespeichert; gleiche Definition → nichts; gleiche `id`, andere
/// Definition → Rückfrage (`conflict`), mit `choice` „Ersetzen“ bzw. „als Kopie speichern“ (`-copy`). Bildfragen
/// werden mit Feldangabe `subject` abgelehnt (AI-030, Nachtrag 28.11.2026, Kriterium (a)); nichts wird gespeichert.
async fn import(app: &App, ctx: &CallCtx, args: ImportArgs) -> Result<ImportResult, CmdError> {
    let text = match (&args.text, &args.path) {
        (Some(text), _) => text.clone(),
        (None, Some(path)) => std::fs::read_to_string(path).map_err(|e| {
            CmdError::new(ErrorCode::Io, "err-ai-question-read")
                .with_arg("path", path.clone())
                .with_detail(e.to_string())
        })?,
        (None, None) => return Err(CmdError::invalid_input("err-ai-question-import", "text")),
    };
    let choice = match args.choice.as_deref() {
        None => None,
        Some("replace") => Some(ImportChoice::Replace),
        Some("copy") => Some(ImportChoice::SaveAsCopy),
        Some(_) => return Err(CmdError::invalid_input("err-ai-question-import", "choice")),
    };
    let p = Profile::load(app, ctx).await?;
    let mut lib = Lib::build(&p.questions)?;
    let imported = match lib.library.import(&text) {
        Ok(i) => i,
        Err(LibraryError::Invalid { errors, .. }) => {
            return Ok(ImportResult {
                errors: parse_errors(&text, &errors),
                ..import_result("invalid", None)
            })
        }
        Err(e) => {
            return Ok(ImportResult {
                errors: lib_errors(&e),
                ..import_result("invalid", None)
            })
        }
    };
    let (state, saved) = match imported {
        Import::Identical => {
            let id = format::parse(&text).ok().map(|q| q.id);
            return Ok(import_result("identical", id));
        }
        Import::Added(q) => ("added", *q),
        Import::Conflict {
            origin,
            existing,
            incoming,
        } => match choice {
            None => {
                return Ok(ImportResult {
                    origin: Some(match origin {
                        Origin::System => "system",
                        Origin::User => "user",
                    }),
                    can_replace: origin == Origin::User,
                    changes: changes(&existing, &incoming),
                    ..import_result("conflict", Some(incoming.id.clone()))
                })
            }
            Some(choice) => match lib.library.resolve(*incoming, choice) {
                Ok(q) => (
                    match choice {
                        ImportChoice::Replace => "replaced",
                        ImportChoice::SaveAsCopy => "copied",
                    },
                    q.clone(),
                ),
                Err(e) => {
                    return Ok(ImportResult {
                        errors: lib_errors(&e),
                        ..import_result("invalid", None)
                    })
                }
            },
        },
    };
    let errors = name_errors(&lib, &p.active, &saved.id);
    if !errors.is_empty() {
        return Ok(ImportResult {
            errors,
            ..import_result("invalid", Some(saved.id))
        });
    }
    let mut questions = p.questions.clone();
    upsert(&mut questions, &saved);
    p.store(app, ctx, Some(questions), None).await?;
    Ok(import_result(state, Some(saved.id)))
}

#[derive(Debug, Deserialize)]
struct ExportArgs {
    id: String,
    #[serde(default)]
    path: Option<String>,
}

/// `ai.questionsExport`: Fragendatei (`library::export`, Import ergibt dieselbe Definition).
async fn export(app: &App, ctx: &CallCtx, args: ExportArgs) -> Result<ExportResult, CmdError> {
    let p = Profile::load(app, ctx).await?;
    let lib = Lib::build(&p.questions)?;
    let text = match lib.definition(&args.id) {
        Some(def) => library::export(&def),
        None => lib
            .raw
            .iter()
            .find(|r| r.id == args.id)
            .map(|r| serde_json::to_string_pretty(&r.value).unwrap_or_default())
            .ok_or_else(|| not_found(&args.id))?,
    };
    if let Some(path) = &args.path {
        std::fs::write(path, &text).map_err(|e| {
            CmdError::new(ErrorCode::Io, "err-ai-question-write")
                .with_arg("path", path.clone())
                .with_detail(e.to_string())
        })?;
    }
    Ok(ExportResult {
        file_name: format!("{}{}", args.id, library::FILE_SUFFIX),
        text,
        path: args.path,
    })
}

#[derive(Debug, Deserialize)]
struct DiffSide {
    id: String,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DiffArgs {
    a: DiffSide,
    b: DiffSide,
}

async fn side(
    app: &App,
    ctx: &CallCtx,
    lib: &Lib,
    side: &DiffSide,
) -> Result<(QuestionDef, VersionRef), CmdError> {
    match &side.version {
        Some(version) => {
            let session = app
                .sessions()
                .current(&ctx.window)
                .ok_or_else(|| CmdError::new(ErrorCode::NoCrawl, "err-no-crawl"))?;
            let (id, v) = (side.id.clone(), version.clone());
            let def = app
                .read_pool()
                .run(session.key.clone(), move |file, _| {
                    library::stored_version(file.conn(), &id, &v)
                })
                .await?
                .ok_or_else(|| not_found(&side.id).with_arg("version", version.clone()))?;
            Ok((
                def,
                VersionRef {
                    id: side.id.clone(),
                    version: version.clone(),
                    source: "stored",
                },
            ))
        }
        None => {
            let def = lib
                .definition(&side.id)
                .ok_or_else(|| not_found(&side.id))?;
            let version = def.version.to_string();
            Ok((
                def,
                VersionRef {
                    id: side.id.clone(),
                    version,
                    source: "current",
                },
            ))
        }
    }
}

/// `ai.questionsDiff`: geänderte Felder zwischen zwei Fassungen (`library::diff`).
async fn diff(app: &App, ctx: &CallCtx, args: DiffArgs) -> Result<DiffResult, CmdError> {
    let p = Profile::load(app, ctx).await?;
    let lib = Lib::build(&p.questions)?;
    let (a, ra) = side(app, ctx, &lib, &args.a).await?;
    let (b, rb) = side(app, ctx, &lib, &args.b).await?;
    Ok(DiffResult {
        a: ra,
        b: rb,
        changes: changes(&a, &b),
    })
}

/// Gemeinsamer Rahmen: Schalter, Sperre, Argumente.
macro_rules! command {
    ($fn:ident, $impl:ident, $args:ty) => {
        fn $fn<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
            Box::pin(async move {
                preview_required(app)?;
                let args: $args = parse_args(args)?;
                let lock = app.ext::<QuestionsLock>();
                let _guard = lock.0.lock().await;
                to_json(&$impl(app, &ctx, args).await?)
            })
        }
    };
}

command!(questions_save, save, SaveArgs);
command!(questions_activate, activate, ActivateArgs);
command!(questions_routing, set_routing, RoutingArgs);
command!(questions_copy, copy, IdArgs);
command!(questions_edit_copy, edit_copy, IdArgs);
command!(questions_delete, delete, IdArgs);
command!(questions_import, import, ImportArgs);
command!(questions_export, export, ExportArgs);
command!(questions_diff, diff, DiffArgs);

/// Handler der Commands dieses Moduls im KI-Katalog von M4-F02 (`ai_catalog::implemented`, wie `ai_run::handler`).
pub fn handler(name: &str) -> Option<Handler> {
    match name {
        "ai.questionsList" => Some(questions_list),
        _ => None,
    }
}

/// Trägt die weiteren Fragen-Commands ein (`ai.questionsList` steht im KI-Katalog, Handler über [`handler`]).
pub fn register(r: &mut Registry) {
    for (name, args, ret) in COMMANDS {
        let handler: Handler = match *name {
            "ai.questionsSave" => questions_save,
            "ai.questionsActivate" => questions_activate,
            "ai.questionsRouting" => questions_routing,
            "ai.questionsCopy" => questions_copy,
            "ai.questionsEditCopy" => questions_edit_copy,
            "ai.questionsDelete" => questions_delete,
            "ai.questionsImport" => questions_import,
            "ai.questionsExport" => questions_export,
            _ => questions_diff,
        };
        r.register(
            CommandMeta {
                name,
                args,
                ret,
                long_running: false,
            },
            handler,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(id: &str, name: &str) -> QuestionDef {
        format::parse(
            &json!({
                "id": id, "version": "1.0.0", "name": name, "type": "predicate",
                "instructions": "Is this a product page?", "subject": "page", "inputs": ["title"]
            })
            .to_string(),
        )
        .unwrap()
    }

    // spec: AI-030 [M4]
    // Name eindeutig unter den aktiven Fragen: der Fehler hängt an der gespeicherten Frage, gleich an welcher Stelle
    // der Kern ihn meldet.
    #[test]
    fn duplicate_active_name_is_reported_at_the_saved_question() {
        let defs = vec![q("a-one", "Same"), q("b-two", "Same")];
        for id in ["a-one", "b-two"] {
            let errors = active_errors(&defs, id);
            assert_eq!(errors.len(), 1, "{id}");
            assert_eq!(errors[0].field, "/name");
            assert_eq!(errors[0].code, Some("name-taken"));
        }
        assert!(active_errors(&[q("a-one", "One"), q("b-two", "Two")], "a-one").is_empty());
    }

    // spec: AI-031 [M4]
    // Upsert ersetzt an der Stelle und entfernt doppelte Einträge derselben `id`.
    #[test]
    fn upsert_replaces_in_place() {
        let mut list = vec![json!({"id": "x"}), json!({"id": "y"}), json!({"id": "x"})];
        upsert(&mut list, &q("x", "X"));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["name"], json!("X"));
        assert_eq!(list[1]["id"], json!("y"));
        upsert(&mut list, &q("z", "Z"));
        assert_eq!(list[2]["id"], json!("z"));
    }

    // spec: AI-031 [M4]
    #[test]
    fn custom_id_matches_the_core_copy() {
        let mut lib = Library::new(library::bundled().unwrap(), Vec::new()).unwrap();
        let copy = lib.edit_copy("page-type").unwrap();
        assert_eq!(copy.id, custom_id("page-type"));
    }
}
