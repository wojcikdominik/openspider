//! Unabhängige Abnahme M4-D06b (Formular des Fragen-Editors) auf Command-Ebene: Speichern mit Ausführung, Export ohne
//! Ausführung, Datenfluss und Einwilligung, ungültige Eingaben.
//! acceptance: independent
//!
//! Soll aus `docs/spec/08-ai.md` AI-018, AI-030, AI-031, AI-032 und AI-035 mit Nachträgen. Dazu die Festlegung des
//! Orchestrators vom 27.12.2026 (steht nicht in der Spec): Die Ausführung je Frage liegt im Profil unter
//! `ai.routing.<Frage-ID>` und nicht in der Fragendatei; ohne Eintrag gilt „automatisch“. Vom Code wurden Command-Namen,
//! Argumente und Antwortformen übernommen. Es wird nichts gesendet; kein Test startet einen KI-Lauf.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use os_app::dto::CmdError;
use os_app::{App, AppConfig, CallCtx};
use os_fetch::secrets::MemorySecretStore;
use serde_json::{json, Value};

const HAIKU: &str = "claude-haiku-5-5";

fn repo(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

/// Fixture `tests/fixtures/ai/questions-ui-acceptance/<name>.question.json`.
fn fixture(name: &str) -> Value {
    let path = repo(&format!(
        "tests/fixtures/ai/questions-ui-acceptance/{name}.question.json"
    ));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

/// „immer strukturierte Ausgabe mit Modell X“.
fn structured(provider: &str, model: &str, endpoint: &str) -> Value {
    json!({
        "mode": "structured-output",
        "model": { "provider": provider, "model": model, "endpoint": endpoint }
    })
}

fn haiku() -> Value {
    structured("anthropic", HAIKU, "messages")
}

fn decisions() -> Value {
    json!({ "mode": "decisions-api" })
}

/// `alpha` mit anderen Eingabefeldern.
fn alpha_with(inputs: Value) -> Value {
    let mut q = fixture("alpha");
    q["inputs"] = inputs;
    q
}

/// Zweite Seitenfrage mit eigener `id`, eigenem Namen und eigenen Feldern.
fn beta_with(inputs: Value) -> Value {
    let mut q = alpha_with(inputs);
    q["id"] = json!("beta");
    q["name"] = json!("Beta Check");
    q
}

struct T {
    app: App,
    _home: tempfile::TempDir,
}

/// App mit Schalter „KI“ an und Testschlüsseln (erfunden, nur im Arbeitsspeicher) für `keys`.
async fn start(keys: &[&str]) -> T {
    let home = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    for k in keys {
        secrets.set(&format!("ai.{k}"), &format!("sk-TEST-D06B-{k}-000000"));
    }
    let app = App::new(AppConfig::new(home.path()).with_secrets(secrets)).expect("App startet");
    let t = T { app, _home: home };
    t.call(
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": true } } }),
    )
    .await;
    t
}

impl T {
    async fn try_call(&self, name: &str, args: Value) -> Result<Value, CmdError> {
        self.app
            .dispatch(CallCtx::for_window("main"), name, args)
            .await
    }

    async fn call(&self, name: &str, args: Value) -> Value {
        self.try_call(name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }

    async fn ai(&self) -> Value {
        self.call("config.get", Value::Null).await["config"]["ai"].clone()
    }

    async fn set_ai(&self, f: impl FnOnce(&mut Value)) {
        let mut dto = self.call("config.get", Value::Null).await;
        f(&mut dto["config"]["ai"]);
        self.call("config.set", dto).await;
    }

    /// Profil mit den Fragen `questions`, davon `active` aktiv.
    async fn profile(&self, questions: Vec<Value>, active: &[&str]) {
        self.set_ai(|ai| {
            ai["enabled"] = json!(true);
            ai["questions"] = json!(questions);
            ai["active_questions"] = json!(active);
        })
        .await;
    }

    /// Eintrag `ai.routing.<id>` des Profils.
    async fn routing(&self, id: &str) -> Option<Value> {
        self.ai().await["routing"].get(id).cloned()
    }

    async fn try_save(
        &self,
        q: &Value,
        previous: Option<&str>,
        routing: Option<Value>,
        dry: bool,
    ) -> Result<Value, CmdError> {
        let mut args = json!({ "text": q.to_string(), "dryRun": dry });
        if let Some(p) = previous {
            args["previousId"] = json!(p);
        }
        if let Some(r) = routing {
            args["routing"] = r;
        }
        self.try_call("ai.questionsSave", args).await
    }

    /// Speichert und erwartet Erfolg.
    async fn save(&self, q: &Value, previous: Option<&str>, routing: Option<Value>) -> Value {
        let out = self
            .try_save(q, previous, routing, false)
            .await
            .unwrap_or_else(|e| panic!("ai.questionsSave: {e:?}"));
        assert_eq!(out["saved"], json!(true), "{out}");
        out
    }

    async fn export(&self, id: &str) -> String {
        self.call("ai.questionsExport", json!({ "id": id })).await["text"]
            .as_str()
            .expect("Exporttext")
            .to_string()
    }

    async fn consent(&self) -> Value {
        self.call("ai.consentStatus", Value::Null).await
    }

    /// Bestätigt alle offenen Anfragen mit den Schlüsseln, die der Dialog zeigt.
    async fn grant_shown(&self) {
        let view = self.consent().await;
        let keys: Vec<Value> = list(&view, "requests")
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        assert!(!keys.is_empty(), "keine offene Anfrage: {view}");
        self.call("ai.consentGrant", json!({ "grant": keys })).await;
    }
}

/// Ausführung aus einem Profileintrag; ein fehlender Eintrag ist „automatisch“ (Festlegung des Orchestrators).
fn mode(entry: Option<&Value>) -> String {
    entry
        .and_then(|e| e["mode"].as_str())
        .unwrap_or("automatic")
        .to_string()
}

fn list<'a>(view: &'a Value, key: &str) -> &'a Vec<Value> {
    view[key]
        .as_array()
        .unwrap_or_else(|| panic!("`{key}` fehlt: {view}"))
}

fn set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|s| s.to_string()).collect()
}

fn key_fields(row: &Value) -> BTreeSet<String> {
    list(&row["key"], "fields")
        .iter()
        .map(|f| f.as_str().unwrap().to_string())
        .collect()
}

/// Zeile der Datenflusstabelle für `decision` beim Anbieter.
fn row<'a>(view: &'a Value, provider: &str) -> Option<&'a Value> {
    list(view, "rows")
        .iter()
        .find(|r| r["key"]["task"] == "decision" && r["key"]["provider"] == provider)
}

/// Offene Anfrage des Dialogs „Datenfluss bestätigen“ für `decision` beim Anbieter (deren Tabellenzeile).
fn request<'a>(view: &'a Value, provider: &str) -> Option<&'a Value> {
    list(view, "requests")
        .iter()
        .map(|r| &r["row"])
        .find(|r| r["key"]["task"] == "decision" && r["key"]["provider"] == provider)
}

fn cell(view: &Value, row: &Value, column: &str) -> String {
    let i = list(view, "columns")
        .iter()
        .position(|c| c == column)
        .unwrap_or_else(|| panic!("Spalte {column} fehlt: {view}"));
    row["cells"][i].as_str().unwrap_or_default().to_string()
}

fn error_fields(out: &Value) -> Vec<String> {
    list(out, "errors")
        .iter()
        .map(|e| e["field"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Abgelehnt ist ein Speichern mit Fehlerliste oder ein Fehler des Commands.
fn rejected(out: &Result<Value, CmdError>) -> bool {
    match out {
        Err(_) => true,
        Ok(v) => {
            v["ok"] == json!(false) && v["saved"] == json!(false) && !error_fields(v).is_empty()
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Ablage der Ausführung

// spec: AI-035
// spec: AI-030
// acceptance: independent
// Jeder Wert des Dropdowns „Ausführung“ steht nach dem Speichern unter `ai.routing.<id>`, die Definition im Profil enthält
// ihn nicht, und die Liste der Fragen nennt ihn. Die Live-Prüfung (`dryRun`) schreibt nichts.
#[tokio::test]
async fn saving_stores_the_execution_in_the_profile_and_not_in_the_definition() {
    let t = start(&[]).await;
    let alpha = fixture("alpha");
    for (routing, want) in [
        (haiku(), "structured-output"),
        (decisions(), "decisions-api"),
        (json!({ "mode": "automatic" }), "automatic"),
    ] {
        let before = t.ai().await;
        let dry = t
            .try_save(&alpha, None, Some(routing.clone()), true)
            .await
            .expect("Live-Prüfung");
        assert_eq!(dry["saved"], json!(false), "{dry}");
        assert_eq!(t.ai().await, before, "Live-Prüfung schreibt nichts");

        let previous = (want != "structured-output").then_some("alpha");
        t.save(&alpha, previous, Some(routing.clone())).await;
        let entry = t.routing("alpha").await;
        assert_eq!(mode(entry.as_ref()), want);
        if want == "structured-output" {
            assert_eq!(entry.unwrap()["model"], routing["model"], "Modell X");
        }
        let ai = t.ai().await;
        assert_eq!(
            ai["questions"],
            json!([alpha]),
            "Definition ohne Ausführung und unverändert"
        );
        let view = t.call("ai.questionsList", Value::Null).await;
        assert_eq!(mode(view["routing"].get("alpha")), want, "{view}");
    }
}

// spec: AI-035
// acceptance: independent
// „automatisch“ ist der Standard: Eine neue Frage ohne Angabe der Ausführung ist „automatisch“.
#[tokio::test]
async fn a_new_question_runs_automatically() {
    let t = start(&[]).await;
    t.save(&fixture("alpha"), None, None).await;
    assert_eq!(mode(t.routing("alpha").await.as_ref()), "automatic");
    let view = t.call("ai.questionsList", Value::Null).await;
    assert_eq!(mode(view["routing"].get("alpha")), "automatic");
}

// spec: AI-035
// acceptance: independent
// Ein Speichern ohne Angabe zur Ausführung lässt sie stehen: beim Ändern der Anweisung und beim Umbenennen der `id`. Sonst
// ginge die Frage ohne Zutun des Nutzers an einen anderen Anbieter. Andere Fragen bleiben unberührt.
#[tokio::test]
async fn saving_without_execution_keeps_it_for_this_question() {
    let t = start(&[]).await;
    t.save(&fixture("alpha"), None, Some(haiku())).await;
    t.save(&beta_with(json!(["title"])), None, Some(decisions()))
        .await;

    t.save(&fixture("alpha-changed"), Some("alpha"), None).await;
    assert_eq!(t.routing("alpha").await, Some(haiku()));

    let mut renamed = fixture("alpha-changed");
    renamed["id"] = json!("gamma");
    t.save(&renamed, Some("alpha"), None).await;
    assert_eq!(
        t.routing("gamma").await,
        Some(haiku()),
        "Ausführung folgt der umbenannten Frage"
    );
    assert_eq!(t.routing("beta").await, Some(decisions()));
}

// spec: AI-031
// spec: AI-035
// acceptance: independent
// Inhaltliche Änderungen sind `instructions`, `choices`, `levels`, `inputs`, `type` (und `params`, `subject`). Die Ausführung
// gehört nicht dazu: Die Version bleibt.
#[tokio::test]
async fn changing_only_the_execution_keeps_the_version() {
    let t = start(&[]).await;
    let alpha = fixture("alpha");
    t.save(&alpha, None, None).await;
    for routing in [haiku(), decisions(), json!({ "mode": "automatic" })] {
        let out = t.save(&alpha, Some("alpha"), Some(routing)).await;
        assert_eq!(out["version"], json!("1.2.0"), "{out}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Export und Import

// spec: AI-031
// spec: AI-030
// spec: AI-035
// acceptance: independent
// Export ohne Ausführung: Die Datei ist bytegleich mit dem Export derselben Frage ohne Ausführung und enthält weder einen
// zusätzlichen Schlüssel noch das Modell. Der Import in einem anderen Profil ergibt dieselbe Definition, Ausführung
// „automatisch“.
#[tokio::test]
async fn export_does_not_contain_the_execution() {
    let t = start(&[]).await;
    let alpha = fixture("alpha");
    t.save(&alpha, None, None).await;
    let plain = t.export("alpha").await;
    t.save(&alpha, Some("alpha"), Some(haiku())).await;
    assert_eq!(t.routing("alpha").await, Some(haiku()));

    let text = t.export("alpha").await;
    assert_eq!(text, plain, "Export hängt nicht von der Ausführung ab");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), alpha);
    for word in ["routing", "structured-output", HAIKU, "anthropic"] {
        assert!(!text.contains(word), "{word} in der Fragendatei: {text}");
    }

    let other = start(&[]).await;
    other
        .call("ai.questionsImport", json!({ "text": text }))
        .await;
    assert_eq!(other.ai().await["questions"], json!([alpha]));
    assert_eq!(mode(other.routing("alpha").await.as_ref()), "automatic");
}

// spec: AI-030
// acceptance: independent
// Die Ausführung ist kein Feld des Fragenformats: Eine Fragendatei mit `routing` wird abgelehnt und ändert nichts.
#[tokio::test]
async fn a_question_file_with_execution_is_rejected() {
    let t = start(&[]).await;
    let mut q = fixture("alpha");
    q["routing"] = haiku();
    let before = t.ai().await;
    let saved = t.try_save(&q, None, None, false).await;
    assert!(rejected(&saved), "{saved:?}");
    let _ = t
        .try_call("ai.questionsImport", json!({ "text": q.to_string() }))
        .await;
    assert_eq!(t.ai().await, before, "nichts gespeichert");
}

// ---------------------------------------------------------------------------------------------------------------------
// Ungültige Eingaben

// spec: AI-035
// acceptance: independent
// „Immer strukturierte Ausgabe mit Modell X“ braucht ein Modell, das strukturierte Ausgabe liefert. Ohne Modell, mit dem
// Endpunkt der Decisions API oder der Embeddings und mit einem unbekannten Wert wird nichts gespeichert.
#[tokio::test]
async fn invalid_execution_is_rejected_and_saves_nothing() {
    let t = start(&[]).await;
    let alpha = fixture("alpha");
    t.profile(vec![alpha.clone()], &["alpha"]).await;
    let before = t.ai().await;
    let changed = fixture("alpha-changed");
    for routing in [
        json!({ "mode": "structured-output" }),
        structured("openai", "gpt-6-luna", "decisions"),
        structured("openai", "text-embedding-3-small", "embeddings"),
        json!({ "mode": "sometimes" }),
    ] {
        for dry in [true, false] {
            let out = t
                .try_save(&changed, Some("alpha"), Some(routing.clone()), dry)
                .await;
            assert!(rejected(&out), "{routing} dry={dry}: {out:?}");
            assert_eq!(t.ai().await, before, "{routing} dry={dry}");
        }
    }
}

// spec: AI-030
// spec: AI-032
// acceptance: independent
// Was sich im Formular eingeben lässt, prüft der Kern mit Feldangabe: Höchstlänge 1 bis 20.000 und nur für `page_text`,
// Pflichtfeld nur `true`/`false`, bekannte Felder, kein Feld doppelt, `alt` nicht bei Seitenfragen.
#[tokio::test]
async fn invalid_inputs_report_the_field_and_save_nothing() {
    let t = start(&[]).await;
    let before = t.ai().await;
    for inputs in [
        json!(["title", { "field": "page_text", "max_chars": 0 }]),
        json!(["title", { "field": "page_text", "max_chars": 20001 }]),
        json!(["title", { "field": "page_text", "max_chars": "abc" }]),
        json!([{ "field": "title", "max_chars": 100 }]),
        json!([{ "field": "title", "required": "yes" }]),
        json!(["title", "keywords"]),
        json!(["title", { "field": "title", "required": true }]),
        json!(["title", "alt"]),
        json!([]),
    ] {
        for dry in [true, false] {
            let out = t
                .try_save(&alpha_with(inputs.clone()), None, None, dry)
                .await
                .expect("Prüfergebnis");
            assert_eq!(out["ok"], json!(false), "{inputs}: {out}");
            assert_eq!(out["saved"], json!(false), "{inputs}: {out}");
            assert!(
                error_fields(&out).iter().any(|f| f.starts_with("/inputs")),
                "{inputs}: Feldangabe unter /inputs erwartet: {out}"
            );
        }
        assert_eq!(t.ai().await, before, "{inputs}");
    }
    for ok in [
        json!([{ "field": "page_text", "max_chars": 1 }]),
        json!([{ "field": "page_text", "max_chars": 20000, "required": true }]),
    ] {
        let out = t
            .try_save(&alpha_with(ok.clone()), None, None, true)
            .await
            .expect("Prüfergebnis");
        assert_eq!(out["ok"], json!(true), "{ok}: {out}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Datenfluss und Einwilligung

// spec: AI-018
// spec: AI-035
// acceptance: independent
// „je Aufgabe Anbieter, Modell, Endpunkt-Host …, übertragene Felder“; „Die angezeigten Felder entsprechen exakt den
// gesendeten“. `alpha` geht fest an Anthropic, `beta` automatisch an die Decisions API: zwei Empfänger, jeder nur mit den
// Feldern seiner Frage.
#[tokio::test]
async fn consent_names_each_recipient_with_exactly_its_fields() {
    let t = start(&["openai", "anthropic"]).await;
    t.profile(
        vec![
            alpha_with(json!(["url", "title", "h1"])),
            beta_with(json!(["url", { "field": "page_text", "max_chars": 2000 }])),
        ],
        &["alpha", "beta"],
    )
    .await;
    t.set_ai(|ai| ai["routing"] = json!({ "alpha": haiku() }))
        .await;

    let view = t.consent().await;
    let claude = request(&view, "anthropic").unwrap_or_else(|| panic!("Anthropic fehlt: {view}"));
    assert_eq!(key_fields(claude), set(&["url", "title", "h1"]), "{claude}");
    assert!(cell(&view, claude, "Model").contains(HAIKU));
    assert!(cell(&view, claude, "Host").contains("anthropic"));
    let openai = request(&view, "openai").unwrap_or_else(|| panic!("OpenAI fehlt: {view}"));
    assert_eq!(key_fields(openai), set(&["url", "page_text"]), "{openai}");
}

// spec: AI-018
// spec: AI-035
// acceptance: independent
// Geht jede aktive Frage fest an Anthropic, erhält OpenAI nichts; die Übersicht nennt OpenAI für `decision` dann nicht. Eine
// inaktive Frage mit eigener Ausführung nennt keinen Empfänger.
#[tokio::test]
async fn consent_lists_no_recipient_that_gets_nothing() {
    let t = start(&["openai", "anthropic", "openrouter"]).await;
    t.profile(
        vec![
            alpha_with(json!(["url", "title"])),
            beta_with(json!(["url", "h1"])),
        ],
        &["alpha"],
    )
    .await;
    t.set_ai(|ai| {
        ai["routing"] = json!({
            "alpha": haiku(),
            "beta": structured("openrouter", "openai/gpt-6-luna", "chat-completions"),
        });
    })
    .await;
    let view = t.consent().await;
    assert!(row(&view, "anthropic").is_some(), "{view}");
    assert!(row(&view, "openai").is_none(), "{view}");
    assert!(row(&view, "openrouter").is_none(), "{view}");
}

// spec: AI-018
// spec: AI-035
// acceptance: independent
// „Die Einwilligung gilt je (Anbieter, Aufgabentyp, Feldmenge)“: Nach der Einwilligung für OpenAI fragt die Umstellung der
// Frage auf Anthropic erneut; zurück auf „automatisch“ ist nichts mehr offen, weil die Einwilligung für OpenAI weiter gilt.
#[tokio::test]
async fn switching_the_recipient_asks_for_consent_again() {
    let t = start(&["openai", "anthropic"]).await;
    let alpha = fixture("alpha");
    t.profile(vec![alpha.clone()], &["alpha"]).await;
    assert!(request(&t.consent().await, "openai").is_some());
    t.grant_shown().await;
    assert!(list(&t.consent().await, "requests").is_empty());

    t.save(&alpha, Some("alpha"), Some(haiku())).await;
    let view = t.consent().await;
    assert!(
        request(&view, "anthropic").is_some(),
        "neuer Empfänger, neue Anfrage: {view}"
    );
    assert!(request(&view, "openai").is_none(), "{view}");

    t.save(&alpha, Some("alpha"), Some(json!({ "mode": "automatic" })))
        .await;
    let view = t.consent().await;
    assert!(list(&view, "requests").is_empty(), "{view}");
}

// spec: AI-018
// spec: AI-035
// acceptance: independent
// Strukturierte Ausgabe bei OpenAI läuft über Responses: `Stored by Provider` ist dort fest `no (store: false)`
// (Nachtrag 24.11.2026, Q00).
#[tokio::test]
async fn structured_output_at_openai_shows_the_storage_of_responses() {
    let t = start(&["openai"]).await;
    t.profile(vec![fixture("alpha")], &["alpha"]).await;
    t.set_ai(|ai| {
        ai["routing"] = json!({ "alpha": structured("openai", "gpt-6-luna", "responses") })
    })
    .await;
    let view = t.consent().await;
    let r = row(&view, "openai").unwrap_or_else(|| panic!("OpenAI fehlt: {view}"));
    assert_eq!(cell(&view, r, "Stored by Provider"), "no (store: false)");
}
