//! Unabhängige Abnahme „Prompt-Tester“ im Kern (04 INTEG-170, -162, -172, -177, -190; 08 AI-013, AI-018, AI-024) gegen den ai-mock.
//! Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_pb_support/mod.rs"]
mod support;

use std::path::Path;

use os_ai::decisions::exec::RunControl;
use os_ai::policy::{ConsentBook, ConsentGate, RedactionSettings};
use os_ai::run::RunEnv;
use os_ai::tasks::prompts::tester::{run as run_test, EmptyInput, PromptTest, PromptTestResult};
use os_model::ai::prompts::PromptPage;
use os_model::budget::{BudgetLedger, BudgetLimits, CrawlBudgetLedger, MicroUsd};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::*;

fn wallet(micro: u64) -> CrawlBudgetLedger {
    CrawlBudgetLedger::new(BudgetLimits {
        crawl: MicroUsd(micro),
        ..BudgetLimits::default()
    })
}

/// Testet den ersten Prompt der Konfiguration für Seite 1.
async fn test_with(
    env: &RunEnv,
    ledger: &CrawlBudgetLedger,
    path: &Path,
    cfg: &CrawlConfig,
    ps: &[PromptPage],
) -> PromptTestResult {
    let def = def(&cfg.ai.prompts[0]);
    run_test(&PromptTest {
        env,
        ledger,
        crawl_path: path,
        config: cfg,
        prompt: &def,
        pages: reader(ps),
        images: None,
        url_id: 1,
        control: &RunControl::new(),
    })
    .await
    .expect("Test läuft")
}

async fn test(env: &RunEnv, path: &Path, cfg: &CrawlConfig, ps: &[PromptPage]) -> PromptTestResult {
    test_with(env, &wallet(5_000_000), path, cfg, ps).await
}

// spec: INTEG-170
// spec: INTEG-172
// spec: INTEG-177
// acceptance: independent
// Je Anbieter: Die angezeigten Texte stehen byte-genau und in dieser Reihenfolge im Request (Platzhalter ersetzt, auf 5.000 Zeichen
// gekürzt, Umlaut an der Grenze), der System-Prompt wird gezeigt; Antwort, Tokens und Laufzeit liegen vor, kein Schlüssel.
#[tokio::test]
async fn the_shown_input_is_exactly_what_the_provider_receives() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let long: String = (0..20_000)
        .map(|i| if i % 7 == 0 { 'ü' } else { 'x' })
        .collect();
    let mut ps = pages(1);
    ps[0].page_text = Some(long.clone());
    for target in PROVIDERS {
        let dir = tmp("pb-tester");
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[chat(
            "a",
            target,
            json!({"prompt": "Titel „{{title}}“\n{{url}}", "systemPrompt": "Antworte auf Deutsch."}),
        )]);
        let before = posts(&mock).len();
        let r = test(&env, &path, &cfg, &ps).await;
        assert_eq!(r.status, SUCCESS, "{}", target.0);
        let sent = posts(&mock).split_off(before);
        assert_eq!(sent.len(), 1, "{}", target.0);
        let received = strings(&json_body(&sent[0]));
        let mut rest = received.iter();
        for shown in &r.input {
            assert!(
                rest.any(|t| t == shown),
                "{}: nicht gesendet: {:?}",
                target.0,
                shown.chars().take(80).collect::<String>()
            );
        }
        let content: String = long.chars().take(5_000).collect();
        let prompt = "Titel „MARK-TITLE-1“\nhttps://shop.test/mark-url/1".to_string();
        if target.0 == "ollama" {
            // Klarstellung 28.12.2026: ein zusammengesetzter Text erscheint genau so, wie er gesendet wurde.
            assert_eq!(r.input.len(), 1, "ollama");
            assert_eq!(r.input, user_parts(&json_body(&sent[0])), "ollama");
            assert!(r.input[0].contains(&prompt), "ollama: Prompt fehlt");
            assert!(r.input[0].contains(&content), "ollama: Inhalt fehlt");
            let longer: String = long.chars().take(5_001).collect();
            assert!(!r.input[0].contains(&longer), "ollama: nicht gekürzt");
        } else {
            assert_eq!(r.input, [prompt, content], "{}", target.0);
        }
        assert!(r.truncated, "{}", target.0);
        assert_eq!(r.system, "Antworte auf Deutsch.", "{}", target.0);
        assert!(
            received.iter().any(|t| t == "Antworte auf Deutsch."),
            "{}",
            target.0
        );
        assert!(r.answer.is_some(), "{}", target.0);
        assert_eq!(r.requests.len(), 1, "{}", target.0);
        let record = &r.requests[0].record;
        assert!(record.input_tokens.unwrap_or(0) > 0, "{}", target.0);
        assert!(record.output_tokens.unwrap_or(0) > 0, "{}", target.0);
        let shown: String = r
            .exchanges
            .iter()
            .map(|e| format!("{} {:?}", e.body, e.reply))
            .collect();
        for key in [
            GEMINI_KEY,
            d01::OPENAI_KEY,
            d01::ANTHROPIC_KEY,
            d01::OPENROUTER_KEY,
        ] {
            assert!(!shown.contains(key), "{}: Schlüssel sichtbar", target.0);
        }
    }
}

// spec: INTEG-170
// spec: INTEG-179
// acceptance: independent
// Fehler des Anbieters stehen im Klartext da; ein Abbruch an der Ausgabegrenze hat seinen Statuswert. Je genau eine Anfrage.
#[tokio::test]
async fn provider_errors_are_shown_in_plain_text() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let ps = pages(1);
    let cfg = config(&[chat("a", PROVIDERS[0], json!({}))]);
    for (scenario, expected) in [
        ("context-length", None),
        ("output-limit", Some("Error: Output limit reached")),
    ] {
        let dir = tmp("pb-tester-error");
        let path = crawl(&dir.0, &ps);
        let before = posts(&mock).len();
        mock.scenario("openai", scenario, 1).await;
        let r = test(&env, &path, &cfg, &ps).await;
        match expected {
            Some(status) => assert_eq!(r.status, status),
            None => assert!(
                r.status.starts_with("Error: 400") && r.status.contains("context"),
                "{}",
                r.status
            ),
        }
        assert_eq!(r.answer, None, "{scenario}: kein Teiltext");
        assert_eq!(posts(&mock).len() - before, 1, "{scenario}");
    }
}

// spec: INTEG-170
// spec: AI-018
// acceptance: independent
// Ohne Einwilligung geht nichts hinaus, bei keinem Anbieter und auch nicht für eine leere Eingabe mit „Senden“.
#[tokio::test]
async fn without_consent_nothing_is_sent() {
    let mock = Mock::start().await;
    let mut env = env4(&mock, &[]);
    env.consent = ConsentGate::dialog(ConsentBook::new());
    for target in PROVIDERS {
        for text in ["MARK-TEXT", ""] {
            let ps = vec![text_page(1, text)];
            let dir = tmp("pb-tester-consent");
            let path = crawl(&dir.0, &ps);
            let cfg = config(&[chat("a", target, json!({"sendEmptyInput": "send"}))]);
            let ledger = wallet(5_000_000);
            let r = test_with(&env, &ledger, &path, &cfg, &ps).await;
            assert_eq!(r.status, "Pending (consent)", "{} {text:?}", target.0);
            assert!(r.exchanges.is_empty());
            assert_eq!(ledger.snapshot().unwrap().spent, MicroUsd(0));
        }
    }
    assert_eq!(posts(&mock).len(), 0);
}

// spec: INTEG-170
// spec: AI-013
// acceptance: independent
// Passt die Reservierung nicht in das Budget, geht nichts hinaus; mehrere Tests nacheinander geben nie mehr aus als erlaubt.
#[tokio::test]
async fn the_test_budget_is_never_exceeded() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let ps = pages(1);
    let dir = tmp("pb-tester-budget");
    let path = crawl(&dir.0, &ps);
    for micro in [0, 1] {
        let cfg = config(&[chat("a", PROVIDERS[0], json!({}))]);
        let ledger = wallet(micro);
        let r = test_with(&env, &ledger, &path, &cfg, &ps).await;
        assert_eq!(r.status, "Budget exceeded", "{micro}");
        assert_eq!(posts(&mock).len(), 0, "{micro}");
    }
    // Ausgabegrenze 1.000 Tokens zu 1 USD je 1 Mio.: jede Reservierung liegt über 1.000 µUSD.
    let ledger = wallet(2_500);
    let mut blocked = 0;
    for i in 0..1_000 {
        let cfg = config(&[chat(
            "a",
            PROVIDERS[0],
            json!({"prompt": format!("Fassung {i}"), "parameters": [{"name": "max_tokens", "value": 1000}]}),
        )]);
        let r = test_with(&env, &ledger, &path, &cfg, &ps).await;
        let snapshot = ledger.snapshot().unwrap();
        assert!(snapshot.spent.0 <= 2_500, "{snapshot:?}");
        assert_eq!(snapshot.reserved, MicroUsd(0), "nichts bleibt reserviert");
        if r.status == "Budget exceeded" {
            blocked += 1;
            break;
        }
        assert_eq!(r.status, SUCCESS);
    }
    assert_eq!(blocked, 1, "das Budget greift");
}

// spec: INTEG-190
// spec: INTEG-170
// acceptance: independent
// Leere Test-Eingabe: Der Tester sagt, ob gesendet wird und ob das am Prompt oder am Anbieter liegt.
#[tokio::test]
async fn an_empty_input_shows_whether_and_why_it_is_sent() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let ps = vec![text_page(1, "")];
    for target in PROVIDERS {
        for (provider_on, setting, sends, by_prompt) in [
            (false, "inherit", false, false),
            (true, "inherit", true, false),
            (true, "skip", false, true),
            (false, "send", true, true),
        ] {
            let case = format!("{} {provider_on} {setting}", target.0);
            let dir = tmp("pb-tester-empty");
            let path = crawl(&dir.0, &ps);
            let mut cfg = config(&[chat("a", target, json!({"sendEmptyInput": setting}))]);
            provider_sends(&mut cfg, target.0, provider_on);
            let before = posts(&mock).len();
            let r = test(&env, &path, &cfg, &ps).await;
            assert_eq!(r.empty, Some(EmptyInput { sends, by_prompt }), "{case}");
            assert_eq!(posts(&mock).len() - before, usize::from(sends), "{case}");
            assert_eq!(r.status, if sends { SUCCESS } else { EMPTY }, "{case}");
        }
        let dir = tmp("pb-tester-full");
        let full = pages(1);
        let path = crawl(&dir.0, &full);
        let cfg = config(&[chat("a", target, json!({"sendEmptyInput": "send"}))]);
        assert_eq!(test(&env, &path, &cfg, &full).await.empty, None);
    }
}

// spec: AI-024
// spec: INTEG-170
// acceptance: independent
// Schwärzung an: E-Mail, Telefon und IBAN aus Text, Title und Extraktion fehlen in Request und Anzeige; die Anzeige gleicht dem Request.
#[tokio::test]
async fn redaction_applies_to_the_tester() {
    let mock = Mock::start().await;
    let mut env = env4(&mock, &[]);
    env.redaction = RedactionSettings::default();
    let private = [
        "max@example.com",
        "+49 30 1234567",
        "DE89370400440532013000",
    ];
    let mut ps = vec![text_page(
        1,
        "Kontakt max@example.com, +49 30 1234567, DE89370400440532013000.",
    )];
    ps[0].details.insert(
        os_model::ai::prompts::UrlDetail::Title1,
        "Schreib an max@example.com".into(),
    );
    ps[0]
        .extractions
        .insert("Preis".into(), "Tel. +49 30 1234567".into());
    for target in PROVIDERS {
        let dir = tmp("pb-tester-redact");
        let path = crawl(&dir.0, &ps);
        let cfg = config(&[chat(
            "a",
            target,
            json!({"prompt": "{{title}} – {{extraction:Preis}}"}),
        )]);
        let before = posts(&mock).len();
        let r = test(&env, &path, &cfg, &ps).await;
        let sent = &posts(&mock)[before];
        let shown = format!(
            "{:?}{:?}",
            r.input,
            r.exchanges
                .iter()
                .map(|e| e.body.clone())
                .collect::<Vec<Value>>()
        );
        for value in private {
            assert!(!sent.body.contains(value), "{}: {value}", target.0);
            assert!(!shown.contains(value), "{}: {value} angezeigt", target.0);
        }
        for mark in ["[EMAIL]", "[PHONE]", "[IBAN]"] {
            assert!(sent.body.contains(mark), "{}: {mark}", target.0);
        }
        let received = strings(&json_body(sent));
        assert!(r.input.iter().all(|t| received.contains(t)), "{}", target.0);
    }
}

// spec: INTEG-170
// spec: AI-042
// acceptance: independent
// Ein Test hinterlässt keine Ergebniszeile des Prompts und verbraucht nichts vom Crawl-Budget; ein späterer Lauf hat alle Einträge.
#[tokio::test]
async fn test_results_do_not_become_crawl_results() {
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let ps = pages(2);
    let dir = tmp("pb-tester-results");
    let path = crawl(&dir.0, &ps);
    let cfg = config(&[chat("a", PROVIDERS[0], json!({}))]);
    let r = test(&env, &path, &cfg, &ps).await;
    assert_eq!(r.status, SUCCESS);
    assert_eq!(rows(&path, &cfg, "a"), 0);
    run(&env, &path, &cfg, &ps).await;
    assert_eq!(rows(&path, &cfg, "a"), 2);
    assert!(statuses(&path, &cfg, "a")
        .iter()
        .all(|s| s.starts_with(SUCCESS)));
}
