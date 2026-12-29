//! Unabhängige Abnahme CRAWL-149 für die Kommandozeile: Zeilen auf stderr, `--progress json` mit `paused_hosts` und Phase `paused`,
//! Aufgeben im unbeaufsichtigten Lauf, „Pausieren“ und „Fortsetzen“ aus einem anderen Prozess (OUT-286). Erwartungen nur aus der Spec.
//!
//! Minuten und Stunden vergehen auf einer verstellbaren Uhr; die Wanduhr dient nur als Wartepunkt. Fortschrittszeilen schreibt die
//! Kommandozeile auf das stderr des Prozesses, deshalb startet sich das Testprogramm dafür selbst als Kindprozess.
// acceptance: independent

mod acceptance_fernpause_support;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use acceptance_fernpause_support::*;
use clap::Parser;
use os_cli::exec::Outcome;
use os_cli::reporter::Reporter;
use os_cli::signals::Signals;
use os_model::{CancelToken, Clock, SystemClock, Timestamp};
use os_testsite::{SiteOptions, TestSite};
use serde_json::Value;

const CHILD: &str = "OPENSPIDER_ACCEPTANCE_HOSTPAUSE";
const SITE: &str = "synthetic:n=40,links=4,seed=7,delay_ms=100";
const NO_ANSWER: &str = os_engine::host_pause::PAUSE_REASON;

/// Systemuhr, die der Test vorstellen kann.
#[derive(Default)]
struct JumpClock(Mutex<Duration>);

impl JumpClock {
    fn jump(&self, seconds: u64) {
        *self.0.lock().unwrap() += Duration::from_secs(seconds);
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

/// Startet den Crawl wie die Kommandozeile, in einem eigenen Thread mit eigener Laufzeit.
fn crawl(home: &Path, url: &str, json: bool, clock: Arc<JumpClock>) -> JoinHandle<Outcome> {
    let mut settings = os_model::settings::AppSettings::default();
    settings.ai_app.preview_enabled = false;
    settings.network.proxy.mode = os_model::ProxyMode::None;
    settings.save(home).unwrap();
    let mut args = vec!["openspider", "--crawl", url, "--set", "speed.threads=2"];
    if json {
        args.extend(["--progress", "json"]);
    }
    let args = os_cli::args::Cli::try_parse_from(args).unwrap().run;
    let paths = os_store::paths::app_paths_with_home(Some(home.as_os_str()));
    std::thread::spawn(move || {
        let rep = Reporter::new(json);
        let plan = os_cli::plan::build(&args, paths, &rep).unwrap();
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
            .block_on(os_cli::exec::execute_with_clock(
                plan,
                rep,
                Signals::manual(CancelToken::new()),
                clock,
            ))
    })
}

fn crawl_file(home: &Path) -> Option<PathBuf> {
    std::fs::read_dir(home.join("crawls"))
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "ospider"))
}

fn is(path: &Path, key: &str, value: &str) -> bool {
    try_meta(path).is_some_and(|m| m.get(key).map(String::as_str) == Some(value))
}

/// Wartet, bis der Crawl läuft, schaltet die Site ab und stellt die Uhr vor, bis der ganze Crawl auf den Host wartet.
fn cut_off(home: &Path, site: TestSite, clock: &JumpClock) -> PathBuf {
    wait_until("der Crawl läuft", || page_requests(&site).len() >= 8);
    let path = crawl_file(home).expect("Crawl-Datei");
    drop(site);
    wait_until("Pausiert – keine Antwort", || {
        clock.jump(1);
        is(&path, "pause_reason", NO_ANSWER) && is(&path, "state", "Paused")
    });
    path
}

fn unanswered(path: &Path) -> usize {
    crawled_set(path).iter().filter(|(_, s, _)| *s == 0).count()
}

/// Kindprozess: ein Lauf mit `--progress json`, dessen Host ausfällt. Er wartet in der Pause, bis der Elternprozess sie gesehen hat,
/// und lässt dann die Höchstdauer ablaufen. Ohne Umgebungsvariable ohne Wirkung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn child_runs_a_crawl_whose_host_falls_silent() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let site = start_site(SITE).await;
    let clock = Arc::new(JumpClock::default());
    let run = crawl(home.path(), &site.url("/"), true, Arc::clone(&clock));
    let path = cut_off(home.path(), site, &clock);
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    wait_until("aufgegeben und beendet", || {
        clock.jump(30);
        run.is_finished()
    });
    assert_eq!(run.join().unwrap().exit.code(), 0);
    assert!(is(&path, "state", "Completed"));
}

// spec: CRAWL-149
// spec: OUT-205
// acceptance: independent
// Kriterium 8 und CLI-Ausgabe; der unbeaufsichtigte Lauf gibt den Host nach der Höchstdauer auf und endet regulär.
#[test]
fn json_progress_reports_the_pause_and_every_event_has_a_line() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_runs_a_crawl_whose_host_falls_silent",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut go = child.stdin.take();
    let mut before = Vec::new();
    let mut after = Vec::new();
    // Endet der Kindprozess, endet auch die Ausgabe; er bricht selbst nach der Wartefrist ab.
    for line in BufReader::new(child.stderr.take().unwrap()).lines() {
        let line = line.unwrap();
        let json = serde_json::from_str::<Value>(&line).ok();
        let paused = json.is_some_and(|j| j["phase"] == "paused" && j["paused_hosts"] == 1);
        if go.is_some() {
            before.push(line);
            if paused {
                writeln!(go.take().unwrap(), "weiter").unwrap();
            }
        } else {
            after.push(line);
        }
    }
    let status = child.wait().unwrap();
    let all = [before.clone(), after.clone()].concat().join("\n");
    assert!(status.success(), "{all}");
    assert!(go.is_none(), "keine Zeile mit Phase `paused`:\n{all}");

    let progress: Vec<Value> = before
        .iter()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    assert!(
        progress
            .iter()
            .any(|j| j["phase"] == "crawl" && j["paused_hosts"] == 0),
        "`paused_hosts` steht auch ohne Pause da:\n{all}"
    );
    let mentions = |lines: &[String]| {
        lines
            .iter()
            .filter(|l| !l.starts_with('{') && l.contains("127.0.0.1"))
            .count()
    };
    assert!(mentions(&before) >= 1, "Zeile zu host_paused fehlt:\n{all}");
    assert!(
        mentions(&after) >= 1,
        "Zeile zu host_abandoned fehlt:\n{all}"
    );
    let last_crawl = after
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .next_back()
        .unwrap();
    assert_eq!(last_crawl["phase"], "done", "{all}");
}

// spec: CRAWL-149
// spec: OUT-286
// acceptance: independent
// Klarstellung „Crawl-Pause von außen“: „Pausieren“ wird angenommen und beendet Prüfabrufe und Höchstdauer; „Fortsetzen“ crawlt zu Ende.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_that_waits_for_its_host_can_be_paused_from_outside() {
    let site = start_site(SITE).await;
    let port = site.addr().port();
    let url = site.url("/");
    let home = tempfile::tempdir().unwrap();
    let clock = Arc::new(JumpClock::default());
    let run = crawl(home.path(), &url, false, Arc::clone(&clock));
    let path = cut_off(home.path(), site, &clock);

    let id = ask_at(&path, "pause", &*clock);
    await_ack(&path, &id, "Paused");
    wait_until("gewöhnliche Pause", || {
        !is(&path, "pause_reason", NO_ANSWER)
    });
    assert_ne!(value(&path, "owner_pid"), "", "der Prozess wartet weiter");

    // Der Host ist wieder da. Weder ein Prüfabruf noch die Höchstdauer von 30 min greifen.
    let options = SiteOptions {
        port,
        log_requests: true,
    };
    let site = TestSite::start_spec(SITE, options).await.unwrap();
    let beat = value(&path, "heartbeat_at");
    clock.jump(3 * 3_600);
    wait_until("Heartbeat nach dem Sprung", || {
        value(&path, "heartbeat_at") > beat
    });
    assert_eq!(page_requests(&site), Vec::<String>::new());
    assert!(!run.is_finished());
    assert_eq!(unanswered(&path), 0);

    let id = ask_at(&path, "resume", &*clock);
    await_ack_of(&path, &id);
    wait_until("Ende des Laufs", || run.is_finished());
    assert_eq!(run.join().unwrap().exit.code(), 0);
    assert!(is(&path, "state", "Completed"));
    assert_eq!(unanswered(&path), 0, "nichts geht verloren");
}

// spec: CRAWL-149
// spec: OUT-286
// acceptance: independent
// Klarstellung in OUT-286: Wartet ein Crawl nur auf Hosts, hebt „Fortsetzen“ aus einem anderen Prozess alle Host-Pausen auf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_that_waits_for_its_host_can_be_resumed_from_outside() {
    let site = start_site(SITE).await;
    let options = SiteOptions {
        port: site.addr().port(),
        log_requests: true,
    };
    let url = site.url("/");
    let home = tempfile::tempdir().unwrap();
    let clock = Arc::new(JumpClock::default());
    let run = crawl(home.path(), &url, false, Arc::clone(&clock));
    let path = cut_off(home.path(), site, &clock);
    let _site = TestSite::start_spec(SITE, options).await.unwrap();
    let id = ask_at(&path, "resume", &*clock);
    await_ack_of(&path, &id);
    // Die Uhr läuft nur noch in Echtzeit: Der nächste Prüfabruf wäre erst in einer halben Minute fällig.
    wait_until("Ende des Laufs", || run.is_finished());
    assert_eq!(run.join().unwrap().exit.code(), 0);
    assert_eq!(unanswered(&path), 0);
}

/// Die Anforderung ist quittiert; der Zustand danach hängt davon ab, wie schnell der Crawl fertig wird.
fn await_ack_of(path: &Path, id: &str) {
    wait_until("Quittung", || is(path, "control_ack", id));
}
