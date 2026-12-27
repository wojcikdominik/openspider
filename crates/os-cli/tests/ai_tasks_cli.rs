//! M4-C01: KI-Aufgaben über die Kommandozeile und in geplanten Aufgaben (08 AI-022, AI-023; 06 OUT-201) gegen den ai-mock
//! und die KI-Fixture-Site. Schlüssel nur erfunden; die Einwilligung kommt nur aus `--ai-consent` bzw. der Aufgabe.
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use common::{read_csv, Env, Run};
use os_model::CrawlConfig;
use os_sched::tasks::{
    AiRun, CrawlSpec, Execution, Notify, Output, Schedule, Source, Task, TaskStore,
};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use os_testsite::TestSite;
use serde_json::{json, Value};

const KEY: &str = "sk-TEST-C01-GEHEIM";
const QUESTION: &str = "t-page-type";
/// Seiten im Geltungsbereich der Seitentyp-Frage (siehe `scenario.toml`).
const PAGES: usize = 22;

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

struct Setup {
    env: Env,
    mock: AiMock,
    server: MockServer,
    site: TestSite,
    profile: PathBuf,
}

impl Setup {
    async fn new() -> Setup {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        let env = Env::new();
        let mut settings = os_model::settings::AppSettings::load(env.home.path()).unwrap();
        settings.ai_app.preview_enabled = true;
        settings.ai_app.redact_personal_data = false;
        settings.ai_app.provider_endpoints.insert(
            "openai".into(),
            os_model::config::ProviderEndpoint {
                timeout_seconds: 20,
                concurrent_requests: 1,
                base_url: Some(format!("http://{}/openai/v1", server.addr())),
                ..Default::default()
            },
        );
        settings.save(env.home.path()).unwrap();
        // Die `id` `page-type` gehört der Systemfrage (AI-031).
        let file = "tests/fixtures/ai/decisions/questions/valid/page-type.question.json";
        let mut question: Value =
            serde_json::from_str(&std::fs::read_to_string(repo(file)).unwrap()).unwrap();
        question["id"] = Value::from(QUESTION);
        let mut cfg = CrawlConfig::default();
        cfg.ai.enabled = true;
        cfg.ai.questions = vec![question];
        cfg.ai.active_questions = vec![QUESTION.into()];
        cfg.ai.queries = vec![os_model::config::SavedQuery {
            name: "Seiten ohne H1".into(),
            question: String::new(),
            sql: "SELECT '=1+1' AS \"Formel\", COUNT(*) AS \"Anzahl\" FROM q_urls".into(),
        }];
        let profile = env.work.path().join("ai.osconfig");
        std::fs::write(&profile, cfg.to_osconfig_string().unwrap()).unwrap();
        let site = TestSite::start_dir(&repo("tests/fixtures/ai/site"), 0)
            .await
            .unwrap();
        Setup {
            env,
            mock,
            server,
            site,
            profile,
        }
    }

    async fn run(&self, args: &[&str]) -> Run {
        let mut cmd = self.env.command();
        cmd.args(args).env("OPENSPIDER_AI_KEY_OPENAI", KEY);
        let run = tokio::task::spawn_blocking(move || {
            Run::from_output(cmd.output().expect("Binary startbar"))
        })
        .await
        .unwrap();
        // AI-022: keine Ausgabe enthält Schlüssel.
        assert!(!run.dump().contains(KEY), "{}", run.dump());
        run
    }

    async fn crawl(&self, args: &[&str]) -> Run {
        let resolve = format!("*.test=127.0.0.1:{}", self.site.port());
        let profile = self.profile.display().to_string();
        let base = [
            "--crawl",
            "http://ai.test/",
            "--resolve",
            &resolve,
            "--config",
            &profile,
        ];
        self.run(&[&base[..], args].concat()).await
    }

    /// Speichert die Aufgabe `ki` für `site`.
    fn schedule(&self, site: &TestSite, ai: AiRun) {
        let task = Task {
            id: "ki".into(),
            name: "KI".into(),
            project: "Shop".into(),
            description: String::new(),
            enabled: true,
            schedule: Schedule::Daily {
                time: "03:00".into(),
                from: None,
            },
            crawl: CrawlSpec {
                source: Source::Spider {
                    url: format!("{}/", site.base_url()),
                },
                config: Some(self.profile.display().to_string()),
                auth_profile: None,
                overrides: BTreeMap::new(),
            },
            execution: Execution::default(),
            apis: Vec::new(),
            output: Output {
                ai: Some(ai),
                ..Output::default()
            },
            exports: Vec::new(),
            export_options: None,
            preset: None,
            custom_summary: None,
            notify: Notify::default(),
        };
        TaskStore::in_settings(self.env.home.path())
            .save(task)
            .unwrap();
    }

    /// „Bestätigung verlangen ab“ in Mikro-USD.
    fn threshold(&self, micro: u64) {
        let mut settings = os_model::settings::AppSettings::load(self.env.home.path()).unwrap();
        settings.ai_app.confirmation_threshold = os_model::budget::MicroUsd(micro);
        settings.save(self.env.home.path()).unwrap();
    }

    fn sent(&self) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.path.ends_with("/decisions") || r.path.ends_with("/responses"))
            .collect()
    }

    fn only_crawl(&self) -> PathBuf {
        let files = self.env.crawl_files();
        assert_eq!(files.len(), 1, "{files:?}");
        files[0].clone()
    }

    async fn scenario(&self, body: Value) {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("http://{}/__mock/scenario", self.server.addr()))
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
    }
}

fn counts(path: &Path) -> BTreeMap<String, u64> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::status_counts(f.conn(), QUESTION, "1.0.0").unwrap()
}

/// Adressen, für die ein Request hinausging.
fn paid(path: &Path) -> BTreeSet<String> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT DISTINCT u.url FROM ai_requests r JOIN urls u ON u.id = r.url_id \
             WHERE r.cache_hit = 0",
        )
        .unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

const DECISIONS: [&str; 5] = [
    "--ai-tasks",
    "decisions",
    "--ai-consent",
    "--api-budget",
    "1",
];

// spec: AI-022 [M4]
// spec: UI-013 [M4]
// Fragen, Zusammenfassung (Anzahl je Status, Kosten, Budgetrest) und Kosten in `--json-progress`; ein weiterer Lauf auf der
// Datei und ein neuer Crawl mit `--ai-reuse-cache` (AI-015) senden nichts mehr.
#[tokio::test(flavor = "multi_thread")]
async fn requested_decisions_run_after_the_crawl_and_are_never_paid_twice() {
    let s = Setup::new().await;
    let run = s
        .crawl(&[&DECISIONS[..], &["--json-progress"]].concat())
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.sent().len(), PAGES);
    let first = s.only_crawl();
    assert_eq!(counts(&first).get("Success"), Some(&(PAGES as u64)));
    let all = run.dump();
    assert!(
        all.contains(&format!(" {PAGES} Success ({PAGES} Anfragen)")),
        "{all}"
    );
    assert!(
        all.contains("KI-Kosten: ") && all.contains("Budgetrest: "),
        "{all}"
    );
    let last = run
        .stderr
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .rfind(|l| l.get("cost_usd").is_some())
        .unwrap_or_else(|| panic!("keine Kosten: {all}"));
    assert!(last["cost_usd"].is_number(), "{last}");
    assert_eq!(last["budget_usd"], json!(1.0));

    let file = first.display().to_string();
    let run = s
        .run(&[&["--load-crawl", &file], &DECISIONS[..]].concat())
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.sent().len(), PAGES, "keine neuen Requests");

    let reuse = [&DECISIONS[..], &["--ai-reuse-cache", &file]].concat();
    let run = s.crawl(&reuse).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.sent().len(), PAGES, "alles aus dem übernommenen Cache");
    let second = s
        .env
        .crawl_files()
        .into_iter()
        .find(|p| *p != first)
        .unwrap();
    let statuses = counts(&second);
    assert_eq!(
        statuses.get("Success (cached)"),
        Some(&(PAGES as u64)),
        "{statuses:?}: {}",
        run.dump()
    );
}

// spec: AI-022 [M4]
// spec: OUT-201 [M4]
// Ein erschöpftes Budget stoppt nur die KI: Crawl und Exporte sind vollständig, der Rest ist `Budget exceeded`; Exit 0, mit
// `--strict` 4.
#[tokio::test(flavor = "multi_thread")]
async fn an_exhausted_budget_stops_only_the_ai() {
    let s = Setup::new().await;
    let out = s.env.out().display().to_string();
    std::fs::create_dir_all(s.env.out()).unwrap();
    let args = [
        "--ai-tasks",
        "decisions",
        "--ai-consent",
        "--ai-budget",
        "0.000001",
        "--strict",
        "--output-folder",
        &out,
        "--export-tabs",
        "Internal:All",
    ];
    let run = s.crawl(&args).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    assert!(run.dump().contains("Budget exceeded"), "{}", run.dump());
    assert!(
        s.sent().is_empty(),
        "jeder Request kostet mehr als das Budget"
    );
    assert_eq!(
        counts(&s.only_crawl()).get("Budget exceeded"),
        Some(&(PAGES as u64))
    );
    let table = read_csv(&s.env.out().join("internal_all.csv"));
    assert!(table.len() > PAGES, "{} Zeilen", table.len());
}

// spec: AI-013 [M4]
// spec: AI-022 [M4]
// „Budget erhöhen und fortsetzen“ auf der Kommandozeile: Ein weiterer Lauf mit höherem `--api-budget` holt die Einträge mit
// `Budget exceeded` nach, ein dritter sendet nichts mehr.
#[tokio::test(flavor = "multi_thread")]
async fn a_higher_budget_continues_where_the_last_one_ended() {
    let s = Setup::new().await;
    let ask = ["--ai-tasks", "decisions", "--ai-consent", "--api-budget"];
    let run = s.crawl(&[&ask[..], &["0.000001"]].concat()).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(s.sent().is_empty());
    let path = s.only_crawl();
    let all = Some(&(PAGES as u64));
    assert_eq!(counts(&path).get("Budget exceeded"), all);
    let file = path.display().to_string();
    for _ in 0..2 {
        let run = s
            .run(&[&["--load-crawl", &file], &ask[..], &["1.00"]].concat())
            .await;
        assert_eq!(run.code, 0, "{}", run.dump());
        assert_eq!(s.sent().len(), PAGES, "{}", run.dump());
        assert_eq!(counts(&path).get("Success"), all);
    }
}

// spec: AI-022 [M4]
// 401 des Anbieters: Exit 0 mit Warnung; die Zusammenfassung nennt die Zahl der Einträge mit diesem Fehler.
#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_key_is_a_warning() {
    let s = Setup::new().await;
    s.scenario(json!({"provider": "openai", "scenario": "401", "count": 1000}))
        .await;
    let run = s.crawl(&DECISIONS).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(run.dump().contains("Error: 401"), "{}", run.dump());
    let counts = counts(&s.only_crawl());
    let failed = counts.iter().filter(|(k, _)| k.starts_with("Error: 401"));
    assert_eq!(
        failed.map(|(_, n)| *n).sum::<u64>(),
        PAGES as u64,
        "{counts:?}"
    );
}

// spec: AI-022 [M4]
// spec: OUT-201 [M4]
// Aufruffehler vor dem Crawl: Exit 2, kein Abruf, keine Crawl-Datei, keine KI-Anfrage.
#[tokio::test(flavor = "multi_thread")]
async fn usage_errors_come_before_the_crawl() {
    let s = Setup::new().await;
    for (args, expected) in [
        (
            &["--ai-tasks", "decisions", "--api-budget", "1"][..],
            "--ai-consent",
        ),
        (
            &[
                "--ai-questions",
                "gibt-es-nicht",
                "--ai-consent",
                "--api-budget",
                "1",
            ],
            "gibt-es-nicht",
        ),
        (&["--ai-tasks", "zaubern"], "zaubern"),
        (
            &["--use-ai", "--require-apis"],
            "keine KI-Prompts konfiguriert",
        ),
        (
            &["--use-embeddings", "--require-apis"],
            "keine Embeddings konfiguriert",
        ),
        (&["--export-query", "Gibt es nicht"], "Seiten ohne H1"),
    ] {
        let run = s.crawl(args).await;
        assert_eq!(run.code, 2, "{args:?}: {}", run.dump());
        assert!(run.stderr.contains(expected), "{args:?}: {}", run.dump());
    }
    // Ein vollständig gespeichertes Profil nennt ein Budget; ohne Profil fehlt es.
    let ask = ["--ai-questions", "page-type", "--ai-consent"];
    let run = s
        .run(&[&["--crawl", "http://ai.test/"], &ask[..]].concat())
        .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(run.stderr.contains("Budget"), "{}", run.dump());
    assert!(s.env.crawl_files().is_empty());
    assert_eq!(s.site.total_requests(), 0);
    assert!(s.sent().is_empty());
}

// spec: AI-023 [M4]
// Dieselbe Zahl ergibt dieselben Seiten; der Rest bleibt `Pending`, und der volle Lauf fragt die Stichprobe nicht erneut.
#[tokio::test(flavor = "multi_thread")]
async fn a_sample_is_reproducible_and_cached() {
    let sample = [
        &DECISIONS[..],
        &["--ai-sample", "5", "--ai-sample-seed", "7"],
    ]
    .concat();
    let mut chosen = Vec::new();
    for _ in 0..2 {
        let s = Setup::new().await;
        let run = s.crawl(&sample).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        assert!(
            run.dump().contains(&format!(
                "Stichprobe mit 5 von {PAGES} Seiten; Hochrechnung"
            )),
            "{}",
            run.dump()
        );
        assert_eq!(s.sent().len(), 5);
        let path = s.only_crawl();
        let counts = counts(&path);
        assert_eq!(counts.get("Success"), Some(&5), "{counts:?}");
        assert_eq!(
            counts.get("Pending"),
            Some(&(PAGES as u64 - 5)),
            "{counts:?}"
        );
        chosen.push(paid(&path));
        if chosen.len() == 2 {
            let file = path.display().to_string();
            let run = s
                .run(&[&["--load-crawl", &file], &DECISIONS[..]].concat())
                .await;
            assert_eq!(run.code, 0, "{}", run.dump());
            assert_eq!(s.sent().len(), PAGES, "nur die übrigen Seiten");
        }
    }
    assert_eq!(chosen[0].len(), 5);
    assert_eq!(chosen[0], chosen[1]);
}

// spec: OUT-201 [M4]
// spec: AI-103 [M4]
// `--export-query` schreibt das Ergebnis ohne KI-Anfrage und ohne Einwilligung; formelartige Zellen sind im CSV maskiert.
#[tokio::test(flavor = "multi_thread")]
async fn a_saved_query_is_exported_without_ai() {
    let s = Setup::new().await;
    let mut cfg_only = std::fs::read_to_string(&s.profile).unwrap();
    // Die automatische Ausführung des Profils ist hier nicht gemeint.
    cfg_only = cfg_only.replace(
        "active_questions = [\"t-page-type\"]",
        "active_questions = []",
    );
    std::fs::write(&s.profile, cfg_only).unwrap();
    let out = s.env.out().display().to_string();
    std::fs::create_dir_all(s.env.out()).unwrap();
    let run = s
        .crawl(&["--export-query", "Seiten ohne H1", "--output-folder", &out])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(s.sent().is_empty());
    let files = common::file_names(&s.env.out());
    let name = files
        .iter()
        .find(|f| f.starts_with("seiten_ohne_h1_") && f.ends_with(".csv"))
        .unwrap_or_else(|| panic!("{files:?}"));
    let table = read_csv(&s.env.out().join(name));
    assert_eq!(table[0], ["Formel", "Anzahl"]);
    assert_eq!(table[1][0], "'=1+1");
    assert!(table[1][1].parse::<u64>().unwrap() >= PAGES as u64);
}

// spec: AI-020 [M4]
// spec: AI-022 [M4]
// Unterbrochener Crawl: kein KI-Lauf, Exit 2, die Datei bleibt byte-gleich.
#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_crawl_is_refused_untouched() {
    let s = Setup::new().await;
    let source = repo("tests/fixtures/ai/suggest/e2e/suggest.ospider");
    let path = s.env.work.path().join("halb.ospider");
    std::fs::copy(source, &path).unwrap();
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.conn()
            .execute(
                "UPDATE crawl_meta SET value = 'Incomplete' WHERE key = 'state'",
                [],
            )
            .unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let file = path.display().to_string();
    let run = s
        .run(&[
            "--load-crawl",
            &file,
            "--ai-tasks",
            "suggest-title",
            "--ai-consent",
            "--api-budget",
            "1",
        ])
        .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(
        run.stderr.contains(os_ai::run::INTERRUPTED_DE),
        "{}",
        run.dump()
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(s.sent().is_empty());
}

// spec: AI-022 [M4]
// spec: AI-071 [M4]
// Vorschläge auf einem gespeicherten Crawl: je betroffener Seite ein Eintrag, ein zweiter Lauf sendet nichts.
#[tokio::test(flavor = "multi_thread")]
async fn suggestions_run_on_a_saved_crawl() {
    let s = Setup::new().await;
    let source = repo("tests/fixtures/ai/suggest/e2e/suggest.ospider");
    let path = s.env.work.path().join("suggest.ospider");
    std::fs::copy(source, &path).unwrap();
    {
        // Ergebnisse der Fixture entfernen, damit alle Einträge offen sind.
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.conn().execute("DELETE FROM ai_suggestions", []).unwrap();
        // Seitentexte mit MOCK-ID, wie sie „KI-Eingaben speichern“ ablegt; die URL-IDs folgen der Reihenfolge der Fixture.
        let pages = std::fs::read_to_string(repo("tests/fixtures/ai/suggest/pages.json")).unwrap();
        let pages: Value = serde_json::from_str(&pages).unwrap();
        for (i, page) in pages["pages"].as_array().unwrap().iter().enumerate() {
            let text = |key: &str| page[key].as_str().map(str::to_string);
            let inputs = os_store::ai::inputs::StoredInputs {
                page_text: text("text"),
                html_lang: text("lang"),
                ..Default::default()
            };
            os_store::ai::inputs::write(f.conn(), i as i64 + 1, &inputs).unwrap();
        }
    }
    let file = path.display().to_string();
    let args = [
        "--load-crawl",
        &file,
        "--ai-tasks",
        "suggest-title",
        "--ai-consent",
        "--api-budget",
        "1",
    ];
    let run = s.run(&args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let sent = s.sent().len();
    assert!(sent > 0, "{}", run.dump());
    assert!(run.dump().contains("KI suggest-title: "), "{}", run.dump());
    let f = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let rows = os_store::ai::suggestions::load_all(f.conn(), "title").unwrap();
    assert!(rows.iter().any(|r| r.status == "Valid"), "{rows:?}");
    drop(f);
    let run = s.run(&args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.sent().len(), sent);
}

// spec: OUT-201 [M4]
// spec: AI-021 [M4]
// `--use-ai` führt die Prompts des Profils aus, `--use-embeddings` die Embeddings, `audit-summary` die Zusammenfassung; alle
// drei nacheinander in einem Lauf und ohne die Fragen des Profils.
#[tokio::test(flavor = "multi_thread")]
async fn prompts_embeddings_and_the_summary_run_in_one_call() {
    let s = Setup::new().await;
    let mut cfg = CrawlConfig::load_file(&s.profile).unwrap().config;
    cfg.ai.prompts = vec![json!({
        "id": "kurz", "provider": "openai", "category": "chat", "model": "gpt-6-luna",
        "prompt": "Beschreibe:", "input": {"type": "pageText"}
    })];
    cfg.embeddings.enabled = true;
    cfg.extraction.store_html = true;
    std::fs::write(&s.profile, cfg.to_osconfig_string().unwrap()).unwrap();
    let args = [
        "--use-ai",
        "--use-embeddings",
        "--ai-tasks",
        "audit-summary",
        "--ai-consent",
        "--api-budget",
        "5",
    ];
    let run = s.crawl(&args).await;
    let all = run.dump();
    assert_eq!(run.code, 0, "{all}");
    for name in ["prompts", "embeddings"] {
        let line = all.lines().find(|l| l.starts_with(&format!("KI {name}: ")));
        assert!(
            line.is_some_and(|l| l.contains(" Success")),
            "{name}: {all}"
        );
    }
    assert!(all.contains("KI audit-summary: "), "{all}");
    assert!(!all.contains("KI decisions: "), "{all}");
    assert!(s
        .mock
        .requests()
        .iter()
        .all(|r| !r.path.ends_with("/decisions")));
}

// spec: AI-022 [M4]
// spec: OUT-165
// Geplante Aufgabe: Ohne Einwilligung laufen Crawl und Aufgabe ohne KI-Anfrage und mit Warnung, mit Einwilligung laufen die
// genannten KI-Aufgaben.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_task_sends_only_with_its_consent() {
    let s = Setup::new().await;
    let save = |consent: bool| {
        s.schedule(
            &s.site,
            AiRun {
                consent,
                tasks: vec!["decisions".into()],
                api_budget: Some("1".into()),
                ..AiRun::default()
            },
        )
    };
    save(false);
    let run = s.run(&["--run-task", "ki"]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.env.crawl_files().len(), 1);
    assert!(s.sent().is_empty(), "ohne Einwilligung kein Versand");
    save(true);
    let run = s.run(&["--run-task", "ki"]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(!s.sent().is_empty(), "{}", run.dump());
}

// spec: AI-022 [M4]
// spec: AI-023 [M4]
// Klarstellung 27.12.2026: Ein geplanter Lauf mit `reuse_cache` fragt nur geänderte Seiten an (AI-015); die Angaben zur
// Stichprobe gelten auch dort.
#[tokio::test(flavor = "multi_thread")]
async fn a_scheduled_task_reuses_the_cache_and_draws_samples() {
    let s = Setup::new().await;
    let dir = s.env.work.path().join("site");
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, body: &str| {
        let html = format!(
            "<!doctype html><html lang=\"de\"><head><title>{name}</title></head><body><main>\
             <h1>{name}</h1><p>MOCK-ID:product-1 Rucksack {name}. {body}</p></main></body></html>"
        );
        std::fs::write(dir.join(format!("{name}.html")), html).unwrap();
    };
    let pages: Vec<String> = (1..=8).map(|n| format!("seite-{n}")).collect();
    let links = pages
        .iter()
        .map(|p| format!("<a href=\"/{p}.html\">{p}</a> "));
    write("index", &links.collect::<String>());
    pages.iter().for_each(|p| write(p, "Auf Lager."));
    let site = TestSite::start_dir(&dir, 0).await.unwrap();
    let ai = |sample: Option<u16>, reuse_cache: Option<PathBuf>| AiRun {
        consent: true,
        tasks: vec!["decisions".into()],
        api_budget: Some("1".into()),
        sample,
        sample_seed: sample.map(|_| 7),
        reuse_cache,
        ..AiRun::default()
    };
    s.schedule(&site, ai(None, None));
    let run = s.run(&["--run-task", "ki"]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let first = s.only_crawl();
    let all = s.sent().len();
    assert_eq!(all, pages.len() + 1, "{}", run.dump());

    let changed = &pages[..3];
    changed.iter().for_each(|p| write(p, "Ausverkauft."));
    s.schedule(&site, ai(None, Some(first)));
    let run = s.run(&["--run-task", "ki"]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.sent().len() - all, changed.len(), "{}", run.dump());

    let before = s.sent().len();
    s.schedule(&site, ai(Some(5), None));
    let run = s.run(&["--run-task", "ki"]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.sent().len() - before, 5, "{}", run.dump());
}

// spec: AI-012 [M4]
// spec: AI-022 [M4]
// Klarstellung 27.12.2026: Ein Budget nur aus dem Profil bestätigt die Kosten nicht: ab der Schwelle geht nichts hinaus, die
// Warnung nennt Betrag und `--api-budget`. Ein ausdrücklich genanntes Budget bestätigt sie.
#[tokio::test(flavor = "multi_thread")]
async fn only_an_explicit_budget_confirms_the_cost() {
    let s = Setup::new().await;
    s.threshold(1);
    let run = s.crawl(&["--ai-tasks", "decisions", "--ai-consent"]).await;
    let all = run.dump();
    assert_eq!(run.code, 0, "{all}");
    assert!(s.sent().is_empty(), "{all}");
    let path = s.only_crawl();
    let pages = Some(&(PAGES as u64));
    assert_eq!(counts(&path).get("Pending (confirmation)"), pages, "{all}");
    let warning = all.lines().find(|l| l.contains("erwartete Kosten 0."));
    assert!(
        warning.is_some_and(|l| l.contains(" USD") && l.contains("--api-budget")),
        "{all}"
    );

    let file = path.display().to_string();
    let load = ["--load-crawl", &file];
    let run = s.run(&[&load[..], &DECISIONS[..]].concat()).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.sent().len(), PAGES);
    assert_eq!(counts(&path).get("Success"), pages);
}

// spec: AI-012 [M4]
// spec: AI-022 [M4]
// Die übrigen Aufgaben warten ebenso; unter der Schwelle laufen sie ohne Rückfrage.
#[tokio::test(flavor = "multi_thread")]
async fn every_task_waits_for_the_confirmation() {
    let s = Setup::new().await;
    let mut cfg = CrawlConfig::load_file(&s.profile).unwrap().config;
    cfg.ai.prompts = vec![json!({
        "id": "kurz", "provider": "openai", "category": "chat", "model": "gpt-6-luna",
        "prompt": "Beschreibe:", "input": {"type": "pageText"}
    })];
    cfg.embeddings.enabled = true;
    cfg.extraction.store_html = true;
    std::fs::write(&s.profile, cfg.to_osconfig_string().unwrap()).unwrap();
    s.threshold(1);
    let args = [
        "--use-ai",
        "--use-embeddings",
        "--ai-tasks",
        "suggest-title,audit-summary",
        "--ai-consent",
    ];
    let run = s.crawl(&args).await;
    let all = run.dump();
    assert_eq!(run.code, 0, "{all}");
    let posts = || {
        let requests = s.mock.requests();
        requests.iter().filter(|r| r.method == "POST").count()
    };
    assert_eq!(posts(), 0, "{all}");
    for name in ["prompts", "embeddings", "suggest-title", "audit-summary"] {
        let line = all.lines().find(|l| l.starts_with(&format!("KI {name}: ")));
        assert!(
            line.is_some_and(|l| l.contains(" Pending (confirmation)")),
            "{name}: {all}"
        );
        let warning = format!("KI-Aufgabe {name}: erwartete Kosten ");
        assert!(all.contains(&warning), "{name}: {all}");
    }
    s.threshold(1_000_000);
    let run = s.crawl(&args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(posts() > 0, "{}", run.dump());
    assert!(!run.dump().contains("Pending (confirmation)"));
}

// spec: OUT-194 [M4]
// spec: AI-107 [M4]
// `AI:Action Plan` schreibt den Maßnahmenplan nach `audit-summary` als Markdown; ohne KI-Lauf im Crawl: Warnung, kein Abbruch.
#[tokio::test(flavor = "multi_thread")]
async fn the_action_plan_is_saved_after_the_summary() {
    let s = Setup::new().await;
    let mut cfg = CrawlConfig::load_file(&s.profile).unwrap().config;
    // Der Name des Segments steht in den Fakten und wählt die Antwort des Mocks.
    cfg.segments.list = serde_json::from_value(json!([{
        "name": "MOCK-ID:m01-plan",
        "color": "#336699",
        "groups": [{"conditions": [{"field": "Address", "op": "contains", "value": "/"}]}]
    }]))
    .unwrap();
    std::fs::write(&s.profile, cfg.to_osconfig_string().unwrap()).unwrap();
    std::fs::create_dir_all(s.env.out()).unwrap();
    let out = s.env.out().display().to_string();
    let save = ["--save-report", "AI:Action Plan", "--output-folder", &out];
    let target = s.env.out().join("ai_action_plan.md");
    let run = s.crawl(&[&save[..], &["--strict"]].concat()).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    let warning = "report 'AI:Action Plan' requires an AI audit summary";
    assert!(run.dump().contains(warning), "{}", run.dump());
    assert!(!target.exists());

    let file = s.only_crawl().display().to_string();
    let args = [
        "--load-crawl",
        &file,
        "--ai-tasks",
        "audit-summary",
        "--ai-consent",
        "--api-budget",
        "1",
    ];
    let run = s.run(&[&args[..], &save[..]].concat()).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let f = CrawlFile::open(Path::new(&file), OpenMode::ReadWrite).unwrap();
    let plan = os_ai::tasks::audit::run::load_plan(&f).unwrap();
    let plan = plan.unwrap_or_else(|| panic!("kein Plan: {}", run.dump()));
    let saved = || std::fs::read_to_string(&target).unwrap();
    assert_eq!(saved(), os_export::ai_report::to_markdown(&plan));

    // Derselbe Plan wie bei der Vorlage ergibt dieselbe Datei.
    let read = |rel: &str| std::fs::read_to_string(repo(rel)).unwrap();
    let plan = read("tests/fixtures/ai/audit/plan.json");
    f.set_meta(os_model::ai::audit::PLAN_META_KEY, &plan)
        .unwrap();
    drop(f);
    let load = ["--load-crawl", &file, "--overwrite"];
    let run = s.run(&[&load[..], &save[..]].concat()).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let golden = read("tests/golden/ai/action-plan.md").replace("\r\n", "\n");
    let names = common::file_names(&s.env.out());
    assert_eq!(saved(), golden, "{names:?}");
}
