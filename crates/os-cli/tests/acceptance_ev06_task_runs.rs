//! Unabhängige Abnahme EV-06, geplante Läufe (12-evnxt.md CLOUD-012, CLOUD-015, CLOUD-017): Lauf im Prozess über
//! `os_cli::run_task::run_in` mit simulierter Zeit, gegen den evnxt-Mock.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::site;
use os_cli::evnxt::{with_overrides, Overrides};
use os_cli::reporter::Reporter;
use os_cli::run_task::{run_in, RunCtx, TaskHooks, TaskRun};
use os_cli::signals::Signals;
use os_fetch::{MemorySecretStore, SecretError, SecretStore};
use os_integrations::evnxt::{Environment, FlowClock};
use os_model::{CancelToken, Clock, CrawlConfig, SystemClock, Timestamp};
use os_sched::history::{EvnxtRunState, RunRecord};
use os_sched::tasks::model::{EvnxtConsent, EvnxtSend};
use os_sched::tasks::{CrawlSpec, Execution, Notify, Output, Schedule, Source, Task, TaskStore};
use os_store::registry::evnxt::EvnxtJournal;
use os_testsite::mocks::evnxt::*;
use os_testsite::mocks::MockServer;
use os_testsite::TestSite;

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const VERSION: u32 = os_integrations::evnxt::consent::CONTENT_VERSION;

/// Zeit, die beim Warten springt.
#[derive(Default)]
struct Jumping(AtomicU64);
impl Clock for Jumping {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_millis(1_796_126_400_000 + self.0.load(Ordering::SeqCst) as i64)
    }
    fn monotonic(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}
impl FlowClock for Jumping {
    fn sleep(&self, d: Duration) -> os_integrations::BoxFuture<'static, ()> {
        self.0.fetch_add(d.as_millis() as u64, Ordering::SeqCst);
        Box::pin(tokio::time::sleep(Duration::from_millis(1)))
    }
}

/// Merkt sich, was in die Abschlussmail ginge.
#[derive(Default)]
struct Mail(Mutex<Vec<String>>);
impl TaskHooks for Mail {
    fn notify(&self, _: &Task, record: &RunRecord) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("{record:?}"));
        Ok(())
    }
}

/// Rechner ohne Schlüsselbund: Jeder Zugriff scheitert.
struct NoKeyring;
impl SecretStore for NoKeyring {
    fn get(&self, _: &str) -> Option<String> {
        None
    }
    fn try_get(&self, _: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::new("Schlüsselbund nicht erreichbar"))
    }
}

struct Setup {
    home: tempfile::TempDir,
    site: TestSite,
    mock: EvnxtMock,
    server: MockServer,
    secrets: Arc<dyn SecretStore>,
    mail: Mail,
}

impl Setup {
    async fn new() -> Setup {
        Setup::with_site(site("out-basic-site").await).await
    }
    async fn with_site(site: TestSite) -> Setup {
        let home = tempfile::tempdir().unwrap();
        let mut s = os_model::settings::AppSettings::default();
        s.general.language = os_model::UiLanguage::En;
        s.ai_app.preview_enabled = false;
        s.network.proxy.mode = os_model::ProxyMode::None;
        s.save(home.path()).unwrap();
        let mut c = CrawlConfig::default();
        c.speed.threads = 2;
        c.robots.retries = 0;
        c.network.resolve = ["kunde.example.net", "alt.example.net"]
            .iter()
            .map(|h| format!("{h}=127.0.0.1:{}", site.port()))
            .collect();
        assert!(!c.extraction.store_html && !c.extraction.http_headers);
        c.save_default(home.path()).unwrap();
        std::env::set_var("OPENSPIDER_HOME", home.path());
        std::env::set_var("OPENSPIDER_SECRET_STORE", "memory");
        std::env::remove_var("OPENSPIDER_EVNXT_KEY");
        let mock = EvnxtMock::default();
        mock.edit_account(ACCOUNT_GOOD, |a| {
            let mut w = a.websites[0].clone();
            w.id = "77".into();
            w.domain = "kunde.example.net".into();
            a.websites.push(w);
        });
        let secrets = MemorySecretStore::new();
        secrets.set("evnxt", KEY_GOOD);
        Setup {
            home,
            site,
            server: MockServer::start(vec![Arc::new(mock.clone())])
                .await
                .unwrap(),
            mock,
            secrets: Arc::new(secrets),
            mail: Mail::default(),
        }
    }
    fn crawls(&self) -> PathBuf {
        self.home.path().join("crawls")
    }
    fn task(&self, consent: Option<(&str, u32)>) -> Task {
        Task {
            id: "nacht".into(),
            name: "Nacht".into(),
            project: "Shop".into(),
            description: String::new(),
            enabled: true,
            schedule: Schedule::Daily {
                time: "03:00".into(),
                from: None,
            },
            crawl: CrawlSpec {
                source: Source::Spider {
                    url: "http://kunde.example.net/".into(),
                },
                config: None,
                auth_profile: None,
                overrides: BTreeMap::new(),
            },
            execution: Execution::default(),
            apis: Vec::new(),
            output: Output {
                evnxt: Some(EvnxtSend {
                    website: "kunde.example.net".into(),
                    accept_publish_warning: false,
                    consent: consent.map(|(account, v)| EvnxtConsent {
                        account_id: account.into(),
                        content_version: v,
                    }),
                }),
                ..Output::default()
            },
            exports: Vec::new(),
            export_options: None,
            preset: None,
            custom_summary: None,
            notify: Notify {
                on_success: true,
                on_failure: true,
                ..Notify::default()
            },
        }
    }
    async fn run(&self, task: Task) -> TaskRun {
        self.run_at(
            task,
            self.server.base_url("evnxt"),
            Arc::new(Jumping::default()),
            1.0,
        )
        .await
    }
    async fn run_at(&self, task: Task, base: String, clock: Arc<Jumping>, scale: f64) -> TaskRun {
        let ctx = RunCtx {
            paths: os_store::paths::app_paths_with_home(Some(self.home.path().as_os_str())),
            clock: Arc::new(SystemClock),
            secrets: self.secrets.clone(),
            run_id: None,
            manual: false,
            log_path: None,
            export_dir: self.home.path().join("exports"),
            json_progress: false,
            heartbeat: Duration::from_millis(200),
            poll: Duration::from_millis(50),
            timeout_scale: scale,
        };
        TaskStore::in_settings(&ctx.paths.settings)
            .save(task)
            .unwrap();
        let environment = Environment {
            clock,
            ..Environment::default()
        };
        // Höchstens 90 s echte Zeit: Kein Lauf wartet auf eine Eingabe.
        tokio::time::timeout(
            Duration::from_secs(90),
            with_overrides(
                Overrides { environment, base },
                Box::pin(run_in(
                    &ctx,
                    "nacht",
                    &self.mail,
                    Signals::manual(CancelToken::new()),
                    Reporter::for_task(false),
                )),
            ),
        )
        .await
        .expect("der Lauf endet ohne Bedienung")
    }
    fn writes(&self) -> usize {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.method != "GET")
            .count()
    }
    fn wishes(&self) -> Vec<os_store::registry::evnxt::SendWish> {
        EvnxtJournal::open(&self.crawls())
            .unwrap()
            .wishes()
            .unwrap()
    }
    fn assert_no_key(&self) {
        let mut stack = vec![self.home.path().to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let b = std::fs::read(&p).unwrap();
                    let k = KEY_GOOD.as_bytes();
                    assert!(!b.windows(k.len()).any(|w| w == k), "{}", p.display());
                }
            }
        }
        assert!(!self.mail.0.lock().unwrap().join("\n").contains(KEY_GOOD));
    }
}

const OWN: Option<(&str, u32)> = Some((ACCOUNT_GOOD, VERSION));

// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scheduled_crawl_is_sent_without_the_app() {
    let _g = SERIAL.lock().await;
    let s = Setup::new().await;
    let run = s.run(s.task(OWN)).await;
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    let record = run.record.unwrap();
    let sent = record.evnxt.clone().unwrap();
    assert_eq!(sent.state, EvnxtRunState::Sent, "{sent:?}");
    assert_eq!(sent.website, "77");
    assert!(sent.error.is_none());
    let uploads = s.mock.uploads();
    assert_eq!(uploads.len(), 1);
    let packed = uploads[0].file();
    assert_eq!(uploads[0].request["size_bytes"], packed.len() as u64);
    assert_eq!(
        uploads[0].request["manifest"]["crawl_id"],
        record.crawl_id.unwrap()
    );
    assert!(s.wishes().is_empty());
    assert!(!s.mail.0.lock().unwrap().is_empty(), "Meldung ausgelöst");
    s.assert_no_key();
}

// spec: CLOUD-015
// spec: CLOUD-017
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_without_valid_consent_ends_with_2_before_the_crawl() {
    let _g = SERIAL.lock().await;
    let s = Setup::new().await;
    for (consent, what) in [
        (None, "keine"),
        (Some((ACCOUNT_OTHER, VERSION)), "anderes Konto"),
        (Some((ACCOUNT_GOOD, VERSION - 1)), "ältere Inhaltsliste"),
    ] {
        let run = s.run(s.task(consent)).await;
        assert_eq!(run.exit.code(), 2, "{what}: {}", run.summary);
        let record = run.record.unwrap();
        let text = format!("{} {}", run.summary, record.message.unwrap_or_default());
        assert!(text.contains("inwilligung"), "{what}: {text}");
        assert_eq!(s.site.total_requests(), 0, "{what}");
        assert_eq!(s.writes(), 0, "{what}");
    }
}

// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_start_url_must_match_even_if_it_would_redirect_there() {
    let _g = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        "[[route]]\npath = \"/\"\nhost = \"alt.example.net\"\nstatus = 301\nlocation = \"http://kunde.example.net/\"\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("index.html"), "<title>x</title>").unwrap();
    let s = Setup::with_site(TestSite::start_dir(dir.path(), 0).await.unwrap()).await;
    let mut t = s.task(OWN);
    t.crawl.source = Source::Spider {
        url: "http://alt.example.net/".into(),
    };
    let run = s.run(t).await;
    assert_eq!(run.exit.code(), 2, "{}", run.summary);
    assert_eq!(s.site.total_requests(), 0);
}

// spec: CLOUD-012
// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unreachable_service_gives_up_after_ten_minutes_and_leaves_a_note() {
    let _g = SERIAL.lock().await;
    let s = Setup::new().await;
    let clock = Arc::new(Jumping::default());
    let run = s
        .run_at(
            s.task(OWN),
            "http://127.0.0.1:9/evnxt".into(),
            clock.clone(),
            1.0,
        )
        .await;
    assert_eq!(run.exit.code(), 0, "wie ohne Senden: {}", run.summary);
    let record = run.record.unwrap();
    let sent = record.evnxt.unwrap();
    assert_eq!(sent.state, EvnxtRunState::Failed);
    assert!(sent.error.is_some() && sent.message.is_some(), "{sent:?}");
    let waited = clock.monotonic();
    assert!(
        waited >= Duration::from_secs(9 * 60) && waited <= Duration::from_secs(16 * 60),
        "höchstens 10 min nach den Wiederholungen: {waited:?}"
    );
    let w = s.wishes();
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].crawl_id.to_string(), record.crawl_id.unwrap());
    assert_eq!(
        w[0].website_id, "kunde.example.net",
        "die Angabe des Aufrufs"
    );
    assert_eq!(w[0].error_code, sent.error);
    s.assert_no_key();
}

// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_used_up_quota_is_not_retried_and_stays_pending() {
    let _g = SERIAL.lock().await;
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::QuotaExhausted);
    let run = s.run(s.task(OWN)).await;
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    let sent = run.record.unwrap().evnxt.unwrap();
    assert_eq!(sent.error.as_deref(), Some("quota_exhausted"));
    assert_eq!(s.mock.count(Endpoint::Announce), 1);
    assert_eq!(s.wishes()[0].error_code.as_deref(), Some("quota_exhausted"));
}

// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn questions_count_as_no_without_an_operator() {
    let _g = SERIAL.lock().await;
    let value = "a1B2c3D4e5F6a7B8c9D0e1F2a3B4c5D6";
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("scenario.toml"),
        format!("[[route]]\npath = \"/\"\ncontent_type = \"text/html\"\nset_cookie = \"visitor={value}\"\nbody = \"<title>x</title><p>{value}</p>\"\n"),
    )
    .unwrap();
    let s = Setup::with_site(TestSite::start_dir(dir.path(), 0).await.unwrap()).await;
    let mut t = s.task(OWN);
    // Nur damit stehen Cookies der Website im Original (Tabelle `cookies`).
    t.crawl
        .overrides
        .insert("extraction.cookies".into(), "true".into());
    let run = s.run(t.clone()).await;
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    let record = run.record.unwrap();
    let sent = record.evnxt.unwrap();
    assert_eq!(
        sent.error.as_deref(),
        Some("confirmation_missing"),
        "{sent:?}"
    );
    let message = sent.message.unwrap();
    assert!(message.contains("--accept-publish-warning") && !message.contains(value));
    assert_eq!(s.writes(), 0);
    // Mit der Angabe der Aufgabe wird gesendet.
    t.output.evnxt.as_mut().unwrap().accept_publish_warning = true;
    let run = s.run(t).await;
    assert_eq!(
        run.record.unwrap().evnxt.unwrap().state,
        EvnxtRunState::Sent
    );
}

// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_maximum_runtime_leaves_the_upload_pending() {
    let _g = SERIAL.lock().await;
    let s = Setup::new().await;
    s.mock.set_limits(2_000_000_000, 1_024);
    s.mock.set_slow_part(16, Duration::from_millis(500));
    s.mock.set_scenario(Scenario::SlowPart);
    let mut t = s.task(OWN);
    t.execution.timeout_min = Some(1);
    // Eine Minute Höchstlaufzeit, verkürzt auf 12 s; die Übertragung dauert Minuten.
    let run = s
        .run_at(t, self::base(&s), Arc::new(Jumping::default()), 0.2)
        .await;
    assert_eq!(s.mock.count(Endpoint::Complete), 0);
    assert!(
        s.mock.count(Endpoint::Announce) > 0,
        "Voraussetzung: beim Senden"
    );
    let record = run.record.unwrap();
    assert_eq!(
        s.wishes().len(),
        1,
        "„Senden ausstehend“ statt verworfen: {:?}",
        record.evnxt
    );
    let file = std::fs::read_dir(s.crawls())
        .unwrap()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|x| x == "ospider"))
        .unwrap();
    let f = os_store::CrawlFile::open(&file.path(), os_store::OpenMode::ReadOnly).unwrap();
    assert_eq!(f.meta().unwrap().state, os_model::CrawlState::Completed);
}

fn base(s: &Setup) -> String {
    s.server.base_url("evnxt")
}

// spec: CLOUD-011
// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_machine_without_a_keyring_works_with_the_variable_or_says_what_to_do() {
    let _g = SERIAL.lock().await;
    let mut s = Setup::new().await;
    // Nur die Variable, leerer Speicher im Arbeitsspeicher (`OPENSPIDER_SECRET_STORE=memory`).
    s.secrets = Arc::new(MemorySecretStore::new());
    std::env::set_var("OPENSPIDER_EVNXT_KEY", KEY_GOOD);
    let run = s.run(s.task(OWN)).await;
    let ok = run.record.unwrap().evnxt.unwrap();
    // Der Schlüsselbund fehlt ganz: Entweder gelingt das Senden oder die Meldung ist verständlich; ohne lesbaren
    // Schlüsselbund verlangt CLOUD-011, dass nicht gesendet wird, sofern ein Eintrag gebraucht wird.
    s.secrets = Arc::new(NoKeyring);
    let run = s.run(s.task(OWN)).await;
    std::env::remove_var("OPENSPIDER_EVNXT_KEY");
    assert_eq!(ok.state, EvnxtRunState::Sent, "{ok:?}");
    let other = run.record.unwrap().evnxt;
    match other {
        Some(r) if r.state == EvnxtRunState::Failed => {
            assert_eq!(r.error.as_deref(), Some("secret_unreadable"), "{r:?}");
            assert!(
                r.message.unwrap().contains("OPENSPIDER_SECRET_STORE"),
                "sagt, was zu tun ist"
            );
        }
        Some(r) => assert_eq!(r.state, EvnxtRunState::Sent),
        None => panic!("kein Ergebnis zum Senden: {}", run.summary),
    }
    s.assert_no_key();
}

// spec: CLOUD-012
// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_busy_account_ends_after_ten_minutes_as_pending() {
    let _g = SERIAL.lock().await;
    let s = Setup::new().await;
    // Der erste Lauf hängt mitten in der Übertragung und hält das Konto; seine Uhr steht nicht, aber der Teil fließt langsam.
    s.mock.set_limits(2_000_000_000, 1_024);
    s.mock.set_slow_part(16, Duration::from_millis(500));
    s.mock.set_scenario(Scenario::SlowPart);
    let first = async {
        let mut t = s.task(OWN);
        t.execution.timeout_min = Some(1);
        s.run_at(t, base(&s), Arc::new(Jumping::default()), 0.6)
            .await
    };
    let second = async {
        while s.mock.crawl_bytes() == 0 && s.mock.count(Endpoint::Announce) == 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let clock = Arc::new(Jumping::default());
        let run = second_run(&s, clock.clone()).await;
        (run, clock.monotonic())
    };
    let (_, (run, waited)) = tokio::join!(first, second);
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    let sent = run.record.unwrap().evnxt.unwrap();
    assert_eq!(sent.error.as_deref(), Some("account_busy"), "{sent:?}");
    assert!(
        waited >= Duration::from_secs(595) && waited <= Duration::from_secs(620),
        "höchstens 10 Minuten: {waited:?}"
    );
    assert!(s
        .wishes()
        .iter()
        .any(|w| w.error_code.as_deref() == Some("account_busy")));
}

/// Eine zweite Aufgabe derselben Installation mit eigener Kennung.
async fn second_run(s: &Setup, clock: Arc<Jumping>) -> TaskRun {
    let mut t = s.task(OWN);
    t.id = "nacht-2".into();
    t.name = "Nacht 2".into();
    let ctx = RunCtx {
        paths: os_store::paths::app_paths_with_home(Some(s.home.path().as_os_str())),
        clock: Arc::new(SystemClock),
        secrets: s.secrets.clone(),
        run_id: None,
        manual: false,
        log_path: None,
        export_dir: s.home.path().join("exports"),
        json_progress: false,
        heartbeat: Duration::from_millis(200),
        poll: Duration::from_millis(50),
        timeout_scale: 1.0,
    };
    TaskStore::in_settings(&ctx.paths.settings).save(t).unwrap();
    let environment = Environment {
        clock,
        ..Environment::default()
    };
    with_overrides(
        Overrides {
            environment,
            base: base(s),
        },
        Box::pin(run_in(
            &ctx,
            "nacht-2",
            &s.mail,
            Signals::manual(CancelToken::new()),
            Reporter::for_task(false),
        )),
    )
    .await
}
