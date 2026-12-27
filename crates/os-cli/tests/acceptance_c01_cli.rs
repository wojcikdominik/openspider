//! Unabhängige Abnahmetests M4-C01: KI-Aufgaben in Kommandozeile und Zeitplanung, Stichprobe.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` AI-011 – AI-015, AI-018, AI-020, AI-022, AI-023 (Klarstellung
//! 27.12.2026), `06-output-ops.md` OUT-194, OUT-201, OUT-204, OUT-206 und `05-ui.md` UI-004, UI-013. Alles läuft gegen den
//! ai-mock und die Testsite; Schlüssel sind erfunden und stehen nur in Umgebungsvariablen des Kindprozesses.
//!
//! Kosten je Request: eigene Preistabelle (`OPENSPIDER_AI_PRICING_FILE`) mit Tokenpreis 0 und Gebühr 0,004 USD je Request;
//! damit sind Reservierung und Ist-Kosten gleich (Vorgabe aus OUT-201 und AI-013).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use common::{column, file_names, read_csv, resolve, Env, Run};
use os_model::budget::MicroUsd;
use os_model::config::{
    ModelChoice, ProviderEndpoint, SegmentCondition, SegmentConfig, SegmentGroup, TaskModelConfig,
};
use os_model::settings::AppSettings;
use os_model::{CrawlConfig, SegmentOp, UiLanguage};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use os_testsite::{fixtures_root, SiteOptions, TestSite};
use serde_json::{json, Value};

const DECISIONS: &str = "/openai/v1/decisions";
const RESPONSES: &str = "/openai/v1/responses";
const CHAT: &str = "/openrouter/api/v1/chat/completions";
const KEY: &str = "sk-TEST-C01-ACCEPTANCE-7f3a9b1c2d";
const QUESTION: &str = "t-page-type";
/// |S| der Fixture-Site (08 Konventionen).
const IN_SCOPE: u64 = 22;
const NO_CONFIRMATION: MicroUsd = MicroUsd(u64::MAX);

struct Lab {
    env: Env,
    mock: AiMock,
    server: MockServer,
    site: TestSite,
}

impl Lab {
    async fn new() -> Lab {
        Lab::with_site(&fixtures_root().join("ai/site")).await
    }

    async fn with_site(dir: &Path) -> Lab {
        Lab::with_mock(dir, AiMock::fixtures().unwrap()).await
    }

    async fn with_mock(dir: &Path, mock: AiMock) -> Lab {
        let server = MockServer::start(mock.registrations()).await.unwrap();
        let lab = Lab {
            env: Env::new(),
            mock,
            server,
            site: start_site(dir).await,
        };
        lab.settings(|s| {
            s.ai_app.preview_enabled = true;
            s.ai_app.redact_personal_data = false;
            s.ai_app.confirmation_threshold = NO_CONFIRMATION;
            for (provider, path) in [
                ("openai", "/openai/v1"),
                ("openrouter", "/openrouter/api/v1"),
            ] {
                s.ai_app.provider_endpoints.insert(
                    provider.into(),
                    ProviderEndpoint {
                        timeout_seconds: 20,
                        concurrent_requests: 1,
                        base_url: Some(format!("http://{}{path}", lab.server.addr())),
                        ..Default::default()
                    },
                );
            }
        });
        std::fs::write(lab.pricing(), pricing().to_string()).unwrap();
        lab
    }

    fn pricing(&self) -> PathBuf {
        self.env.work.path().join("pricing.json")
    }

    fn settings(&self, change: impl FnOnce(&mut AppSettings)) {
        let mut s = AppSettings::load(self.env.home.path()).unwrap();
        change(&mut s);
        s.save(self.env.home.path()).unwrap();
    }

    /// Schreibt ein Profil und liefert seinen Pfad.
    fn profile(&self, cfg: &CrawlConfig) -> String {
        let path = self.env.work.path().join("c01.osconfig");
        std::fs::write(&path, cfg.to_osconfig_string().unwrap()).unwrap();
        path.display().to_string()
    }

    fn command(&self, args: &[String]) -> std::process::Command {
        let mut cmd = self.env.command();
        cmd.args(args)
            .env("OPENSPIDER_AI_KEY_OPENAI", KEY)
            .env("OPENSPIDER_AI_KEY_OPENROUTER", KEY)
            .env("OPENSPIDER_AI_PRICING_FILE", self.pricing());
        cmd
    }

    /// Führt das Binary aus und prüft bei jedem Lauf, dass kein Schlüssel und kein Seiteninhalt ausgegeben wird (AI-022).
    async fn run(&self, args: Vec<String>) -> Run {
        let mut cmd = self.command(&args);
        let run = tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
            .await
            .unwrap();
        assert_clean(&run);
        run
    }

    fn crawl(&self, profile: &str, extra: &[&str]) -> Vec<String> {
        let mut args: Vec<String> = [
            "--crawl",
            "http://ai.test/",
            "--resolve",
            &resolve(&self.site),
            "--config",
            profile,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        args.extend(extra.iter().map(|s| s.to_string()));
        args
    }

    /// Späterer KI-Lauf auf der gespeicherten Crawl-Datei.
    fn again(&self, file: &Path, extra: &[&str]) -> Vec<String> {
        let mut args = vec![
            "--load-crawl".to_string(),
            file.file_stem().unwrap().to_string_lossy().into_owned(),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        args
    }

    fn sent(&self, path: &str) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.path == path && !r.aborted)
            .collect()
    }

    /// Alle Requests an KI-Anbieter außer dem Abruf von Modelllisten.
    fn paid(&self) -> usize {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.method == "POST" && !r.path.starts_with("/__mock"))
            .count()
    }

    fn only_file(&self) -> PathBuf {
        let files = self.env.crawl_files();
        assert_eq!(files.len(), 1, "{files:?}");
        files[0].clone()
    }

    async fn control(&self, path: &str, body: Value) {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("http://{}{path}", self.server.addr()))
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
    }

    fn assert_nothing_happened(&self, run: &Run) {
        assert_eq!(run.code, 2, "{}", run.dump());
        assert_eq!(
            self.site.total_requests(),
            0,
            "Fehler erst nach Crawlbeginn"
        );
        assert_eq!(self.mock.requests().len(), 0, "KI-Request trotz Fehler");
        assert!(self.env.crawl_files().is_empty(), "Crawl-Datei angelegt");
    }
}

async fn start_site(dir: &Path) -> TestSite {
    TestSite::start_dir_with(
        dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap()
}

fn pricing() -> Value {
    let entry = |endpoint: &str, caps: Value| {
        json!({
            "provider": "openai", "model": "gpt-6-luna", "endpoint": endpoint,
            "input_per_million": 0, "output_per_million": 0, "per_request": 0.004,
            "capabilities": caps,
            "source_url": "docs/spec/08-ai.md", "verified_at": "2026-12-27",
        })
    };
    json!({
        "test_only": true, "source_url": "docs/spec/08-ai.md", "verified_at": "2026-12-27", "currency": "USD",
        "prices": [
            entry("decisions", json!({"decisions": true})),
            entry("responses", json!({"text": true, "structured_output": true, "vision": true, "batch": true})),
        ],
    })
}

fn assert_clean(run: &Run) {
    for text in [&run.stdout, &run.stderr] {
        assert!(!text.contains(KEY), "Schlüssel in der Ausgabe");
        assert!(
            !text.contains("MOCK-ID:") && !text.contains("Robuster Rucksack mit 30 Liter"),
            "Seiteninhalt in der Ausgabe:\n{text}"
        );
    }
}

/// Profil mit der aktiven Seitentyp-Frage (eigene ID, damit die Systemfrage nicht gewinnt).
fn config() -> CrawlConfig {
    let mut q: Value = serde_json::from_str(
        &std::fs::read_to_string(
            fixtures_root().join("ai/decisions/questions/valid/page-type.question.json"),
        )
        .unwrap(),
    )
    .unwrap();
    q["id"] = json!(QUESTION);
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = vec![q];
    cfg.ai.active_questions = vec![QUESTION.into()];
    cfg.speed.threads = 1;
    cfg
}

fn counts(file: &Path) -> BTreeMap<String, u64> {
    let f = CrawlFile::open(file, OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::status_counts(f.conn(), QUESTION, "1.0.0").unwrap()
}

fn count(file: &Path, status: &str) -> u64 {
    counts(file).get(status).copied().unwrap_or(0)
}

/// Verbuchte Kosten in µUSD.
fn spent(file: &Path) -> u64 {
    let f = CrawlFile::open(file, OpenMode::ReadOnly).unwrap();
    os_store::ai::requests::total_cost(f.conn()).unwrap().0
}

/// Markierungen der gesendeten Seiten (je Request eine).
fn pages(requests: &[RequestRecord]) -> Vec<String> {
    let mut ids: Vec<String> = requests
        .iter()
        .map(|r| {
            let at = r.body.find("MOCK-ID:").expect("Seitentext im Request");
            r.body[at + 8..]
                .split(|c: char| c.is_whitespace() || c == '"' || c == '\\')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    ids.sort();
    ids
}

fn unique(ids: &[String]) -> BTreeSet<String> {
    ids.iter().cloned().collect()
}

/// Alle Dezimalzahlen eines Textes (Punkt oder Komma).
fn decimals(text: &str) -> Vec<f64> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .filter_map(|t| {
            t.trim_matches(['.', ','])
                .replace(',', ".")
                .parse::<f64>()
                .ok()
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// 1. Einwilligung, Budget, Schalter
// ---------------------------------------------------------------------------------------------------------------------

// spec: AI-022 [M4]
// spec: AI-018 [M4]
// acceptance: independent
// `--ai-tasks decisions` ohne `--ai-consent` → Exit 2 vor dem Crawl mit verständlicher Meldung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_consent_ends_before_the_crawl() {
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    let run = lab
        .run(lab.crawl(
            &profile,
            &["--ai-tasks", "decisions", "--api-budget", "1.00"],
        ))
        .await;
    lab.assert_nothing_happened(&run);
    assert!(run.stderr.contains("--ai-consent"), "{}", run.dump());
}

// spec: AI-022 [M4]
// acceptance: independent
// Ohne `--api-budget`, ohne `--ai-budget` und ohne Profil → Exit 2 vor dem Crawl; die Meldung nennt das Budget.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_budget_ends_before_the_crawl() {
    let lab = Lab::new().await;
    let args: Vec<String> = [
        "--crawl",
        "http://ai.test/",
        "--resolve",
        &resolve(&lab.site),
        "--ai-tasks",
        "decisions",
        "--ai-questions",
        "page-type",
        "--ai-consent",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let run = lab.run(args).await;
    lab.assert_nothing_happened(&run);
    assert!(run.stderr.contains("--api-budget"), "{}", run.dump());
}

// spec: AI-022 [M4]
// spec: AI-023 [M4]
// acceptance: independent
// Klarstellung 27.12.2026: Ein im Profil gespeichertes Budget (auch der Standard) zählt als vorhandenes Budget.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_profile_budget_is_enough() {
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    let run = lab
        .run(lab.crawl(&profile, &["--ai-tasks", "decisions", "--ai-consent"]))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(lab.sent(DECISIONS).len() as u64, IN_SCOPE);
    assert_eq!(count(&lab.only_file(), "Success"), IN_SCOPE);
}

// spec: AI-022 [M4]
// acceptance: independent
// Unbekannte Frage-ID bzw. unbekannte Aufgabe → Exit 2 vor dem Crawl; die Meldung nennt den Wert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_questions_and_tasks_end_before_the_crawl() {
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    for (extra, name) in [
        (
            vec![
                "--ai-tasks",
                "decisions",
                "--ai-questions",
                "gibt-es-nicht-c01",
            ],
            "gibt-es-nicht-c01",
        ),
        (vec!["--ai-tasks", "unbekannt-c01"], "unbekannt-c01"),
    ] {
        let mut extra = extra;
        extra.extend(["--ai-consent", "--api-budget", "1"]);
        let run = lab.run(lab.crawl(&profile, &extra)).await;
        lab.assert_nothing_happened(&run);
        assert!(run.stderr.contains(name), "{}", run.dump());
    }
}

// spec: AI-022 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// Schalter „KI“ aus: Die Optionen fehlen in der Hilfe und werden vor dem Crawl abgelehnt; mit Schalter an stehen sie dort.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_switch_hides_and_rejects_the_options() {
    const OPTIONS: [&str; 9] = [
        "--ai-tasks",
        "--ai-questions",
        "--ai-consent",
        "--ai-budget",
        "--api-budget",
        "--ai-batch",
        "--ai-reuse-cache",
        "--ai-sample-seed",
        "--ai-sample-by-segment",
    ];
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    let help = lab.run(vec!["--help".into()]).await;
    for o in OPTIONS {
        assert!(help.stdout.contains(o), "{o} fehlt bei Schalter an");
    }
    lab.settings(|s| s.ai_app.preview_enabled = false);
    let help = lab.run(vec!["--help".into()]).await;
    assert_eq!(help.code, 0);
    for o in OPTIONS {
        assert!(!help.stdout.contains(o), "{o} sichtbar bei Schalter aus");
    }
    let run = lab
        .run(lab.crawl(
            &profile,
            &[
                "--ai-tasks",
                "decisions",
                "--ai-consent",
                "--api-budget",
                "1",
            ],
        ))
        .await;
    lab.assert_nothing_happened(&run);
}

// ---------------------------------------------------------------------------------------------------------------------
// 2. Budget
// ---------------------------------------------------------------------------------------------------------------------

// spec: OUT-201 [M4]
// spec: AI-013 [M4]
// acceptance: independent
// `--api-budget 0.01` bei 0,004 USD je Request → genau 2 KI-Requests, danach `Budget exceeded`; Crawl und Exporte vollständig,
// Exit 0; mit `--strict` 4 (AI-022: `Budget exceeded` gilt als Warnung).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn crawl_budget_allows_exactly_two_requests() {
    for (strict, code) in [(false, 0), (true, 4)] {
        let lab = Lab::new().await;
        let profile = lab.profile(&config());
        let out = lab.env.out().display().to_string();
        let mut extra = vec![
            "--ai-tasks",
            "decisions",
            "--ai-consent",
            "--api-budget",
            "0.01",
            "--output-folder",
            &out,
            "--export-tabs",
            "Internal:All",
        ];
        if strict {
            extra.push("--strict");
        }
        let run = lab.run(lab.crawl(&profile, &extra)).await;
        assert_eq!(run.code, code, "{}", run.dump());
        assert_eq!(lab.sent(DECISIONS).len(), 2, "{}", run.dump());
        assert_eq!(lab.paid(), 2);
        let file = lab.only_file();
        assert_eq!(count(&file, "Success"), 2, "{:?}", counts(&file));
        assert_eq!(
            count(&file, "Budget exceeded"),
            IN_SCOPE - 2,
            "{:?}",
            counts(&file)
        );
        assert_eq!(spent(&file), 8_000);
        assert!(run.stderr.contains("Budget exceeded"), "{}", run.dump());
        // Crawl vollständig: alle 25 Seiten aus G stehen im Export.
        let rows = read_csv(&lab.env.out().join("internal_all.csv"));
        let pages = column(&rows, "Address");
        for path in ["products/5", "guides/3", "noindex", "error", "redirect"] {
            assert!(
                pages.contains(&format!("http://ai.test/{path}")),
                "{path} fehlt: {pages:?}"
            );
        }
    }
}

// spec: AI-022 [M4]
// spec: AI-013 [M4]
// acceptance: independent
// Teilbudget „KI gesamt“ 0,008 USD bei Crawl-Budget 1,00 USD → genau 2 Requests, Rest `Budget exceeded`. Allein `--ai-budget`
// genügt als Budgetangabe.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ai_budget_limits_the_ai_share() {
    for extra in [
        vec!["--api-budget", "1.00", "--ai-budget", "0.008"],
        vec!["--ai-budget", "0.01"],
    ] {
        let lab = Lab::new().await;
        let profile = lab.profile(&config());
        let mut args = vec!["--ai-tasks", "decisions", "--ai-consent"];
        args.extend(extra);
        let run = lab.run(lab.crawl(&profile, &args)).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        assert_eq!(lab.sent(DECISIONS).len(), 2, "{}", run.dump());
        assert_eq!(count(&lab.only_file(), "Budget exceeded"), IN_SCOPE - 2);
    }
}

// spec: AI-013 [M4]
// acceptance: independent
// Teilbudget der Aufgabe `suggest-title` aus dem Profil (Nachtrag 28.11.2026, K4-46): stoppt nur die Title-Vorschläge, die
// Fragen laufen alle.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_budget_stops_only_that_task() {
    let lab = Lab::new().await;
    let mut cfg = config();
    cfg.ai
        .budget
        .tasks
        .entry("ai".into())
        .or_default()
        .insert("suggest-title".into(), MicroUsd(8_000));
    let profile = lab.profile(&cfg);
    let run = lab
        .run(lab.crawl(
            &profile,
            &[
                "--ai-tasks",
                "decisions,suggest-title",
                "--ai-consent",
                "--api-budget",
                "1.00",
            ],
        ))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(lab.sent(DECISIONS).len() as u64, IN_SCOPE, "{}", run.dump());
    assert_eq!(
        lab.sent(RESPONSES).len(),
        2,
        "Title-Vorschläge: {}",
        run.dump()
    );
    let file = lab.only_file();
    assert_eq!(count(&file, "Success"), IN_SCOPE);
    let f = CrawlFile::open(&file, OpenMode::ReadOnly).unwrap();
    let exceeded: i64 = f
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM ai_suggestions WHERE status = 'Budget exceeded'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(exceeded > 0, "offene Title-Vorschläge ohne Status");
}

// spec: AI-013 [M4]
// acceptance: independent
// „Budget erhöhen und fortsetzen“ sendet nur die Einträge mit `Budget exceeded`; der bisherige Verbrauch gilt weiter. Auf der
// Kommandozeile ist das ein weiterer Lauf auf der Crawl-Datei: mit gleichem Budget 0, mit höherem genau 20 Requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_later_run_with_a_higher_budget_sends_only_the_open_entries() {
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    let ai = |budget: &'static str| {
        [
            "--ai-tasks",
            "decisions",
            "--ai-consent",
            "--api-budget",
            budget,
        ]
    };
    let run = lab.run(lab.crawl(&profile, &ai("0.01"))).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(lab.sent(DECISIONS).len(), 2);
    let file = lab.only_file();
    let run = lab.run(lab.again(&file, &ai("0.01"))).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(lab.sent(DECISIONS).len(), 2, "Verbrauch gilt weiter");
    let run = lab.run(lab.again(&file, &ai("1.00"))).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let ids = pages(&lab.sent(DECISIONS));
    assert_eq!(ids.len() as u64, IN_SCOPE, "{}", run.dump());
    assert_eq!(
        unique(&ids).len(),
        ids.len(),
        "Seite doppelt bezahlt: {ids:?}"
    );
    assert_eq!(count(&file, "Budget exceeded"), 0, "{:?}", counts(&file));
    assert_eq!(spent(&file), 88_000);
}

// ---------------------------------------------------------------------------------------------------------------------
// 3. Wiederverwendung
// ---------------------------------------------------------------------------------------------------------------------

/// Kopie der Fixture-Site, in der sich der Seitentext der Seiten mit diesen Markierungen geändert hat.
fn changed_site(dir: &Path, ids: &[&str]) {
    let mut text = std::fs::read_to_string(fixtures_root().join("ai/site/scenario.toml")).unwrap();
    for id in ids {
        let mark = format!("<p>MOCK-ID:{id}</p>");
        assert_eq!(text.matches(&mark).count(), 1, "{id}");
        text = text.replace(&mark, &format!("<p>Neuer Absatz seit gestern.</p>{mark}"));
    }
    std::fs::write(dir.join("scenario.toml"), text).unwrap();
}

// spec: AI-015 [M4]
// spec: AI-022 [M4]
// acceptance: independent
// Recrawl mit `--ai-reuse-cache`: unveränderte Site → 0 Requests, 22 × `Success (cached)`; 3 geänderte Seiten → genau diese 3.
// Die übernommene Datei bleibt byte-identisch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reuse_cache_sends_only_changed_pages() {
    let mut lab = Lab::new().await;
    let profile = lab.profile(&config());
    let ai = [
        "--ai-tasks",
        "decisions",
        "--ai-consent",
        "--api-budget",
        "1",
    ];
    let run = lab.run(lab.crawl(&profile, &ai)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(lab.sent(DECISIONS).len() as u64, IN_SCOPE);
    let first = lab.env.work.path().join("vorlauf.ospider");
    std::fs::copy(lab.only_file(), &first).unwrap();
    let before = std::fs::read(&first).unwrap();
    let known: BTreeSet<PathBuf> = lab.env.crawl_files().into_iter().collect();
    let first_arg = first.display().to_string();
    let mut reuse = ai.to_vec();
    reuse.extend(["--ai-reuse-cache", &first_arg]);

    let run = lab.run(lab.crawl(&profile, &reuse)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(
        lab.sent(DECISIONS).len() as u64,
        IN_SCOPE,
        "0 neue Requests"
    );
    let second = lab
        .env
        .crawl_files()
        .into_iter()
        .find(|f| !known.contains(f))
        .unwrap();
    assert_eq!(count(&second, "Success (cached)"), IN_SCOPE);
    assert_eq!(spent(&second), 0);

    let changed = tempfile::tempdir().unwrap();
    changed_site(changed.path(), &["product-1", "guide-2", "category-3"]);
    lab.site = start_site(changed.path()).await;
    let run = lab.run(lab.crawl(&profile, &reuse)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let all = lab.sent(DECISIONS);
    assert_eq!(
        pages(&all[IN_SCOPE as usize..]),
        ["category-3", "guide-2", "product-1"]
    );
    assert!(
        before == std::fs::read(&first).unwrap(),
        "Vorlauf verändert"
    );
}

// spec: AI-015 [M4]
// acceptance: independent
// Zweiter Lauf auf derselben Crawl-Datei → 0 Requests, Kosten unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_run_on_the_same_file_sends_nothing() {
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    let ai = [
        "--ai-tasks",
        "decisions",
        "--ai-consent",
        "--api-budget",
        "1",
    ];
    let run = lab.run(lab.crawl(&profile, &ai)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let file = lab.only_file();
    let run = lab.run(lab.again(&file, &ai)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(lab.sent(DECISIONS).len() as u64, IN_SCOPE);
    assert_eq!(spent(&file), 88_000);
}

// ---------------------------------------------------------------------------------------------------------------------
// 4. Preis erst mit der Modellliste bekannt
// ---------------------------------------------------------------------------------------------------------------------

/// Crawl mit der Seitentyp-Frage auf `model` und Export; Crawl und Export laufen in jedem Fall durch. Das Profil trägt ein
/// Budget von 100 USD, `budget` sind die ausdrücklichen Budgetangaben des Aufrufs (leer = nur Profilbudget).
async fn priced_run(
    threshold: MicroUsd,
    model: Option<ModelChoice>,
    mock: AiMock,
    budget: &[&str],
) -> (Lab, Run) {
    let lab = Lab::with_mock(&fixtures_root().join("ai/site"), mock).await;
    lab.settings(|s| s.ai_app.confirmation_threshold = threshold);
    let mut table = pricing();
    table["prices"][0]["per_request"] = json!(0.10);
    std::fs::write(lab.pricing(), table.to_string()).unwrap();
    lab.mock.set_models(
        "openrouter",
        json!({"data": [{
            "id": "mock/text", "name": "Mock text", "context_length": 200000,
            "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]},
            "supported_parameters": ["response_format", "structured_outputs"],
            "pricing": {"prompt": "0", "completion": "0", "request": "0.10", "image": "0"}
        }]}),
    );
    let mut cfg = config();
    cfg.ai.tasks.insert(
        "decision".into(),
        TaskModelConfig {
            model,
            ..Default::default()
        },
    );
    cfg.ai.budget.crawl = MicroUsd(100_000_000);
    let profile = lab.profile(&cfg);
    let out = lab.env.out().display().to_string();
    let mut extra = vec![
        "--ai-tasks",
        "decisions",
        "--ai-consent",
        "--output-folder",
        &out,
        "--export-tabs",
        "Internal:All",
    ];
    extra.extend(budget);
    let run = lab.run(lab.crawl(&profile, &extra)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(file_names(&lab.env.out()), ["internal_all.csv"]);
    (lab, run)
}

/// Protokollzeilen (Status, Reservierung, Kosten, Fehler) für Fehlermeldungen.
fn log_rows(file: &Path) -> Vec<String> {
    let f = CrawlFile::open(file, OpenMode::ReadOnly).unwrap();
    let mut stmt = f.conn().prepare("SELECT url_id, status, reservation_microusd, cost_microusd, over_reservation FROM ai_requests").unwrap();
    let names: Vec<String> = stmt.column_names().map(|n| n.to_string()).collect();
    let rows = stmt
        .query_map([], |r| {
            Ok(names
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    format!(
                        "{n}={}",
                        match r.get_ref(i).unwrap().as_str() {
                            Ok(t) => t.to_string(),
                            Err(_) => format!("{:?}", r.get_ref(i).unwrap()),
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(" "))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// Mock, der für jede Seite der Fixture-Site eine gültige strukturierte Antwort auf die Seitentyp-Frage liefert.
fn valid_answers() -> AiMock {
    let site = std::fs::read_to_string(fixtures_root().join("ai/site/scenario.toml")).unwrap();
    let mut probabilities = serde_json::Map::new();
    for value in config().ai.questions[0]["choices"].as_array().unwrap() {
        probabilities.insert(value["value"].as_str().unwrap().into(), json!(0.0));
    }
    probabilities["product"] = json!(1.0);
    let answer = json!({"default": {"probabilities": probabilities, "abstain": false}});
    let book: serde_json::Map<String, Value> = site
        .split("MOCK-ID:")
        .skip(1)
        .map(|t| (t.split('<').next().unwrap().to_string(), answer.clone()))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("c01.json"), Value::Object(book).to_string()).unwrap();
    AiMock::from_fragments(dir.path()).unwrap()
}

fn openrouter() -> Option<ModelChoice> {
    Some(ModelChoice {
        provider: "openrouter".into(),
        model: "mock/text".into(),
        endpoint: "chat-completions".into(),
    })
}

fn assert_waits(lab: &Lab, run: &Run) {
    let file = lab.only_file();
    assert_eq!(
        lab.paid(),
        0,
        "Request ohne Bestätigung; {:?}\n{}",
        log_rows(&file),
        run.dump()
    );
    assert_eq!(
        count(&file, "Pending (confirmation)"),
        IN_SCOPE,
        "{:?}",
        counts(&file)
    );
    assert!(
        run.stderr
            .lines()
            .any(|l| l.contains("--api-budget")
                && decimals(l).iter().any(|v| (v - 2.2).abs() < 0.005)),
        "keine Warnung mit erwartetem Betrag 2,20 USD und `--api-budget`: {}",
        run.dump()
    );
}

// spec: AI-012 [M4]
// spec: AI-022 [M4]
// spec: AI-011 [M4]
// acceptance: independent
// Klarstellung 27.12.2026 (Kostenbestätigung ohne Dialog): Das Budget steht nur im Profil, 22 × 0,10 USD = 2,20 USD liegen
// über der Schwelle 1,00 USD → 0 Requests, `Pending (confirmation)`, Warnung mit erwartetem Betrag und `--api-budget`. Gilt
// für Preise aus der Modellliste (erst beim Lauf bekannt) und aus der Preistabelle.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_profile_budget_above_the_threshold_waits_for_confirmation() {
    for (model, mock) in [
        (openrouter(), valid_answers()),
        (None, AiMock::fixtures().unwrap()),
    ] {
        let (lab, run) = priced_run(MicroUsd(1_000_000), model, mock, &[]).await;
        assert_waits(&lab, &run);
    }
}

// spec: AI-012 [M4]
// spec: AI-022 [M4]
// acceptance: independent
// Dieselbe Klarstellung: Ein ausdrücklich genanntes Budget bestätigt die Kosten bis zu diesem Betrag. Mit 3,00 USD lägen
// 2,20 USD über der Schwelle und über 50 % des Budgets; trotzdem gehen alle 22 Seiten ohne Rückfrage hinaus.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_explicit_budget_confirms_the_cost() {
    for option in ["--api-budget", "--ai-budget"] {
        for (model, mock) in [
            (openrouter(), valid_answers()),
            (None, AiMock::fixtures().unwrap()),
        ] {
            let (lab, run) = priced_run(MicroUsd(1_000_000), model, mock, &[option, "3.00"]).await;
            let file = lab.only_file();
            assert_eq!(
                count(&file, "Success"),
                IN_SCOPE,
                "{option}: {}",
                run.dump()
            );
            assert_eq!(lab.paid() as u64, IN_SCOPE, "{option}");
            assert_eq!(spent(&file), 2_200_000, "{option}");
        }
    }
}

// spec: AI-012 [M4]
// spec: AI-013 [M4]
// acceptance: independent
// Gegenprobe unter der Schwelle: Der Preis aus der Modellliste gilt (Budget 100 USD reicht für alle 22 Seiten), jede Seite
// geht hinaus und kostet 0,10 USD je Request; kein Eintrag endet mit `Budget exceeded`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_price_from_the_model_list_below_the_threshold_runs() {
    let (lab, run) = priced_run(
        NO_CONFIRMATION,
        openrouter(),
        valid_answers(),
        &["--api-budget", "100"],
    )
    .await;
    let file = lab.only_file();
    let sent = lab.sent(CHAT);
    assert_eq!(
        count(&file, "Budget exceeded"),
        0,
        "{:?}\n{}",
        log_rows(&file),
        run.dump()
    );
    assert_eq!(count(&file, "Success"), IN_SCOPE, "{}", run.dump());
    assert_eq!(unique(&pages(&sent)).len() as u64, IN_SCOPE);
    assert_eq!(spent(&file), sent.len() as u64 * 100_000);
}

// spec: AI-013 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Unbrauchbare Antworten (die Standardantwort des Mocks verletzt das Schema) sind Teilfehler je Eintrag: Solange das Budget
// von 100 USD reicht und keine Reservierung überschritten ist, erhält kein Eintrag `Budget exceeded`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_answers_do_not_exhaust_the_budget() {
    let (lab, run) = priced_run(
        NO_CONFIRMATION,
        openrouter(),
        AiMock::fixtures().unwrap(),
        &["--api-budget", "100"],
    )
    .await;
    let file = lab.only_file();
    assert_eq!(
        count(&file, "Budget exceeded"),
        0,
        "{:?}\n{}",
        log_rows(&file),
        run.dump()
    );
    assert_eq!(unique(&pages(&lab.sent(CHAT))).len() as u64, IN_SCOPE);
}

// ---------------------------------------------------------------------------------------------------------------------
// 5. Stichprobe
// ---------------------------------------------------------------------------------------------------------------------

const SAMPLE: [&str; 7] = [
    "--ai-tasks",
    "decisions",
    "--ai-consent",
    "--api-budget",
    "1",
    "--ai-sample",
    "5",
];

async fn sample(seed: &str) -> (BTreeSet<String>, Lab, Run) {
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    let mut extra = SAMPLE.to_vec();
    extra.extend(["--ai-sample-seed", seed]);
    let run = lab.run(lab.crawl(&profile, &extra)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let ids = pages(&lab.sent(DECISIONS));
    assert_eq!(ids.len(), 5, "Stichprobe von 5: {}", run.dump());
    (unique(&ids), lab, run)
}

// spec: AI-023 [M4]
// acceptance: independent
// Gleicher Seed → identische URL-Menge bei zwei getrennten Läufen; der Seed legt die Auswahl fest (von drei anderen Seeds
// ergibt mindestens einer eine andere Menge).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_seed_determines_the_sample() {
    let (first, ..) = sample("7").await;
    let (second, ..) = sample("7").await;
    assert_eq!(first, second);
    let mut other = false;
    for seed in ["8", "9", "10"] {
        other |= sample(seed).await.0 != first;
    }
    assert!(other, "Seed ohne Wirkung: {first:?}");
}

// spec: AI-023 [M4]
// acceptance: independent
// Übrige Einträge `Pending`; die Ausgabe nennt die Hochrechnung auf den Gesamtlauf (Ist 22 × 0,004 = 0,088 USD, ±30 %); der
// volle Lauf danach sendet nur die übrigen 17 Seiten.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_sample_projects_the_cost_and_is_reused_by_the_full_run() {
    let (sampled, lab, run) = sample("7").await;
    let file = lab.only_file();
    assert_eq!(count(&file, "Pending"), IN_SCOPE - 5, "{:?}", counts(&file));
    let text = format!("{}\n{}", run.stdout, run.stderr);
    assert!(
        decimals(&text)
            .iter()
            .any(|v| (0.0616..=0.1144).contains(v)),
        "keine Hochrechnung um 0,088 USD:\n{text}"
    );
    let run = lab
        .run(lab.again(
            &file,
            &[
                "--ai-tasks",
                "decisions",
                "--ai-consent",
                "--api-budget",
                "1",
            ],
        ))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let all = lab.sent(DECISIONS);
    assert_eq!(all.len() as u64, IN_SCOPE, "{}", run.dump());
    assert!(unique(&pages(&all[5..])).is_disjoint(&sampled));
    assert_eq!(spent(&file), 88_000);
}

// spec: AI-023 [M4]
// acceptance: independent
// Mit Schichtung enthält die Stichprobe aus jedem Segment mit ≥ 1 URL mindestens eine URL.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stratified_sample_covers_every_segment() {
    let segment = |name: &str, path: &str| SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: path.into(),
            }],
        }],
    };
    for seed in ["1", "2", "3"] {
        let lab = Lab::new().await;
        let mut cfg = config();
        cfg.segments.list = vec![
            segment("Produkte", "/products/"),
            segment("Kategorien", "/categories/"),
            segment("Ratgeber", "/guides/"),
            segment("Kontakt", "/contact"),
        ];
        let profile = lab.profile(&cfg);
        let mut extra = SAMPLE.to_vec();
        extra.extend(["--ai-sample-by-segment", "--ai-sample-seed", seed]);
        let run = lab.run(lab.crawl(&profile, &extra)).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let ids = pages(&lab.sent(DECISIONS));
        assert_eq!(ids.len(), 5, "{ids:?}");
        for prefix in ["product-", "category-", "guide-", "contact"] {
            assert!(
                ids.iter().any(|i| i.starts_with(prefix)),
                "Seed {seed}, Segment {prefix} fehlt: {ids:?}"
            );
        }
    }
}

// spec: AI-023 [M4]
// acceptance: independent
// Stichprobe mit einer nicht unterstützten Aufgabe und Größen außerhalb von 5–500 → Exit 2 vor dem Crawl.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unsupported_samples_end_before_the_crawl() {
    let lab = Lab::new().await;
    let profile = lab.profile(&config());
    for (tasks, size) in [
        ("audit-summary", "5"),
        ("decisions,audit-summary", "5"),
        ("decisions", "4"),
        ("decisions", "501"),
    ] {
        let run = lab
            .run(lab.crawl(
                &profile,
                &[
                    "--ai-tasks",
                    tasks,
                    "--ai-consent",
                    "--api-budget",
                    "1",
                    "--ai-sample",
                    size,
                ],
            ))
            .await;
        lab.assert_nothing_happened(&run);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// 6. Fortschritt als JSON
// ---------------------------------------------------------------------------------------------------------------------

// spec: UI-013 [M4]
// spec: OUT-205
// acceptance: independent
// `--json-progress` liefert Verbrauch und Budget als Zahl mit Punkt, unabhängig von der UI-Sprache.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn json_progress_reports_amounts_as_numbers_in_every_language() {
    for language in [UiLanguage::De, UiLanguage::En] {
        let lab = Lab::new().await;
        lab.settings(|s| s.general.language = language);
        let profile = lab.profile(&config());
        let run = lab
            .run(lab.crawl(
                &profile,
                &[
                    "--ai-tasks",
                    "decisions",
                    "--ai-consent",
                    "--api-budget",
                    "0.01",
                    "--json-progress",
                ],
            ))
            .await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let lines: Vec<Value> = run
            .stderr
            .lines()
            .filter(|l| l.starts_with('{'))
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
            .collect();
        let last = lines
            .iter()
            .rfind(|l| l.get("cost_usd").is_some())
            .unwrap_or_else(|| panic!("kein `cost_usd`: {}", run.dump()));
        assert_eq!(last["cost_usd"].as_f64(), Some(0.008), "{last}");
        assert_eq!(last["budget_usd"].as_f64(), Some(0.01), "{last}");
        for l in &lines {
            for key in ["cost_usd", "budget_usd"] {
                assert!(l.get(key).is_none_or(Value::is_number), "{key}: {l}");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// 7. Geplante Aufgaben
// ---------------------------------------------------------------------------------------------------------------------

mod scheduled {
    use super::*;
    use os_sched::history::HistoryStore;
    use os_sched::tasks::ai::AiRun;
    use os_sched::tasks::{
        bundle, CrawlSpec, Execution, ExportFormat, ExportOptions, Notify, Output, Schedule,
        Source, Task, TaskStore,
    };

    fn task(lab: &Lab, consent: bool) -> Task {
        let mut cfg = config();
        cfg.network.resolve = vec![resolve(&lab.site)];
        Task {
            id: "c01".into(),
            name: "Nightly".into(),
            project: "Shop".into(),
            description: String::new(),
            enabled: true,
            schedule: Schedule::Daily {
                time: "03:00".into(),
                from: None,
            },
            crawl: CrawlSpec {
                source: Source::Spider {
                    url: "http://ai.test/".into(),
                },
                config: Some(lab.profile(&cfg)),
                auth_profile: None,
                overrides: BTreeMap::new(),
            },
            execution: Execution::default(),
            apis: Vec::new(),
            output: Output {
                ai: Some(AiRun {
                    consent,
                    tasks: vec!["decisions".into()],
                    api_budget: Some("1".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            exports: Vec::new(),
            export_options: Some(ExportOptions {
                items: vec![("tab".into(), "Internal:All".into())],
                format: ExportFormat::Csv,
                dir: lab.env.out().display().to_string(),
                single_workbook: false,
                skip_empty: false,
            }),
            preset: None,
            custom_summary: None,
            notify: Notify::default(),
        }
    }

    fn exported(dir: &Path) -> usize {
        std::fs::read_dir(dir).map_or(0, |d| {
            d.filter_map(Result::ok)
                .map(|e| {
                    let p = e.path();
                    if p.is_dir() {
                        exported(&p)
                    } else {
                        usize::from(p.file_name().is_some_and(|n| n == "internal_all.csv"))
                    }
                })
                .sum()
        })
    }

    // spec: AI-022 [M4]
    // spec: AI-018 [M4]
    // spec: AI-023 [M4]
    // acceptance: independent
    // `[output.ai]` ohne `consent`: Crawl und Exporte laufen, 0 KI-Requests, eine Warnung im Verlauf. Mit `consent`: 22
    // Requests, ohne diese Warnung.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_task_runs_ai_only_with_its_own_consent() {
        for consent in [false, true] {
            let lab = Lab::new().await;
            TaskStore::in_settings(lab.env.home.path())
                .save(task(&lab, consent))
                .unwrap();
            let run = lab.run(vec!["--run-task".into(), "c01".into()]).await;
            assert_eq!(run.code, 0, "{}", run.dump());
            assert_eq!(exported(&lab.env.out()), 1, "{}", run.dump());
            let record = HistoryStore::in_settings(lab.env.home.path())
                .last("c01")
                .unwrap();
            let named = record
                .warnings
                .iter()
                .filter(|w| {
                    let w = w.to_lowercase();
                    w.contains("consent") || w.contains("einwilligung")
                })
                .count();
            if consent {
                assert_eq!(lab.sent(DECISIONS).len() as u64, IN_SCOPE);
                assert_eq!(count(&lab.only_file(), "Success"), IN_SCOPE);
                assert_eq!(named, 0, "{:?}", record.warnings);
            } else {
                assert_eq!(lab.mock.requests().len(), 0, "{}", run.dump());
                assert_eq!(named, 1, "{:?}", record.warnings);
            }
        }
    }

    /// Trägt `reuse_cache` in den Abschnitt `[output.ai]` der gespeicherten Aufgabe ein (Schreibweise der Spec).
    fn set_reuse_cache(dir: &Path, cache: &Path) -> usize {
        let mut changed = 0;
        for e in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                changed += set_reuse_cache(&p, cache);
            } else if let Ok(text) = std::fs::read_to_string(&p) {
                if text.lines().any(|l| l.trim() == "[output.ai]") {
                    let line = format!(
                        "[output.ai]\nreuse_cache = {}",
                        json!(cache.display().to_string())
                    );
                    std::fs::write(&p, text.replacen("[output.ai]", &line, 1)).unwrap();
                    changed += 1;
                }
            }
        }
        changed
    }

    // spec: AI-022 [M4]
    // spec: AI-015 [M4]
    // spec: AI-023 [M4]
    // acceptance: independent
    // Ein geplanter Lauf mit `reuse_cache` des Vorlaufs sendet nur Requests für die drei geänderten Seiten; der Vorlauf bleibt
    // byte-identisch.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_task_with_reuse_cache_sends_only_changed_pages() {
        let mut lab = Lab::new().await;
        let store = TaskStore::in_settings(lab.env.home.path());
        store.save(task(&lab, true)).unwrap();
        let run_task = || vec!["--run-task".to_string(), "c01".into()];
        let run = lab.run(run_task()).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        assert_eq!(lab.sent(DECISIONS).len() as u64, IN_SCOPE);
        let first = lab.env.work.path().join("vorlauf.ospider");
        std::fs::copy(lab.only_file(), &first).unwrap();
        let before = std::fs::read(&first).unwrap();
        let known = lab.only_file();

        let changed = tempfile::tempdir().unwrap();
        changed_site(changed.path(), &["product-1", "guide-2", "category-3"]);
        lab.site = start_site(changed.path()).await;
        store.save(task(&lab, true)).unwrap();
        assert_eq!(
            set_reuse_cache(lab.env.home.path(), &first),
            1,
            "Vorbedingung: genau eine Aufgabendatei mit [output.ai]"
        );
        let run = lab.run(run_task()).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let all = lab.sent(DECISIONS);
        assert_eq!(
            pages(&all[IN_SCOPE as usize..]),
            ["category-3", "guide-2", "product-1"],
            "{}",
            run.dump()
        );
        let second = lab
            .env
            .crawl_files()
            .into_iter()
            .find(|f| *f != known)
            .unwrap();
        assert_eq!(count(&second, "Success (cached)"), IN_SCOPE - 3);
        assert!(
            before == std::fs::read(&first).unwrap(),
            "Vorlauf verändert"
        );
    }

    // spec: AI-022 [M4]
    // spec: AI-023 [M4]
    // acceptance: independent
    // Der Export einer Aufgabe entfernt die Einwilligung (auch nach dem Import), behält die übrigen KI-Angaben und lässt die
    // gespeicherte Aufgabe unverändert.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_export_of_a_task_carries_no_consent() {
        let lab = Lab::new().await;
        let stored = task(&lab, true);
        let text = bundle::export_text(std::slice::from_ref(&stored)).unwrap();
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            !compact.contains("consent=true") && !compact.contains("\"consent\":true"),
            "{text}"
        );
        let imported = bundle::import_text(&text).unwrap();
        let ai = imported[0].output.ai.as_ref().expect("KI-Angaben bleiben");
        assert!(!ai.consent);
        assert_eq!(ai.tasks, ["decisions"]);
        assert!(stored.output.ai.unwrap().consent);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// 8. Fehler des Anbieters, Schlüssel, Abbruch
// ---------------------------------------------------------------------------------------------------------------------

/// Sucht den Schlüssel in allen Dateien unter `dir`.
fn files_with_key(dir: &Path) -> Vec<PathBuf> {
    let mut hits = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
        let p = e.path();
        if p.is_dir() {
            hits.extend(files_with_key(&p));
        } else if std::fs::read(&p).is_ok_and(|b| b.windows(KEY.len()).any(|w| w == KEY.as_bytes()))
        {
            hits.push(p);
        }
    }
    hits
}

// spec: AI-022 [M4]
// spec: OUT-204
// acceptance: independent
// Anbieter antwortet mit 401 → Exit 0 (mit `--strict` 4); die Zusammenfassung nennt die Zahl der Einträge mit `Error: 401 …`.
// Der Schlüssel steht in keiner Ausgabe und keiner Datei.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejected_key_is_a_warning_and_never_printed() {
    for (strict, code) in [(false, 0), (true, 4)] {
        let lab = Lab::new().await;
        lab.control(
            "/__mock/scenario",
            json!({"provider": "openai", "scenario": "401", "count": 1000}),
        )
        .await;
        let profile = lab.profile(&config());
        let mut extra = vec![
            "--ai-tasks",
            "decisions",
            "--ai-consent",
            "--api-budget",
            "1",
        ];
        if strict {
            extra.push("--strict");
        }
        let run = lab.run(lab.crawl(&profile, &extra)).await;
        assert_eq!(run.code, code, "{}", run.dump());
        let failed: u64 = counts(&lab.only_file())
            .iter()
            .filter(|(s, _)| s.starts_with("Error: 401"))
            .map(|(_, n)| n)
            .sum();
        assert_eq!(failed, IN_SCOPE);
        assert!(
            run.stderr
                .lines()
                .chain(run.stdout.lines())
                .any(|l| l.contains("Error: 401") && l.contains(&failed.to_string())),
            "{}",
            run.dump()
        );
        assert_eq!(files_with_key(lab.env.home.path()), Vec::<PathBuf>::new());
        assert_eq!(files_with_key(lab.env.work.path()), Vec::<PathBuf>::new());
    }
}

#[cfg(unix)]
mod interrupt {
    use super::*;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    /// Wartepunkt mit Abbruch, kein Zeitbudget.
    async fn wait_until(what: &str, f: impl Fn() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "Zeitüberschreitung: {what}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    // spec: AI-022 [M4]
    // spec: AI-020 [M4]
    // spec: OUT-206
    // acceptance: independent
    // SIGINT, während nur noch die KI-Aufgaben laufen: Exit 130, keine Exporte, laufender Request übernommen, der Rest bleibt
    // `Pending`, die Crawl-Datei ist lesbar. Ein neuer Lauf auf der Datei sendet genau den Rest. Kein Schlüssel in Ausgabe
    // oder Dateien.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sigint_in_the_ai_phase_keeps_the_file_and_a_new_run_continues() {
        let lab = Lab::new().await;
        lab.control(
            "/__mock/scenario",
            json!({"provider": "openai", "scenario": "hold", "count": 1000}),
        )
        .await;
        let profile = lab.profile(&config());
        let out = lab.env.out().display().to_string();
        let ai = [
            "--ai-tasks",
            "decisions",
            "--ai-consent",
            "--api-budget",
            "1",
        ];
        let mut extra = ai.to_vec();
        extra.extend(["--output-folder", &out, "--export-tabs", "Internal:All"]);
        let mut cmd = lab.command(&lab.crawl(&profile, &extra));
        let child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        wait_until("Crawl fertig und KI-Request gehalten", || {
            let state = lab.env.crawl_files().first().and_then(|f| {
                CrawlFile::open(f, OpenMode::ReadOnly)
                    .ok()?
                    .get_meta("state")
                    .ok()?
            });
            state.as_deref() == Some("Completed") && lab.sent(DECISIONS).iter().any(|r| r.held)
        })
        .await;
        let pid = i32::try_from(child.id()).unwrap();
        // SAFETY: Signal an einen eigenen Kindprozess.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
        tokio::time::sleep(Duration::from_millis(500)).await;
        let sent = lab.sent(DECISIONS).len();
        lab.control(
            "/__mock/scenario",
            json!({"provider": "openai", "scenario": "hold", "count": 0}),
        )
        .await;
        lab.control("/__mock/release", json!({"provider": "openai"}))
            .await;
        let run = tokio::task::spawn_blocking(move || {
            Run::from_output(child.wait_with_output().unwrap())
        })
        .await
        .unwrap();
        assert_clean(&run);
        assert_eq!(run.code, 130, "{}", run.dump());
        assert_eq!(
            lab.sent(DECISIONS).len(),
            sent,
            "Request nach SIGINT gesendet"
        );
        assert!(file_names(&lab.env.out()).is_empty(), "Export nach SIGINT");
        let file = lab.only_file();
        assert_eq!(count(&file, "Success"), sent as u64, "{:?}", counts(&file));
        assert_eq!(
            count(&file, "Pending"),
            IN_SCOPE - sent as u64,
            "{:?}",
            counts(&file)
        );

        let run = lab.run(lab.again(&file, &ai)).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let ids = pages(&lab.sent(DECISIONS));
        assert_eq!(ids.len() as u64, IN_SCOPE, "{}", run.dump());
        assert_eq!(unique(&ids).len(), ids.len(), "doppelt gesendet: {ids:?}");
        assert_eq!(count(&file, "Pending"), 0, "{:?}", counts(&file));
        assert_eq!(files_with_key(lab.env.home.path()), Vec::<PathBuf>::new());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Report nach `audit-summary` (OUT-194)
// ---------------------------------------------------------------------------------------------------------------------

// spec: OUT-194 [M4]
// acceptance: independent
// `--save-report "AI:Action Plan"` nach `--ai-tasks audit-summary` erzeugt `ai_action_plan.md` ohne Warnung (`--strict` → 0);
// ohne KI-Lauf gilt die Voraussetzungsregel (Exit 0, mit `--strict` 4).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_action_plan_report_follows_the_audit_summary() {
    for (with_run, code) in [(true, 0), (false, 4)] {
        let lab = Lab::new().await;
        let mut cfg = CrawlConfig::default();
        cfg.speed.threads = 1;
        let profile = lab.profile(&cfg);
        let out = lab.env.out().display().to_string();
        let mut extra = vec![
            "--strict",
            "--output-folder",
            &out,
            "--save-report",
            "AI:Action Plan",
        ];
        if with_run {
            extra.extend([
                "--ai-tasks",
                "audit-summary",
                "--ai-consent",
                "--api-budget",
                "1",
            ]);
        }
        let run = lab.run(lab.crawl(&profile, &extra)).await;
        assert_eq!(run.code, code, "{}", run.dump());
        if with_run {
            assert_eq!(file_names(&lab.env.out()), ["ai_action_plan.md"]);
            let text = std::fs::read_to_string(lab.env.out().join("ai_action_plan.md")).unwrap();
            assert!(!text.trim().is_empty());
        } else {
            assert_eq!(lab.mock.requests().len(), 0);
        }
    }
}
