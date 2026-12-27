//! Unabhängige Abnahme M4-D06 (Fragen-Oberfläche, Etappe a) auf Command-Ebene: `ai.questions*`.
//! acceptance: independent
//!
//! Soll ausschließlich aus `docs/spec/08-ai.md` AI-030 und AI-031 mit allen Nachträgen (K4-45, Bildfragen 28.11.2026,
//! Segment-Bereich 28.11.2026, K4-63, K4-94/K4-95, K4-92, K4-98) sowie `docs/spec/05-ui.md` UI-004 (Schalter „KI
//! (Vorschau)“, K4-89) und den Kriterien (1)–(8) aus `docs/plan/M4-packages.json` (M4-D06, `prompt_notes`). Der Code
//! wurde nur gelesen, um Command-Namen und Antwortformen zu finden; Bericht und Tests des Bauers wurden nicht gelesen.
//!
//! Fixtures: `tests/fixtures/ai/questions-ui/` (Paket) und `tests/fixtures/ai/questions-ui-acceptance/` (eigene):
//! `alpha` (gültige Benutzerfrage 1.2.0), `alpha-changed` (gleiche `id`, andere `instructions`), `alpha-system-name`
//! (gleiche `id`, Name der Systemfrage `page-type`), `beta-same-name` (andere `id`, Name von `alpha`),
//! `page-type-modified` (`id` einer Systemfrage), `broken.json` (abgeschnittenes JSON), `foreign-profile.json`
//! (Profilausschnitt statt Frage), `list-of-questions.json` (Liste statt Frage).
//!
//! Die Commands wirken ohne geöffneten Crawl auf das Konfigurationsprofil des Fensters (`config.get`/`config.set`);
//! „das Profil“ ist hier der Stand, den `config.get` danach liefert.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use os_app::dto::CmdError;
use os_app::{App, AppConfig, CallCtx};
use serde_json::{json, Value};

/// Systemfragen der Bibliothek von 1.1 (Abschnitt C von 08; eingebettet nach K4-63).
const SYSTEM_IDS: [&str; 5] = [
    "page-type",
    "search-intent",
    "soft-404",
    "title-matches-content",
    "meta-description-matches-content",
];

/// Wortlaut des Hinweises „Profileintrag nicht verwendet“ (08 AI-031, Nachtrag 29.11.2026 aus M4-D01b).
const SHADOWED_DE: &str =
    "Profileintrag mit der Kennung einer Systemfrage wird nicht verwendet; es gilt die Systemfrage";
const SHADOWED_EN: &str =
    "Profile entry with the id of a system question is not used; the system question applies";

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn read(rel: &str) -> String {
    let path = repo(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Fixture des Pakets (`tests/fixtures/ai/questions-ui/<name>.question.json`).
fn ui(name: &str) -> String {
    read(&format!(
        "tests/fixtures/ai/questions-ui/{name}.question.json"
    ))
}

/// Eigene Fixture (`tests/fixtures/ai/questions-ui-acceptance/<file>`).
fn own(file: &str) -> String {
    read(&format!("tests/fixtures/ai/questions-ui-acceptance/{file}"))
}

fn own_q(name: &str) -> String {
    own(&format!("{name}.question.json"))
}

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// Bibliotheksdatei einer Systemfrage.
fn system_file(id: &str) -> Value {
    value(&read(&format!(
        "resources/ai/questions/library/{id}.question.json"
    )))
}

fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

struct T {
    app: App,
    home: tempfile::TempDir,
}

async fn start(preview: bool) -> T {
    let home = tempfile::tempdir().unwrap();
    let app = App::new(AppConfig::new(home.path())).expect("App startet");
    if preview {
        app.dispatch(
            ctx(),
            "settings.set",
            json!({ "patch": { "aiApp": { "previewEnabled": true } } }),
        )
        .await
        .expect("settings.set");
    }
    T { app, home }
}

impl T {
    fn dir(&self) -> &Path {
        self.home.path()
    }

    async fn try_call(&self, name: &str, args: Value) -> Result<Value, CmdError> {
        self.app.dispatch(ctx(), name, args).await
    }

    async fn call(&self, name: &str, args: Value) -> Value {
        self.try_call(name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }

    /// `config.ai` des Fensters.
    async fn ai(&self) -> Value {
        self.call("config.get", Value::Null).await["config"]["ai"].clone()
    }

    /// Ändert `config.ai` über `config.set` (Weg des Konfigurationsdialogs bzw. der JSON-Ansicht des Profils).
    async fn set_ai(&self, f: impl FnOnce(&mut Value)) {
        let mut dto = self.call("config.get", Value::Null).await;
        f(&mut dto["config"]["ai"]);
        self.call("config.set", dto).await;
    }

    async fn profile(&self, enabled: bool, questions: Vec<Value>, active: &[&str]) {
        self.set_ai(|ai| {
            ai["enabled"] = json!(enabled);
            ai["questions"] = json!(questions);
            ai["active_questions"] = json!(active);
        })
        .await;
    }

    async fn list(&self) -> Value {
        self.call("ai.questionsList", Value::Null).await
    }

    async fn active(&self) -> Vec<String> {
        strings(&self.ai().await["active_questions"])
    }

    async fn enabled(&self) -> bool {
        self.ai().await["enabled"].as_bool().unwrap_or(false)
    }

    /// `id`s in `ai.questions` (mit Wiederholungen).
    async fn profile_ids(&self) -> Vec<String> {
        self.ai().await["questions"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|q| q["id"].as_str().map(str::to_string))
            .collect()
    }

    async fn profile_entry(&self, id: &str) -> Option<Value> {
        self.ai().await["questions"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|q| q["id"].as_str() == Some(id))
    }

    async fn save(&self, text: &str, previous: Option<&str>, dry: bool) -> Value {
        let mut args = json!({ "text": text, "dryRun": dry });
        if let Some(p) = previous {
            args["previousId"] = json!(p);
        }
        self.call("ai.questionsSave", args).await
    }

    async fn activate(&self, id: &str, on: bool) -> Result<Value, CmdError> {
        self.try_call("ai.questionsActivate", json!({ "id": id, "active": on }))
            .await
    }

    async fn import(&self, text: &str, choice: Option<&str>) -> Result<Value, CmdError> {
        let mut args = json!({ "text": text });
        if let Some(c) = choice {
            args["choice"] = json!(c);
        }
        self.try_call("ai.questionsImport", args).await
    }

    async fn export(&self, id: &str) -> String {
        self.call("ai.questionsExport", json!({ "id": id })).await["text"]
            .as_str()
            .expect("Exporttext")
            .to_string()
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|s| s.as_str().map(str::to_string))
        .collect()
}

/// Alle Zeilen (beide Reiter) mit der `id`.
fn rows<'a>(list: &'a Value, id: &str) -> Vec<&'a Value> {
    ["system", "user"]
        .iter()
        .flat_map(|tab| list[*tab].as_array().into_iter().flatten())
        .filter(|r| r["id"].as_str() == Some(id))
        .collect()
}

fn row<'a>(list: &'a Value, tab: &str, id: &str) -> &'a Value {
    list[tab]
        .as_array()
        .and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(id)))
        .unwrap_or_else(|| panic!("Reiter {tab}: keine Zeile {id}: {list}"))
}

/// Feldangaben der Fehler einer Antwort (`errors[].field`).
fn fields(out: &Value) -> Vec<String> {
    out["errors"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|e| e["field"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Ist die Antwort eine erfolgreiche Änderung? (`ok: true` bzw. Importzustand mit Schreibwirkung)
fn wrote(out: &Result<Value, CmdError>) -> bool {
    match out {
        Err(_) => false,
        Ok(v) => {
            v["ok"].as_bool() == Some(true)
                || matches!(v["state"].as_str(), Some("added" | "replaced" | "copied"))
        }
    }
}

/// Namen der aktiven Fragen nach Auflösung wie im Lauf (Systemfrage vor Profileintrag, K4-63).
fn active_names(list: &Value) -> Vec<String> {
    strings(&list["active"])
        .iter()
        .filter_map(|id| {
            row_opt(list, "system", id)
                .or_else(|| row_opt(list, "user", id))
                .and_then(|r| r["name"].as_str().map(str::to_string))
        })
        .collect()
}

fn row_opt<'a>(list: &'a Value, tab: &str, id: &str) -> Option<&'a Value> {
    list[tab]
        .as_array()
        .and_then(|a| a.iter().find(|r| r["id"].as_str() == Some(id)))
}

// ---------------------------------------------------------------------------------------------------------------------
// Schalter „KI (Vorschau)“

// spec: UI-004 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// Kriterium (8) bzw. E-2 b: Schalter aus → jeder Fragen-Command endet mit demselben Fehler wie die übrigen KI-Commands
// (Vergleich: `ai.decisionsRun`), auch `ai.questionsSave` mit `dryRun`; nichts wird geschrieben, keine Exportdatei.
// Die Liste deckt jeden registrierten `ai.questions*`-Command ab (ein neuer Command ohne Prüfung fiele hier auf).
#[tokio::test]
async fn switch_off_every_question_command_fails_like_other_ai_commands_and_writes_nothing() {
    let t = start(false).await;
    t.profile(false, vec![value(&own_q("alpha"))], &["alpha"])
        .await;
    let before = t.ai().await;
    let reference = t
        .try_call("ai.decisionsRun", json!({ "confirmed": true }))
        .await
        .expect_err("ai.decisionsRun mit Schalter aus");
    assert_ne!(reference.message_key, "err-not-implemented");
    let out_file = t.dir().join("export-off.question.json");
    let calls: Vec<(&str, Value)> = vec![
        ("ai.questionsList", Value::Null),
        (
            "ai.questionsSave",
            json!({ "text": own_q("beta-same-name"), "dryRun": true }),
        ),
        (
            "ai.questionsSave",
            json!({ "text": own_q("beta-same-name") }),
        ),
        (
            "ai.questionsActivate",
            json!({ "id": "page-type", "active": true }),
        ),
        (
            "ai.questionsActivate",
            json!({ "id": "alpha", "active": false }),
        ),
        (
            "ai.questionsRouting",
            json!({ "id": "page-type", "routing": { "mode": "decisions-api" } }),
        ),
        ("ai.questionsCopy", json!({ "id": "alpha" })),
        ("ai.questionsEditCopy", json!({ "id": "page-type" })),
        ("ai.questionsDelete", json!({ "id": "alpha" })),
        (
            "ai.questionsImport",
            json!({ "text": own_q("beta-same-name") }),
        ),
        (
            "ai.questionsImport",
            json!({ "text": own_q("alpha-changed"), "choice": "replace" }),
        ),
        (
            "ai.questionsExport",
            json!({ "id": "alpha", "path": out_file }),
        ),
        (
            "ai.questionsDiff",
            json!({ "a": { "id": "page-type" }, "b": { "id": "soft-404" } }),
        ),
    ];
    let registered: BTreeSet<String> = t
        .app
        .registry()
        .manifest()
        .into_iter()
        .map(|m| m.name.to_string())
        .filter(|n| n.starts_with("ai.questions"))
        .collect();
    let covered: BTreeSet<String> = calls.iter().map(|(n, _)| n.to_string()).collect();
    assert_eq!(
        registered, covered,
        "registrierte Fragen-Commands vs. geprüfte"
    );
    for (name, args) in calls {
        let err = match t.try_call(name, args.clone()).await {
            Ok(v) => panic!(
                "{name} {args}: Schalter aus darf nicht gelingen: {}",
                v.to_string().chars().take(200).collect::<String>()
            ),
            Err(e) => e,
        };
        assert_eq!(err.code, reference.code, "{name}: {err:?}");
        assert_eq!(err.message_key, reference.message_key, "{name}: {err:?}");
    }
    assert_eq!(t.ai().await, before, "Profil unverändert");
    assert!(!out_file.exists(), "keine Exportdatei mit Schalter aus");
}

// ---------------------------------------------------------------------------------------------------------------------
// Liste (Bibliotheksdialog)

// spec: AI-031 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// Reiter „System“: alle Systemfragen der Bibliothek mit Herkunft und Version der Bibliotheksdatei; Reiter „Benutzer“: die
// Fragen des Profils; „aktiv“ folgt `ai.active_questions`. Die Frage mit Segment-Bereich trägt ihr Segment (Grundlage
// des Hinweises, 08 AI-020, Nachtrag 28.11.2026).
#[tokio::test]
async fn list_shows_system_and_user_questions_with_origin_version_and_active() {
    let t = start(true).await;
    t.profile(
        true,
        vec![value(&own_q("alpha")), value(&ui("blog-tone"))],
        &["page-type", "alpha"],
    )
    .await;
    let list = t.list().await;
    for id in SYSTEM_IDS {
        let r = row(&list, "system", id);
        assert_eq!(r["origin"], json!("system"), "{id}");
        assert_eq!(r["version"], system_file(id)["version"], "{id}");
        assert_eq!(r["active"], json!(id == "page-type"), "{id}");
        assert!(
            row_opt(&list, "user", id).is_none(),
            "{id} nicht im Reiter Benutzer"
        );
    }
    let alpha = row(&list, "user", "alpha");
    assert_eq!(alpha["origin"], json!("user"));
    assert_eq!(alpha["version"], json!("1.2.0"));
    assert_eq!(alpha["active"], json!(true));
    let blog = row(&list, "user", "blog-tone");
    assert_eq!(blog["active"], json!(false));
    assert_eq!(blog["segment"], json!("Blog"));
    assert!(row(&list, "system", "page-type")["segment"].is_null());
    assert!(alpha["segment"].is_null());
}

// ---------------------------------------------------------------------------------------------------------------------
// Fragen-Editor: Speichern und Live-Prüfung

// spec: AI-030 [M4]
// acceptance: independent
// Kriterium (1): Speichern einer ungültigen Frage (`id` mit Großbuchstaben, `predicate` mit `choices`, doppeltes Feld in
// `inputs` nach K4-92, abgeschnittenes JSON) liefert Fehler mit Feldangabe und speichert nichts – beim Speichern wie bei
// der Live-Prüfung (`dryRun`).
#[tokio::test]
async fn invalid_question_reports_field_and_saves_nothing() {
    let t = start(true).await;
    t.profile(true, vec![value(&own_q("alpha"))], &["alpha"])
        .await;
    let before = t.ai().await;
    let cases: [(String, &str); 4] = [
        (ui("invalid-uppercase-id"), "/id"),
        (ui("invalid-predicate-choices"), "choices"),
        (ui("invalid-duplicate-field"), "/inputs"),
        (own("broken.json"), ""),
    ];
    for (text, field) in &cases {
        for dry in [true, false] {
            let out = t.save(text, None, dry).await;
            assert_eq!(out["ok"], json!(false), "{field} dry={dry}: {out}");
            assert_eq!(out["saved"], json!(false), "{field} dry={dry}: {out}");
            let got = fields(&out);
            assert!(!got.is_empty(), "{field} dry={dry}: keine Fehler: {out}");
            if !field.is_empty() {
                assert!(
                    got.iter().any(|f| f.contains(*field)),
                    "Feldangabe {field} erwartet (dry={dry}): {got:?}"
                );
            }
        }
    }
    assert_eq!(t.ai().await, before, "nichts gespeichert");
}

// spec: AI-030 [M4]
// acceptance: independent
// Kriterium (1), doppelter `name`: Der Name ist eindeutig unter allen aktiven Fragen (auch gegenüber einer aktiven
// Systemfrage). Eine aktive Benutzerfrage auf den Namen der aktiven Systemfrage `page-type` umbenennen → Fehler mit
// Feldangabe `name`, nichts gespeichert.
#[tokio::test]
async fn duplicate_name_among_active_questions_is_a_save_error_at_name() {
    let t = start(true).await;
    t.profile(true, vec![value(&own_q("alpha"))], &["page-type", "alpha"])
        .await;
    let before = t.ai().await;
    for dry in [true, false] {
        let out = t
            .save(&own_q("alpha-system-name"), Some("alpha"), dry)
            .await;
        assert_eq!(out["ok"], json!(false), "dry={dry}: {out}");
        assert_eq!(out["saved"], json!(false), "dry={dry}: {out}");
        assert!(
            fields(&out).iter().any(|f| f.ends_with("name")),
            "dry={dry}: {out}"
        );
    }
    assert_eq!(t.ai().await, before);
}

// spec: AI-030 [M4]
// acceptance: independent
// Eindeutig nur unter *aktiven* Fragen: eine inaktive Frage mit gleichem Namen darf gespeichert werden; ihr Aktivieren
// neben der gleichnamigen aktiven Frage scheitert mit Feldangabe `name`, `ai.active_questions` bleibt.
#[tokio::test]
async fn same_name_allowed_while_inactive_but_activation_reports_name() {
    let t = start(true).await;
    t.profile(true, vec![value(&own_q("alpha"))], &["alpha"])
        .await;
    let saved = t.save(&own_q("beta-same-name"), None, false).await;
    assert_eq!(saved["saved"], json!(true), "{saved}");
    let out = t.activate("beta", true).await;
    assert!(!wrote(&out), "Aktivieren mit doppeltem Namen: {out:?}");
    if let Ok(v) = &out {
        assert!(fields(v).iter().any(|f| f.ends_with("name")), "{v}");
    }
    assert_eq!(t.active().await, vec!["alpha".to_string()]);
}

// spec: AI-030 [M4]
// acceptance: independent
// Live-Validierung: eine gültige Frage mit `dryRun` meldet „gültig“ und schreibt nichts; erst Speichern schreibt.
#[tokio::test]
async fn live_check_of_valid_question_writes_nothing() {
    let t = start(true).await;
    let before = t.ai().await;
    let out = t.save(&own_q("alpha"), None, true).await;
    assert_eq!(out["ok"], json!(true), "{out}");
    assert_eq!(out["saved"], json!(false), "{out}");
    assert!(fields(&out).is_empty());
    assert_eq!(t.ai().await, before);
    let out = t.save(&own_q("alpha"), None, false).await;
    assert_eq!(out["saved"], json!(true), "{out}");
    assert_eq!(t.profile_ids().await, vec!["alpha".to_string()]);
    assert!(t.active().await.is_empty(), "Speichern aktiviert nicht");
}

// spec: AI-031 [M4]
// acceptance: independent
// Versionsregel beim Speichern aus dem Editor: Änderung der `instructions` einer Nutzerfrage 1.2.0 → 1.3.0.
#[tokio::test]
async fn saving_changed_instructions_raises_minor_version() {
    let t = start(true).await;
    t.save(&own_q("alpha"), None, false).await;
    let out = t.save(&own_q("alpha-changed"), Some("alpha"), false).await;
    assert_eq!(out["saved"], json!(true), "{out}");
    assert_eq!(out["version"], json!("1.3.0"));
    let entry = t.profile_entry("alpha").await.unwrap();
    assert_eq!(entry["version"], json!("1.3.0"));
    assert_eq!(t.profile_ids().await, vec!["alpha".to_string()]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Schreibschutz der Systemfragen

// spec: AI-031 [M4]
// acceptance: independent
// Kriterium (3), Teil 1: Systemfragen sind schreibgeschützt – auf jedem schreibenden Command: Speichern unter der `id`
// einer Systemfrage (neu und als Bearbeitung), Löschen, Import mit „Ersetzen“. Nichts im Profil ändert sich, die
// Systemfrage bleibt, wie sie war.
#[tokio::test]
async fn system_questions_are_read_only_on_every_writing_command() {
    let t = start(true).await;
    let before = t.ai().await;
    let system_before = row(&t.list().await, "system", "page-type").clone();
    let modified = own_q("page-type-modified");
    for previous in [None, Some("page-type")] {
        for dry in [true, false] {
            let out = t.save(&modified, previous, dry).await;
            assert_eq!(out["saved"], json!(false), "{previous:?} dry={dry}: {out}");
            assert_eq!(out["ok"], json!(false), "{previous:?} dry={dry}: {out}");
        }
    }
    let del = t
        .try_call("ai.questionsDelete", json!({ "id": "page-type" }))
        .await;
    assert!(!wrote(&del), "Löschen einer Systemfrage: {del:?}");
    let conflict = t.import(&modified, None).await.expect("Import");
    assert_eq!(conflict["state"], json!("conflict"), "{conflict}");
    assert_eq!(conflict["canReplace"], json!(false), "{conflict}");
    let replace = t.import(&modified, Some("replace")).await;
    assert!(
        !matches!(&replace, Ok(v) if v["state"] == json!("replaced")),
        "Ersetzen einer Systemfrage: {replace:?}"
    );
    assert_eq!(t.ai().await, before, "Profil unverändert");
    assert_eq!(
        row(&t.list().await, "system", "page-type"),
        &system_before,
        "Systemfrage unverändert"
    );
}

// spec: AI-031 [M4]
// acceptance: independent
// Kriterium (3), Teil 2: „Bearbeiten“ einer Systemfrage legt die Benutzerkopie `<id>-custom` mit Namen „<Name> (custom)“
// an; die Systemfrage bleibt unverändert. Ein zweites „Bearbeiten“ legt keine zweite Kopie an. Die Kopie lässt sich
// danach im Editor ändern, die Systemfrage nicht.
#[tokio::test]
async fn edit_of_system_question_creates_custom_copy() {
    let t = start(true).await;
    let system = row(&t.list().await, "system", "page-type").clone();
    t.call("ai.questionsEditCopy", json!({ "id": "page-type" }))
        .await;
    let entry = t
        .profile_entry("page-type-custom")
        .await
        .expect("Kopie im Profil");
    assert_eq!(entry["name"], json!("AI Page Type (custom)"));
    assert_eq!(
        entry["instructions"],
        system_file("page-type")["instructions"]
    );
    assert_eq!(entry["choices"], system_file("page-type")["choices"]);
    t.call("ai.questionsEditCopy", json!({ "id": "page-type" }))
        .await;
    let ids = t.profile_ids().await;
    assert_eq!(
        ids.iter().filter(|i| *i == "page-type-custom").count(),
        1,
        "{ids:?}"
    );
    assert!(!ids.iter().any(|i| i == "page-type"), "{ids:?}");
    let list = t.list().await;
    assert_eq!(
        row(&list, "user", "page-type-custom")["origin"],
        json!("user")
    );
    assert_eq!(row(&list, "system", "page-type"), &system);

    let mut edited = entry.clone();
    edited["instructions"] = json!("Classify the page by its main purpose only.");
    let out = t
        .save(&edited.to_string(), Some("page-type-custom"), false)
        .await;
    assert_eq!(out["saved"], json!(true), "{out}");
    assert_eq!(row(&t.list().await, "system", "page-type"), &system);
}

// spec: AI-031 [M4]
// acceptance: independent
// „Kopieren“: legt eine Benutzerfrage mit neuer `id` und derselben Definition an; Original (System wie Benutzer) bleibt.
#[tokio::test]
async fn copy_creates_user_question_with_new_id_and_same_definition() {
    let t = start(true).await;
    t.profile(true, vec![value(&own_q("alpha"))], &[]).await;
    for source in ["page-type", "alpha"] {
        let before: BTreeSet<String> = t.profile_ids().await.into_iter().collect();
        t.call("ai.questionsCopy", json!({ "id": source })).await;
        let after: BTreeSet<String> = t.profile_ids().await.into_iter().collect();
        let new: Vec<&String> = after.difference(&before).collect();
        assert_eq!(new.len(), 1, "{source}: {new:?}");
        assert_ne!(new[0], source);
        assert!(!SYSTEM_IDS.contains(&new[0].as_str()));
        let copy = t.profile_entry(new[0]).await.unwrap();
        let original = if source == "page-type" {
            system_file(source)
        } else {
            value(&own_q(source))
        };
        assert_eq!(copy["instructions"], original["instructions"], "{source}");
        assert_eq!(copy["type"], original["type"], "{source}");
    }
    assert!(t.profile_entry("alpha").await.is_some());
    assert!(t.active().await.is_empty(), "Kopieren aktiviert nicht");
}

// ---------------------------------------------------------------------------------------------------------------------
// Aktivieren / Deaktivieren (K4-63, K4-98)

// spec: AI-031 [M4]
// acceptance: independent
// K4-63 und K4-98 (Kriterien 1 und 2 auf Command-Ebene): Profil mit `ai.enabled = false` ohne aktive Fragen; `page-type`
// aktivieren → `ai.active_questions = ["page-type"]`, `ai.enabled = true`, keine Definition in `ai.questions`;
// deaktivieren → `ai.active_questions` leer, `ai.enabled` bleibt `true`.
#[tokio::test]
async fn activate_system_question_writes_only_id_and_enables_ai() {
    let t = start(true).await;
    t.profile(false, vec![], &[]).await;
    assert!(!t.enabled().await);
    t.activate("page-type", true).await.expect("Aktivieren");
    let ai = t.ai().await;
    assert_eq!(ai["active_questions"], json!(["page-type"]), "{ai}");
    assert_eq!(ai["enabled"], json!(true), "K4-98: {ai}");
    assert_eq!(ai["questions"], json!([]), "K4-63: nur die id: {ai}");
    t.activate("page-type", false).await.expect("Deaktivieren");
    let ai = t.ai().await;
    assert_eq!(ai["active_questions"], json!([]), "{ai}");
    assert_eq!(ai["enabled"], json!(true), "K4-98: bleibt an: {ai}");
}

// spec: AI-031 [M4]
// acceptance: independent
// K4-98 gilt für jede im Dialog aktivierte Frage, auch eine Benutzerfrage; Deaktivieren der letzten Frage lässt
// `ai.enabled` an.
#[tokio::test]
async fn activate_user_question_enables_ai_too() {
    let t = start(true).await;
    t.profile(false, vec![value(&own_q("alpha"))], &[]).await;
    t.activate("alpha", true).await.expect("Aktivieren");
    assert_eq!(t.active().await, vec!["alpha".to_string()]);
    assert!(t.enabled().await, "K4-98");
    t.activate("alpha", false).await.expect("Deaktivieren");
    assert!(t.active().await.is_empty());
    assert!(t.enabled().await, "K4-98: bleibt an");
}

// spec: AI-031 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// Scheitert das Aktivieren (unbekannte `id`, ungültige Bildfrage im Profil, doppelter Name), wird nichts gespeichert: `ai.active_questions` und `ai.enabled` bleiben (K4-98: nur „derselbe Speichervorgang“ setzt das Feld).
#[tokio::test]
async fn failed_activation_changes_neither_active_questions_nor_enabled() {
    let t = start(true).await;
    // Ohne das Feld `image` ist eine Bildfrage ungültig (gültige sind seit 1.2 wählbar, AI-030).
    let mut broken_image = value(&ui("image-alt"));
    broken_image["inputs"] = json!(["alt"]);
    t.profile(
        false,
        vec![
            value(&own_q("alpha")),
            value(&own_q("beta-same-name")),
            broken_image,
        ],
        &["alpha"],
    )
    .await;
    let before = t.ai().await;
    for id in ["does-not-exist", "image-alt", "beta"] {
        let out = t.activate(id, true).await;
        assert!(!wrote(&out), "{id}: {out:?}");
        assert_eq!(t.ai().await, before, "{id}: Profil unverändert");
    }
}

// spec: AI-031 [M4]
// acceptance: independent
// `ai.active_questions` ohne Dubletten: zweimal aktivieren ergibt einen Eintrag; Deaktivieren entfernt die `id`
// vollständig, auch wenn das Profil (auf anderem Weg) eine Dublette enthält; andere aktive Fragen bleiben.
#[tokio::test]
async fn activation_is_idempotent_and_deactivation_removes_every_copy_of_the_id() {
    let t = start(true).await;
    t.profile(true, vec![], &[]).await;
    t.activate("page-type", true).await.unwrap();
    t.activate("page-type", true).await.unwrap();
    t.activate("soft-404", true).await.unwrap();
    let active = t.active().await;
    assert_eq!(
        active.iter().filter(|i| *i == "page-type").count(),
        1,
        "{active:?}"
    );
    assert!(active.contains(&"soft-404".to_string()));
    assert_eq!(active.len(), 2, "{active:?}");

    t.profile(true, vec![], &["page-type", "soft-404", "page-type"])
        .await;
    t.activate("page-type", false).await.unwrap();
    assert_eq!(t.active().await, vec!["soft-404".to_string()]);
}

// ---------------------------------------------------------------------------------------------------------------------
// Löschen eigener Fragen

// spec: AI-031 [M4]
// acceptance: independent
// Löschen einer eigenen, aktiven Frage entfernt sie aus `ai.questions` und aus `ai.active_questions` (eine aktive `id`
// ohne Frage wäre im nächsten KI-Lauf ein Fehler); andere Fragen bleiben. Eine unbekannte `id` ändert nichts.
#[tokio::test]
async fn deleting_active_own_question_also_deactivates_it() {
    let t = start(true).await;
    t.profile(
        true,
        vec![value(&own_q("alpha")), value(&own_q("beta-same-name"))],
        &["page-type", "alpha"],
    )
    .await;
    t.call("ai.questionsDelete", json!({ "id": "alpha" })).await;
    assert_eq!(t.profile_ids().await, vec!["beta".to_string()]);
    assert_eq!(t.active().await, vec!["page-type".to_string()]);
    let before = t.ai().await;
    let out = t
        .try_call("ai.questionsDelete", json!({ "id": "does-not-exist" }))
        .await;
    assert!(!wrote(&out), "{out:?}");
    assert_eq!(t.ai().await, before);
}

// ---------------------------------------------------------------------------------------------------------------------
// Import / Export

// spec: AI-031 [M4]
// acceptance: independent
// Kriterium (2), Teil 1: Export einer Benutzerfrage und Import derselben Datei ergibt eine identische Definition – auch
// bytegenau (Export nach Löschen und Wiederimport gleich dem ersten Export); Export in eine Datei schreibt denselben
// Text; Import derselben Datei bei vorhandener Frage ändert nichts.
#[tokio::test]
async fn export_import_round_trip_is_identical() {
    let t = start(true).await;
    t.save(&own_q("alpha"), None, false).await;
    let definition = t.profile_entry("alpha").await.unwrap();
    let first = t.export("alpha").await;
    let file = t.dir().join("alpha-export.question.json");
    let out = t
        .call("ai.questionsExport", json!({ "id": "alpha", "path": file }))
        .await;
    assert_eq!(out["text"].as_str(), Some(first.as_str()));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), first);

    let before = t.ai().await;
    let again = t.import(&first, None).await.expect("Import");
    assert!(!wrote(&Ok(again.clone())), "identische Frage: {again}");
    assert_eq!(t.ai().await, before, "identischer Import ändert nichts");

    t.call("ai.questionsDelete", json!({ "id": "alpha" })).await;
    assert!(t.profile_entry("alpha").await.is_none());
    let added = t
        .try_call("ai.questionsImport", json!({ "path": file }))
        .await
        .expect("Import aus Datei");
    assert!(wrote(&Ok(added.clone())), "{added}");
    assert_eq!(t.profile_entry("alpha").await.unwrap(), definition);
    assert_eq!(t.export("alpha").await, first, "bytegenau");
}

// spec: AI-031 [M4]
// acceptance: independent
// Export einer Systemfrage und Import derselben Datei: identisch, nichts wird angelegt.
#[tokio::test]
async fn export_import_of_system_question_is_identical() {
    let t = start(true).await;
    let before = t.ai().await;
    let text = t.export("page-type").await;
    let out = t.import(&text, None).await.expect("Import");
    assert!(!wrote(&Ok(out.clone())), "{out}");
    assert_ne!(out["state"], json!("conflict"), "{out}");
    assert_eq!(t.ai().await, before);
}

// spec: AI-031 [M4]
// acceptance: independent
// Kriterium (2), Teil 2: Import mit gleicher `id` und anderer Definition fragt „Ersetzen / als Kopie speichern“ (ohne
// vorher zu schreiben); „als Kopie“ legt `<id>-copy` an, erneut `-copy-2`; „Ersetzen“ übernimmt die Definition mit der
// Versionsregel (Minor-Erhöhung 1.2.0 → 1.3.0).
#[tokio::test]
async fn import_conflict_asks_and_copy_or_replace_resolve_it() {
    let t = start(true).await;
    t.save(&own_q("alpha"), None, false).await;
    let before = t.ai().await;
    let changed = own_q("alpha-changed");
    let ask = t.import(&changed, None).await.expect("Import");
    assert_eq!(ask["state"], json!("conflict"), "{ask}");
    assert_eq!(ask["canReplace"], json!(true), "{ask}");
    assert!(
        ask["changes"].to_string().contains("instructions"),
        "geänderte Felder: {ask}"
    );
    assert_eq!(t.ai().await, before, "Rückfrage schreibt nichts");

    t.import(&changed, Some("copy")).await.expect("als Kopie");
    let copy = t.profile_entry("alpha-copy").await.expect("alpha-copy");
    assert_eq!(
        copy["instructions"],
        value(&changed)["instructions"],
        "Kopie mit importierter Definition"
    );
    assert_eq!(
        t.profile_entry("alpha").await.unwrap()["instructions"],
        value(&own_q("alpha"))["instructions"]
    );
    t.import(&changed, Some("copy")).await.expect("als Kopie 2");
    assert!(t.profile_entry("alpha-copy-2").await.is_some());

    t.import(&changed, Some("replace")).await.expect("Ersetzen");
    let alpha = t.profile_entry("alpha").await.unwrap();
    assert_eq!(alpha["instructions"], value(&changed)["instructions"]);
    assert_eq!(alpha["version"], json!("1.3.0"));
}

// spec: AI-030 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// Import mit kaputtem JSON oder fremder Form (Profilausschnitt, Liste, leerer Text, `null`) legt nichts an und meldet
// einen Fehler; das Profil bleibt unverändert.
#[tokio::test]
async fn import_of_broken_or_foreign_json_adds_nothing() {
    let t = start(true).await;
    t.profile(true, vec![value(&own_q("alpha"))], &["alpha"])
        .await;
    let before = t.ai().await;
    for text in [
        own("broken.json"),
        own("foreign-profile.json"),
        own("list-of-questions.json"),
        String::new(),
        "null".to_string(),
    ] {
        for choice in [None, Some("copy"), Some("replace")] {
            let out = t.import(&text, choice).await;
            assert!(!wrote(&out), "{text:?} {choice:?}: {out:?}");
            if let Ok(v) = &out {
                assert!(
                    !v["errors"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .is_empty(),
                    "Fehler erwartet: {v}"
                );
            }
        }
    }
    assert_eq!(t.ai().await, before);
}

// spec: AI-030 [M4]
// acceptance: independent
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Kriterium (6): Import und Speichern einer gültigen Bildfrage → in der Benutzerbibliothek, wählbar; eine Bildfrage ohne
// Feld `image` → Fehler mit Feldangabe `inputs`, nichts gespeichert.
#[tokio::test]
async fn image_question_import_and_save_are_accepted_and_broken_ones_rejected() {
    let t = start(true).await;
    t.profile(true, vec![value(&own_q("alpha"))], &[]).await;
    let image = ui("image-alt");
    let mut broken = value(&image);
    broken["inputs"] = json!(["alt"]);
    let before = t.ai().await;
    let out = t
        .import(&broken.to_string(), None)
        .await
        .expect("Import antwortet");
    assert!(!wrote(&Ok(out.clone())), "{out}");
    assert!(
        fields(&out).iter().any(|f| f.contains("inputs")),
        "Feldangabe inputs: {out}"
    );
    let out = t.save(&image, None, true).await;
    assert_eq!(out["ok"], json!(true), "Prüfung ohne Speichern: {out}");
    assert_eq!(t.ai().await, before);

    t.import(&image, None).await.expect("Import antwortet");
    assert_eq!(t.profile_entry("image-alt").await, Some(value(&image)));
    let out = t
        .call(
            "ai.questionsActivate",
            json!({ "id": "image-alt", "active": true }),
        )
        .await;
    assert_eq!(out["ok"], json!(true), "wählbar: {out}");
    let mut second = value(&image);
    second["id"] = json!("image-alt-two");
    second["name"] = json!("Alt Text Matches Two");
    let out = t.save(&second.to_string(), None, false).await;
    assert_eq!(out["saved"], json!(true), "{out}");
}

// spec: AI-030 [M4]
// acceptance: independent
// Name eindeutig unter allen aktiven Fragen gilt für jeden Speicherweg: „Ersetzen“ beim Import einer aktiven Frage mit
// dem Namen einer anderen aktiven Frage darf keine zwei aktiven Fragen gleichen Namens hinterlassen.
#[tokio::test]
async fn import_replace_does_not_create_duplicate_active_names() {
    let t = start(true).await;
    t.profile(true, vec![value(&own_q("alpha"))], &["page-type", "alpha"])
        .await;
    let before = t.ai().await;
    let text = own_q("alpha-system-name");
    let ask = t.import(&text, None).await.expect("Import");
    assert_eq!(ask["state"], json!("conflict"), "{ask}");
    let out = t.import(&text, Some("replace")).await;
    let names = active_names(&t.list().await);
    let unique: BTreeSet<&String> = names.iter().collect();
    assert_eq!(
        unique.len(),
        names.len(),
        "doppelte Namen unter aktiven Fragen nach „Ersetzen“: {names:?}; Antwort {out:?}"
    );
    assert!(!wrote(&out), "Ersetzen mit doppeltem Namen: {out:?}");
    assert_eq!(t.ai().await, before);
}

// ---------------------------------------------------------------------------------------------------------------------
// Versionsvergleich, Hinweise

// spec: AI-031 [M4]
// acceptance: independent
// Kriterium (5), ohne Crawl-Datei: Vergleich der Systemfrage mit ihrer bearbeiteten Benutzerkopie zeigt die geänderten
// Felder (`instructions`, `name`), unveränderte (`choices`, `type`) nicht. (Vergleich mit der in der Crawl-Datei
// gespeicherten Version: `acceptance_d06_crawl.rs`.)
#[tokio::test]
async fn diff_shows_changed_fields() {
    let t = start(true).await;
    t.call("ai.questionsEditCopy", json!({ "id": "page-type" }))
        .await;
    let mut edited = t.profile_entry("page-type-custom").await.unwrap();
    edited["instructions"] = json!("Classify the page by its main purpose only.");
    t.save(&edited.to_string(), Some("page-type-custom"), false)
        .await;
    let out = t
        .call(
            "ai.questionsDiff",
            json!({ "a": { "id": "page-type" }, "b": { "id": "page-type-custom" } }),
        )
        .await;
    let changed: Vec<String> = out["changes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|c| c["field"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(changed.iter().any(|f| f.contains("instructions")), "{out}");
    assert!(changed.iter().any(|f| f.ends_with("name")), "{out}");
    assert!(!changed.iter().any(|f| f.contains("choices")), "{out}");
    assert!(!changed.iter().any(|f| f.ends_with("type")), "{out}");
}

// spec: AI-031 [M4]
// acceptance: independent
// K4-63/K4-95 an der Frage: Profileintrag `page-type` (abweichend oder gleich der Systemfrage) und `page-type` aktiv →
// die Frage trägt den Hinweis mit dem Wortlaut de/en; ohne `page-type` in `ai.active_questions` kein Hinweis.
#[tokio::test]
async fn shadowed_profile_entry_notice_at_the_question() {
    let t = start(true).await;
    let modified = value(&own_q("page-type-modified"));
    let identical = system_file("page-type");
    for (entry, active, expect) in [
        (modified.clone(), true, true),
        (identical.clone(), true, true),
        (modified, false, false),
        (identical, false, false),
    ] {
        let ids: &[&str] = if active { &["page-type"] } else { &[] };
        t.profile(true, vec![entry], ids).await;
        let list = t.list().await;
        let text = rows(&list, "page-type")
            .iter()
            .map(|r| r["notices"].to_string())
            .collect::<String>();
        assert_eq!(
            text.contains(SHADOWED_DE),
            expect,
            "active={active}: {list}"
        );
        assert_eq!(
            text.contains(SHADOWED_EN),
            expect,
            "active={active}: {list}"
        );
        let others = ["system", "user"]
            .iter()
            .flat_map(|tab| list[*tab].as_array().cloned().unwrap_or_default())
            .filter(|r| r["id"] != json!("page-type"))
            .map(|r| r["notices"].to_string())
            .collect::<String>();
        assert!(
            !others.contains(SHADOWED_EN),
            "Hinweis nur an page-type: {list}"
        );
    }
}
