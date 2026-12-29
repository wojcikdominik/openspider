//! Unabhängige Abnahmetests OUT-286: geplante Läufe in der Pause (Historie, Exporte, Abschlussmail, Überlappung, Abbruch) und
//! die Höchstdauer der Pause. Erwartungen nur aus der Spec (OUT-286 mit Klarstellung vom 29.12.2026, OUT-160, OUT-161, OUT-167,
//! OUT-169, OUT-171). Stunden vergehen nur auf einer verstellbaren Uhr; Wanduhr-Angaben sind Wartepunkte.

mod acceptance_fernpause_support;
mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use acceptance_fernpause_support::*;
use clap::Parser;
use common::{column, read_csv};
use os_analyze::analysis::CancelToken;
use os_cli::reporter::Reporter;
use os_cli::run_task::{run_in, DefaultHooks, RunCtx, TaskRun};
use os_cli::signals::Signals;
use os_fetch::MemorySecretStore;
use os_model::{Clock, SystemClock, Timestamp};
use os_sched::history::{HistoryStore, RunRecord, RunResult};
use os_sched::mail::{Account, AccountStore, Auth, Tls};
use os_sched::tasks::{
    CrawlSpec, Execution, ExportFormat, ExportOptions, Notify, Output, Overlap, Schedule, Source,
    Task, TaskStore,
};
use os_testsite::mocks::smtp::{Config, SmtpMock};
use os_testsite::TestSite;

const SLOW: &str = "synthetic:n=40,links=4,seed=7,delay_ms=250";
const TASK: &str = "nightly";
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// Systemuhr, die der Test vorstellen kann.
#[derive(Default)]
struct JumpClock(Mutex<Duration>);

impl JumpClock {
    fn jump(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }
}

impl Clock for JumpClock {
    fn now(&self) -> Timestamp {
        Timestamp::now_utc().plus(*self.0.lock().unwrap())
    }

    fn monotonic(&self) -> Duration {
        SystemClock.monotonic() + *self.0.lock().unwrap()
    }
}

struct Planner {
    home: tempfile::TempDir,
    secrets: Arc<MemorySecretStore>,
    clock: Arc<JumpClock>,
    timeout_scale: f64,
}

impl Planner {
    fn new() -> Planner {
        let home = tempfile::tempdir().unwrap();
        let mut settings = os_model::settings::AppSettings::default();
        settings.ai_app.preview_enabled = false;
        settings.network.proxy.mode = os_model::ProxyMode::None;
        settings.save(home.path()).unwrap();
        Planner {
            home,
            secrets: Arc::new(MemorySecretStore::new()),
            clock: Arc::new(JumpClock::default()),
            timeout_scale: 1.0,
        }
    }

    fn out(&self) -> PathBuf {
        self.home.path().join("out")
    }

    fn save(&self, task: &Task) {
        TaskStore::in_settings(self.home.path())
            .save(task.clone())
            .unwrap();
    }

    fn history(&self) -> HistoryStore {
        HistoryStore::in_settings(self.home.path())
    }

    fn record(&self, run_id: &str) -> RunRecord {
        self.history()
            .get(TASK, run_id)
            .expect("Lauf in der Historie")
    }

    fn crawls(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.home.path().join("crawls"))
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "ospider"))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Startet den Lauf wie `--run-task` in einem eigenen Thread mit eigener Laufzeit.
    fn start(&self, run_id: &str) -> JoinHandle<TaskRun> {
        let ctx = RunCtx {
            paths: os_store::paths::app_paths_with_home(Some(self.home.path().as_os_str())),
            clock: self.clock.clone(),
            secrets: self.secrets.clone(),
            run_id: Some(run_id.to_owned()),
            manual: false,
            log_path: None,
            export_dir: self.home.path().join("exports"),
            json_progress: false,
            heartbeat: Duration::from_millis(200),
            poll: Duration::from_millis(50),
            timeout_scale: self.timeout_scale,
        };
        std::thread::spawn(move || {
            runtime().block_on(run_in(
                &ctx,
                TASK,
                &DefaultHooks,
                Signals::manual(CancelToken::new()),
                Reporter::for_task(false),
            ))
        })
    }

    /// Wartet auf den laufenden Crawl der Aufgabe mit mindestens `n` Abrufen und gespeicherter robots.txt.
    fn await_crawl(&self, site: &TestSite, n: usize) -> PathBuf {
        wait_until("Crawl der Aufgabe läuft", || {
            page_requests(site).len() >= n
                && self.crawls().first().is_some_and(|f| {
                    robots_stored(f, site)
                        && try_meta(f).is_some_and(|m| {
                            m.get("control").map(String::as_str) == Some("1")
                                && m.get("state").map(String::as_str) == Some("Running")
                        })
                })
        });
        self.crawls().remove(0)
    }

    fn pause(&self, crawl: &Path) {
        let id = ask_at(crawl, "pause", self.clock.as_ref());
        await_ack(crawl, &id, "Paused");
    }

    /// Wie [`Planner::pause`], wartet zusätzlich auf `Paused` in der Historie: Die Quittung kommt etwas früher, als der Lauf
    /// den Beginn der Pause festhält; ein Uhrsprung dazwischen zählte als Laufzeit.
    fn pause_task(&self, crawl: &Path, run_id: &str) {
        self.pause(crawl);
        wait_until("Historie zeigt Paused", || {
            self.history()
                .get(TASK, run_id)
                .is_some_and(|r| r.result == RunResult::Paused)
        });
    }

    /// Stellt die Uhr in Achteln von `limit` über die Höchstdauer hinaus vor und wartet nach jedem Schritt auf neue
    /// Heartbeats, solange der Lauf lebt. Beginnt die Messung erst nach dem ersten Schritt, fehlt höchstens dieses Achtel;
    /// das Ende liegt deshalb ein Achtel hinter der Höchstdauer. Mit `holds` darf der Lauf vorher nicht enden.
    fn exceed_the_pause_limit<T>(
        &self,
        crawl: &Path,
        run: &JoinHandle<T>,
        limit: Duration,
        holds: bool,
    ) {
        let step = limit / 8;
        for by in [step; 7].into_iter().chain([step * 3 / 4]) {
            self.clock.jump(by);
            for _ in 0..2 {
                let before = value(crawl, "heartbeat_at");
                wait_until("neuer Heartbeat oder Ende des Laufs", || {
                    run.is_finished()
                        || try_meta(crawl).is_some_and(|m| {
                            m.get("heartbeat_at")
                                .is_some_and(|h| !h.is_empty() && *h != before)
                        })
                });
            }
            if holds {
                assert!(!run.is_finished(), "Ende vor der Höchstdauer");
                let m = meta(crawl);
                assert_eq!(m["state"], "Paused");
                assert_eq!(m["owner_pid"], std::process::id().to_string());
            }
        }
        self.clock.jump(step * 5 / 4);
    }

    fn resume(&self, crawl: &Path) {
        resume_at(crawl, self.clock.as_ref());
    }

    /// Die Pause besteht nach einem Uhrsprung fort: Der Besitzer schlägt weiter und führt den Crawl noch.
    fn assert_still_waiting(&self, crawl: &Path, run: Option<&JoinHandle<TaskRun>>) {
        await_two_heartbeats(crawl);
        let m = meta(crawl);
        assert_eq!(m["state"], "Paused");
        assert_eq!(m["owner_pid"], std::process::id().to_string());
        if let Some(run) = run {
            assert!(!run.is_finished(), "der Lauf endete in der Pause");
        }
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// Wartepunkt auf das Ende des Laufs.
fn join<T>(run: JoinHandle<T>) -> T {
    wait_until("Ende des Laufs", || run.is_finished());
    run.join().unwrap()
}

fn task(planner: &Planner, site: &TestSite) -> Task {
    Task {
        id: TASK.into(),
        name: "Nightly".into(),
        project: "Shop".into(),
        description: String::new(),
        enabled: true,
        schedule: Schedule::Daily {
            time: "03:00".into(),
            from: None,
        },
        crawl: CrawlSpec {
            source: Source::Spider { url: site.url("/") },
            config: None,
            auth_profile: None,
            overrides: [("threads", "1"), ("robots.retries", "0")]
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
            dir: planner.out().to_string_lossy().into_owned(),
            single_workbook: false,
            skip_empty: false,
        }),
        preset: None,
        custom_summary: None,
        notify: Notify::default(),
    }
}

/// Alle Dateien unter dem Ausgabeordner der Aufgabe.
fn exported(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.filter_map(Result::ok) {
        if entry.path().is_dir() {
            files.extend(exported(&entry.path()));
        } else {
            files.push(entry.path());
        }
    }
    files
}

async fn smtp(planner: &Planner) -> SmtpMock {
    let mock = SmtpMock::start(Config {
        username: String::new(),
        ..Config::default()
    })
    .await
    .unwrap();
    AccountStore::new(planner.home.path())
        .save(
            &Account {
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
            },
            None,
            &MemorySecretStore::new(),
        )
        .unwrap();
    planner.secrets.set("mail/fixture", "unused");
    mock
}

fn assert_ended_by_the_limit(planner: &Planner, crawl: &Path, run: &TaskRun) {
    assert_eq!(run.exit.code(), 130, "{}", run.summary);
    assert_released(crawl, "Paused");
    let record = run.record.as_ref().unwrap();
    assert_eq!(record.result, RunResult::Aborted, "{record:?}");
    assert_eq!(record.exit_code, Some(130));
    assert!(
        record
            .message
            .as_deref()
            .unwrap_or_default()
            .contains("Pause-Höchstdauer erreicht"),
        "{record:?}"
    );
    assert!(record.exports.is_empty());
    assert!(exported(&planner.out()).is_empty(), "keine Exporte");
    assert_eq!(planner.record(&record.run_id).result, RunResult::Aborted);
}

/// Historie in der Pause `Paused`, danach `Completed`; Exporte und Abschlussmail genau einmal, mit dem vollständigen Stand.
// spec: OUT-286
// spec: OUT-169
// spec: OUT-281
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scheduled_run_is_paused_in_the_history_and_exports_and_mails_exactly_once() {
    let site = start_site(SLOW).await;
    let planner = Planner::new();
    let mock = smtp(&planner).await;
    let mut t = task(&planner, &site);
    t.notify = Notify {
        on_success: true,
        on_failure: true,
        account: Some("fixture".into()),
        to: vec!["recipient@site.test".into()],
    };
    planner.save(&t);
    let run = planner.start("run-1");
    let crawl = planner.await_crawl(&site, 3);
    assert_eq!(planner.record("run-1").result, RunResult::Running);

    for _ in 0..2 {
        planner.pause_task(&crawl, "run-1");
        let paused = planner.record("run-1");
        assert_eq!(paused.result.label(), "Paused");
        assert!(paused.ended_at.is_none() && paused.exit_code.is_none());
        assert_eq!(paused.crawl_id.as_deref(), Some(id_of(&crawl).as_str()));
        // Die Historie eines wartenden Laufs veraltet nicht: Minuten später ist er kein abgestürzter Lauf.
        planner.clock.jump(5 * MINUTE);
        planner.assert_still_waiting(&crawl, Some(&run));
        assert!(mock.messages().is_empty(), "keine Mail in der Pause");
        assert!(exported(&planner.out()).is_empty());
        let requests = page_requests(&site).len();
        planner.resume(&crawl);
        wait_until("Historie zeigt wieder Running", || {
            planner.record("run-1").result == RunResult::Running
        });
        wait_until("der Crawl geht weiter", || {
            page_requests(&site).len() >= requests + 2
        });
    }

    let run = join(run);
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    let record = planner.record("run-1");
    assert!(common::is_completed(&record), "{record:?}");
    assert_eq!(planner.history().list(Some(TASK), 0, 10).len(), 1);
    assert_released(&crawl, "Completed");
    assert_nothing_twice(&site);

    let files = exported(&planner.out());
    assert_eq!(files.len(), 1, "genau ein Export: {files:?}");
    assert_eq!(record.exports.len(), 1);
    let addresses = column(&read_csv(&files[0]), "Address");
    for (path, _, _) in crawled_set(&crawl) {
        assert_eq!(
            addresses.iter().filter(|a| path_of(a) == path).count(),
            1,
            "{path}"
        );
    }
    let messages = mock.messages();
    assert_eq!(messages.len(), 1, "genau eine Abschlussmail");
    assert!(!messages[0].data.contains("[FAILED]"));
}

/// „Überspringen, wenn noch aktiv“: Ein pausierter Lauf ist aktiv, auch lange nach der Frist für abgestürzte Läufe.
// spec: OUT-286
// spec: OUT-167
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_run_keeps_the_next_run_of_the_same_task_from_starting() {
    let site = start_site(SLOW).await;
    let planner = Planner::new();
    let mut t = task(&planner, &site);
    t.execution.overlap = Overlap::Skip;
    planner.save(&t);
    let first = planner.start("run-1");
    let crawl = planner.await_crawl(&site, 3);
    planner.pause_task(&crawl, "run-1");
    planner.clock.jump(3 * HOUR);
    planner.assert_still_waiting(&crawl, Some(&first));
    wait_until("Herzschlag der Historie nach dem Sprung", || {
        let record = planner.record("run-1");
        record.result == RunResult::Paused && record.is_alive(planner.clock.now())
    });

    let requests = site.total_requests();
    let second = join(planner.start("run-2"));
    assert_eq!(second.exit.code(), 0, "{}", second.summary);
    let skipped = planner.record("run-2");
    assert_eq!(skipped.result, RunResult::Skipped);
    assert_eq!(
        skipped.message.as_deref(),
        Some("Skipped: previous run still active")
    );
    assert_eq!(site.total_requests(), requests);
    assert_eq!(planner.crawls().len(), 1);
    assert_eq!(planner.record("run-1").result, RunResult::Paused);

    planner.resume(&crawl);
    let first = join(first);
    assert_eq!(first.exit.code(), 0, "{}", first.summary);
    assert!(common::is_completed(&planner.record("run-1")));
}

/// „Abbrechen“ (OUT-171) wirkt auch in der Pause: `Aborted`, keine Exporte, gewöhnlicher pausierter Crawl.
// spec: OUT-286
// spec: OUT-171
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_a_paused_run_aborts_it_without_exports() {
    let site = start_site(SLOW).await;
    let planner = Planner::new();
    planner.save(&task(&planner, &site));
    let run = planner.start("run-1");
    let crawl = planner.await_crawl(&site, 3);
    planner.pause(&crawl);
    let requests = page_requests(&site).len();
    planner.history().request_cancel(TASK, "run-1").unwrap();
    let run = join(run);
    assert_eq!(run.exit.code(), 130, "{}", run.summary);
    let record = planner.record("run-1");
    assert_eq!(record.result, RunResult::Aborted);
    assert!(
        !record
            .message
            .as_deref()
            .unwrap_or_default()
            .contains("Höchstdauer"),
        "Abbruch ist nicht die Höchstdauer: {record:?}"
    );
    assert!(exported(&planner.out()).is_empty());
    assert_eq!(page_requests(&site).len(), requests);
    assert_released(&crawl, "Paused");
}

/// Standard 24 h.
// spec: OUT-286
// spec: OUT-161
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_setting_a_paused_task_ends_after_twenty_four_hours() {
    let site = start_site(SLOW).await;
    let planner = Planner::new();
    planner.save(&task(&planner, &site));
    let run = planner.start("run-1");
    let crawl = planner.await_crawl(&site, 3);
    planner.pause_task(&crawl, "run-1");
    planner.exceed_the_pause_limit(&crawl, &run, 24 * HOUR, true);
    let run = join(run);
    assert_ended_by_the_limit(&planner, &crawl, &run);
}

/// Option je Aufgabe; die Zeit vor der Pause zählt nicht mit.
// spec: OUT-286
// spec: OUT-161
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_limit_of_the_task_counts_from_the_pause_on() {
    let site = start_site(SLOW).await;
    let planner = Planner::new();
    let mut t = task(&planner, &site);
    t.execution.max_pause_h = Some(1);
    planner.save(&t);
    let run = planner.start("run-1");
    let crawl = planner.await_crawl(&site, 3);
    planner.clock.jump(2 * HOUR);
    planner.pause_task(&crawl, "run-1");
    planner.exceed_the_pause_limit(&crawl, &run, HOUR, true);
    let run = join(run);
    assert_ended_by_the_limit(&planner, &crawl, &run);
}

/// 0 = unbegrenzt.
// spec: OUT-286
// spec: OUT-161
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_limit_of_zero_waits_for_weeks_and_still_completes() {
    let site = start_site(SLOW).await;
    let planner = Planner::new();
    let mut t = task(&planner, &site);
    t.execution.max_pause_h = Some(0);
    planner.save(&t);
    let run = planner.start("run-1");
    let crawl = planner.await_crawl(&site, 3);
    planner.pause_task(&crawl, "run-1");
    planner.clock.jump(24 * 30 * HOUR);
    planner.assert_still_waiting(&crawl, Some(&run));
    planner.resume(&crawl);
    let run = join(run);
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    assert_eq!(exported(&planner.out()).len(), 1);
    assert_released(&crawl, "Completed");
}

/// `--max-pause-h` eines Laufs der Kommandozeile, auch wenn vorher schon einmal fortgesetzt wurde.
// spec: OUT-286
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_command_line_limit_ends_the_process_with_130_and_no_exports() {
    let site = start_site(SLOW).await;
    let planner = Planner::new();
    let out = planner.out();
    let url = site.url("/");
    let args = os_cli::args::Cli::try_parse_from([
        "openspider",
        "--crawl",
        &url,
        "--set",
        "speed.threads=1",
        "--max-pause-h",
        "2",
        "--export-tabs",
        "Internal:All",
        "--output-folder",
        &out.to_string_lossy(),
    ])
    .unwrap()
    .run;
    let paths = os_store::paths::app_paths_with_home(Some(planner.home.path().as_os_str()));
    let clock = planner.clock.clone();
    let run = std::thread::spawn(move || {
        let rep = Reporter::new(false);
        let plan = os_cli::plan::build(&args, paths, &rep).unwrap();
        runtime().block_on(os_cli::exec::execute_with_clock(
            plan,
            rep,
            Signals::manual(CancelToken::new()),
            clock,
        ))
    });
    let crawl = planner.await_crawl(&site, 3);
    planner.pause(&crawl);
    planner.clock.jump(HOUR);
    planner.assert_still_waiting(&crawl, None);
    let requests = page_requests(&site).len();
    planner.resume(&crawl);
    wait_until("der Crawl geht weiter", || {
        page_requests(&site).len() >= requests + 2
    });
    planner.pause(&crawl);
    // Ob die erste Pause mitzählt, lässt die Spec offen; geprüft wird nur das Ende.
    planner.exceed_the_pause_limit(&crawl, &run, 2 * HOUR, false);
    let outcome = join(run);
    assert_eq!(outcome.exit.code(), 130, "{}", outcome.summary);
    assert_released(&crawl, "Paused");
    assert!(exported(&out).is_empty());
}

/// Klarstellung 29.12.2026: Zeit in der Pause zählt nicht zur „Max. Laufzeit (h)“ (OUT-171). Die Laufzeitgrenze ist hier auf
/// 15 s verkürzt; die Pause dauert länger, auf der verstellbaren Uhr zusätzlich drei Stunden.
// spec: OUT-286
// spec: OUT-171
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn time_spent_paused_does_not_count_towards_the_maximum_run_time() {
    let site = start_site("synthetic:n=20,links=4,seed=7,delay_ms=150").await;
    let mut planner = Planner::new();
    planner.timeout_scale = 0.25;
    let mut t = task(&planner, &site);
    t.execution.timeout_min = Some(1);
    planner.save(&t);
    let run = planner.start("run-1");
    let crawl = planner.await_crawl(&site, 3);
    planner.pause_task(&crawl, "run-1");
    planner.clock.jump(3 * HOUR);
    std::thread::sleep(Duration::from_secs(16));
    planner.assert_still_waiting(&crawl, Some(&run));
    planner.resume(&crawl);
    let run = join(run);
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    let record = planner.record("run-1");
    assert!(
        common::is_completed(&record),
        "Pausenzeit zählt nicht als Laufzeit: {record:?}"
    );
    assert_released(&crawl, "Completed");
    assert_eq!(value(&crawl, "end_reason"), "queue_empty");
}
