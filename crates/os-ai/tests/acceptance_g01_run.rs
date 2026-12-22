//! Unabhängige Abnahme G01 (Gemini im KI-Lauf): Ergebnis, Protokoll und Kosten, abgelehnter Schlüssel, Guthaben,
//! Verweigerung, Abbruch, Reparatur, Budget, Einwilligung, „Nur lokal“, Schalter „KI“, Bilder, Schlüsselverwaltung.
//!
//! Soll aus `docs/spec/08-ai.md` (AI-001, AI-007, AI-009, AI-011, AI-013, AI-014, AI-018 – AI-021, AI-026, AI-032, AI-034)
//! und `docs/spec/04-custom-integrations.md` (INTEG-002). Gegenstelle: eigener Testserver nach der Dokumentation der
//! Gemini API (Quellen und Datum in `acceptance_g01_support/mod.rs`); Seiten, Crawl-Datei und Laufumgebung aus
//! `run_support.rs` (nur Aufbau, kein Soll). Der ai-mock läuft mit und darf keine Anfrage erhalten.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_g01_support;
#[path = "run_support.rs"]
mod rs;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use acceptance_g01_support::*;
use os_ai::adapters::gemini::{ApiKey, GeminiAdapter, GeminiConfig};
use os_ai::catalog::{AvailableModel, PriceTable};
use os_ai::decisions::exec::{RunControl, RunEnd, RunItem, RunOptions, Selection};
use os_ai::decisions::input::{ImageData, SubjectData};
use os_ai::keys::{AiKeyProvider, AiKeyStore, KeyError, KeySource, SaveOutcome};
use os_ai::policy::{ConsentBook, ConsentGate};
use os_ai::run::job::RunNotice;
use os_ai::run::{run_decisions, JobConfirmation, JobOutcome, RunEnv, TablePrices};
use os_ai::PreviewSwitch;
use os_fetch::{MemorySecretStore, SecretStore, SecretStoreMut};
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, TaskModelConfig};
use os_model::CrawlConfig;
use os_store::ai::requests::{LoggedRequest, PriceSource};
use rs::*;
use serde_json::{json, Value};

const MODEL: &str = "gemini-3.8-flash";
const QUESTION: &str = "t-page-type";
/// 600 × 1,50 + 400 × 0,15 + 200 × 7,50 µUSD (Preis-Nachtrag AI-007; `text()` meldet 1.000/400/120/80 Tokens).
const COST: u64 = 2_460;

fn choice(model: &str) -> TaskModelConfig {
    TaskModelConfig {
        model: Some(ModelChoice {
            provider: "gemini".into(),
            model: model.into(),
            endpoint: "chat-completions".into(),
        }),
        ..Default::default()
    }
}

/// Ein KI-Lauf der Seitentyp-Frage über Gemini auf der Fixture-Site (22 Seiten im Geltungsbereich).
struct Bench {
    server: Server,
    mock: Mock,
    dir: TempDir,
    path: PathBuf,
    pages: Vec<os_model::ai::hook::PageAiFields>,
    config: CrawlConfig,
}

impl Bench {
    async fn new(handler: impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static) -> Self {
        let dir = tmp("g01");
        let pages = site_pages("site");
        let path = crawl_file(&dir.0, &pages);
        let mut config = config(&[t_page_type()], 5_000_000);
        config.ai.tasks.insert("decision".into(), choice(MODEL));
        Self {
            server: Server::start(handler).await,
            mock: Mock::start().await,
            dir,
            path,
            pages,
            config,
        }
    }

    /// Anbieterzustand und Preise aus dem mitgelieferten Katalog, wie CLI und MCP sie verwenden.
    fn env(&self) -> RunEnv {
        let mut env = env(&self.mock, &["gemini"], NO_CONFIRMATION);
        env.providers.keys = BTreeMap::from([("gemini".to_string(), KEY.to_string())]);
        env.providers
            .base_urls
            .insert("gemini".into(), self.server.base());
        env.provider_states =
            RunEnv::catalog_states(&PriceTable::bundled().unwrap(), &env.providers);
        env.task_settings =
            os_ai::catalog::choice::settings_from_profile(&self.config.ai.tasks).unwrap();
        env.prices = Arc::new(TablePrices::load().unwrap());
        env
    }

    async fn run(&self, env: &RunEnv, selection: Selection) -> JobOutcome {
        let mut job = job(
            &self.path,
            &self.config,
            &self.pages,
            JobConfirmation::Confirmed,
        );
        job.selection = selection;
        let outcome = run_decisions(env, job).await.expect("KI-Lauf");
        assert_eq!(self.mock.log().len(), 0, "kein anderer Anbieter gefragt");
        outcome
    }

    /// Status der Einträge im Geltungsbereich.
    fn statuses(&self) -> BTreeMap<String, u64> {
        counts(&self.path, QUESTION)
            .into_iter()
            .filter(|(status, _)| status != "Skipped (scope)")
            .collect()
    }

    fn rows(&self) -> Vec<LoggedRequest> {
        let file = os_store::CrawlFile::open(&self.path, os_store::OpenMode::ReadOnly).unwrap();
        d01::logged(file.conn())
    }

    fn assert_no_key(&self, outcome: &JobOutcome) {
        assert_eq!(leaking_files(&self.dir.0), Vec::<String>::new());
        assert_eq!(leak(&format!("{outcome:?}")), None);
    }
}

fn all(status: &str) -> BTreeMap<String, u64> {
    BTreeMap::from([(status.to_string(), 22)])
}

// ---------------------------------------------------------------------------------------------------------------
// Ergebnis, Protokoll, Kosten

// spec: AI-007
// spec: AI-011
// spec: AI-013
// spec: AI-014
// spec: AI-034
// 22 Seiten → 22 Requests in dokumentierter Form, Stufe `off` wird zur niedrigsten Stufe des Modells (`low`), Grenze
// 2 × (64 + 16 × W) + 1.024. Jede Zeile kostet 2.460 µUSD; Reasoning ist nicht doppelt gezählt.
#[tokio::test]
async fn a_run_over_gemini_logs_exact_costs_and_no_key() {
    let bench = Bench::new(|seen, _| answer(seen)).await;
    let outcome = bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(outcome.end, RunEnd::Completed);
    assert_eq!(bench.statuses(), all("Success"));
    let seen = bench.server.seen();
    assert_eq!(seen.len(), 22);
    for s in &seen {
        assert_eq!(generate_violations(s, MODEL), Vec::<String>::new());
        let config = &s.json()["generationConfig"];
        let level = config["thinkingConfig"]["thinkingLevel"].as_str().unwrap();
        assert!(level.eq_ignore_ascii_case("low"), "{level}");
        let values = s.schema().unwrap()["properties"]["probabilities"]["properties"]
            .as_object()
            .unwrap()
            .len();
        assert_eq!(
            config["maxOutputTokens"],
            json!(2 * (64 + 16 * values) + 1_024)
        );
    }
    let rows = bench.rows();
    assert_eq!(rows.len(), 22);
    for row in &rows {
        let r = &row.record;
        assert_eq!(
            (r.provider.as_str(), r.model.as_str(), r.endpoint.as_str()),
            ("gemini", MODEL, "chat-completions")
        );
        assert_eq!(
            (r.input_tokens, r.cached_input_tokens, r.output_tokens),
            (Some(1_000), Some(400), Some(200))
        );
        assert_eq!(row.details.reasoning_tokens, Some(80));
        assert_eq!(row.details.reasoning_level.as_deref(), Some("low"));
        assert_eq!(r.cost, MicroUsd(COST));
        assert_eq!(r.price_source, PriceSource::Table);
        assert_eq!((r.http_status, r.retries), (Some(200), 0));
        assert_eq!(r.status, "Success");
    }
    bench.assert_no_key(&outcome);
}

// spec: AI-014
// Antwort ohne `usageMetadata`: Tokenfelder leer, Kosten aus der Schätzung, `Price Source = estimate`.
#[tokio::test]
async fn answers_without_usage_are_logged_as_estimate() {
    let bench = Bench::new(|seen, _| {
        let mut reply = answer(seen);
        let mut body: Value = serde_json::from_str(&reply.body).unwrap();
        body.as_object_mut().unwrap().remove("usageMetadata");
        reply.body = body.to_string();
        reply
    })
    .await;
    bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(bench.statuses(), all("Success"));
    for row in bench.rows() {
        let r = &row.record;
        assert_eq!(r.output_tokens, None);
        assert!(
            r.price_source == PriceSource::Estimate && r.cost > MicroUsd(0),
            "Price Source {:?}, Kosten {:?}",
            r.price_source,
            r.cost
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Abgelehnter Schlüssel, Guthaben

// spec: AI-020
// spec: AI-009
// spec: AI-007
// K4-54 für Gemini: abgelehnter Schlüssel als 401 und – so meldet es Google – als 400 mit `API_KEY_INVALID` → genau 1
// Request, 22 × `Error: <Code> <Meldung>` ohne Schlüssel, 1 Protokollzeile, kein `Pending`, Meldung nennt den Anbieter;
// „Fehlgeschlagene erneut anfragen“ sendet wieder genau 1 Request.
#[tokio::test]
async fn a_rejected_key_ends_the_run_after_one_request() {
    for code in [400u16, 401] {
        let bench = Bench::new(move |_, _| {
            let message = format!("API key not valid: {KEY}");
            if code == 400 {
                invalid_key(&message)
            } else {
                error(401, "UNAUTHENTICATED", &message, json!([]))
            }
        })
        .await;
        for (round, selection) in [(1, Selection::Open), (2, Selection::Failed)] {
            let outcome = bench.run(&bench.env(), selection).await;
            assert_eq!(bench.server.count(), round, "HTTP {code}");
            assert_eq!(bench.rows().len(), round, "HTTP {code}");
            let statuses = bench.statuses();
            assert_eq!(statuses.values().sum::<u64>(), 22, "{statuses:?}");
            for status in statuses.keys() {
                assert!(
                    status.starts_with(&format!("Error: {code} API key not valid")),
                    "{status}"
                );
            }
            assert_eq!(outcome.end, RunEnd::Completed);
            let notice = outcome
                .notices
                .iter()
                .find(|n| matches!(n, RunNotice::ProviderRejected { .. }))
                .unwrap_or_else(|| panic!("HTTP {code}: keine Meldung {:?}", outcome.notices));
            for text in [notice.message_de(), notice.message_en()] {
                assert!(text.contains("Gemini"), "{text}");
                assert!(text.contains(&format!("(HTTP {code})")), "{text}");
            }
            bench.assert_no_key(&outcome);
        }
    }
}

// spec: AI-020
// Ein 400, das nicht am Schlüssel liegt, und ein 403 beenden den Lauf nicht.
#[tokio::test]
async fn other_client_errors_do_not_end_the_run() {
    for code in [400u16, 403] {
        let bench = Bench::new(move |seen, i| {
            if i == 0 {
                error(code, "INVALID_ARGUMENT", "Nur diese Seite", json!([]))
            } else {
                answer(seen)
            }
        })
        .await;
        let outcome = bench.run(&bench.env(), Selection::Open).await;
        assert_eq!(bench.server.count(), 22, "HTTP {code}");
        assert_eq!(
            bench.statuses(),
            BTreeMap::from([
                (format!("Error: {code} Nur diese Seite"), 1),
                ("Success".to_string(), 21),
            ])
        );
        assert!(outcome.notices.is_empty(), "{:?}", outcome.notices);
    }
}

// spec: AI-020
// Guthaben leer (HTTP 402 `RESOURCE_EXHAUSTED`) → 1 Request, 22 × `Quota exceeded`.
#[tokio::test]
async fn depleted_credits_stop_the_provider() {
    let bench = Bench::new(|_, _| {
        error(
            402,
            "RESOURCE_EXHAUSTED",
            "Your prepayment credits are depleted.",
            json!([]),
        )
    })
    .await;
    bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(bench.server.count(), 1);
    assert_eq!(bench.statuses(), all("Quota exceeded"));
}

// spec: AI-020
// spec: AI-009
// Ohne Schlüssel: 0 Requests, `Error: Missing API key`.
#[tokio::test]
async fn without_a_key_nothing_is_sent() {
    let bench = Bench::new(|seen, _| answer(seen)).await;
    let mut env = bench.env();
    env.providers.keys.clear();
    env.provider_states = RunEnv::catalog_states(&PriceTable::bundled().unwrap(), &env.providers);
    bench.run(&env, Selection::Open).await;
    assert_eq!(bench.server.count(), 0);
    assert_eq!(bench.statuses(), all("Error: Missing API key"));
}

// ---------------------------------------------------------------------------------------------------------------
// Verweigerung, Abbruch, Reparatur

// spec: AI-020
// spec: AI-014
// Blockierte Eingabe → `Refusal` ohne Reparaturversuch, mit Grund im Protokoll.
#[tokio::test]
async fn blocked_answers_are_refusals_without_repair() {
    let bench = Bench::new(|_, _| {
        Reply::new(
            200,
            json!({
                "promptFeedback": {"blockReason": "PROHIBITED_CONTENT"},
                "usageMetadata": {"promptTokenCount": 1_000, "totalTokenCount": 1_000},
            }),
        )
    })
    .await;
    bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(bench.server.count(), 22);
    assert_eq!(bench.statuses(), all("Refusal"));
    for row in bench.rows() {
        assert_eq!(row.record.status, "Refusal");
        assert_eq!(row.record.cost, MicroUsd(1_500), "gemeldete Eingabe-Tokens");
        let reason = row.record.refusal_reason.unwrap_or_default();
        assert!(reason.contains("PROHIBITED_CONTENT"), "{reason:?}");
    }
}

// spec: AI-020
// spec: AI-021
// spec: AI-014
// spec: AI-017
// Ausgabegrenze → 22 Requests (kein Reparaturversuch, kein Schutzschalter), Tokens verbucht, Grund im Protokoll.
#[tokio::test]
async fn truncated_answers_are_logged_and_not_repaired() {
    let bench = Bench::new(|_, _| {
        Reply::new(
            200,
            candidate(
                json!([{"text": "{\"probabilities\": {"}]),
                "MAX_TOKENS",
                // Eingabe unter der Schätzung: Sonst läge der Betrag über der Reservierung, und AI-013 beendet den Lauf.
                usage(100, 0, 10, 1_590),
            ),
        )
    })
    .await;
    bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(bench.server.count(), 22);
    assert_eq!(bench.statuses(), all("Error: Output limit reached"));
    for row in bench.rows() {
        assert_eq!(row.record.http_status, Some(200));
        assert_eq!(row.record.error_code.as_deref(), Some("MAX_TOKENS"));
        assert_eq!(row.record.output_tokens, Some(1_600));
        // 100 × 1,50 + 1.600 × 7,50
        assert_eq!(row.record.cost, MicroUsd(12_150));
    }
}

// spec: AI-021
// Einmal kaputtes JSON → ein Reparaturversuch mit derselben Eingabe, Stufe und Grenze, danach gültig; dauerhaft kaputt →
// 2 Requests je Eintrag und `Error: Invalid output`.
#[tokio::test]
async fn invalid_answers_are_repaired_once() {
    let bench = Bench::new(|seen, i| {
        if i == 0 {
            text("{\"probabilities\": ")
        } else {
            answer(seen)
        }
    })
    .await;
    bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(bench.server.count(), 23);
    assert_eq!(bench.statuses(), all("Success"));
    let seen = bench.server.seen();
    let (first, second) = (seen[0].json(), seen[1].json());
    assert_eq!(generate_violations(&seen[1], MODEL), Vec::<String>::new());
    assert_eq!(first["generationConfig"], second["generationConfig"]);
    assert_eq!(
        first["contents"][0]["parts"][0],
        second["contents"][0]["parts"][0]
    );
    assert_ne!(first["contents"], second["contents"], "mit Fehlermeldung");
    assert_eq!(bench.rows().len(), 23);

    let bench = Bench::new(|_, _| text("{\"abstain\": \"nein\"}")).await;
    bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(bench.server.count(), 44);
    assert_eq!(bench.statuses(), all("Error: Invalid output"));
}

// ---------------------------------------------------------------------------------------------------------------
// Budget, Einwilligung, Richtlinie, Schalter

// spec: AI-013
// Budget 0 → kein Request. Kleines Budget → es wird nie überschritten, der Rest trägt `Budget exceeded`.
#[tokio::test]
async fn the_budget_is_never_exceeded() {
    for budget in [0u64, 40_000] {
        let mut bench = Bench::new(|seen, _| answer(seen)).await;
        bench.config.ai.budget.crawl = MicroUsd(budget);
        bench.run(&bench.env(), Selection::Open).await;
        let sent = bench.server.count() as u64;
        let spent: u64 = bench.rows().iter().map(|r| r.record.cost.0).sum();
        assert!(spent <= budget, "{spent} > {budget}");
        assert_eq!(spent, sent * COST);
        if budget == 0 {
            assert_eq!(sent, 0);
        } else {
            assert!((1..22).contains(&sent), "{sent} Requests");
        }
        let statuses = bench.statuses();
        assert_eq!(statuses.get("Success").copied().unwrap_or(0), sent);
        assert_eq!(
            statuses.get("Budget exceeded").copied().unwrap_or(0),
            22 - sent
        );
    }
}

// spec: AI-018
// spec: AI-019
// Ohne Einwilligung bzw. unter „Nur lokal“ geht nichts hinaus.
#[tokio::test]
async fn consent_and_local_only_block_every_request() {
    let bench = Bench::new(|seen, _| answer(seen)).await;
    let mut env = bench.env();
    env.consent = ConsentGate::dialog(ConsentBook::new());
    bench.run(&env, Selection::Open).await;
    assert_eq!(bench.server.count(), 0);
    assert_eq!(bench.statuses(), all("Pending (consent)"));

    let bench = Bench::new(|seen, _| answer(seen)).await;
    let mut env = bench.env();
    env.policy.local_only = true;
    bench.run(&env, Selection::Open).await;
    assert_eq!(bench.server.count(), 0);
    assert_eq!(bench.statuses(), all("Skipped (policy)"));
}

// spec: UI-004
// spec: AI-007
// Schalter „KI“ aus: kein Request, keine Protokollzeile, kein Ergebnis.
#[tokio::test]
async fn with_the_switch_off_nothing_is_sent() {
    let bench = Bench::new(|seen, _| answer(seen)).await;
    let mut env = bench.env();
    env.switch = PreviewSwitch::OFF;
    let job = job(
        &bench.path,
        &bench.config,
        &bench.pages,
        JobConfirmation::Confirmed,
    );
    let _ = run_decisions(&env, job).await;
    assert_eq!(bench.server.count(), 0);
    assert_eq!(bench.rows().len(), 0);
    assert_eq!(bench.statuses().get("Success"), None);
}

// ---------------------------------------------------------------------------------------------------------------
// Bilder

fn gif_40x40() -> Vec<u8> {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        40,
        40,
        image::Rgb([200, 30, 30]),
    ));
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Gif).unwrap();
    out.into_inner()
}

/// ISO-BMFF-Kopf (`ftyp`) mit der Marke `brand` (AVIF, HEIC).
fn ftyp(brand: &[u8; 4]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 20];
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(brand);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(brand);
    out.extend_from_slice(&[0; 200]);
    out
}

fn fixture_image(name: &str) -> Vec<u8> {
    std::fs::read(
        d01::repo_root()
            .join("tests/fixtures/ai/site/images")
            .join(name),
    )
    .unwrap()
}

/// Stellt die Bildfrage „Alt-Text passt“ zu einem Bild an Gemini; Status des Eintrags und Anfragen.
async fn ask_about_image(bytes: Vec<u8>, claimed: &str, vision: bool) -> (String, Vec<Seen>) {
    let server = Server::start(|seen, _| answer(seen)).await;
    let gemini = GeminiAdapter::new(
        d01::client(),
        GeminiConfig::new(ApiKey::new(KEY)).with_base_url(server.base()),
    );
    let mut env = d01::Env::new(&["gemini"]).await;
    env.providers = d01::providers(
        &["gemini"],
        vec![AvailableModel {
            model: d01::model(
                "gemini",
                MODEL,
                "chat-completions",
                d01::caps(false, vision, false),
            ),
            max_output_tokens: None,
        }],
    );
    env.settings = os_ai::catalog::choice::settings_from_profile(&BTreeMap::from([(
        "decision-vision".to_string(),
        choice(MODEL),
    )]))
    .unwrap();
    let items = [RunItem {
        url_id: 1,
        is_image: true,
        content_class: "image".into(),
        status_code: Some(200),
        indexable: true,
        segments: Vec::new(),
        data: SubjectData {
            url: "http://ai.test:8080/bild".into(),
            image: Some(ImageData {
                media_type: Some(claimed.into()),
                bytes,
            }),
            alt: Some("Ein Wald".into()),
            image_context: Some("Wanderung".into()),
            ..SubjectData::default()
        },
        params: BTreeMap::new(),
    }];
    let question = d01::question("alt-fits");
    let questions = [d01::active(question.clone())];
    let dir = tmp("g01-image");
    let (file, run_id) = d01::crawl_file(&dir.0, &items);
    let ledger = d01::ledger(file.conn(), 5_000_000);
    let mut run = env.run(
        file.conn(),
        run_id,
        &questions,
        &items,
        &ledger,
        RunControl::new(),
        RunOptions::default(),
    );
    run.adapters.gemini = Some(&gemini);
    run.run().await.unwrap();
    let counts = d01::counts(file.conn(), &question);
    assert_eq!(counts.values().sum::<u64>(), 1, "{counts:?}");
    (counts.into_keys().next().unwrap(), server.seen())
}

// spec: AI-007
// spec: AI-032
// spec: AI-034
// PNG, JPEG und WebP gehen inline mit dem Medientyp der Bytes hinaus (nicht dem behaupteten).
#[tokio::test]
async fn supported_images_reach_gemini_with_their_real_media_type() {
    for (name, expected) in [
        ("forest.png", "image/png"),
        ("trail.jpg", "image/jpeg"),
        ("boots.webp", "image/webp"),
    ] {
        let bytes = fixture_image(name);
        let (status, seen) = ask_about_image(bytes.clone(), "image/gif", true).await;
        assert_eq!(status, "Success", "{name}");
        assert_eq!(seen.len(), 1, "{name}");
        assert_eq!(generate_violations(&seen[0], MODEL), Vec::<String>::new());
        let body = seen[0].json();
        let images: Vec<&Value> = body["contents"][0]["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["inlineData"].is_object())
            .map(|p| &p["inlineData"])
            .collect();
        assert_eq!(images.len(), 1, "{name}");
        assert_eq!(images[0]["mimeType"], expected, "{name}");
        assert_eq!(
            images[0]["data"],
            os_ai::adapters::shared::base64_encode(&bytes),
            "{name}: unveränderte Bytes"
        );
    }
}

// spec: AI-007
// spec: AI-026
// spec: AI-020
// Nicht unterstützte Formate: AVIF, HEIC, SVG → `Skipped (unsupported format)`, 0 Requests. GIF steht nicht auf Googles
// Liste: Es geht nie als `image/gif` hinaus, sondern umgewandelt oder gar nicht (`Skipped (unsupported format)`).
#[tokio::test]
async fn unsupported_images_never_reach_gemini() {
    for (name, bytes) in [
        ("AVIF", ftyp(b"avif")),
        ("HEIC", ftyp(b"heic")),
        ("SVG", fixture_image("map.svg")),
    ] {
        let (status, seen) = ask_about_image(bytes, "image/png", true).await;
        assert_eq!(status, "Skipped (unsupported format)", "{name}");
        assert!(seen.is_empty(), "{name}");
    }
    let (status, seen) = ask_about_image(gif_40x40(), "image/gif", true).await;
    assert!(
        seen.iter().all(|s| !s.body.contains("image/gif")),
        "GIF gesendet, Status {status}"
    );
    let expected = if seen.is_empty() {
        "Skipped (unsupported format)"
    } else {
        "Success"
    };
    assert_eq!(status, expected);
}

// spec: AI-001
// Ein Modell ohne Bildeingabe erhält nie ein Bild.
#[tokio::test]
async fn a_model_without_vision_gets_no_image() {
    let (status, seen) = ask_about_image(fixture_image("forest.png"), "image/png", false).await;
    assert_eq!(status, "Skipped (no capable model)");
    assert!(seen.is_empty());
}

// ---------------------------------------------------------------------------------------------------------------
// Schlüsselverwaltung

fn key_store(env: Option<&'static str>) -> (Arc<MemorySecretStore>, AiKeyStore) {
    let secrets = Arc::new(MemorySecretStore::new());
    let store = AiKeyStore::with_env(
        secrets.clone(),
        Arc::new(move |name: &str| {
            (name == "OPENSPIDER_AI_KEY_GEMINI")
                .then(|| env.map(str::to_string))
                .flatten()
        }),
    );
    (secrets, store)
}

// spec: AI-009
// spec: INTEG-002
// Nachtrag 22.12.2026: Konto `ai.gemini`, Variable `OPENSPIDER_AI_KEY_GEMINI`, vier Schlüsselkonten; Vorrang Umgebung vor
// Sitzung vor Schlüsselbund; Leerraum am Rand entfällt, nur Leerraum gilt als nicht gesetzt.
#[test]
fn the_gemini_key_follows_the_common_rules() {
    let accounts: Vec<&str> = AiKeyProvider::ALL.iter().map(|p| p.account()).collect();
    assert_eq!(accounts.len(), 4);
    assert!(accounts.contains(&"ai.gemini"));
    let gemini = AiKeyProvider::Gemini;

    let (secrets, store) = key_store(None);
    assert_eq!(store.save(gemini, "  \t ", true), Err(KeyError::Empty));
    assert_eq!(SecretStore::get(&*secrets, "ai.gemini"), None);
    assert_eq!(
        store.save(gemini, "  TEST-g01-bund  ", true),
        Ok(SaveOutcome::Keychain)
    );
    assert_eq!(
        SecretStore::get(&*secrets, "ai.gemini").as_deref(),
        Some("TEST-g01-bund"),
        "Klartext unter ai.gemini"
    );
    let resolved = store.resolve(gemini).unwrap().unwrap();
    assert_eq!(resolved.source, KeySource::Keychain);
    assert_eq!(
        store.save(gemini, "TEST-g01-sitzung", false),
        Ok(SaveOutcome::SessionOnly)
    );
    assert_eq!(SecretStore::get(&*secrets, "ai.gemini"), None);
    let resolved = store.resolve(gemini).unwrap().unwrap();
    assert_eq!(resolved.source, KeySource::Session);
    assert_eq!(resolved.secret.expose(), "TEST-g01-sitzung");

    for (env, source, value) in [
        (
            "  TEST-g01-umgebung ",
            KeySource::Environment,
            "TEST-g01-umgebung",
        ),
        ("   ", KeySource::Keychain, "TEST-g01-bund"),
    ] {
        let (secrets, store) = key_store(Some(env));
        SecretStoreMut::set(&*secrets, "ai.gemini", "TEST-g01-bund").unwrap();
        let resolved = store.resolve(gemini).unwrap().unwrap();
        assert_eq!((resolved.source, resolved.secret.expose()), (source, value));
        assert_eq!(
            SecretStore::get(&*secrets, "ai.gemini").as_deref(),
            Some("TEST-g01-bund"),
            "Umgebung wird nie geschrieben"
        );
    }
}

// spec: AI-017
// spec: INTEG-005
// Drosselung im Lauf: zwei 429 beim ersten Eintrag → alle Einträge erfolgreich, eine Zeile mit `Retries = 2`.
#[tokio::test]
async fn throttling_inside_a_run_is_one_row_with_retries() {
    let failures = Arc::new(AtomicUsize::new(0));
    let counter = failures.clone();
    let bench = Bench::new(move |seen, _| {
        if counter.fetch_add(1, Ordering::SeqCst) < 2 {
            error(429, "RESOURCE_EXHAUSTED", "Slow down", json!([]))
        } else {
            answer(seen)
        }
    })
    .await;
    bench.run(&bench.env(), Selection::Open).await;
    assert_eq!(bench.server.count(), 24);
    assert_eq!(bench.statuses(), all("Success"));
    let rows = bench.rows();
    assert_eq!(rows.len(), 22);
    let retried: Vec<u32> = rows
        .iter()
        .map(|r| r.record.retries)
        .filter(|r| *r > 0)
        .collect();
    assert_eq!(retried, [2]);
    assert!(rows.iter().all(|r| r.record.cost == MicroUsd(COST)));
}

// spec: AI-009
// Gegenprobe zur Schlüsselsuche dieser Datei: Ein absichtlich abgelegtes Teilstück wird gefunden.
#[test]
fn the_leak_scan_finds_a_planted_key() {
    let dir = tmp("g01-scan");
    let file = dir.0.join("x.log");
    std::fs::write(&file, format!("vor {} nach", &KEY[18..30])).unwrap();
    assert_eq!(leaking_files(&dir.0).len(), 1);
    std::fs::write(&file, "nichts").unwrap();
    assert!(leaking_files(&dir.0).is_empty());
}
