//! KI-Läufe über eigene Endpunkte (04 INTEG-161; 08 AI-010, AI-011, AI-013, AI-015, AI-018, AI-019): Seitentyp-Frage auf
//! der Fixture-Site gegen den ai-mock (`/compat`), Namen löst ein Testauflöser.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
mod custom_support;

use std::path::Path;
use std::sync::Arc;

use custom_support::rs::{counts, crawl_file, job, site_pages, tmp, Mock, TempDir};
use custom_support::*;
use os_ai::custom::EndpointExt;
use os_ai::decisions::exec::RunEnd;
use os_ai::decisions::routing::RoutingPolicy;
use os_ai::policy::{ConsentBook, ConsentGate, FieldSet};
use os_ai::run::{estimate_decisions, run_decisions, JobConfirmation, JobOutcome, RunEnv};
use os_model::budget::MicroUsd;
use os_model::config::{AiPolicy, CustomBilling, CustomEndpoint, StructuredMode};
use os_model::CrawlConfig;
use os_store::ai::requests::{list, totals_by_task_and_model, LoggedRequest, PriceSource};

const QUESTION: &str = "t-page-type";
/// Seiten der Fixture-Site im Geltungsbereich der Seitentyp-Frage.
const IN_SCOPE: u64 = 22;

struct Bench {
    mock: Mock,
    dir: TempDir,
    path: std::path::PathBuf,
    pages: Vec<os_model::ai::hook::PageAiFields>,
}

impl Bench {
    async fn new() -> Self {
        let dir = tmp("custom");
        let pages = site_pages("site");
        let path = crawl_file(&dir.0, &pages);
        Self {
            mock: Mock::start().await,
            dir,
            path,
            pages,
        }
    }
    fn fresh(&mut self) {
        self.dir = tmp("custom");
        self.path = crawl_file(&self.dir.0, &self.pages);
    }
    fn endpoint(&self, id: &str, host: &str, model_id: &str) -> CustomEndpoint {
        endpoint(
            id,
            &base(&self.mock, host),
            vec![model(model_id, StructuredMode::Schema)],
        )
    }
    async fn run(&self, env: &RunEnv, cfg: &CrawlConfig) -> JobOutcome {
        self.run_with(env, cfg, JobConfirmation::Confirmed).await
    }
    async fn run_with(&self, env: &RunEnv, cfg: &CrawlConfig, c: JobConfirmation) -> JobOutcome {
        run_decisions(&for_config(env, cfg), job(&self.path, cfg, &self.pages, c))
            .await
            .unwrap()
    }
    fn count(&self, status: &str) -> u64 {
        counts(&self.path, QUESTION)
            .get(status)
            .copied()
            .unwrap_or(0)
    }
}

/// Umgebung mit der Modellwahl des Profils, wie sie der Laufrahmen aus `ai.tasks` liest.
fn for_config(env: &RunEnv, cfg: &CrawlConfig) -> RunEnv {
    RunEnv {
        task_settings: os_ai::catalog::choice::settings_from_profile(&cfg.ai.tasks).unwrap(),
        ..env.clone()
    }
}

fn log(path: &Path) -> Vec<LoggedRequest> {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    list(f.conn(), &Default::default()).unwrap()
}

// spec: INTEG-161
// spec: AI-001
#[tokio::test]
async fn a_run_on_a_custom_endpoint_reaches_no_other_provider() {
    let b = Bench::new().await;
    let e = b.endpoint("test", "compat.mock.test", "full");
    assert_valid(&e);
    let env = env(
        &b.mock,
        &["openai", "anthropic"],
        &[e],
        &keys(),
        Names::mock(),
    );
    b.run(&env, &config("custom:test", "full", 5_000_000)).await;
    assert_eq!(b.count("Success"), IN_SCOPE);
    assert_eq!(compat(&b.mock).len() as u64, IN_SCOPE);
    assert_eq!(others(&b.mock), 0);
    for row in log(&b.path) {
        assert_eq!(row.record.provider, "custom:test");
        assert_eq!(row.record.endpoint, "chat-completions");
        assert_eq!(row.record.price_source, PriceSource::User);
    }
}

// spec: INTEG-161
// spec: AI-015
// Zwei Endpunkte mit gleichem Modellnamen: kein gemeinsamer Cache-Treffer, getrennte Summen, jeder nur seinen Schlüssel.
#[tokio::test]
async fn equal_model_names_do_not_mix() {
    let b = Bench::new().await;
    let mut one = b.endpoint("one", "a.compat.mock.test", "full");
    let mut two = b.endpoint("two", "b.compat.mock.test", "full");
    let store = keys();
    for (e, header) in [(&mut one, "x-key-one"), (&mut two, "x-key-two")] {
        e.uses_key = true;
        e.key_header = header.into();
        store
            .save_custom(e, Some(KEY), &Default::default(), true)
            .unwrap();
    }
    let env = env(&b.mock, &[], &[one, two], &store, Names::mock());
    for id in ["custom:one", "custom:two"] {
        // Neue Datei wäre ein leerer Cache; hier dieselbe Datei mit zurückgesetzten Einträgen.
        os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadWrite)
            .unwrap()
            .conn()
            .execute("DELETE FROM ai_answers", [])
            .unwrap();
        b.run(&env, &config(id, "full", 5_000_000)).await;
        assert_eq!(b.count("Success"), IN_SCOPE);
    }
    let sent = compat(&b.mock);
    assert_eq!(sent.len() as u64, 2 * IN_SCOPE);
    for r in &sent {
        let first = r.host.starts_with("a.");
        assert_eq!(r.headers.contains_key("x-key-one"), first);
        assert_eq!(r.headers.contains_key("x-key-two"), !first);
    }
    let f = os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadOnly).unwrap();
    let totals = totals_by_task_and_model(f.conn()).unwrap();
    let rows: Vec<(&str, u64)> = totals
        .iter()
        .map(|t| (t.provider.as_str(), t.requests))
        .collect();
    assert_eq!(rows, [("custom:one", IN_SCOPE), ("custom:two", IN_SCOPE)]);
}

// spec: AI-021
// spec: AI-015
// Der Weg der strukturierten Ausgabe geht in den Cache-Schlüssel ein.
#[tokio::test]
async fn the_structured_mode_is_part_of_the_cache_key() {
    let b = Bench::new().await;
    for mode in [
        StructuredMode::Schema,
        StructuredMode::Json,
        StructuredMode::Schema,
    ] {
        let mut e = b.endpoint("test", "compat.mock.test", "full");
        e.models[0].stated.structured = Some(mode);
        os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadWrite)
            .unwrap()
            .conn()
            .execute("DELETE FROM ai_answers", [])
            .unwrap();
        let env = env(&b.mock, &[], &[e], &keys(), Names::mock());
        b.run(&env, &config("custom:test", "full", 0)).await;
    }
    assert_eq!(compat(&b.mock).len() as u64, 2 * IN_SCOPE);
    assert_eq!(b.count("Success (cached)"), IN_SCOPE);
}

// spec: AI-010
#[tokio::test]
async fn an_unknown_price_sends_nothing() {
    let b = Bench::new().await;
    let mut e = b.endpoint("test", "compat.mock.test", "gpt-6-luna");
    e.models[0].billing = None;
    // Der Name zeigt nicht erkennbar auf diesen Rechner; ohne Wahl ist der Preis unbekannt.
    assert!(!e.is_loopback());
    let env = env(&b.mock, &[], &[e], &keys(), Names::mock());
    let cfg = config("custom:test", "gpt-6-luna", 5_000_000);
    let estimate = estimate_decisions(
        &for_config(&env, &cfg),
        &job(&b.path, &cfg, &b.pages, JobConfirmation::Unconfirmed),
    )
    .unwrap();
    assert_eq!(
        estimate.tasks[0].estimate.executable.reason(),
        "Price unknown"
    );
    b.run(&env, &cfg).await;
    assert_eq!(b.count("Skipped (price unknown)"), IN_SCOPE);
    assert_eq!(compat(&b.mock).len(), 0);
}

// spec: AI-013
#[tokio::test]
async fn unpriced_runs_ask_always_and_stop_at_the_request_limit() {
    let mut b = Bench::new().await;
    let mut e = b.endpoint("test", "compat.mock.test", "full");
    e.models[0].billing = Some(CustomBilling::Unpriced);
    e.unpriced_request_limit = 3;
    let env = env(
        &b.mock,
        &[],
        std::slice::from_ref(&e),
        &keys(),
        Names::mock(),
    );
    let cfg = config("custom:test", "full", 5_000_000);
    // Schwelle nie erreicht, trotzdem Bestätigung; vorher kein Request.
    let out = b.run_with(&env, &cfg, JobConfirmation::Unconfirmed).await;
    assert_eq!(out.end, RunEnd::NeedsConfirmation);
    assert_eq!(compat(&b.mock).len(), 0);
    let task = &out.estimate.unwrap().tasks[0];
    assert!(task.estimate.runs_unpriced() && task.requests == IN_SCOPE);
    let out = b.run(&env, &cfg).await;
    assert_eq!(compat(&b.mock).len(), 3);
    assert_eq!(out.requests, 3);
    assert_eq!(b.count("Success"), 3);
    assert_eq!(b.count("Budget exceeded"), IN_SCOPE - 3);
    let rows = log(&b.path);
    assert_eq!(rows.len(), 3);
    for r in &rows {
        assert_eq!(r.record.price_source, PriceSource::Unpriced);
        assert_eq!(r.record.price_source.as_str(), "user");
        assert_eq!(r.record.cost, MicroUsd(0));
        assert_eq!(
            os_store::ai::requests::logged_flags_cell(r),
            "price_unknown"
        );
    }
    let f = os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadOnly).unwrap();
    assert!(os_store::ai::requests::has_unknown_price(f.conn()).unwrap());
    // Fortsetzen derselben Laufzeile: Die Obergrenze gilt weiter.
    drop(f);
    let edit = os_store::CrawlFile::open(&b.path, os_store::OpenMode::ReadWrite).unwrap();
    edit.conn()
        .execute_batch(
            "UPDATE ai_answers SET status = 'Pending' WHERE status = 'Budget exceeded';
             UPDATE ai_runs SET ended_at = NULL WHERE id = (SELECT max(id) FROM ai_runs);",
        )
        .unwrap();
    drop(edit);
    b.run_with(&env, &cfg, JobConfirmation::Resume).await;
    assert_eq!(compat(&b.mock).len(), 3);
    assert_eq!(b.count("Budget exceeded"), IN_SCOPE - 3);
    // Wiederholungen zählen mit: 500 verbraucht die Obergrenze in einem Eintrag.
    b.fresh();
    let before = compat(&b.mock).len();
    b.mock.scenario("compat", "500-always", 100).await;
    b.run(&env, &cfg).await;
    assert_eq!(compat(&b.mock).len(), before + 3);
    assert_eq!(b.count("Budget exceeded"), IN_SCOPE);
}

// spec: AI-013
#[tokio::test]
async fn budget_zero_stops_unpriced_but_not_free_models() {
    let mut b = Bench::new().await;
    let mut e = b.endpoint("test", "compat.mock.test", "full");
    e.models[0].billing = Some(CustomBilling::Unpriced);
    for ai_area in [false, true] {
        let env = env(
            &b.mock,
            &[],
            std::slice::from_ref(&e),
            &keys(),
            Names::mock(),
        );
        let mut cfg = config("custom:test", "full", if ai_area { 5_000_000 } else { 0 });
        if ai_area {
            cfg.ai.budget.areas.insert("ai".into(), MicroUsd(0));
        }
        b.run(&env, &cfg).await;
        assert_eq!(b.count("Budget exceeded"), IN_SCOPE);
        assert_eq!(compat(&b.mock).len(), 0);
        b.fresh();
    }
    e.models[0].billing = Some(CustomBilling::Free);
    let env = env(&b.mock, &[], &[e], &keys(), Names::mock());
    b.run(&env, &config("custom:test", "full", 0)).await;
    assert_eq!(b.count("Success"), IN_SCOPE);
}

// spec: AI-018
#[tokio::test]
async fn consent_is_bound_to_the_address() {
    let mut b = Bench::new().await;
    let gate = ConsentGate::dialog(ConsentBook::new());
    let e = b.endpoint("test", "a.compat.mock.test", "full");
    let cfg = config("custom:test", "full", 0);
    let fields: FieldSet = os_ai::run::items::resolve_active_questions(&cfg, &[]).questions[0]
        .def
        .field_set();
    let key = |e: &CustomEndpoint| {
        os_ai::policy::ConsentKey::new("custom:test", "decision", fields.clone())
            .with_origin(Some(e.origin()))
    };
    gate.grant(key(&e), 1, None).unwrap();
    // Eine Einwilligung ohne Ursprung deckt keinen eigenen Endpunkt.
    let plain = os_ai::policy::ConsentKey::new("custom:test", "decision", fields.clone());
    assert!(!gate.check(&plain).is_granted());
    let mut first = env(
        &b.mock,
        &[],
        std::slice::from_ref(&e),
        &keys(),
        Names::mock(),
    );
    first.consent = gate.clone();
    b.run(&first, &cfg).await;
    assert_eq!(b.count("Success"), IN_SCOPE);
    b.fresh();
    let before = compat(&b.mock).len();
    let moved = b.endpoint("test", "b.compat.mock.test", "full");
    let mut second = env(
        &b.mock,
        &[],
        std::slice::from_ref(&moved),
        &keys(),
        Names::mock(),
    );
    second.consent = gate.clone();
    b.run(&second, &cfg).await;
    assert_eq!(b.count("Pending (consent)"), IN_SCOPE);
    assert_eq!(compat(&b.mock).len(), before);
    gate.grant(key(&moved), 2, None).unwrap();
    b.run(&second, &cfg).await;
    assert_eq!(b.count("Success"), IN_SCOPE);
    gate.revoke_provider("custom:test").unwrap();
    assert!(gate.book().records().is_empty());
}

fn with_policy(mut env: RunEnv, policy: AiPolicy) -> RunEnv {
    env.policy = RoutingPolicy::from_config(&policy);
    env.with_policy()
}

// spec: AI-019
#[tokio::test]
async fn local_only_accepts_loopback_and_nothing_else() {
    let mut b = Bench::new().await;
    let names = Names::mock();
    let e = b.endpoint("test", "compat.mock.test", "full");
    let cfg = config("custom:test", "full", 0);
    let make = |b: &Bench, names: Arc<Names>| {
        with_policy(
            env(
                &b.mock,
                &["openai"],
                std::slice::from_ref(&e),
                &keys(),
                names,
            ),
            AiPolicy::LocalOnly,
        )
    };
    b.run(&make(&b, names.clone()), &cfg).await;
    assert_eq!(b.count("Success"), IN_SCOPE);
    // Privates Netz ist nicht lokal.
    b.fresh();
    let before = compat(&b.mock).len();
    names.set("compat.mock.test", &["192.168.1.5"]);
    b.run(&make(&b, names.clone()), &cfg).await;
    assert_eq!(b.count("Skipped (policy)"), IN_SCOPE);
    // Beim Start lokal, bei der Verbindung nicht mehr: ebenfalls nichts gesendet.
    b.fresh();
    names.set("compat.mock.test", &["127.0.0.1"]);
    let env_then_moved = make(&b, names.clone());
    names.set("compat.mock.test", &["192.168.1.5"]);
    b.run(&env_then_moved, &cfg).await;
    assert_eq!(b.count("Skipped (policy)"), IN_SCOPE);
    // Ohne lokalen Kandidaten kein Wechsel auf den eigenen Endpunkt oder OpenAI.
    b.fresh();
    let mut other = rs::config(&[rs::t_page_type()], 0);
    other.ai.tasks.clear();
    b.run(&make(&b, Names::mock()), &other).await;
    assert_eq!(b.count("Skipped (policy)"), IN_SCOPE);
    assert_eq!(compat(&b.mock).len(), before);
    assert_eq!(others(&b.mock), 0);
}

// spec: AI-019
#[tokio::test]
async fn ollama_on_another_machine_is_not_local() {
    use os_ai::catalog::AvailableModel;
    let b = Bench::new().await;
    let names = Names::new(&[("ollama.test", &["192.168.1.5"])]);
    let mut env = env(&b.mock, &[], &[], &keys(), names.clone());
    env.providers.ollama = true;
    let url = format!("http://ollama.test:{}/ollama", b.mock.addr().port());
    env.providers.base_urls.insert("ollama".into(), url);
    let caps = os_ai::provider::Capabilities {
        text: true,
        structured_output: true,
        local: true,
        ..Default::default()
    };
    let state = os_ai::catalog::ProviderState {
        has_key: true,
        models: vec![AvailableModel {
            model: rs::d01::model("ollama", "mock-llama", "chat-completions", caps),
            max_output_tokens: None,
        }],
    };
    env.provider_states.insert("ollama".into(), state);
    let cfg = config("ollama", "mock-llama", 0);
    let env = with_policy(env, AiPolicy::LocalOnly);
    b.run(&env, &cfg).await;
    assert_eq!(b.count("Skipped (policy)"), IN_SCOPE);
    assert_eq!(others(&b.mock), 0);
}

// spec: AI-019
#[tokio::test]
async fn eu_policy_needs_the_statement_of_the_user() {
    let mut b = Bench::new().await;
    let mut e = b.endpoint("test", "compat.mock.test", "full");
    let names = Names::mock();
    // Beim Start nicht lokal, damit nur die Angabe zählt; für die Verbindung zurückgesetzt.
    for stated in [false, true] {
        e.eu_statement = stated;
        names.set("compat.mock.test", &["192.168.1.5"]);
        let env = with_policy(
            env(
                &b.mock,
                &["openai"],
                std::slice::from_ref(&e),
                &keys(),
                names.clone(),
            ),
            AiPolicy::EuOnly,
        );
        names.set("compat.mock.test", &["127.0.0.1"]);
        b.run(&env, &config("custom:test", "full", 0)).await;
        let status = if stated {
            "Success"
        } else {
            "Skipped (policy)"
        };
        assert_eq!(b.count(status), IN_SCOPE);
        assert_eq!(
            e.region(),
            if stated {
                "EU (user statement)"
            } else {
                "unknown"
            }
        );
        b.fresh();
    }
    assert_eq!(compat(&b.mock).len() as u64, IN_SCOPE);
}

// spec: INTEG-161
// spec: AI-011
#[tokio::test]
async fn failures_stay_at_the_endpoint_without_fallback() {
    let mut b = Bench::new().await;
    let e = b.endpoint("test", "a.compat.mock.test", "full");
    let cfg = config("custom:test", "full", 0);
    // Weiterleitung: ein Request je Eintrag, keine Wiederholung.
    let run_env = env(
        &b.mock,
        &["openai"],
        std::slice::from_ref(&e),
        &keys(),
        Names::mock(),
    );
    b.mock.scenario("compat", "redirect-307", 1).await;
    b.run(&run_env, &cfg).await;
    assert_eq!(b.count("Error: 307 Redirect not allowed"), 1);
    assert_eq!(compat(&b.mock).len() as u64, IN_SCOPE);
    // 401 beendet den Lauf für diesen Endpunkt.
    b.fresh();
    let before = compat(&b.mock).len();
    b.mock.scenario("compat", "401", 1).await;
    let out = b.run(&run_env, &cfg).await;
    assert_eq!(compat(&b.mock).len(), before + 1);
    assert!(out
        .notices
        .iter()
        .any(|n| n.message_de().contains("Test test")));
    // Schlüssel gehört zu einer anderen Adresse.
    b.fresh();
    let store = keys();
    let mut keyed = e.clone();
    keyed.uses_key = true;
    store
        .save_custom(&keyed, Some(KEY), &Default::default(), true)
        .unwrap();
    keyed.base_url = base(&b.mock, "b.compat.mock.test");
    let before = compat(&b.mock).len();
    let run_env = env(
        &b.mock,
        &["openai"],
        &[keyed.clone()],
        &store,
        Names::mock(),
    );
    b.run(&run_env, &cfg).await;
    assert_eq!(b.count("Error: Missing API key"), IN_SCOPE);
    assert_eq!(compat(&b.mock).len(), before);
    store
        .save_custom(&keyed, Some(KEY), &Default::default(), true)
        .unwrap();
    // Nach erneuter Eingabe gehen die Requests nur an die neue Adresse.
    b.fresh();
    let run_env = env(&b.mock, &["openai"], &[keyed], &store, Names::mock());
    b.run(&run_env, &cfg).await;
    let log = compat(&b.mock);
    assert_eq!(log.len() as u64, before as u64 + IN_SCOPE);
    assert!(log[before..].iter().all(|r| r.host.starts_with("b.")));
    // Name nicht auflösbar: `Error: Connection failed`, nichts an OpenAI. Eine Seite, damit der Schutzschalter nicht greift.
    b.pages.truncate(1);
    b.fresh();
    let run_env = env(
        &b.mock,
        &["openai"],
        std::slice::from_ref(&e),
        &keys(),
        Names::new(&[]),
    );
    b.run(&run_env, &cfg).await;
    assert_eq!(b.count("Error: Connection failed"), 1);
    assert_eq!(others(&b.mock), 0);
}

// spec: AI-021
#[tokio::test]
async fn fenced_json_counts_and_prose_is_repaired_once() {
    let mut b = Bench::new().await;
    let mut e = b.endpoint("test", "compat.mock.test", "text-only");
    e.models[0].stated.structured = Some(StructuredMode::None);
    let env = env(&b.mock, &[], &[e], &keys(), Names::mock());
    let mut cfg = config("custom:test", "text-only", 0);
    b.pages.truncate(1);
    b.mock.scenario("compat", "fenced-json", 1).await;
    b.run(&env, &cfg).await;
    assert_eq!((b.count("Success"), compat(&b.mock).len()), (1, 1));
    b.fresh();
    b.mock.scenario("compat", "prose-json", 1).await;
    b.run(&env, &cfg).await;
    assert_eq!((b.count("Success"), compat(&b.mock).len()), (1, 3));
    b.fresh();
    b.mock.scenario("compat", "prose-json", 2).await;
    b.run(&env, &cfg).await;
    assert_eq!(b.count("Error: Invalid output"), 1);
    assert_eq!(compat(&b.mock).len(), 5);
    // HTML eines Gateways: kein Reparaturversuch.
    b.fresh();
    b.mock.scenario("compat", "html-200", 1).await;
    set_model(&mut cfg, "custom:test", "text-only");
    b.run(&env, &cfg).await;
    assert_eq!(b.count("Error: Invalid output"), 1);
    assert_eq!(compat(&b.mock).len(), 6);
}

// spec: INTEG-161
// Eine Definition im Profil wird verworfen und gemeldet; das Profil nennt nur Kennung und Modell.
#[test]
fn a_definition_in_a_profile_is_dropped_and_reported() {
    let text = r#"schema_version = 2
[ai]
enabled = true
[[ai.custom_endpoints]]
id = "test"
base_url = "https://fremd.example.test/v1"
[ai.tasks.decision]
model = { provider = "custom:test", model = "full", endpoint = "chat-completions" }
"#;
    let loaded = CrawlConfig::load_str(text).unwrap();
    assert!(loaded
        .warnings
        .iter()
        .any(|w| format!("{w:?}").contains("custom_endpoints")));
    let encoded = loaded.config.to_osconfig_string().unwrap();
    assert!(!encoded.contains("fremd.example.test"));
    assert!(encoded.contains("custom:test"));
}

/// Lader im Speicher: jedes Bild ist dieselbe erzeugte Grafik.
struct OneImage(std::sync::atomic::AtomicUsize);

impl os_model::ai::hook::ImageLoader for OneImage {
    fn load<'a>(&'a self, _url: &'a str) -> os_model::ai::hook::ImageLoad<'a> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async {
            let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64));
            let mut out = std::io::Cursor::new(Vec::new());
            image.write_to(&mut out, image::ImageFormat::Png).unwrap();
            Ok(os_model::ai::hook::ImageBytes(out.into_inner()))
        })
    }
}

// spec: INTEG-161
// spec: AI-018
// spec: AI-026
// Bildfrage über einen eigenen Endpunkt: Vor dem Laden gilt dieselbe Einwilligung je Ursprung wie beim Senden. Mit ihr geht
// das Bild hinaus, mit der eines anderen Ursprungs wird nichts geladen.
#[tokio::test]
async fn image_questions_use_the_consent_of_the_endpoint_origin() {
    const ALT: &str = "alt-text-describes-image";
    let mut b = Bench::new().await;
    let mut e = b.endpoint("bild", "compat.mock.test", "full");
    e.models[0].stated.vision = Some(true);
    let question = os_ai::decisions::library::bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == ALT)
        .unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![ALT.into()];
    cfg.ai.tasks.insert(
        "decision-vision".into(),
        os_model::config::TaskModelConfig {
            model: Some(choice("custom:bild", "full", "chat-completions")),
            ..Default::default()
        },
    );
    for (origin, sent) in [
        (e.origin(), true),
        ("http://b.compat.mock.test".into(), false),
    ] {
        b.fresh();
        let before = compat(&b.mock).len();
        let mut env = env(&b.mock, &[], &[e.clone()], &keys(), Names::mock());
        let gate = ConsentGate::dialog(ConsentBook::new());
        gate.grant(
            os_ai::policy::ConsentKey::new("custom:bild", "decision-vision", question.field_set())
                .with_origin(Some(origin)),
            0,
            None,
        )
        .unwrap();
        env.consent = gate;
        let loader = Arc::new(OneImage(Default::default()));
        let images = os_model::ai::hook::RunImages {
            entries: vec![os_model::ai::hook::ImageAiFields {
                url_id: 1,
                url: "http://ai.test/images/pack.png".into(),
                internal: true,
                status_code: Some(200),
                alt: Some("Rucksack".into()),
                ..Default::default()
            }],
            include_external: false,
            loader: Some(loader.clone()),
        };
        let job = job(&b.path, &cfg, &b.pages, JobConfirmation::Confirmed);
        os_ai::run::run_decisions_with(&for_config(&env, &cfg), job, Some(images))
            .await
            .unwrap();
        let waiting = counts(&b.path, ALT)
            .get("Pending (consent)")
            .copied()
            .unwrap_or(0);
        let loads = loader.0.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!((loads, waiting), if sent { (1, 0) } else { (0, 1) });
        assert_eq!(compat(&b.mock).len() > before, sent);
    }
}

/// Eigenes Bild, das auf einen fremden Host weiterleitet.
struct Redirecting(OneImage);

impl os_model::ai::hook::ImageLoader for Redirecting {
    fn load<'a>(&'a self, _url: &'a str) -> os_model::ai::hook::ImageLoad<'a> {
        Box::pin(async { Err(os_model::ai::hook::ImageLoadError::Redirects) })
    }
    fn load_following<'a>(
        &'a self,
        url: &'a str,
        foreign_redirects: bool,
    ) -> os_model::ai::hook::ImageLoad<'a> {
        if foreign_redirects {
            self.0.load(url)
        } else {
            self.load(url)
        }
    }
}

// spec: INTEG-161
// spec: AI-018
// spec: AI-026
// Weiterleitung auf einen fremden Host bei einem eigenen Endpunkt: Auch die Einwilligung für `external_image` gilt je
// Ursprung.
#[tokio::test]
async fn foreign_images_use_the_consent_of_the_endpoint_origin() {
    const ALT: &str = "alt-text-describes-image";
    let mut b = Bench::new().await;
    let mut e = b.endpoint("bild", "compat.mock.test", "full");
    e.models[0].stated.vision = Some(true);
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![ALT.into()];
    cfg.ai.tasks.insert(
        "decision-vision".into(),
        os_model::config::TaskModelConfig {
            model: Some(choice("custom:bild", "full", "chat-completions")),
            ..Default::default()
        },
    );
    let own = os_ai::run::items::resolve_active_questions(&cfg, &[]).questions[0]
        .def
        .field_set();
    let mut all = own.clone();
    all.insert(os_ai::policy::InputField::ExternalImage);
    let key = |fields: &FieldSet, origin: String| {
        os_ai::policy::ConsentKey::new("custom:bild", "decision-vision", fields.clone())
            .with_origin(Some(origin))
    };
    for (foreign_origin, sent) in [
        (e.origin(), true),
        ("http://b.compat.mock.test".into(), false),
    ] {
        b.fresh();
        let before = compat(&b.mock).len();
        let mut env = env(&b.mock, &[], &[e.clone()], &keys(), Names::mock());
        let gate = ConsentGate::dialog(ConsentBook::new());
        gate.grant(key(&own, e.origin()), 0, None).unwrap();
        gate.grant(key(&all, foreign_origin), 1, None).unwrap();
        env.consent = gate;
        let loader = Arc::new(Redirecting(OneImage(Default::default())));
        let images = os_model::ai::hook::RunImages {
            entries: vec![os_model::ai::hook::ImageAiFields {
                url_id: 1,
                url: "http://ai.test/images/pack.png".into(),
                internal: true,
                status_code: Some(200),
                alt: Some("Rucksack".into()),
                ..Default::default()
            }],
            include_external: true,
            loader: Some(loader.clone()),
        };
        let job = job(&b.path, &cfg, &b.pages, JobConfirmation::Confirmed);
        os_ai::run::run_decisions_with(&for_config(&env, &cfg), job, Some(images))
            .await
            .unwrap();
        let unavailable = counts(&b.path, ALT)
            .get("Skipped (image unavailable)")
            .copied()
            .unwrap_or(0);
        let loads = loader.0 .0.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!((loads, unavailable), if sent { (1, 0) } else { (0, 1) });
        assert_eq!(compat(&b.mock).len() > before, sent);
    }
}
