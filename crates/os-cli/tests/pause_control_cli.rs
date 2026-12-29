//! Läufe der Kommandozeile aus einem anderen Prozess pausieren und fortsetzen (OUT-286). Der Test ist dabei die App: Er
//! schreibt Anforderungen über `os_store::control`, der Lauf ist ein eigener Prozess gegen das verlangsamte
//! `out-basic-site`.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{column, file_names, read_csv, site, Env, Run};
use os_analyze::analysis::CancelToken;
use os_cli::reporter::Reporter;
use os_cli::run_task::{run_in, DefaultHooks, RunCtx, TaskRun};
use os_cli::signals::Signals;
use os_fetch::MemorySecretStore;
use os_model::{Clock, CrawlState, SystemClock, Timestamp};
use os_sched::history::{HistoryStore, RunResult};
use os_sched::mail::{Account, AccountStore, Auth, Tls};
use os_sched::tasks::{
    CrawlSpec, Execution, ExportFormat, ExportOptions, Notify, Output, Overlap, Schedule, Source,
    Task, TaskStore,
};
use os_store::control::{self, ControlError, Request};
use os_store::{registry, CrawlFile, OpenMode};
use os_testsite::mocks::smtp::{Config, SmtpMock};
use os_testsite::{SiteOptions, TestSite};

const PATIENCE: Duration = Duration::from_secs(60);
const EXPORT: &str = "internal_all.csv";

async fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let began = Instant::now();
    while !ready() {
        assert!(began.elapsed() < PATIENCE, "nicht eingetreten: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn crawl_args(base: &str, out: &Path, slow: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "--crawl",
        base,
        "--set",
        "speed.threads=1",
        "--set",
        "robots.retries=0",
        "--save-crawl",
        "--export-tabs",
        "Internal:All",
        "--output-folder",
    ]
    .map(String::from)
    .to_vec();
    args.push(out.to_string_lossy().into_owned());
    if slow {
        args.extend(["--set", "speed.max_urls_per_sec=3"].map(String::from));
    }
    args
}

struct Paused {
    env: Env,
    site: TestSite,
    child: Child,
    crawl: PathBuf,
}

impl Paused {
    /// Startet einen verlangsamten CLI-Lauf und pausiert ihn nach den ersten Seiten.
    async fn new(extra: &[&str]) -> Paused {
        let site = site("out-basic-site").await;
        let env = Env::new();
        let mut args = crawl_args(&site.base_url(), &env.out(), true);
        args.extend(extra.iter().map(|a| a.to_string()));
        let child = env
            .command()
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        until("Crawl läuft", || {
            site.total_requests() >= 3 && env.crawl_files().len() == 1
        })
        .await;
        let crawl = env.crawl_files().remove(0);
        until("Besitzer erreichbar", || {
            listing(&env).controllable(SystemClock.now())
        })
        .await;
        ask(&crawl, Request::Pause).await.unwrap();
        until("wartet auf Fortsetzen", || waits(&env)).await;
        Paused {
            env,
            site,
            child,
            crawl,
        }
    }

    async fn end(self) -> (Env, PathBuf, Run) {
        let child = self.child;
        let output = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
            .await
            .unwrap();
        (self.env, self.crawl, Run::from_output(output))
    }
}

fn listing(env: &Env) -> registry::CrawlListing {
    registry::list_crawls(&env.crawls_dir()).unwrap().remove(0)
}

fn waits(env: &Env) -> bool {
    listing(env).waits_for_resume(SystemClock.now())
}

async fn ask(crawl: &Path, request: Request) -> Result<(), ControlError> {
    let crawl = crawl.to_path_buf();
    tokio::task::spawn_blocking(move || control::send_and_wait(&crawl, request, &SystemClock))
        .await
        .unwrap()
}

fn meta(crawl: &Path, key: &str) -> Option<String> {
    let file = CrawlFile::open(crawl, OpenMode::ReadOnly).unwrap();
    file.get_meta(key).unwrap().filter(|v| !v.is_empty())
}

fn state(crawl: &Path) -> CrawlState {
    let file = CrawlFile::open(crawl, OpenMode::ReadOnly).unwrap();
    file.meta().unwrap().state
}

/// Adresse, Statuscode und Tiefe jeder Zeile, sortiert.
fn pages(export: &Path) -> Vec<[String; 3]> {
    let rows = read_csv(export);
    let [address, status, depth] =
        ["Address", "Status Code", "Crawl Depth"].map(|name| column(&rows, name));
    let mut pages: Vec<_> = address
        .into_iter()
        .zip(status)
        .zip(depth)
        .map(|((a, s), d)| [a, s, d])
        .collect();
    pages.sort();
    pages
}

// spec: OUT-286
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_cli_run_waits_as_owner_and_then_ends_like_an_uninterrupted_run() {
    let mut run = Paused::new(&["--progress", "json"]).await;
    // Der Prozess läuft weiter und bleibt Besitzer.
    assert!(run.child.try_wait().unwrap().is_none());
    assert_eq!(
        meta(&run.crawl, "owner_pid"),
        Some(run.child.id().to_string())
    );
    assert_eq!(state(&run.crawl), CrawlState::Paused);
    let before = run.site.total_requests();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        run.site.total_requests(),
        before,
        "Anfrage während der Pause"
    );
    assert!(waits(&run.env), "der Heartbeat läuft weiter");
    // Fremde Aufrufe setzen den wartenden Crawl nicht selbst fort.
    let id = listing(&run.env).meta.crawl_id.to_string();
    let refused = run
        .env
        .run_async(vec!["--load-crawl".to_string(), id, "--resume".into()])
        .await;
    assert_ne!(refused.code, 0, "{}", refused.dump());
    assert!(waits(&run.env));

    ask(&run.crawl, Request::Resume).await.unwrap();
    let base = run.site.base_url();
    let reference = Env::new();
    let (env, crawl, ended) = run.end().await;
    assert_eq!(ended.code, 0, "{}", ended.dump());
    for text in ["Pausiert (ID", "Fortgesetzt (ID", r#""phase":"paused""#] {
        assert!(ended.stderr.contains(text), "{text}: {}", ended.dump());
    }
    assert_eq!(state(&crawl), CrawlState::Completed);
    assert_eq!(meta(&crawl, "owner_pid"), None);
    assert_eq!(meta(&crawl, "control"), None);
    assert!(file_names(&env.crawls_dir())
        .iter()
        .all(|name| !name.ends_with(".control")));

    // Ein zweiter Server hätte andere Adressen: Die Seite bleibt bis hier bestehen.
    let site = site("out-basic-site").await;
    let whole = reference
        .run_async(crawl_args(&site.base_url(), &reference.out(), false))
        .await;
    assert_eq!(whole.code, 0, "{}", whole.dump());
    let expected: Vec<_> = pages(&reference.out().join(EXPORT))
        .into_iter()
        .map(|[a, s, d]| [a.replace(&site.base_url(), &base), s, d])
        .collect();
    assert_eq!(pages(&env.out().join(EXPORT)), expected);
}

// spec: OUT-286
// spec: CRAWL-126
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_signal_during_the_pause_ends_the_process_and_leaves_an_ordinary_paused_crawl() {
    let run = Paused::new(&[]).await;
    let pid = i32::try_from(run.child.id()).unwrap();
    // SAFETY: Signal an den eigenen Kindprozess, der noch nicht abgeholt ist.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    let (env, crawl, ended) = run.end().await;
    assert_eq!(ended.code, 130, "{}", ended.dump());
    assert_eq!(state(&crawl), CrawlState::Paused);
    assert_eq!(meta(&crawl, "owner_pid"), None);
    assert!(!waits(&env));
    assert!(!env.out().join(EXPORT).exists(), "keine Exporte");
}

// spec: OUT-286
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_killed_waiting_owner_leaves_a_crawl_that_can_be_resumed_elsewhere() {
    // Die Site bleibt bis zum Ende: Ein toter Host hielte den fortgesetzten Lauf an (CRAWL-149).
    let Paused {
        env,
        site: _site,
        mut child,
        crawl,
    } = Paused::new(&[]).await;
    child.kill().unwrap();
    child.wait().unwrap();
    // Nach Ablauf des Heartbeats steht `Paused` ohne wartenden Besitzer da.
    let later = SystemClock.now().plus(Duration::from_secs(11));
    let l = listing(&env);
    assert_eq!(l.effective_state(later), CrawlState::Paused);
    assert!(!l.waits_for_resume(later) && !l.occupied(later) && !l.controllable(later));

    CrawlFile::open(&crawl, OpenMode::ReadWrite)
        .unwrap()
        .set_meta("heartbeat_at", "2026-01-01T00:00:00.000Z")
        .unwrap();
    assert!(matches!(
        ask(&crawl, Request::Resume).await,
        Err(ControlError::Unreachable)
    ));
    let id = l.meta.crawl_id.to_string();
    let resumed = env
        .run_async(vec!["--load-crawl".to_string(), id, "--resume".into()])
        .await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_eq!(state(&crawl), CrawlState::Completed);
}

/// CLI-Lauf, dessen einziger Host ausgefallen ist: Der Crawl wartet mit laufender Engine.
struct HostsPaused {
    env: Env,
    base: String,
    port: u16,
    child: Child,
    crawl: PathBuf,
}

impl HostsPaused {
    async fn new(unresponsive: &[&str]) -> HostsPaused {
        let site = site("out-basic-site").await;
        let (base, port) = (site.base_url(), site.port());
        let env = Env::new();
        let mut args = crawl_args(&base, &env.out(), true);
        args.extend(["--progress", "json"].map(String::from));
        for set in ["after_s=10", "min_failures=1"].iter().chain(unresponsive) {
            args.extend(["--set".to_string(), format!("speed.unresponsive.{set}")]);
        }
        let child = env
            .command()
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        until("Crawl läuft", || {
            site.total_requests() >= 4 && env.crawl_files().len() == 1
        })
        .await;
        let crawl = env.crawl_files().remove(0);
        drop(site);
        until("alle Hosts pausiert", || {
            meta(&crawl, "pause_reason").as_deref() == Some("no_response")
        })
        .await;
        assert_eq!(state(&crawl), CrawlState::Paused);
        HostsPaused {
            env,
            base,
            port,
            child,
            crawl,
        }
    }

    /// Der Host ist unter derselben Adresse wieder da.
    async fn site(&self) -> TestSite {
        let options = SiteOptions {
            port: self.port,
            log_requests: true,
        };
        let dir = os_testsite::fixtures_root().join("out-basic-site");
        TestSite::start_dir_with(dir, options).await.unwrap()
    }

    /// Wartet auf das Ende; Exporte und Crawl-Datei sind wie nach einem Lauf ohne Ausfall.
    async fn end_like_an_undisturbed_run(self) -> Run {
        let child = self.child;
        let output = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
            .await
            .unwrap();
        let ended = Run::from_output(output);
        assert_eq!(ended.code, 0, "{}", ended.dump());
        assert_eq!(state(&self.crawl), CrawlState::Completed);
        for key in ["owner_pid", "control", "pause_reason"] {
            assert_eq!(meta(&self.crawl, key), None, "{key}");
        }
        let reference = Env::new();
        let whole = reference
            .run_async(crawl_args(&self.base, &reference.out(), false))
            .await;
        assert_eq!(whole.code, 0, "{}", whole.dump());
        assert_eq!(
            pages(&self.env.out().join(EXPORT)),
            pages(&reference.out().join(EXPORT))
        );
        ended
    }
}

// Ohne automatisches Fortsetzen gibt es keine Prüfabrufe: Nur „Fortsetzen“ aus dem anderen Prozess kann die Pause beenden.
// spec: OUT-286
// spec: CRAWL-149
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_from_another_process_lifts_the_host_pause_of_a_cli_run() {
    let mut run = HostsPaused::new(&["auto_resume=false"]).await;
    let site = run.site().await;
    // Länger als die Grenze der Erreichbarkeit: Der Heartbeat läuft weiter, Abrufe gibt es keine.
    tokio::time::sleep(Duration::from_secs(6)).await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(run.child.try_wait().unwrap().is_none());
    assert_eq!(
        meta(&run.crawl, "owner_pid"),
        Some(run.child.id().to_string())
    );
    let l = listing(&run.env);
    let now = SystemClock.now();
    assert!(l.controllable(now) && l.waits_for_resume(now) && l.waits_for_hosts(now));
    assert_eq!(site.total_requests(), 0);

    ask(&run.crawl, Request::Resume).await.unwrap();
    let ended = run.end_like_an_undisturbed_run().await;
    assert!(ended.stderr.contains(r#""phase":"paused""#));
    // Die Engine lief durch: weder angehalten noch neu gestartet.
    assert!(!ended.stderr.contains("Pausiert (ID"), "{}", ended.dump());
}

// „Pausieren“ während des Wartens auf Hosts: eine gewöhnliche Pause ohne Prüfabrufe, obwohl der Host wieder da ist.
// spec: OUT-286
// spec: CRAWL-149
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_from_another_process_turns_the_wait_for_hosts_into_an_ordinary_pause() {
    let mut run = HostsPaused::new(&["probe_interval_s=2"]).await;
    ask(&run.crawl, Request::Pause).await.unwrap();
    until("angefordert pausiert", || {
        let l = listing(&run.env);
        let now = SystemClock.now();
        l.waits_for_resume(now) && !l.waits_for_hosts(now)
    })
    .await;
    assert_eq!(meta(&run.crawl, "pause_reason"), None);
    let site = run.site().await;
    // Die Prüfabrufe kämen nach höchstens 4, 8 und 16 s.
    tokio::time::sleep(Duration::from_secs(18)).await;
    assert_eq!(site.total_requests(), 0, "Prüfabruf trotz Pause");
    assert!(run.child.try_wait().unwrap().is_none());
    assert!(waits(&run.env));
    let twice = ask(&run.crawl, Request::Pause).await.unwrap_err();
    assert!(matches!(
        twice,
        ControlError::WrongState(CrawlState::Paused)
    ));

    ask(&run.crawl, Request::Resume).await.unwrap();
    let ended = run.end_like_an_undisturbed_run().await;
    for text in ["Pausiert (ID", "Fortgesetzt (ID"] {
        assert!(ended.stderr.contains(text), "{text}: {}", ended.dump());
    }
}

/// Legt eine Anforderung so ab, wie die App sie schreibt.
fn put_order(crawl: &Path, request: &str, request_id: &str, valid_until: Timestamp) -> PathBuf {
    let id = CrawlFile::open(crawl, OpenMode::ReadOnly)
        .unwrap()
        .meta()
        .unwrap()
        .crawl_id;
    let path = crawl.with_file_name(format!("{id}.control"));
    let tmp = crawl.with_file_name("order.tmp");
    let order = serde_json::json!({
        "request": request, "request_id": request_id, "valid_until": valid_until.to_db(),
    });
    std::fs::write(&tmp, order.to_string()).unwrap();
    std::fs::rename(&tmp, &path).unwrap();
    path
}

// spec: OUT-286
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_expired_order_is_deleted_and_not_carried_out() {
    let run = Paused::new(&[]).await;
    let past = Timestamp::from_unix_millis(SystemClock.now().unix_millis() - 1);
    let order = put_order(&run.crawl, "resume", "too-late", past);
    until("Anforderung gelöscht", || !order.exists()).await;
    assert_ne!(meta(&run.crawl, "control_ack").as_deref(), Some("too-late"));
    let before = run.site.total_requests();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(waits(&run.env));
    assert_eq!(run.site.total_requests(), before);
    ask(&run.crawl, Request::Resume).await.unwrap();
    let (_, _, ended) = run.end().await;
    assert_eq!(ended.code, 0, "{}", ended.dump());
}

// ---------------------------------------------------------------------------------------------------
// Geplante Läufe

fn task(url: &str, out: &Path) -> Task {
    Task {
        id: "nightly".into(),
        name: "Nightly".into(),
        project: "Shop".into(),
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
            overrides: [
                ("threads", "1"),
                ("robots.retries", "0"),
                ("speed.max_urls_per_sec", "3"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        },
        execution: Execution::default(),
        apis: Vec::new(),
        output: Output::default(),
        exports: Vec::new(),
        export_options: Some(ExportOptions {
            items: vec![("tab".into(), "Internal:All".into())],
            format: ExportFormat::Csv,
            dir: out.to_string_lossy().into_owned(),
            single_workbook: false,
            skip_empty: false,
        }),
        preset: None,
        custom_summary: None,
        notify: Notify::default(),
    }
}

/// Alle exportierten Dateien unterhalb von `out`.
fn exports(out: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![out.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found
}

// spec: OUT-286
// spec: OUT-167
// spec: OUT-169
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_scheduled_run_counts_as_active_and_finishes_with_one_export_and_one_mail() {
    let site = site("out-basic-site").await;
    let mock = SmtpMock::start(Config {
        username: String::new(),
        ..Config::default()
    })
    .await
    .unwrap();
    let env = Env::new();
    let mut settings = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    settings.network.proxy.mode = os_model::ProxyMode::None;
    settings.save(env.home.path()).unwrap();
    let account = Account {
        id: "fixture".into(),
        label: "Mock".into(),
        host: "localhost".into(),
        port: mock.addr.port(),
        tls: Tls::None,
        username: String::new(),
        from: "crawler@site.test".into(),
        auth: Auth::Password,
        allow_insecure: true,
        client_id: None,
    };
    AccountStore::new(env.home.path())
        .save(&account, None, &MemorySecretStore::new())
        .unwrap();
    let out = env.work.path().join("task-out");
    let mut t = task(&site.base_url(), &out);
    t.execution.overlap = Overlap::Skip;
    t.notify = Notify {
        on_success: true,
        on_failure: true,
        account: Some("fixture".into()),
        to: vec!["recipient@site.test".into()],
    };
    TaskStore::in_settings(env.home.path()).save(t).unwrap();
    let history = HistoryStore::in_settings(env.home.path());
    // Das Kennwort des Mail-Kontos liegt nur in diesem Prozess; der Lauf gehört deshalb ihm.
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("mail/fixture", "unused");
    let first = scheduled(&env, Arc::new(SystemClock), secrets.clone(), "run-1");

    until("Crawl läuft", || {
        assert!(!first.is_finished(), "Lauf endete vorzeitig");
        site.total_requests() >= 3
            && env.crawl_files().len() == 1
            && listing(&env).controllable(SystemClock.now())
    })
    .await;
    let crawl = env.crawl_files().remove(0);
    order_now(&crawl, "pause", "please-wait");
    until("Historie zeigt Paused", || {
        history
            .get("nightly", "run-1")
            .is_some_and(|r| r.result == RunResult::Paused)
    })
    .await;
    let record = history.get("nightly", "run-1").unwrap();
    assert_eq!(
        record.crawl_id,
        Some(listing(&env).meta.crawl_id.to_string())
    );
    assert_eq!(record.ended_at, None);

    // Der nächste Lauf derselben Aufgabe entfällt, solange dieser pausiert ist.
    let next = scheduled(&env, Arc::new(SystemClock), secrets, "run-2");
    until("zweiter Lauf beendet", || next.is_finished()).await;
    let next = next.join().unwrap();
    assert_eq!(next.exit.code(), 0, "{}", next.summary);
    let skipped = history.get("nightly", "run-2").unwrap();
    assert_eq!(skipped.result, RunResult::Skipped);
    assert_eq!(
        skipped.message.as_deref(),
        Some("Skipped: previous run still active")
    );
    assert!(exports(&out).is_empty());
    assert!(mock.messages().is_empty());

    order_now(&crawl, "resume", "go-on");
    until("Lauf beendet", || first.is_finished()).await;
    let ended = first.join().unwrap();
    assert_eq!(ended.exit.code(), 0, "{}", ended.summary);
    let record = history.get("nightly", "run-1").unwrap();
    assert_eq!(record.result, RunResult::Completed);
    assert_eq!(record.exports.len(), 1);
    assert_eq!(exports(&out).len(), 1);
    assert_eq!(mock.messages().len(), 1, "{}", ended.summary);
}

/// Führt die Aufgabe `nightly` in einem eigenen Thread dieses Prozesses aus.
fn scheduled(
    env: &Env,
    clock: Arc<dyn Clock>,
    secrets: Arc<MemorySecretStore>,
    run_id: &str,
) -> std::thread::JoinHandle<TaskRun> {
    let ctx = RunCtx {
        paths: os_store::paths::app_paths_with_home(Some(env.home.path().as_os_str())),
        clock,
        secrets,
        run_id: Some(run_id.into()),
        // Die Überlappungsregel gilt für Läufe des Planers.
        manual: false,
        log_path: None,
        export_dir: env.home.path().join("exports"),
        json_progress: false,
        heartbeat: Duration::from_millis(200),
        poll: Duration::from_millis(50),
        timeout_scale: 1.0,
    };
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        runtime.block_on(run_in(
            &ctx,
            "nightly",
            &DefaultHooks,
            Signals::manual(CancelToken::new()),
            Reporter::for_task(false),
        ))
    })
}

/// Legt eine Anforderung von Hand ab: Der Lauf gehört hier zum Testprozess, `send` spräche nur einen fremden Besitzer an.
fn order_now(crawl: &Path, request: &str, request_id: &str) {
    let valid = SystemClock.now().plus(Duration::from_secs(10));
    put_order(crawl, request, request_id, valid);
}

/// Systemuhr mit einem Vorsprung, den der Test setzt.
#[derive(Debug, Default)]
struct AheadClock(AtomicI64);

impl Clock for AheadClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_millis(SystemClock.now().unix_millis() + self.0.load(Ordering::SeqCst))
    }
    fn monotonic(&self) -> Duration {
        let ahead = u64::try_from(self.0.load(Ordering::SeqCst)).unwrap();
        SystemClock.monotonic() + Duration::from_millis(ahead)
    }
}

// spec: OUT-286
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pause_longer_than_allowed_ends_the_run_as_aborted_without_exports() {
    for (hours, max) in [(Some(2), 2), (None, 24)] {
        let site = site("out-basic-site").await;
        let env = Env::new();
        let out = env.work.path().join("task-out");
        let mut t = task(&site.base_url(), &out);
        t.execution.max_pause_h = hours;
        TaskStore::in_settings(env.home.path()).save(t).unwrap();
        let clock = Arc::new(AheadClock::default());
        let running = scheduled(
            &env,
            clock.clone(),
            Arc::new(MemorySecretStore::new()),
            "run-1",
        );
        until("Crawl nimmt Anforderungen an", || {
            site.total_requests() >= 3
                && env.crawl_files().len() == 1
                && meta(&env.crawl_files()[0], "control").is_some()
        })
        .await;
        let crawl = env.crawl_files().remove(0);
        order_now(&crawl, "pause", "please-wait");
        until("pausiert", || state(&crawl) == CrawlState::Paused).await;
        assert_eq!(meta(&crawl, "control_ack").as_deref(), Some("please-wait"));
        // Ab hier wartet der Lauf; erst jetzt zählt die Höchstdauer.
        let history = HistoryStore::in_settings(env.home.path());
        until("Historie zeigt Paused", || {
            history
                .get("nightly", "run-1")
                .is_some_and(|r| r.result == RunResult::Paused)
        })
        .await;

        let hour = 3_600_000;
        clock.0.store(max * hour - 60_000, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(!running.is_finished(), "{max} h sind noch nicht um");
        clock.0.store((max + 1) * hour, Ordering::SeqCst);
        until("Lauf endet nach der Höchstdauer", || running.is_finished()).await;
        let ended = running.join().unwrap();
        assert_eq!(ended.exit.code(), 130, "{}", ended.summary);
        let record = ended.record.unwrap();
        assert_eq!(record.result, RunResult::Aborted);
        assert_eq!(
            record.message.as_deref(),
            Some("Pause-Höchstdauer erreicht")
        );
        assert_eq!(state(&crawl), CrawlState::Paused);
        assert_eq!(meta(&crawl, "owner_pid"), None);
        assert!(exports(&out).is_empty());
    }
}

// spec: OUT-286
// spec: OUT-171
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn time_in_a_pause_does_not_count_towards_the_maximum_runtime() {
    const MINUTE: i64 = 60_000;
    // Laufzeit außerhalb der Pausen bei einer Grenze von 60 min: 50 min bzw. 80 min.
    for (last, result) in [
        (0, RunResult::Completed),
        (30 * MINUTE, RunResult::CompletedWithWarnings),
    ] {
        let site = site("out-basic-site").await;
        let env = Env::new();
        let out = env.work.path().join("task-out");
        let mut t = task(&site.base_url(), &out);
        t.execution.timeout_min = Some(60);
        // Mit einer Anfrage je Sekunde bleibt genug Crawl für beide Pausen und das Erreichen der Grenze.
        t.crawl
            .overrides
            .insert("speed.max_urls_per_sec".into(), "1".into());
        TaskStore::in_settings(env.home.path()).save(t).unwrap();
        let history = HistoryStore::in_settings(env.home.path());
        let shows = |result| {
            history
                .get("nightly", "run-1")
                .is_some_and(|r| r.result == result)
        };
        let clock = Arc::new(AheadClock::default());
        let advance = |ms: i64| clock.0.fetch_add(ms, Ordering::SeqCst);
        let running = scheduled(
            &env,
            clock.clone(),
            Arc::new(MemorySecretStore::new()),
            "run-1",
        );
        until("Crawl nimmt Anforderungen an", || {
            site.total_requests() >= 3
                && env.crawl_files().len() == 1
                && meta(&env.crawl_files()[0], "control").is_some()
        })
        .await;
        let crawl = env.crawl_files().remove(0);
        for round in ["1", "2"] {
            advance(25 * MINUTE);
            let valid = clock.now().plus(Duration::from_secs(10));
            put_order(&crawl, "pause", &format!("pause-{round}"), valid);
            until("Historie zeigt Paused", || shows(RunResult::Paused)).await;
            // Jede Pause reicht für sich über die Höchstlaufzeit hinaus.
            advance(5 * 60 * MINUTE);
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(!running.is_finished(), "Pause {round} beendet den Lauf");
            let valid = clock.now().plus(Duration::from_secs(10));
            put_order(&crawl, "resume", &format!("resume-{round}"), valid);
            until("Lauf crawlt wieder", || {
                shows(RunResult::Running) && state(&crawl) == CrawlState::Running
            })
            .await;
        }
        advance(last);
        until("Lauf beendet", || running.is_finished()).await;
        let ended = running.join().unwrap();
        assert_eq!(ended.exit.code(), 0, "{}", ended.summary);
        assert_eq!(ended.record.unwrap().result, result, "{}", ended.summary);
        assert_eq!(exports(&out).len(), 1);
        let complete = state(&crawl) == CrawlState::Completed;
        assert_eq!(complete, result == RunResult::Completed);
    }
}

/// Ein Rechner, der gleich nach der Quittung in den Ruhezustand geht: Die Uhr springt um Stunden, bevor der Crawl
/// angehalten ist und der Lauf davon erfährt.
// spec: OUT-286
// spec: OUT-171
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_clock_jump_right_after_the_pause_neither_ends_the_run_nor_its_heartbeat() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let out = env.work.path().join("task-out");
    let mut t = task(&site.base_url(), &out);
    t.execution.timeout_min = Some(60);
    t.execution.max_pause_h = Some(5);
    TaskStore::in_settings(env.home.path()).save(t).unwrap();
    let clock = Arc::new(AheadClock::default());
    let running = scheduled(
        &env,
        clock.clone(),
        Arc::new(MemorySecretStore::new()),
        "run-1",
    );
    until("Crawl nimmt Anforderungen an", || {
        site.total_requests() >= 3
            && env.crawl_files().len() == 1
            && meta(&env.crawl_files()[0], "control").is_some()
    })
    .await;
    let crawl = env.crawl_files().remove(0);
    order_now(&crawl, "pause", "pause");
    let asked = Instant::now();
    while meta(&crawl, "control_ack").as_deref() != Some("pause") {
        assert!(asked.elapsed() < PATIENCE, "nicht quittiert");
        std::thread::yield_now();
    }
    clock.0.store(3 * 3_600_000, Ordering::SeqCst);
    let jumped = clock.now().to_db();
    until("Heartbeat nach dem Sprung", || {
        meta(&crawl, "heartbeat_at").is_some_and(|at| at >= jumped)
    })
    .await;
    // Mehrere Durchgänge der Laufzeitprüfung (alle 50 ms).
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!running.is_finished(), "der Zeitsprung beendet den Lauf");
    assert_eq!(
        meta(&crawl, "owner_pid"),
        Some(std::process::id().to_string())
    );
    let valid = clock.now().plus(Duration::from_secs(10));
    put_order(&crawl, "resume", "resume", valid);
    until("Lauf beendet", || running.is_finished()).await;
    let ended = running.join().unwrap();
    assert_eq!(ended.exit.code(), 0, "{}", ended.summary);
    assert_eq!(ended.record.unwrap().result, RunResult::Completed);
    assert_eq!(state(&crawl), CrawlState::Completed);
    assert_eq!(exports(&out).len(), 1);
}

/// Die Höchstdauer zählt ab der Annahme: Springt die Uhr gleich nach der Quittung darüber hinweg, endet der Lauf.
// spec: OUT-286
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_maximum_pause_counts_from_the_acceptance_of_the_request() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let out = env.work.path().join("task-out");
    let mut t = task(&site.base_url(), &out);
    t.execution.max_pause_h = Some(2);
    TaskStore::in_settings(env.home.path()).save(t).unwrap();
    let clock = Arc::new(AheadClock::default());
    let running = scheduled(
        &env,
        clock.clone(),
        Arc::new(MemorySecretStore::new()),
        "run-1",
    );
    until("Crawl nimmt Anforderungen an", || {
        site.total_requests() >= 3
            && env.crawl_files().len() == 1
            && meta(&env.crawl_files()[0], "control").is_some()
    })
    .await;
    let crawl = env.crawl_files().remove(0);
    order_now(&crawl, "pause", "pause");
    let asked = Instant::now();
    while meta(&crawl, "control_ack").as_deref() != Some("pause") {
        assert!(asked.elapsed() < PATIENCE, "nicht quittiert");
        std::thread::yield_now();
    }
    clock.0.store(2 * 3_600_000, Ordering::SeqCst);
    until("Lauf endet", || running.is_finished()).await;
    let ended = running.join().unwrap();
    assert_eq!(ended.exit.code(), 130, "{}", ended.summary);
    let record = ended.record.unwrap();
    assert_eq!(
        record.message.as_deref(),
        Some("Pause-Höchstdauer erreicht")
    );
    assert_eq!(state(&crawl), CrawlState::Paused);
    assert!(exports(&out).is_empty());
}

// spec: OUT-286
#[test]
fn the_maximum_pause_belongs_to_the_task_when_a_task_runs() {
    let env = Env::new();
    let run = env.run(&["--run-task", "nightly", "--max-pause-h", "3"]);
    assert_eq!(run.code, 2, "{}", run.dump());
}

mod zeitbudget {
    use super::*;

    // spec: OUT-286
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn no_request_starts_later_than_three_seconds_after_the_pause() {
        let site = site("out-basic-site").await;
        let env = Env::new();
        let child = env
            .command()
            .args(crawl_args(&site.base_url(), &env.out(), true))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        until("Besitzer erreichbar", || {
            env.crawl_files().len() == 1
                && site.total_requests() >= 3
                && listing(&env).controllable(SystemClock.now())
        })
        .await;
        let crawl = env.crawl_files().remove(0);
        let asked = Instant::now();
        control::send(&crawl, Request::Pause, SystemClock.now()).unwrap();
        tokio::time::sleep(Duration::from_secs(3).saturating_sub(asked.elapsed())).await;
        let before = site.total_requests();
        assert!(waits(&env));
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(site.total_requests(), before);
        let mut child = child;
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
