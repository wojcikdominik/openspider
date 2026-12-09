//! M4-D06: Fragen-Commands des Bibliotheksdialogs und des Fragen-Editors (08 AI-030, AI-031 samt Nachträgen 28./29.11.2026).
//! Fixtures: `tests/fixtures/ai/questions-ui/*.question.json`, Systemfragen aus der eingebetteten Bibliothek
//! (`library::bundled`). Ohne Crawl: `config.get`/`config.set` arbeiten auf dem Entwurf des Fensters (das Profil des
//! nächsten Crawls).
use std::path::{Path, PathBuf};

use os_ai::run::items::{PROFILE_ENTRY_SHADOWED_DE, PROFILE_ENTRY_SHADOWED_EN};
use os_ai::run::job::{SEGMENT_AFTER_CRAWL_DE, SEGMENT_AFTER_CRAWL_EN};
use os_app::{App, AppConfig, CallCtx, CmdError};
use serde_json::{json, Value};

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(repo(&format!("tests/fixtures/ai/questions-ui/{name}"))).unwrap()
}

fn app(home: &Path) -> App {
    App::new(AppConfig::new(home)).expect("App startet")
}

async fn call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(CallCtx::for_window("main"), name, args).await
}

async fn ok(app: &App, name: &str, args: Value) -> Value {
    call(app, name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

async fn preview(app: &App, on: bool) {
    ok(
        app,
        "settings.set",
        json!({"patch": {"aiApp": {"previewEnabled": on}}}),
    )
    .await;
}

/// Abschnitt `ai` des Profils (Konfiguration des Fensters).
async fn profile_ai(app: &App) -> Value {
    ok(app, "config.get", Value::Null).await["config"]["ai"].clone()
}

async fn set_profile(app: &App, f: impl FnOnce(&mut Value)) {
    let mut dto = ok(app, "config.get", Value::Null).await;
    f(&mut dto["config"]);
    ok(app, "config.set", dto).await;
}

async fn on_app(home: &Path) -> App {
    let app = app(home);
    preview(&app, true).await;
    app
}

fn row<'a>(list: &'a Value, tab: &str, id: &str) -> &'a Value {
    list[tab]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(id))
        .unwrap_or_else(|| panic!("{tab}: {id} fehlt in {list}"))
}

fn fields(errors: &Value) -> Vec<String> {
    errors
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["field"].as_str().unwrap().to_string())
        .collect()
}

// spec: AI-031 [M4]
// Kriterium (8) (E-2 b): Schalter „KI (Vorschau)“ aus → jeder Fragen-Command antwortet mit dem Fehler der übrigen
// KI-Commands und ändert nichts.
#[tokio::test]
async fn every_questions_command_refuses_while_the_switch_is_off() {
    let home = tempfile::tempdir().unwrap();
    let app = app(home.path());
    let before = profile_ai(&app).await;
    for (name, args) in [
        ("ai.questionsList", Value::Null),
        (
            "ai.questionsSave",
            json!({"text": fixture("product-page.question.json")}),
        ),
        (
            "ai.questionsActivate",
            json!({"id": "page-type", "active": true}),
        ),
        ("ai.questionsCopy", json!({"id": "page-type"})),
        ("ai.questionsEditCopy", json!({"id": "page-type"})),
        ("ai.questionsDelete", json!({"id": "page-type"})),
        (
            "ai.questionsImport",
            json!({"text": fixture("product-page.question.json")}),
        ),
        ("ai.questionsExport", json!({"id": "page-type"})),
        (
            "ai.questionsDiff",
            json!({"a": {"id": "page-type"}, "b": {"id": "soft-404"}}),
        ),
    ] {
        let err = call(&app, name, args).await.expect_err(name);
        assert_eq!(err.message_key, "err-ai-preview-off", "{name}");
    }
    assert_eq!(profile_ai(&app).await, before);
}

// spec: AI-031 [M4]
// `ai.questionsList`: Systemfragen (eingebettet) und Benutzerfragen (Profil) mit Herkunft, Version und aktiv ja/nein.
#[tokio::test]
async fn list_shows_system_and_user_questions_with_origin_version_and_active() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let user: Value = serde_json::from_str(&fixture("product-page.question.json")).unwrap();
    set_profile(&app, |c| {
        c["ai"]["questions"] = json!([user]);
        c["ai"]["active_questions"] = json!(["product-page"]);
    })
    .await;
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    let system: Vec<&str> = list["system"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    for id in ["page-type", "search-intent", "soft-404"] {
        assert!(system.contains(&id), "{system:?}");
    }
    let pt = row(&list, "system", "page-type");
    assert_eq!(
        (
            pt["origin"].clone(),
            pt["version"].clone(),
            pt["active"].clone()
        ),
        // AI-050, Nachtrag 09.12.2026: Bibliotheksversion 1.1.0 (vorher 1.0.0).
        (json!("system"), json!("1.1.0"), json!(false))
    );
    let pp = row(&list, "user", "product-page");
    assert_eq!(
        (
            pp["origin"].clone(),
            pp["version"].clone(),
            pp["active"].clone(),
            pp["state"].clone()
        ),
        (json!("user"), json!("1.2.0"), json!(true), json!("ok"))
    );
    // Dateiform mit Pflichtfeld (K4-86).
    assert_eq!(
        pp["definition"]["inputs"][1],
        json!({"field": "title", "required": true})
    );
    assert_eq!(list["active"], json!(["product-page"]));
}

// spec: AI-030 [M4]
// Kriterium (1): ungültige Frage (Großbuchstabe in `id`, `predicate` mit `choices`, doppeltes Feld, doppelter Name
// unter den aktiven Fragen) → Fehler mit Feldangabe, nichts gespeichert.
#[tokio::test]
async fn saving_an_invalid_question_reports_the_field_and_stores_nothing() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": true}),
    )
    .await;
    let before = profile_ai(&app).await;
    for (file, field) in [
        ("invalid-uppercase-id.question.json", "/id"),
        ("invalid-predicate-choices.question.json", "/choices"),
        ("invalid-duplicate-field.question.json", "/inputs/1"),
    ] {
        let r = ok(&app, "ai.questionsSave", json!({"text": fixture(file)})).await;
        assert_eq!(
            (r["ok"].clone(), r["saved"].clone()),
            (json!(false), json!(false)),
            "{file}"
        );
        assert!(
            fields(&r["errors"]).iter().any(|f| f.starts_with(field)),
            "{file}: {r}"
        );
    }
    // Doppelter Name unter den aktiven Fragen: die Systemfrage „AI Page Type“ ist aktiv.
    ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("product-page.question.json")}),
    )
    .await;
    ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "product-page", "active": true}),
    )
    .await;
    let saved = profile_ai(&app).await;
    let mut same_name: Value =
        serde_json::from_str(&fixture("product-page.question.json")).unwrap();
    same_name["name"] = json!("AI Page Type");
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": same_name.to_string(), "previousId": "product-page"}),
    )
    .await;
    assert_eq!(r["ok"], json!(false));
    assert_eq!(fields(&r["errors"]), vec!["/name".to_string()]);
    assert_eq!(r["errors"][0]["code"], json!("name-taken"));
    assert_eq!(profile_ai(&app).await, saved);
    // Ungültiges JSON: Fehler ohne Feld, nichts gespeichert.
    let r = ok(&app, "ai.questionsSave", json!({"text": "{ nope"})).await;
    assert_eq!(r["ok"], json!(false));
    assert_ne!(before, saved);
}

// spec: AI-030 [M4]
// Live-Prüfung (`dryRun`): dieselbe Prüfung, nichts gespeichert; die Versionsregel aus AI-031 liefert die neue Version.
#[tokio::test]
async fn dry_run_validates_without_writing_and_reports_the_next_version() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("product-page.question.json")}),
    )
    .await;
    let before = profile_ai(&app).await;
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("product-page-changed.question.json"), "previousId": "product-page", "dryRun": true}),
    )
    .await;
    assert_eq!(
        (r["ok"].clone(), r["saved"].clone(), r["version"].clone()),
        (json!(true), json!(false), json!("1.3.0"))
    );
    assert_eq!(profile_ai(&app).await, before);
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("product-page-changed.question.json"), "previousId": "product-page"}),
    )
    .await;
    assert_eq!(
        (r["saved"].clone(), r["version"].clone()),
        (json!(true), json!("1.3.0"))
    );
    let ai = profile_ai(&app).await;
    assert_eq!(ai["questions"].as_array().unwrap().len(), 1);
    assert_eq!(ai["questions"][0]["version"], json!("1.3.0"));
    // Eine neue Frage mit der `id` einer vorhandenen überschreibt diese nicht.
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("product-page.question.json")}),
    )
    .await;
    assert_eq!(r["errors"][0]["code"], json!("id-taken"));
}

// spec: AI-031 [M4]
// Kriterium (2): Export einer Benutzerfrage und Import derselben Datei ergibt eine identische Definition; Import mit
// gleicher `id` und anderer Definition fragt „Ersetzen / als Kopie speichern“, „als Kopie“ legt `-copy` an.
#[tokio::test]
async fn export_import_round_trip_and_conflict_answers() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("product-page.question.json")}),
    )
    .await;
    let path = home.path().join("out").join("product-page.question.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let exported = ok(
        &app,
        "ai.questionsExport",
        json!({"id": "product-page", "path": path.to_string_lossy()}),
    )
    .await;
    assert_eq!(exported["fileName"], json!("product-page.question.json"));
    let before = profile_ai(&app).await;
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"path": path.to_string_lossy()}),
    )
    .await;
    assert_eq!(r["state"], json!("identical"));
    assert_eq!(profile_ai(&app).await, before);
    // Gelöscht und wieder importiert → identische Definition.
    ok(&app, "ai.questionsDelete", json!({"id": "product-page"})).await;
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"text": exported["text"]}),
    )
    .await;
    assert_eq!(r["state"], json!("added"));
    assert_eq!(profile_ai(&app).await["questions"], before["questions"]);

    let changed = fixture("product-page-changed.question.json");
    let r = ok(&app, "ai.questionsImport", json!({"text": changed})).await;
    assert_eq!(
        (
            r["state"].clone(),
            r["canReplace"].clone(),
            r["origin"].clone()
        ),
        (json!("conflict"), json!(true), json!("user"))
    );
    assert_eq!(
        fields(&r["changes"]),
        vec!["instructions".to_string()],
        "{r}"
    );
    assert_eq!(profile_ai(&app).await, before, "Rückfrage speichert nichts");
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"text": changed, "choice": "copy"}),
    )
    .await;
    assert_eq!(
        (r["state"].clone(), r["id"].clone()),
        (json!("copied"), json!("product-page-copy"))
    );
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"text": changed, "choice": "copy"}),
    )
    .await;
    assert_eq!(r["id"], json!("product-page-copy-2"));
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"text": changed, "choice": "replace"}),
    )
    .await;
    assert_eq!(r["state"], json!("replaced"));
    let ai = profile_ai(&app).await;
    let ids: Vec<&str> = ai["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec!["product-page", "product-page-copy", "product-page-copy-2"]
    );
    assert_eq!(
        ai["questions"][0]["version"],
        json!("1.3.0"),
        "Ersetzen mit Versionsregel"
    );
}

// spec: AI-031 [M4]
// Kriterium (3): Systemfragen sind schreibgeschützt; „Bearbeiten“ legt `<id>-custom` mit „<Name> (custom)“ an.
#[tokio::test]
async fn system_questions_are_read_only_and_edit_creates_a_custom_copy() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    let original = row(&list, "system", "page-type").clone();
    let r = ok(&app, "ai.questionsEditCopy", json!({"id": "page-type"})).await;
    assert_eq!(
        (r["id"].clone(), r["created"].clone()),
        (json!("page-type-custom"), json!(true))
    );
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    let copy = row(&list, "user", "page-type-custom");
    assert_eq!(
        copy["name"],
        json!(format!("{} (custom)", original["name"].as_str().unwrap()))
    );
    assert_eq!(copy["origin"], json!("user"));
    // Zweites „Bearbeiten“ legt nichts neu an.
    let r = ok(&app, "ai.questionsEditCopy", json!({"id": "page-type"})).await;
    assert_eq!(r["created"], json!(false));
    // Speichern mit der `id` der Systemfrage und Löschen der Systemfrage werden abgelehnt.
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": original["definition"].to_string()}),
    )
    .await;
    assert_eq!(
        (r["ok"].clone(), r["errors"][0]["code"].clone()),
        (json!(false), json!("read-only"))
    );
    let err = call(&app, "ai.questionsDelete", json!({"id": "page-type"}))
        .await
        .unwrap_err();
    assert_eq!(err.message_key, "err-ai-question-read-only");
    assert_eq!(
        row(
            &ok(&app, "ai.questionsList", Value::Null).await,
            "system",
            "page-type"
        )["definition"],
        original["definition"]
    );
    // „Kopieren“ legt `<id>-copy` an.
    let r = ok(&app, "ai.questionsCopy", json!({"id": "soft-404"})).await;
    assert_eq!(r["id"], json!("soft-404-copy"));
}

// spec: AI-031 [M4]
// Kriterium (4), Teil Profil: Aktivieren/Deaktivieren ändert `ai.active_questions`; eine Systemfrage nur mit ihrer `id`
// (08 AI-031, Nachtrag 29.11.2026, K4-63), `ai.questions` bleibt unverändert.
#[tokio::test]
async fn activating_a_system_question_writes_only_its_id() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let before = profile_ai(&app).await;
    let r = ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": true}),
    )
    .await;
    assert_eq!(r["ok"], json!(true));
    let ai = profile_ai(&app).await;
    assert_eq!(ai["active_questions"], json!(["page-type"]));
    assert_eq!(ai["questions"], before["questions"]);
    ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "search-intent", "active": true}),
    )
    .await;
    ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": false}),
    )
    .await;
    assert_eq!(
        profile_ai(&app).await["active_questions"],
        json!(["search-intent"])
    );
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    assert_eq!(row(&list, "system", "page-type")["active"], json!(false));
    assert_eq!(row(&list, "system", "search-intent")["active"], json!(true));
    // Löschen einer aktiven eigenen Frage entfernt sie auch aus `ai.active_questions`.
    ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("product-page.question.json")}),
    )
    .await;
    ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "product-page", "active": true}),
    )
    .await;
    ok(&app, "ai.questionsDelete", json!({"id": "product-page"})).await;
    let ai = profile_ai(&app).await;
    assert_eq!(ai["active_questions"], json!(["search-intent"]));
    assert_eq!(ai["questions"], json!([]));
}

// spec: AI-031 [M4]
// Kriterium (5): Versionsvergleich zweier Fassungen zeigt die geänderten Felder.
#[tokio::test]
async fn diff_shows_the_changed_fields() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    ok(&app, "ai.questionsEditCopy", json!({"id": "soft-404"})).await;
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    let mut def = row(&list, "user", "soft-404-custom")["definition"].clone();
    def["instructions"] =
        json!("The page says that the content does not exist, although the status is 200.");
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": def.to_string(), "previousId": "soft-404-custom"}),
    )
    .await;
    assert_eq!(r["saved"], json!(true), "{r}");
    let d = ok(
        &app,
        "ai.questionsDiff",
        json!({"a": {"id": "soft-404"}, "b": {"id": "soft-404-custom"}}),
    )
    .await;
    let changed: Vec<&str> = d["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["field"].as_str().unwrap())
        .collect();
    assert_eq!(changed, vec!["id", "instructions", "name", "version"]);
    assert_eq!(
        (d["a"]["source"].clone(), d["b"]["version"].clone()),
        (json!("current"), json!("1.1.0"))
    );
    // Ohne Crawl gibt es keine gespeicherten Versionen.
    let err = call(
        &app,
        "ai.questionsDiff",
        json!({"a": {"id": "soft-404", "version": "1.0.0"}, "b": {"id": "soft-404"}}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.message_key, "err-no-crawl");
}

// spec: AI-030 [M4]
// Kriterium (6) (08 AI-030, Nachtrag 28.11.2026, Kriterium (a)): Import einer Bildfrage → Fehler mit Feldangabe
// `subject` und dem Hinweis de/en, Bibliothek unverändert; ebenso Speichern im Editor. Eine Bildfrage im Profil
// (Weg (b)) erscheint mit Hinweis und ist nicht aktivierbar.
#[tokio::test]
async fn image_questions_are_rejected_on_import_and_save() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let before = profile_ai(&app).await;
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"text": fixture("image-alt.question.json")}),
    )
    .await;
    assert_eq!(r["state"], json!("invalid"));
    assert_eq!(r["errors"][0]["field"], json!("/subject"));
    assert_eq!(
        r["errors"][0]["message"],
        json!("Image questions are not supported in this version")
    );
    assert_eq!(
        r["errors"][0]["messageDe"],
        json!("Bildfragen werden in dieser Version nicht unterstützt")
    );
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("image-alt.question.json")}),
    )
    .await;
    assert_eq!(
        (r["ok"].clone(), r["errors"][0]["field"].clone()),
        (json!(false), json!("/subject"))
    );
    assert_eq!(profile_ai(&app).await, before);
    // Im Profil (über `config.set`) bleibt sie stehen, ist aber nicht wählbar.
    let image: Value = serde_json::from_str(&fixture("image-alt.question.json")).unwrap();
    set_profile(&app, |c| c["ai"]["questions"] = json!([image])).await;
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    let r = row(&list, "user", "image-alt");
    assert_eq!(r["state"], json!("image"));
    assert_eq!(
        r["notices"][0]["en"],
        json!("Image questions are not supported in this version")
    );
    let r = ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "image-alt", "active": true}),
    )
    .await;
    assert_eq!(
        (r["ok"].clone(), r["errors"][0]["field"].clone()),
        (json!(false), json!("/subject"))
    );
    assert_eq!(profile_ai(&app).await["active_questions"], json!([]));
}

// spec: AI-030 [M4]
// Kriterium (7), Kern-Teil: Fragen mit Segment-Bereich tragen ihr Segment in der Zeile (Hinweis der Oberfläche, Wortlaut
// wie `SEGMENT_AFTER_CRAWL_*`); Speichern warnt bei einem Segment, das keinem Segment des Profils exakt entspricht,
// und speichert trotzdem.
#[tokio::test]
async fn segment_questions_carry_their_segment_and_warn_on_an_inexact_name() {
    assert_eq!(
        SEGMENT_AFTER_CRAWL_DE,
        "Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten)."
    );
    assert_eq!(
        SEGMENT_AFTER_CRAWL_EN,
        "Questions limited to a segment run after the crawl (Start AI analysis)."
    );
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    set_profile(&app, |c| {
        c["segments"]["list"] = json!([{ "name": "blog", "color": "#336699", "groups": [] }]);
    })
    .await;
    let r = ok(
        &app,
        "ai.questionsSave",
        json!({"text": fixture("blog-tone.question.json")}),
    )
    .await;
    assert_eq!(r["saved"], json!(true));
    assert_eq!(
        r["warnings"],
        json!([{ "field": "/scope/segment", "kind": "segment-unknown", "segment": "Blog", "similar": "blog" }])
    );
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    assert_eq!(row(&list, "user", "blog-tone")["segment"], json!("Blog"));
    assert_eq!(list["segments"], json!(["blog"]));
}

// spec: AI-031 [M4]
// Hinweis „Profileintrag nicht verwendet“ (08 AI-031, Nachträge 29.11.2026, K4-63, K4-94, K4-95) an der Frage: nur wenn
// die Systemfrage aktiv ist, auch bei identischem Eintrag; Wortlaut wie die `notices` von `ai.decisionsRun`.
#[tokio::test]
async fn shadowed_profile_entry_is_noted_at_the_question_only_while_active() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    let same = row(&list, "system", "page-type")["definition"].clone();
    set_profile(&app, |c| c["ai"]["questions"] = json!([same])).await;
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    assert_eq!(row(&list, "system", "page-type")["notices"], json!([]));
    assert_eq!(row(&list, "user", "page-type")["state"], json!("shadowed"));
    ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": true}),
    )
    .await;
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    let want = json!([{ "kind": "profile-entry-shadowed", "de": PROFILE_ENTRY_SHADOWED_DE, "en": PROFILE_ENTRY_SHADOWED_EN }]);
    assert_eq!(row(&list, "system", "page-type")["notices"], want);
    assert_eq!(row(&list, "user", "page-type")["notices"], want);
    // Der ungenutzte Profileintrag lässt sich löschen; die Aktivierung der Systemfrage bleibt.
    ok(&app, "ai.questionsDelete", json!({"id": "page-type"})).await;
    let ai = profile_ai(&app).await;
    assert_eq!(
        (ai["questions"].clone(), ai["active_questions"].clone()),
        (json!([]), json!(["page-type"]))
    );
}

/// Benutzerfrage `product-page` (Fixture) mit anderem Namen.
fn product_named(name: &str) -> Value {
    let mut q: Value = serde_json::from_str(&fixture("product-page.question.json")).unwrap();
    q["name"] = json!(name);
    q
}

/// Fehler einer Antwort, die nichts geschrieben hat: genau ein Feldfehler `/name` (`name-taken`).
fn assert_name_taken(r: &Value) {
    assert_eq!(fields(&r["errors"]), vec!["/name".to_string()], "{r}");
    assert_eq!(r["errors"][0]["code"], json!("name-taken"), "{r}");
}

// spec: AI-030 [M4]
// Abnahme D06, B-1 (Nacharbeit N2): Import „Ersetzen“ einer aktiven Frage durch eine Definition mit dem Namen einer anderen
// aktiven Frage → Speicherfehler mit Feldangabe `name`, nichts geschrieben.
#[tokio::test]
async fn import_replace_checks_the_name_rule() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let own = product_named("Product Page");
    set_profile(&app, |c| {
        c["ai"]["questions"] = json!([own]);
        c["ai"]["active_questions"] = json!(["page-type", "product-page"]);
    })
    .await;
    let before = profile_ai(&app).await;
    let text = product_named("AI Page Type").to_string();
    let r = ok(&app, "ai.questionsImport", json!({"text": text})).await;
    assert_eq!(r["state"], json!("conflict"));
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"text": text, "choice": "replace"}),
    )
    .await;
    assert_eq!(r["state"], json!("invalid"), "{r}");
    assert_name_taken(&r);
    assert_eq!(profile_ai(&app).await, before);
}

// spec: AI-030 [M4]
// Nachbarweg Import „als Kopie speichern“: steht die `id` der Kopie schon in `ai.active_questions` und trägt eine andere
// aktive Frage denselben Namen → Fehler `name`, nichts geschrieben.
#[tokio::test]
async fn import_copy_checks_the_name_rule() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    set_profile(&app, |c| {
        c["ai"]["questions"] = json!([product_named("Product Page")]);
        c["ai"]["active_questions"] = json!(["product-page", "product-page-copy"]);
    })
    .await;
    let before = profile_ai(&app).await;
    let changed = fixture("product-page-changed.question.json");
    let r = ok(
        &app,
        "ai.questionsImport",
        json!({"text": changed, "choice": "copy"}),
    )
    .await;
    assert_eq!(r["state"], json!("invalid"), "{r}");
    assert_name_taken(&r);
    assert_eq!(profile_ai(&app).await, before);
}

// spec: AI-030 [M4]
// Nachbarweg „Kopieren“: Kopie `soft-404-copy` steht schon in `ai.active_questions`, die Systemfrage „AI Soft 404“ ist aktiv
// → Fehler `name`, nichts geschrieben.
#[tokio::test]
async fn copy_checks_the_name_rule() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    set_profile(&app, |c| {
        c["ai"]["active_questions"] = json!(["soft-404", "soft-404-copy"])
    })
    .await;
    let before = profile_ai(&app).await;
    let r = ok(&app, "ai.questionsCopy", json!({"id": "soft-404"})).await;
    assert_eq!(r["ok"], json!(false), "{r}");
    assert_name_taken(&r);
    assert_eq!(profile_ai(&app).await, before);
}

// spec: AI-030 [M4]
// Nachbarweg „Bearbeiten“: die Benutzerkopie `soft-404-custom` („AI Soft 404 (custom)“) steht schon in
// `ai.active_questions`, eine andere aktive Frage heißt genauso → Fehler `name`, keine Kopie angelegt.
#[tokio::test]
async fn edit_copy_checks_the_name_rule() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    set_profile(&app, |c| {
        c["ai"]["questions"] = json!([product_named("AI Soft 404 (custom)")]);
        c["ai"]["active_questions"] = json!(["product-page", "soft-404-custom"]);
    })
    .await;
    let before = profile_ai(&app).await;
    let r = ok(&app, "ai.questionsEditCopy", json!({"id": "soft-404"})).await;
    assert_eq!(
        (r["ok"].clone(), r["created"].clone()),
        (json!(false), json!(false)),
        "{r}"
    );
    assert_name_taken(&r);
    assert_eq!(profile_ai(&app).await, before);
}

// spec: AI-030 [M4]
// Nachbarweg „Aktivieren“: eine Frage, deren Name schon unter den aktiven vorkommt, wird nicht aktiviert (Fehler `name`).
#[tokio::test]
async fn activate_checks_the_name_rule() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    set_profile(&app, |c| {
        c["ai"]["enabled"] = json!(true);
        c["ai"]["questions"] = json!([product_named("AI Page Type")]);
        c["ai"]["active_questions"] = json!(["page-type"]);
    })
    .await;
    let before = profile_ai(&app).await;
    let r = ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "product-page", "active": true}),
    )
    .await;
    assert_eq!(r["ok"], json!(false), "{r}");
    assert_name_taken(&r);
    assert_eq!(profile_ai(&app).await, before);
}

/// Einträge der Systemfrage `page-type` 1.1.0 (AI-050, Nachtrag 09.12.2026; vorher 1.0.0) je Status in der Crawl-Datei
/// (nach dem Lauf, Datei geschlossen gelesen).
#[allow(clippy::disallowed_types, clippy::disallowed_methods)]
fn page_type_entries(path: &Path) -> std::collections::BTreeMap<String, u64> {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::status_counts(f.conn(), "page-type", "1.1.0").unwrap()
}

/// Hilfen der KI-Lauf-Tests von M4-D05 (ai-mock, App mit Schlüssel auf den Mock, gecrawlte KI-Fixture-Site).
#[path = "ai_run_support.rs"]
mod run_support;

// spec: AI-031 [M4]
// 08 AI-031, Nachtrag 30.11.2026 (K4-98), Kriterien (a) und (b): Profil mit `ai.enabled = false` und ohne aktive Fragen;
// `page-type` im Bibliotheksdialog aktivieren → `ai.active_questions = ["page-type"]` und `ai.enabled = true`, ein KI-Lauf
// legt danach Einträge an und sendet an `/v1/decisions` (ai-mock). Weg: statt eines Crawls mit automatischer Ausführung der
// kürzeste vorhandene Weg über die gecrawlte KI-Fixture-Site, in der App geöffnet, und „KI-Analyse starten“
// (`ai.decisionsRun`, dieselbe Auflösung `resolve_active_questions` wie die Warteschlange). Danach deaktivieren → Liste
// leer, `ai.enabled` bleibt `true`.
#[tokio::test]
async fn activating_switches_ai_on_and_the_run_resolves_the_question() {
    use run_support::*;
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = os_model::CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.extraction.structured_data.json_ld = true;
    assert!(!cfg.ai.enabled && cfg.ai.active_questions.is_empty());
    let path = crawled(dir.path(), &cfg).await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    let ai = profile_ai(&app).await;
    assert_eq!(
        (ai["enabled"].clone(), ai["active_questions"].clone()),
        (json!(false), json!([]))
    );

    let r = ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": true}),
    )
    .await;
    assert_eq!(r["ok"], json!(true));
    let ai = profile_ai(&app).await;
    assert_eq!(ai["active_questions"], json!(["page-type"]));
    assert_eq!(ai["enabled"], json!(true));
    assert_eq!(ai["questions"], json!([]), "nur die id (K4-63)");

    let system = os_ai::decisions::library::bundled().unwrap();
    let page_type = system.iter().find(|q| q.id == "page-type").unwrap();
    grant(&app, &[serde_json::to_value(page_type).unwrap()]);
    let op = ok(
        &app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await;
    let status = wait_op(&app, &op).await;
    assert_eq!(status.state, os_app::dto::OpState::Done, "{status:?}");
    assert!(
        mock.decisions() > 0,
        "Mock-Log ohne /v1/decisions: {:?}",
        mock.log()
    );
    let entries: u64 = page_type_entries(&path).values().sum();
    assert!(entries > 0, "keine Einträge für page-type");

    let r = ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": false}),
    )
    .await;
    assert_eq!(r["ok"], json!(true));
    let ai = profile_ai(&app).await;
    assert_eq!(
        (ai["active_questions"].clone(), ai["enabled"].clone()),
        (json!([]), json!(true))
    );
}
