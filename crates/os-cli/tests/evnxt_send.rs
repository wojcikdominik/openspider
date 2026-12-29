//! Senden an evnxt aus Kommandozeile und Aufgaben gegen den evnxt-Mock (CLOUD-015). Die Aufrufe des Binaries prüfen Schalter,
//! Exit-Codes und Ausgabe; Läufe mit langen Wartezeiten gehen im selben Prozess mit einer Uhr, deren Wartezeiten sofort
//! vergehen.
mod common;

use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::{site, Env, Run};
use os_analyze::analysis::CancelToken;
use os_cli::evnxt::{with_overrides, Overrides};
use os_cli::exit::Exit;
use os_cli::reporter::Reporter;
use os_cli::run_task::{run_in, DefaultHooks, RunCtx, TaskRun};
use os_cli::signals::Signals;
use os_fetch::MemorySecretStore;
use os_integrations::evnxt::consent::CONTENT_VERSION;
use os_integrations::evnxt::{Environment, Evnxt, FlowClock};
use os_integrations::BoxFuture;
use os_model::config::BasicAuth;
use os_model::{Clock, CrawlConfig, SystemClock, Timestamp};
use os_sched::history::{EvnxtRunState, RunResult};
use os_sched::tasks::model::{EvnxtConsent, EvnxtSend};
use os_sched::tasks::{
    CrawlSpec, Execution, ExportItem, Notify, Output, Schedule, Source, Task, TaskStore,
};
use os_store::registry::evnxt::{EvnxtJournal, SendWish};
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::evnxt::{self as mock, Endpoint, EvnxtMock, Scenario};
use os_testsite::mocks::MockServer;
use os_testsite::TestSite;
use serde_json::Value;

const GOOD: &str = mock::ACCOUNT_GOOD;
const SITE: &str = "127.0.0.1";

struct Service {
    mock: EvnxtMock,
    server: MockServer,
}

impl Service {
    async fn start() -> Self {
        let mock = EvnxtMock::default();
        Self {
            server: MockServer::start(vec![Arc::new(mock.clone())])
                .await
                .unwrap(),
            mock,
        }
    }

    fn base(&self) -> String {
        self.server.base_url("evnxt")
    }

    fn command(&self, env: &Env, key: Option<&str>, args: &[&str]) -> std::process::Command {
        let mut cmd = env.command();
        cmd.env("OPENSPIDER_API_BASE_EVNXT", self.base())
            .env_remove("OPENSPIDER_EVNXT_KEY")
            .args(args);
        if let Some(key) = key {
            cmd.env("OPENSPIDER_EVNXT_KEY", key);
        }
        cmd
    }

    async fn run_as(&self, env: &Env, key: Option<&str>, args: &[&str]) -> Run {
        let mut cmd = self.command(env, key, args);
        tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
            .await
            .unwrap()
    }

    async fn run(&self, env: &Env, args: &[&str]) -> Run {
        self.run_as(env, Some(mock::KEY_GOOD), args).await
    }

    fn spawn(&self, env: &Env, args: &[&str]) -> Child {
        let mut cmd = self.command(env, Some(mock::KEY_GOOD), args);
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// Wartet, bis der Mock `n` Anfragen an `endpoint` gesehen hat.
    async fn until(&self, endpoint: Endpoint, n: usize) {
        for _ in 0..600 {
            if self.mock.count(endpoint) >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{endpoint:?}: {:?}", self.mock.requests());
    }
}

async fn finish(child: Child) -> Run {
    tokio::task::spawn_blocking(move || Run::from_output(child.wait_with_output().unwrap()))
        .await
        .unwrap()
}

fn wishes(home: &Path) -> Vec<SendWish> {
    EvnxtJournal::open(&home.join("crawls"))
        .unwrap()
        .wishes()
        .unwrap()
}

/// Zwischendateien und Sperren unter `.evnxt`, außer Einwilligung und der Sperre über die Sperren.
fn leftovers(home: &Path) -> Vec<String> {
    let dir = home.join("crawls").join(".evnxt");
    let mut names = common::file_names(&dir.join("tmp"));
    names.extend(
        common::file_names(&dir)
            .into_iter()
            .filter(|n| n.ends_with(".sperre")),
    );
    names
}

fn assert_nowhere(dir: &Path, needle: &str) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            assert_nowhere(&path, needle);
            continue;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(&path)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let hit = bytes.windows(needle.len()).any(|w| w == needle.as_bytes());
        assert!(!hit, "Schlüssel in {}", path.display());
    }
}

/// JSON-Zeilen auf stderr.
fn json_lines(run: &Run) -> Vec<Value> {
    run.stderr
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn crawl_id(env: &Env) -> String {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].file_stem().unwrap().to_string_lossy().into_owned()
}

/// Ein lokal gespeicherter, sendbarer Crawl, der noch nicht gesendet wurde.
async fn stored_crawl(env: &Env, site: &TestSite) -> String {
    let run = env
        .run_async(vec![
            "--crawl".to_string(),
            site.base_url(),
            "--set".into(),
            "extraction.store_html=true".into(),
            "--set".into(),
            "extraction.http_headers=true".into(),
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    crawl_id(env)
}

const CONSENT: [&str; 2] = ["--evnxt-consent", "--accept-publish-warning"];

// spec: CLOUD-015
// spec: OUT-205
#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_machine_sends_a_new_crawl_with_key_and_consent_from_the_call() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let env = Env::new();
    let base = site.base_url();
    let mut args = vec![
        "--crawl",
        &base,
        "--send-evnxt",
        SITE,
        "--progress",
        "json",
        "--export-tabs",
        "Internal:All",
        "--output-folder",
        "out",
    ];
    args.extend(CONSENT);
    let run = service.run(&env, &args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        run.stderr.contains("extraction.store_html"),
        "{}",
        run.dump()
    );

    let uploads = service.mock.uploads();
    assert_eq!(uploads.len(), 1, "{}", run.dump());
    let upload = &uploads[0];
    assert_eq!(upload.website, mock::SITE_LOOPBACK);
    assert_eq!(upload.state, "received");
    assert_eq!(
        mock::sha256_hex([upload.file().as_slice()]),
        upload.request["sha256"].as_str().unwrap()
    );
    let file = CrawlFile::open(&env.crawl_files()[0], OpenMode::ReadOnly).unwrap();
    for table in ["page_html", "http_headers"] {
        let rows: i64 = file
            .conn()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert!(rows > 0, "{table}");
    }
    drop(file);

    let lines = json_lines(&run);
    let mut phases: Vec<&str> = lines.iter().map(|l| l["phase"].as_str().unwrap()).collect();
    phases.dedup();
    let tail = &phases[phases.len() - 4..];
    assert_eq!(tail, ["export", "send", "notify", "done"], "{phases:?}");
    let last = &lines.last().unwrap()["evnxt"];
    assert_eq!(last["state"], "sent");
    assert_eq!(last["website"], mock::SITE_LOOPBACK);
    assert_eq!(last["upload_id"], upload.id.as_str());
    assert!(last["error"].is_null() && last.get("error").is_some());

    assert!(wishes(env.home.path()).is_empty());
    assert_eq!(leftovers(env.home.path()), [""; 0]);
    assert!(!run.dump().contains(mock::KEY_GOOD));
    assert_nowhere(env.home.path(), mock::KEY_GOOD);
    assert_nowhere(env.work.path(), mock::KEY_GOOD);

    // Derselbe Crawl noch einmal: Verweis, keine Crawl-Daten.
    let (id, bytes) = (crawl_id(&env), service.mock.crawl_bytes());
    let mut again = vec!["--load-crawl", &id, "--send-evnxt", mock::SITE_LOOPBACK];
    again.extend(CONSENT);
    let run = service.run(&env, &again).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(run.stderr.contains("Unverändert"), "{}", run.dump());
    assert_eq!(service.mock.crawl_bytes(), bytes);
    assert_eq!(service.mock.uploads().len(), 1);
}

// spec: CLOUD-015
// spec: OUT-204
#[tokio::test(flavor = "multi_thread")]
async fn problems_known_before_the_crawl_end_with_2_and_no_request_to_the_website() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    service.mock.edit_account(GOOD, |a| {
        let mut second = a.websites[2].clone();
        second.id = "zweite".into();
        second.domain = "doppelt.test".into();
        let mut third = second.clone();
        third.id = "dritte".into();
        a.websites.extend([second, third]);
    });
    let env = Env::new();
    let base = site.base_url();
    let good = Some(mock::KEY_GOOD);
    let cases: Vec<(Option<&str>, &str, Vec<&str>, &str)> = vec![
        (None, SITE, vec![], "OPENSPIDER_EVNXT_KEY"),
        (Some(mock::KEY_BAD), SITE, vec![], "ungültig"),
        (
            Some(mock::KEY_READONLY),
            SITE,
            vec![],
            "Der Schlüssel erlaubt kein Senden",
        ),
        (good, "fremd.example", vec![], "shop.example.org"),
        (good, "doppelt.test", vec![], "zweite"),
        (good, "example.org", vec![], "passt nicht"),
        (good, "gesperrt.test", vec![], "nicht freigeschaltet"),
        (
            good,
            SITE,
            vec!["--set", "extraction.store_html=false"],
            "extraction.store_html",
        ),
        (
            good,
            SITE,
            vec!["--set", "extraction.http_headers=false"],
            "extraction.http_headers",
        ),
        (good, SITE, vec!["--no-store"], "--no-store"),
    ];
    for (key, website, extra, expected) in cases {
        let mut args = vec!["--crawl", &base, "--send-evnxt", website];
        args.extend(CONSENT);
        args.extend(extra);
        let run = service.run_as(&env, key, &args).await;
        assert_eq!(run.code, 2, "{website}: {}", run.dump());
        assert!(run.stderr.contains(expected), "{expected}: {}", run.dump());
        assert!(run.last_line().ends_with("(Exit-Code 2)"), "{}", run.dump());
        if let Some(key) = key {
            assert!(!run.dump().contains(key));
        }
    }
    let run = service
        .run(&env, &["--crawl", &base, "--send-evnxt", SITE])
        .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(run.stderr.contains("Einwilligung fehlt"), "{}", run.dump());
    // Der Schlüssel versehentlich als Website.
    let mut args = vec!["--crawl", &base, "--send-evnxt", mock::KEY_GOOD];
    args.extend(CONSENT);
    let run = service.run(&env, &args).await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(!run.dump().contains(mock::KEY_GOOD), "{}", run.dump());

    assert_eq!(site.total_requests(), 0);
    assert_eq!(service.mock.count(Endpoint::Announce), 0);
    assert!(env.crawl_files().is_empty());
}

// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn a_used_up_quota_leaves_the_crawl_complete_and_the_sending_pending() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    service.mock.set_scenario(Scenario::QuotaExhausted);
    let env = Env::new();
    let base = site.base_url();
    let mut args = vec!["--crawl", &base, "--send-evnxt", SITE, "--progress", "json"];
    args.extend(CONSENT);
    let run = service.run(&env, &args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let last = json_lines(&run).pop().unwrap();
    assert_eq!(last["phase"], "done");
    assert_eq!(last["evnxt"]["state"], "failed");
    assert_eq!(last["evnxt"]["error"], "quota_exhausted");
    let id = crawl_id(&env);
    let pending = wishes(env.home.path());
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].crawl_id.to_string(), id);
    assert_eq!(pending[0].website_id, mock::SITE_LOOPBACK);
    assert_eq!(pending[0].error_code.as_deref(), Some("quota_exhausted"));
    assert_eq!(service.mock.crawl_bytes(), 0);
    assert_eq!(leftovers(env.home.path()), [""; 0]);

    // Ein gespeicherter Crawl ohne neuen Crawl: 4. Danach gelingt „Erneut senden“, und der Vermerk ist weg.
    let mut again = vec!["--load-crawl", &id, "--send-evnxt", SITE];
    again.extend(CONSENT);
    let run = service.run(&env, &again).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    assert!(run.stderr.contains("quota_exhausted"), "{}", run.dump());
    assert_eq!(wishes(env.home.path()).len(), 1);
    service.mock.set_scenario(Scenario::Ok);
    let run = service.run(&env, &again).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(wishes(env.home.path()).is_empty());

    // Mit --strict zählt das gescheiterte Senden, auch mit --quiet steht es auf stderr.
    service.mock.set_scenario(Scenario::QuotaExhausted);
    let env = Env::new();
    args.truncate(4);
    args.extend(CONSENT);
    args.extend(["--strict", "--quiet"]);
    let run = service.run(&env, &args).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    assert!(run.stderr.contains("quota_exhausted"), "{}", run.dump());
}

// spec: CLOUD-015
// spec: CLOUD-010
#[tokio::test(flavor = "multi_thread")]
async fn a_private_start_url_is_only_sent_with_the_confirmation() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let env = Env::new();
    let base = site.base_url();
    let args = [
        "--crawl",
        &base,
        "--send-evnxt",
        SITE,
        "--evnxt-consent",
        "--progress",
        "json",
    ];
    let run = service.run(&env, &args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let last = json_lines(&run).pop().unwrap();
    assert_eq!(last["evnxt"]["error"], "confirmation_missing");
    let message = last["evnxt"]["message"].as_str().unwrap();
    assert!(message.contains("--accept-publish-warning"), "{message}");
    assert!(message.contains("private"), "{message}");
    assert_eq!(service.mock.count(Endpoint::Announce), 0);
    assert_eq!(wishes(env.home.path()).len(), 1);
}

// spec: CLOUD-015
// spec: CLOUD-018
#[tokio::test(flavor = "multi_thread")]
async fn a_crawl_without_source_cannot_be_sent_later() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let env = Env::new();
    let run = env
        .run_async(vec!["--crawl".to_string(), site.base_url()])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let id = crawl_id(&env);
    let mut args = vec!["--load-crawl", &id, "--send-evnxt", SITE];
    args.extend(CONSENT);
    let run = service.run(&env, &args).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    assert!(run.stderr.contains("source_not_stored"), "{}", run.dump());
    assert_eq!(service.mock.count(Endpoint::Announce), 0);
    assert!(
        wishes(env.home.path()).is_empty(),
        "ein späterer Versuch kann nicht gelingen"
    );
}

// spec: CLOUD-012
// spec: OUT-206
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn ctrl_c_while_sending_cleans_up_and_ends_with_130() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let env = Env::new();
    let id = stored_crawl(&env, &site).await;
    service.mock.set_scenario(Scenario::SlowPart);
    service.mock.set_slow_part(256, Duration::from_millis(500));
    let mut args = vec!["--load-crawl", &id, "--send-evnxt", SITE];
    args.extend(CONSENT);
    let child = service.spawn(&env, &args);
    service.until(Endpoint::Part, 1).await;
    // SAFETY: `kill` mit der PID eines eigenen Kindprozesses.
    assert_eq!(
        unsafe { libc::kill(i32::try_from(child.id()).unwrap(), libc::SIGINT) },
        0
    );
    let run = finish(child).await;
    assert_eq!(run.code, 130, "{}", run.dump());
    assert_eq!(leftovers(env.home.path()), [""; 0]);
    assert!(wishes(env.home.path()).is_empty());
    assert_eq!(service.mock.uploads()[0].state, "aborted");
    assert_eq!(env.crawl_files().len(), 1);
}

// spec: CLOUD-012
// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn two_calls_for_the_same_crawl_transfer_it_once() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let env = Env::new();
    let id = stored_crawl(&env, &site).await;
    service.mock.set_scenario(Scenario::SlowPart);
    // Zusammen gut zehn Sekunden: Der zweite Aufruf fällt sicher in die Übertragung des ersten.
    service.mock.set_slow_part(1024, Duration::from_millis(250));
    let mut args = vec!["--load-crawl", &id, "--send-evnxt", SITE];
    args.extend(CONSENT);
    let first = service.spawn(&env, &args);
    service.until(Endpoint::Part, 1).await;
    let second = service.run(&env, &args).await;
    assert_eq!(second.code, 4, "{}", second.dump());
    assert!(
        second.stderr.contains("already_sending"),
        "{}",
        second.dump()
    );
    assert_eq!(
        wishes(env.home.path()).len(),
        1,
        "der Vermerk des ersten Aufrufs bleibt"
    );
    let first = finish(first).await;
    assert_eq!(first.code, 0, "{}", first.dump());
    assert_eq!(service.mock.uploads().len(), 1);
    assert!(wishes(env.home.path()).is_empty());
}

// ---------------------------------------------------------------------------------------------------------------
// Aufgaben

/// Uhr, deren Wartezeiten sofort vergehen; die Uhrzeit bleibt die echte.
#[derive(Default)]
struct FastClock {
    waited_ms: AtomicU64,
}

impl Clock for FastClock {
    fn now(&self) -> Timestamp {
        SystemClock.now()
    }
    fn monotonic(&self) -> Duration {
        Duration::from_millis(self.waited_ms.load(Ordering::SeqCst))
    }
}

impl FlowClock for FastClock {
    fn sleep(&self, d: Duration) -> BoxFuture<'static, ()> {
        let ms = u64::try_from(d.as_millis()).unwrap();
        self.waited_ms.fetch_add(ms, Ordering::SeqCst);
        Box::pin(tokio::time::sleep(Duration::from_millis(1)))
    }
}

struct Tasks {
    env: Env,
    secrets: Arc<MemorySecretStore>,
    clock: Arc<FastClock>,
    timeout_scale: f64,
}

impl Tasks {
    /// Wie nach „evnxt verbinden“ in der App: Der Schlüssel liegt im Schlüsselspeicher.
    fn new() -> Self {
        let secrets = Arc::new(MemorySecretStore::new());
        secrets.set("evnxt", mock::KEY_GOOD);
        Self {
            env: Env::new(),
            secrets,
            clock: Arc::default(),
            timeout_scale: 1.0,
        }
    }

    fn home(&self) -> &Path {
        self.env.home.path()
    }

    fn grant(&self) {
        Evnxt::open(&self.env.crawls_dir())
            .unwrap()
            .consent()
            .grant(GOOD, SystemClock.now())
            .unwrap();
    }

    async fn run(&self, task: &Task, base: String) -> TaskRun {
        TaskStore::in_settings(self.home())
            .save(task.clone())
            .unwrap();
        let ctx = RunCtx {
            paths: os_store::paths::app_paths_with_home(Some(self.home().as_os_str())),
            clock: Arc::new(SystemClock),
            secrets: self.secrets.clone(),
            run_id: None,
            manual: true,
            log_path: None,
            export_dir: self.home().join("exports"),
            json_progress: false,
            heartbeat: Duration::from_millis(200),
            poll: Duration::from_millis(50),
            timeout_scale: self.timeout_scale,
        };
        let overrides = Overrides {
            environment: Environment {
                clock: self.clock.clone(),
                ..Environment::default()
            },
            base,
        };
        let work = run_in(
            &ctx,
            &task.id,
            &DefaultHooks,
            Signals::manual(CancelToken::new()),
            Reporter::for_task(false),
        );
        with_overrides(overrides, Box::pin(work)).await
    }
}

fn task(url: &str) -> Task {
    Task {
        id: "nachts".into(),
        name: "Nachts".into(),
        project: "Kunde".into(),
        description: String::new(),
        enabled: true,
        schedule: Schedule::Daily {
            time: "03:00".into(),
            from: None,
        },
        crawl: CrawlSpec {
            source: Source::Spider { url: url.into() },
            config: None,
            auth_profile: None,
            overrides: Default::default(),
        },
        execution: Execution::default(),
        apis: Vec::new(),
        output: Output {
            evnxt: Some(EvnxtSend {
                website: SITE.into(),
                accept_publish_warning: true,
                consent: None,
            }),
            ..Output::default()
        },
        exports: vec![ExportItem {
            kind: "sitemap".into(),
            name: "pages".into(),
            format: Default::default(),
            dir: None,
        }],
        export_options: None,
        preset: None,
        custom_summary: None,
        notify: Notify::default(),
    }
}

// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn a_task_sends_after_the_crawl_although_the_profile_stores_no_sources() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let tasks = Tasks::new();
    let profile = CrawlConfig::default();
    assert!(!profile.extraction.store_html && !profile.extraction.http_headers);
    profile.save_default(tasks.home()).unwrap();
    tasks.grant();
    let run = tasks.run(&task(&site.base_url()), service.base()).await;
    assert_eq!(run.exit, Exit::Ok, "{}", run.summary);
    let record = run.record.unwrap();
    assert_eq!(record.result, RunResult::Completed, "{record:?}");
    let evnxt = record.evnxt.unwrap();
    assert_eq!(evnxt.state, EvnxtRunState::Sent);
    let uploads = service.mock.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!(evnxt.upload_id.as_deref(), Some(uploads[0].id.as_str()));
    assert_nowhere(tasks.home(), mock::KEY_GOOD);
}

// spec: CLOUD-015
// spec: CLOUD-017
#[tokio::test(flavor = "multi_thread")]
async fn a_task_needs_a_consent_for_this_account_and_this_content_list() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let tasks = Tasks::new();
    let mut task = task(&site.base_url());
    let consent = |account: &str, version| {
        Some(EvnxtConsent {
            account_id: account.into(),
            content_version: version,
        })
    };
    for given in [
        None,
        consent(mock::ACCOUNT_OTHER, CONTENT_VERSION),
        consent(GOOD, CONTENT_VERSION + 1),
    ] {
        task.output.evnxt.as_mut().unwrap().consent = given;
        let run = tasks.run(&task, service.base()).await;
        assert_eq!(run.exit, Exit::Usage, "{}", run.summary);
        let record = run.record.unwrap();
        assert_eq!(record.result, RunResult::Failed);
        let message = record.message.unwrap();
        assert!(message.contains("Einwilligung fehlt"), "{message}");
        assert!(message.contains(&format!("Konto {GOOD} ")), "{message}");
    }
    assert_eq!(site.total_requests(), 0);
    assert_eq!(service.mock.count(Endpoint::Announce), 0);

    task.output.evnxt.as_mut().unwrap().consent = consent(GOOD, CONTENT_VERSION);
    let run = tasks.run(&task, service.base()).await;
    assert_eq!(run.exit, Exit::Ok, "{}", run.summary);
    assert_eq!(service.mock.uploads().len(), 1);
}

// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_service_ends_after_ten_minutes_and_sending_again_works() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let tasks = Tasks::new();
    tasks.grant();
    // Ein Port, an dem niemand lauscht.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let run = tasks.run(&task(&site.base_url()), address).await;
    assert_eq!(run.exit, Exit::Ok, "{}", run.summary);
    let record = run.record.unwrap();
    assert_eq!(record.result, RunResult::CompletedWithWarnings);
    let evnxt = record.evnxt.unwrap();
    assert_eq!(evnxt.state, EvnxtRunState::Failed);
    assert_eq!(evnxt.error.as_deref(), Some("connection_failed"));
    assert!(record.warnings.iter().any(|w| w.contains("evnxt")));
    let waited = tasks.clock.monotonic().as_secs();
    assert!((600..700).contains(&waited), "{waited} s");
    let pending = wishes(tasks.home());
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].website_id, SITE);
    assert_eq!(pending[0].error_code.as_deref(), Some("connection_failed"));

    // Von Hand, mit derselben Einwilligung aus der App.
    let id = crawl_id(&tasks.env);
    let args = [
        "--load-crawl",
        &id,
        "--send-evnxt",
        SITE,
        "--accept-publish-warning",
    ];
    let run = service.run(&tasks.env, &args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(service.mock.uploads().len(), 1);
    assert!(wishes(tasks.home()).is_empty());
}

// spec: CLOUD-012
// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn a_halted_transfer_is_continued_by_the_next_call() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    service.mock.set_limits(100_000_000, 2_000);
    service.mock.set_scenario(Scenario::DropAfterHalf);
    let tasks = Tasks::new();
    tasks.grant();
    let run = tasks.run(&task(&site.base_url()), service.base()).await;
    let evnxt = run.record.unwrap().evnxt.unwrap();
    assert_eq!(evnxt.error.as_deref(), Some("connection_failed"));
    let confirmed: Vec<u32> = service.mock.uploads()[0].parts.keys().copied().collect();
    assert!(!confirmed.is_empty());
    assert_eq!(leftovers(tasks.home()).len(), 1, "die Kopie bleibt");
    assert_eq!(wishes(tasks.home()).len(), 1);

    service.mock.set_scenario(Scenario::Ok);
    let before = service.mock.requests().len();
    let id = crawl_id(&tasks.env);
    let args = [
        "--load-crawl",
        &id,
        "--send-evnxt",
        SITE,
        "--accept-publish-warning",
    ];
    let run = service.run(&tasks.env, &args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let uploads = service.mock.uploads();
    assert_eq!(uploads.len(), 1, "{}", run.dump());
    assert_eq!(uploads[0].state, "received");
    let repeated = service.mock.requests()[before..]
        .iter()
        .filter_map(|r| r.part)
        .any(|n| confirmed.contains(&n));
    assert!(!repeated, "bestätigter Teil erneut gesendet");
    assert_eq!(leftovers(tasks.home()), [""; 0]);
    assert!(wishes(tasks.home()).is_empty());
}

// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn a_crawl_with_basic_login_needs_the_confirmation_and_its_password_is_searched() {
    const PASSWORD: &str = "Kennwort-4711-geheim";
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let tasks = Tasks::new();
    tasks.grant();
    tasks.secrets.set("basic/kunde", PASSWORD);
    let mut profile = CrawlConfig::default();
    profile.auth.basic = vec![BasicAuth {
        prefix: site.base_url(),
        username: "redaktion".into(),
        secret_ref: "basic/kunde".into(),
    }];
    profile.save_default(tasks.home()).unwrap();
    let mut task = task(&site.base_url());
    task.output.evnxt.as_mut().unwrap().accept_publish_warning = false;
    let run = tasks.run(&task, service.base()).await;
    assert_eq!(run.exit, Exit::Ok, "{}", run.summary);
    let evnxt = run.record.unwrap().evnxt.unwrap();
    assert_eq!(evnxt.error.as_deref(), Some("confirmation_missing"));
    let message = evnxt.message.unwrap();
    assert!(message.contains("Anmeldung"), "{message}");
    assert_eq!(service.mock.count(Endpoint::Announce), 0);

    // Steht das Kennwort im Quelltext, hilft auch die Bestätigung nicht.
    tasks.secrets.set("basic/kunde", "<!doctype html>");
    task.output.evnxt.as_mut().unwrap().accept_publish_warning = true;
    let run = tasks.run(&task, service.base()).await;
    let evnxt = run.record.unwrap().evnxt.unwrap();
    assert_eq!(evnxt.error.as_deref(), Some("secrets_found"));
    let message = evnxt.message.unwrap();
    assert!(message.contains("page_html"), "{message}");
    assert!(!message.contains("doctype"), "{message}");
    assert_eq!(service.mock.crawl_bytes(), 0);
    assert_nowhere(&tasks.home().join("schedules"), PASSWORD);
}

// spec: CLOUD-015
// spec: OUT-171
#[tokio::test(flavor = "multi_thread")]
async fn the_maximum_runtime_stops_the_sending_but_keeps_crawl_and_exports() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    service.mock.set_scenario(Scenario::SlowPart);
    service.mock.set_slow_part(64, Duration::from_secs(1));
    let mut tasks = Tasks::new();
    // 20 s: reichlich für den kleinen Crawl, kurz gegenüber der Übertragung.
    tasks.timeout_scale = 1.0 / 3.0;
    tasks.grant();
    let mut task = task(&site.base_url());
    task.execution.timeout_min = Some(1);
    let run = tasks.run(&task, service.base()).await;
    assert_eq!(run.exit, Exit::Ok, "{}", run.summary);
    let record = run.record.unwrap();
    assert_eq!(record.result, RunResult::CompletedWithWarnings);
    assert_eq!(record.evnxt.unwrap().state, EvnxtRunState::Cancelled);
    assert!(record.exports.iter().any(|e| e.contains("sitemap")));
    assert_eq!(wishes(tasks.home()).len(), 1, "steht weiter aus");
    assert_eq!(leftovers(tasks.home()), [""; 0]);
}

// spec: CLOUD-011
// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn the_value_of_an_own_header_in_the_source_needs_the_confirmation() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    // Kein Hinweis zur privaten Adresse soll den Fund verdecken: Die Start-URL ist öffentlich, die Auflösung lokal.
    let tasks = Tasks::new();
    tasks.grant();
    let mut profile = CrawlConfig::default();
    profile.http.headers = vec![os_model::HeaderEntry {
        name: "X-Env".into(),
        value: "fixture site".into(),
        host: None,
    }];
    profile.network.resolve = vec![format!("example.org=127.0.0.1:{}", site.port())];
    profile.save_default(tasks.home()).unwrap();
    let mut task = task("http://example.org/");
    let send = task.output.evnxt.as_mut().unwrap();
    send.website = "example.org".into();
    send.accept_publish_warning = false;
    let run = tasks.run(&task, service.base()).await;
    assert_eq!(run.exit, Exit::Ok, "{}", run.summary);
    let evnxt = run.record.unwrap().evnxt.unwrap();
    assert_eq!(evnxt.error.as_deref(), Some("confirmation_missing"));
    let message = evnxt.message.unwrap();
    assert!(message.contains("X-Env"), "{message}");
    assert!(message.contains("--accept-publish-warning"), "{message}");
    assert!(!message.contains("fixture site"), "{message}");
    assert_eq!(service.mock.count(Endpoint::Announce), 0);
    assert_eq!(leftovers(tasks.home()), [""; 0]);

    task.output.evnxt.as_mut().unwrap().accept_publish_warning = true;
    let run = tasks.run(&task, service.base()).await;
    let evnxt = run.record.unwrap().evnxt.unwrap();
    assert_eq!(evnxt.state, EvnxtRunState::Sent, "{evnxt:?}");
    assert_eq!(service.mock.uploads().len(), 1);
}

// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread")]
async fn a_task_waits_ten_minutes_for_a_busy_account_and_stays_pending() {
    let site = site("out-basic-site").await;
    let service = Service::start().await;
    let tasks = Tasks::new();
    tasks.grant();
    let other = stored_crawl(&tasks.env, &site).await;
    // Ein anderer Prozess sendet einen anderen Crawl desselben Kontos und kommt nicht voran.
    service.mock.set_scenario(Scenario::SlowPart);
    service.mock.set_slow_part(1, Duration::from_secs(3600));
    let mut args = vec!["--load-crawl", &other, "--send-evnxt", SITE];
    args.extend(CONSENT);
    let mut busy = service.spawn(&tasks.env, &args);
    service.until(Endpoint::Part, 1).await;
    let run = tasks.run(&task(&site.base_url()), service.base()).await;
    busy.kill().unwrap();
    busy.wait().unwrap();
    assert_eq!(run.exit, Exit::Ok, "{}", run.summary);
    let record = run.record.unwrap();
    assert_eq!(record.result, RunResult::CompletedWithWarnings);
    let evnxt = record.evnxt.unwrap();
    assert_eq!(evnxt.error.as_deref(), Some("account_busy"));
    let waited = tasks.clock.monotonic().as_secs();
    assert_eq!(waited, 600);
    let id = record.crawl_id.unwrap();
    let pending = wishes(tasks.home());
    let own = pending.iter().find(|w| w.crawl_id.to_string() == id);
    assert_eq!(own.unwrap().error_code.as_deref(), Some("account_busy"));
    assert_eq!(service.mock.uploads().len(), 1, "nur der andere Vorgang");
}
