//! M4-D06b: Ausführung je Frage (08 AI-035, Dropdown „Ausführung“ im Fragen-Editor). Sie steht im Profil unter
//! `ai.routing.<id>`, nicht in der Fragendatei. Fixtures: `tests/fixtures/ai/questions-ui/*.question.json`. Ohne Crawl:
//! `config.get`/`config.set` arbeiten auf dem Entwurf des Fensters.
use std::path::{Path, PathBuf};

use os_ai::catalog::TaskDefaults;
use os_ai::decisions::routing::RoutingSetting;
use os_app::commands::ai_consent::{profile_question_fields, routed_question_flows};
use os_app::commands::ai_run::config_for_run;
use os_app::dto::ai::AiRunModel;
use os_app::{App, AppConfig, CallCtx};
use os_model::config::{AiAppSettings, ModelChoice, QuestionRouting, QuestionRoutingMode};
use os_model::CrawlConfig;
use serde_json::{json, Value};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/questions-ui")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

async fn ok(app: &App, name: &str, args: Value) -> Value {
    app.dispatch(CallCtx::for_window("main"), name, args)
        .await
        .unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

async fn on_app(home: &Path) -> App {
    let app = App::new(AppConfig::new(home)).expect("App startet");
    ok(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"previewEnabled": true}}}),
    )
    .await;
    app
}

async fn profile_ai(app: &App) -> Value {
    ok(app, "config.get", Value::Null).await["config"]["ai"].clone()
}

async fn set_ai(app: &App, f: impl FnOnce(&mut Value)) {
    let mut dto = ok(app, "config.get", Value::Null).await;
    f(&mut dto["config"]["ai"]);
    ok(app, "config.set", dto).await;
}

fn claude() -> Value {
    json!({"mode": "structured-output",
           "model": {"provider": "anthropic", "model": "claude-haiku-5-5", "endpoint": "messages"}})
}

// spec: AI-035 [M4]
// spec: AI-031 [M4]
// Die Ausführung landet im Profil unter der `id`, nicht in der Definition und nicht im Export; die Version bleibt. Ohne
// Angabe bleibt sie beim nächsten Speichern erhalten, „automatisch“ entfernt den Eintrag.
#[tokio::test]
async fn routing_is_stored_in_the_profile_and_not_in_the_question_file() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let text = fixture("product-page.question.json");
    let saved = ok(
        &app,
        "ai.questionsSave",
        json!({"text": text, "routing": claude()}),
    )
    .await;
    assert_eq!(saved["saved"], json!(true), "{saved}");
    let version = saved["version"].clone();
    let ai = profile_ai(&app).await;
    assert_eq!(ai["routing"], json!({"product-page": claude()}));
    assert!(ai["questions"][0].get("routing").is_none(), "{ai}");
    let exported = ok(&app, "ai.questionsExport", json!({"id": "product-page"})).await;
    let file: Value = serde_json::from_str(exported["text"].as_str().unwrap()).unwrap();
    assert_eq!(file, ai["questions"][0]);
    let list = ok(&app, "ai.questionsList", Value::Null).await;
    assert_eq!(list["routing"], json!({"product-page": claude()}));

    let again = ok(
        &app,
        "ai.questionsSave",
        json!({"text": text, "previousId": "product-page"}),
    )
    .await;
    assert_eq!(again["version"], version);
    assert_eq!(
        profile_ai(&app).await["routing"],
        json!({"product-page": claude()})
    );
    ok(
        &app,
        "ai.questionsSave",
        json!({"text": text, "previousId": "product-page", "routing": {"mode": "automatic"}}),
    )
    .await;
    let ai = profile_ai(&app).await;
    assert!(
        ai["routing"].as_object().is_none_or(|r| r.is_empty()),
        "{ai}"
    );
}

// spec: AI-035 [M4]
// „strukturierte Ausgabe“ ohne Modell bzw. mit einem Decisions-Modell → Feldfehler, nichts gespeichert; die Live-Prüfung
// schreibt nie.
#[tokio::test]
async fn an_unusable_model_is_a_field_error_and_dry_run_writes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let before = profile_ai(&app).await;
    let text = fixture("product-page.question.json");
    for routing in [
        json!({"mode": "structured-output"}),
        json!({"mode": "structured-output",
               "model": {"provider": "openai", "model": "gpt-6-luna", "endpoint": "decisions"}}),
        json!({"mode": "structured-output",
               "model": {"provider": "openai", "model": "x", "endpoint": "unknown"}}),
    ] {
        let r = ok(
            &app,
            "ai.questionsSave",
            json!({"text": text, "routing": routing}),
        )
        .await;
        assert_eq!(r["ok"], json!(false), "{r}");
        assert_eq!(r["errors"][0]["field"], "/routing/model", "{r}");
        assert_eq!(r["errors"][0]["code"], "routing-model", "{r}");
    }
    let dry = ok(
        &app,
        "ai.questionsSave",
        json!({"text": text, "routing": claude(), "dryRun": true}),
    )
    .await;
    assert_eq!(dry["ok"], json!(true), "{dry}");
    assert_eq!(profile_ai(&app).await, before);
}

// spec: AI-035 [M4]
// Geänderte `id`: die Ausführung zieht mit um. Löschen entfernt sie. Ein übrig gebliebener Eintrag ohne Frage stört
// Liste, Aktivieren und Speichern nicht und gilt nicht für eine neue Frage gleicher `id`; die Ausführung einer Systemfrage
// bleibt unberührt.
#[tokio::test]
async fn routing_follows_rename_and_delete_and_leftovers_do_no_harm() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let leftover = json!({"mode": "structured-output"});
    set_ai(&app, |ai| {
        ai["routing"] = json!({"product-page": leftover, "gone": leftover,
                               "page-type": {"mode": "decisions-api"}});
    })
    .await;
    ok(&app, "ai.questionsList", Value::Null).await;
    let activated = ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": true}),
    )
    .await;
    assert_eq!(activated["ok"], json!(true), "{activated}");

    let text = fixture("product-page.question.json");
    ok(&app, "ai.questionsSave", json!({"text": text})).await;
    let routing = profile_ai(&app).await["routing"].clone();
    assert!(routing.get("product-page").is_none(), "{routing}");
    assert_eq!(routing["gone"]["mode"], "structured-output");

    ok(
        &app,
        "ai.questionsSave",
        json!({"text": text, "previousId": "product-page", "routing": claude()}),
    )
    .await;
    let mut renamed: Value = serde_json::from_str(&text).unwrap();
    renamed["id"] = json!("shop-page");
    ok(
        &app,
        "ai.questionsSave",
        json!({"text": renamed.to_string(), "previousId": "product-page"}),
    )
    .await;
    let routing = profile_ai(&app).await["routing"].clone();
    assert_eq!(routing["shop-page"], claude());
    assert!(routing.get("product-page").is_none(), "{routing}");

    ok(&app, "ai.questionsDelete", json!({"id": "shop-page"})).await;
    let routing = profile_ai(&app).await["routing"].clone();
    assert!(routing.get("shop-page").is_none(), "{routing}");
    assert_eq!(routing["page-type"], json!({"mode": "decisions-api"}));
}

fn choice(provider: &str, model: &str, endpoint: &str) -> ModelChoice {
    ModelChoice {
        provider: provider.into(),
        model: model.into(),
        endpoint: endpoint.into(),
    }
}

/// Zwei aktive Seitenfragen: `product-page` mit fester Ausführung, `blog-tone` automatisch.
fn config(routing: QuestionRouting) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = ["product-page", "blog-tone"]
        .map(|n| serde_json::from_str(&fixture(&format!("{n}.question.json"))).unwrap())
        .to_vec();
    cfg.ai.active_questions = vec!["product-page".into(), "blog-tone".into()];
    cfg.ai.routing.insert("product-page".into(), routing);
    cfg
}

fn routings(cfg: &CrawlConfig) -> Vec<RoutingSetting> {
    os_ai::run::items::active_questions(cfg, &[])
        .0
        .into_iter()
        .map(|q| q.routing)
        .collect()
}

// spec: AI-035 [M4]
// spec: AI-018 [M4]
// Der Lauf nimmt die Ausführung aus dem Profil; die Datenflussübersicht nennt den eigenen Empfänger der Frage mit ihren
// Feldern, die übrigen Fragen bleiben unter der Modellwahl der Aufgabe. Ein unvollständiger Eintrag einer aktiven Frage
// wechselt nicht still auf „automatisch“.
#[test]
fn run_and_data_flow_use_the_routing_of_the_profile() {
    let defaults = TaskDefaults::bundled().unwrap();
    let settings = AiAppSettings::default();
    let structured = QuestionRouting {
        mode: QuestionRoutingMode::StructuredOutput,
        model: Some(choice("anthropic", "claude-haiku-5-5", "messages")),
    };
    let cfg = config(structured);
    let got = routings(&cfg);
    assert!(matches!(&got[0], RoutingSetting::StructuredOutput { model }
        if model.provider == "anthropic" && model.model == "claude-haiku-5-5"));
    assert_eq!(got[1], RoutingSetting::Automatic);

    let flows = routed_question_flows(&cfg, &settings, &defaults);
    assert_eq!(flows.len(), 1, "{flows:?}");
    assert_eq!(flows[0].provider, "anthropic");
    assert_eq!(flows[0].task, "decision");
    assert_eq!(flows[0].api.as_deref(), Some("messages"));
    let fixed = os_ai::decisions::format::parse(&fixture("product-page.question.json")).unwrap();
    let auto = os_ai::decisions::format::parse(&fixture("blog-tone.question.json")).unwrap();
    assert_eq!(flows[0].fields, fixed.field_set());
    let rest = profile_question_fields(&cfg);
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].fields, auto.field_set());

    let decisions = config(QuestionRouting {
        mode: QuestionRoutingMode::DecisionsApi,
        model: None,
    });
    assert_eq!(routings(&decisions)[0], RoutingSetting::DecisionsApi);
    let flows = routed_question_flows(&decisions, &settings, &defaults);
    assert_eq!(flows[0].provider, "openai");
    assert_eq!(flows[0].api.as_deref(), Some("decisions"));

    let broken = config(QuestionRouting {
        mode: QuestionRoutingMode::StructuredOutput,
        model: None,
    });
    let (questions, errors) = os_ai::run::items::active_questions(&broken, &[]);
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].def.id, "blog-tone");
    assert!(errors[0].starts_with("product-page: "), "{errors:?}");
}

// spec: AI-035 [M4]
// spec: AI-018 [M4]
// Der Dialog „Datenfluss bestätigen“ fragt nach dem Anbieter der festen Ausführung und nimmt die Einwilligung an; eine
// Zeile je Empfänger und Aufgabe.
#[tokio::test]
async fn consent_dialog_asks_for_the_provider_of_a_fixed_routing() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    let cfg = config(QuestionRouting {
        mode: QuestionRoutingMode::StructuredOutput,
        model: Some(choice("anthropic", "claude-haiku-5-5", "messages")),
    });
    set_ai(&app, |ai| *ai = serde_json::to_value(&cfg.ai).unwrap()).await;
    let view = ok(&app, "ai.consentStatus", Value::Null).await;
    let keys: Vec<Value> = view["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["row"]["key"].clone())
        .collect();
    let mut recipients: Vec<String> = keys
        .iter()
        .map(|k| format!("{}|{}", k["provider"], k["task"]))
        .collect();
    let count = recipients.len();
    recipients.sort();
    recipients.dedup();
    assert_eq!(recipients.len(), count, "{view}");
    let anthropic = keys
        .iter()
        .find(|k| k["provider"] == "anthropic")
        .unwrap_or_else(|| panic!("Anthropic fehlt: {view}"));
    let after = ok(&app, "ai.consentGrant", json!({"grant": [anthropic]})).await;
    assert!(
        after["requests"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["row"]["key"]["provider"] != "anthropic"),
        "{after}"
    );
}

// spec: AI-035 [M4]
// spec: AI-038 [M4]
// „Refusals mit anderem Modell erneut versuchen“: Das Modell des Laufs geht der festen Ausführung vor; ohne Modell des
// Laufs bleibt sie.
#[test]
fn the_model_of_a_run_overrides_the_fixed_routing() {
    let cfg = config(QuestionRouting {
        mode: QuestionRoutingMode::DecisionsApi,
        model: None,
    });
    assert_eq!(
        routings(&config_for_run(&cfg, None))[0],
        RoutingSetting::DecisionsApi
    );
    let model: AiRunModel = serde_json::from_value(
        json!({"provider": "anthropic", "model": "claude-haiku-5-5", "endpoint": "messages"}),
    )
    .unwrap();
    let run = config_for_run(&cfg, Some(&model));
    assert_eq!(routings(&run), vec![RoutingSetting::Automatic; 2]);
    assert_eq!(
        run.ai.tasks["decision"].model.as_ref().unwrap().provider,
        "anthropic"
    );
}

// spec: AI-035 [M4]
// spec: AI-031 [M4]
// `ai.questionsRouting`: Ausführung einer mitgelieferten Frage ohne Kopie und ohne Änderung der Frage; dieselbe
// Modellprüfung wie beim Speichern; „automatisch“ entfernt den Eintrag; unbekannte `id` → Fehler. Lauf und Einwilligung
// richten sich danach.
#[tokio::test]
async fn routing_of_a_system_question_is_set_without_a_copy() {
    let home = tempfile::tempdir().unwrap();
    let app = on_app(home.path()).await;
    ok(
        &app,
        "ai.questionsActivate",
        json!({"id": "page-type", "active": true}),
    )
    .await;
    let before = ok(&app, "ai.questionsList", Value::Null).await;

    for routing in [
        json!({"mode": "structured-output"}),
        json!({"mode": "structured-output",
               "model": {"provider": "openai", "model": "gpt-6-luna", "endpoint": "decisions"}}),
    ] {
        let r = ok(
            &app,
            "ai.questionsRouting",
            json!({"id": "page-type", "routing": routing}),
        )
        .await;
        assert_eq!(r["ok"], json!(false), "{r}");
        assert_eq!(r["errors"][0]["field"], "/routing/model", "{r}");
        assert_eq!(r["errors"][0]["code"], "routing-model", "{r}");
    }
    assert_eq!(ok(&app, "ai.questionsList", Value::Null).await, before);

    let set = ok(
        &app,
        "ai.questionsRouting",
        json!({"id": "page-type", "routing": claude()}),
    )
    .await;
    assert_eq!(set["ok"], json!(true), "{set}");
    assert_eq!(set["routing"], json!({"page-type": claude()}));
    let ai = profile_ai(&app).await;
    assert_eq!(ai["routing"], json!({"page-type": claude()}));
    assert_eq!(ai["questions"], json!([]), "keine Kopie");
    let after = ok(&app, "ai.questionsList", Value::Null).await;
    assert_eq!(after["system"], before["system"], "Frage unverändert");
    let consent = ok(&app, "ai.consentStatus", Value::Null).await;
    assert!(
        consent["requests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["row"]["key"]["provider"] == "anthropic"),
        "{consent}"
    );

    ok(
        &app,
        "ai.questionsRouting",
        json!({"id": "page-type", "routing": {"mode": "automatic"}}),
    )
    .await;
    assert_eq!(ok(&app, "ai.questionsList", Value::Null).await, before);

    let unknown = app
        .dispatch(
            CallCtx::for_window("main"),
            "ai.questionsRouting",
            json!({"id": "gone", "routing": {"mode": "decisions-api"}}),
        )
        .await
        .unwrap_err();
    assert_eq!(unknown.message_key, "err-ai-question-unknown");
}
