//! Absturz mitten im Crawl (CRAWL-125, CRAWL-128, PERF-005-Vorlage): Ein Kindprozess (`examples/crawl_child.rs`)
//! crawlt eine synthetische Site und wird hart beendet (SIGKILL bzw. `TerminateProcess`). Danach ist die Datei
//! konsistent und „Unterbrochen“, und das Fortsetzen ergibt dieselbe URL-Menge mit denselben Statuscodes wie ein
//! ununterbrochener Crawl.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use os_engine::writer_thread::{BATCH_PAGES_BACKLOG, CHANNEL_CAPACITY};
use os_model::time::ManualClock;
use os_model::Clock;
use os_model::{CrawlState, EndReason};
use os_testsite::{SiteOptions, SyntheticConfig, TestSite};
use support::*;

const THREADS: u32 = 4;

/// B3-FLAKES: Wartefrist bis zum Fortschrittspunkt des Kindes (vorher 60 s). Auf einem ausgelasteten
/// macOS-arm64-Runner erreichte das Kind 700 URLs nicht in 60 s (Testdauer 105 s, Lauf 41965062474); nominal
/// braucht es etwa 2 s. Nur die Wartezeit wächst; Abbruchpunkt, Konsistenz- und Fortsetzungsprüfungen bleiben.
const CHILD_DEADLINE: Duration = Duration::from_secs(180);

/// Beide Tests starten je einen Kind-Crawl samt Testsite; nacheinander statt gleichzeitig, damit sie sich auf
/// kleinen Runnern nicht gegenseitig ausbremsen (B3-FLAKES).
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Die synthetische Site: 1 500 Seiten, 10 Links je Seite, einige Weiterleitungen und Fehler, jede Antwort
/// 10 ms langsam (damit der Abbruch mitten im Crawl liegt).
fn synthetic() -> SyntheticConfig {
    SyntheticConfig {
        pages: 1_500,
        links_per_page: 10,
        seed: 42,
        status_301_share: 0.02,
        status_404_share: 0.02,
        status_5xx_share: 0.01,
        delay_ms: 10,
        slow_share: 1.0,
        ..SyntheticConfig::default()
    }
}

async fn site() -> TestSite {
    TestSite::start_synthetic(
        synthetic(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap()
}

/// Pfad des Beispielprogramms `crawl_child`; fehlt es (z. B. bei `cargo test --test lifecycle_crash`), wird es
/// gebaut.
fn child_binary() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile_dir = exe.parent().unwrap().parent().unwrap();
    let path = profile_dir
        .join("examples")
        .join(format!("crawl_child{}", std::env::consts::EXE_SUFFIX));
    if !path.exists() {
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "--example",
                "crawl_child",
                "-p",
                "os-engine",
                "--locked",
            ])
            .status()
            .expect("cargo startet");
        assert!(status.success(), "crawl_child lässt sich nicht bauen");
    }
    assert!(path.exists(), "{} fehlt", path.display());
    path
}

/// Zeilen der Standardausgabe des Kindes, aus einem eigenen Thread gelesen.
fn lines_of(child: &mut std::process::Child) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

/// Wiederholte Abrufe nach K-49 (`docs/plan/M1.md`, Entscheidung vom 14.10.2026): Je Abbruch dürfen genau die URLs
/// erneut abgerufen werden, die beim Abbruch in Bearbeitung oder abgerufen, aber noch nicht dauerhaft gespeichert
/// waren. Obergrenze je Abbruch: Abrufe in Bearbeitung (Threads) plus voller Kanal zum Writer-Thread plus größter
/// Batch der Writer-Stufe, aus den Konstanten des Produkts (`writer_thread.rs`, wie `REPEAT_BUFFER_ALLOWANCE` im
/// Lasttest). Die frühere Planzahl Threads + 200 ist mit K-49 entfallen.
fn repeat_bound() -> u64 {
    u64::from(THREADS) + (CHANNEL_CAPACITY + BATCH_PAGES_BACKLOG) as u64
}

/// Pfade (Schlüssel von `TestSite::request_counts`) der beim Abbruch dauerhaft gespeicherten URLs.
fn stored_paths(path: &Path) -> BTreeSet<String> {
    let prefix = start_url();
    let prefix = prefix.trim_end_matches('/');
    statuses(path)
        .into_keys()
        .map(|u| match u.strip_prefix(prefix) {
            Some(rest) => rest.split_once('?').map_or(rest, |(p, _)| p).to_string(),
            None => u,
        })
        .collect()
}

/// Kennzahlen der wiederholten Abrufe eines Abbruchs.
struct Repeats {
    /// Summe der Abrufe über eins hinaus.
    repeated: u64,
    /// Vor dem Fortsetzen angefragte, beim Abbruch nicht gespeicherte URLs (die Lücke).
    gap: usize,
}

/// Prüft (a)–(d) nach CRAWL-125/PERF-005 und K-49. `before`: Abrufzähler der Site nach dem harten Ende des
/// Kindes, vor dem Fortsetzen; `stored`: beim Abbruch gespeicherte URLs; `after`: Abrufzähler nach dem Fortsetzen.
fn check_repeats(
    before: &BTreeMap<String, u64>,
    stored: &BTreeSet<String>,
    after: &BTreeMap<String, u64>,
) -> Repeats {
    // (a) CRAWL-125: „Fortsetzen … crawlt keine bereits gespeicherte URL erneut“
    let refetched_stored: Vec<(&String, u64)> = stored
        .iter()
        .map(|p| (p, after.get(p).copied().unwrap_or(0)))
        .filter(|(_, n)| *n != 1)
        .collect();
    assert!(
        refetched_stored.is_empty(),
        "beim Abbruch gespeicherte URLs nicht genau einmal abgerufen: {refetched_stored:?}"
    );
    // (b) mehrfach abgerufen nur, was vor dem Abbruch angefragt, aber nicht gespeichert war
    let unstored: BTreeSet<&String> = before.keys().filter(|p| !stored.contains(*p)).collect();
    let foreign: Vec<&String> = after
        .iter()
        .filter(|(p, n)| **n > 1 && !unstored.contains(p))
        .map(|(p, _)| p)
        .collect();
    assert!(
        foreign.is_empty(),
        "mehrfach abgerufen, ohne beim Abbruch angefragt und ungespeichert zu sein: {foreign:?}"
    );
    // (c) jede URL höchstens zweimal (ein Abbruch)
    let over: Vec<(&String, &u64)> = after.iter().filter(|(_, n)| **n > 2).collect();
    assert!(over.is_empty(), "mehr als zweimal abgerufen: {over:?}");
    // (d) Zahl der Wiederholungen innerhalb der Grenze nach K-49
    let repeated: u64 = after.values().map(|c| c.saturating_sub(1)).sum();
    let bound = repeat_bound();
    eprintln!(
        "lifecycle_crash: {} Abrufe, davon {repeated} wiederholt; Lücke beim Abbruch {} \
         (angefragt {}, gespeichert {}); Grenze K-49 {bound}",
        after.values().sum::<u64>(),
        unstored.len(),
        before.len(),
        stored.len()
    );
    assert!(
        repeated <= bound,
        "{repeated} wiederholte Abrufe (Grenze K-49: {bound})"
    );
    Repeats {
        repeated,
        gap: unstored.len(),
    }
}

fn crawled_of(line: &str) -> Option<u64> {
    line.strip_prefix("PROGRESS crawled=")?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

// spec: CRAWL-125, CRAWL-128
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_killed_crawl_is_incomplete_and_consistent_and_resumes_to_the_reference_result() {
    kill_and_resume(None).await;
}

// Langsame Platte: Jeder Commit dauert 1,5 s länger. Vorher lag eine Seite bis zu zwei Commits plus Sammelzeit (3,5 s)
// ungeschrieben im Speicher, während der Crawl weiterlief (Nachtlauf 51751264086, macOS Intel: 479 von 482 URLs).
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_slow_commits_everything_crawled_two_seconds_before_the_kill_is_stored() {
    kill_and_resume(Some(1_500)).await;
}

/// Bricht einen Kind-Crawl nach 700 URLs hart ab, prüft die Datei und setzt ihn fort; `slow_sink_ms` verlängert jeden
/// Commit des Kindes.
async fn kill_and_resume(slow_sink_ms: Option<u64>) {
    let _serial = SERIAL.lock().await;
    // Referenz: ununterbrochen, im eigenen Prozess
    let ref_site = site().await;
    let ref_work = tempfile::tempdir().unwrap();
    let ref_path = crawl_file_in(&ref_work, "ref.ospider");
    let ref_summary =
        run_to_end(start(config_for(&ref_site, THREADS), &ref_path, deps()).await).await;
    assert_eq!(ref_summary.end_reason, Some(EndReason::QueueEmpty));
    assert!(ref_summary.crawled >= 1_000, "{}", ref_summary.crawled);

    // Kindprozess crawlt dieselbe Site (andere Instanz, anderer Port, gleicher Host `site.test`)
    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut child = Command::new(child_binary())
        .arg("--file")
        .arg(&path)
        .args(["--start", &start_url()])
        .args(["--resolve", &format!("*.test={}", site.addr())])
        .args(["--threads", &THREADS.to_string()])
        .args(slow_sink_ms.map_or(Vec::new(), |ms| {
            vec!["--slow-sink-ms".to_string(), ms.to_string()]
        }))
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("crawl_child startet");
    let lines = lines_of(&mut child);

    // lesen, bis genug gecrawlt ist, und den Fortschritt mit Zeitstempeln festhalten
    let mut progress: Vec<(Instant, u64)> = Vec::new();
    let deadline = Instant::now() + CHILD_DEADLINE;
    loop {
        let line = lines
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|e| {
                panic!(
                    "das Kind meldet Fortschritt: {e}, zuletzt {:?}",
                    progress.last().map(|p| p.1)
                )
            });
        // Endet der Kind-Crawl vor dem Abbruchpunkt (z. B. automatische Pause), sofort mit Ursache scheitern statt
        // bis zur Frist zu warten.
        assert!(
            !line.starts_with("DONE "),
            "Kind-Crawl endete vor 700 URLs: {line}"
        );
        if let Some(n) = crawled_of(&line) {
            progress.push((Instant::now(), n));
            if n >= 700 {
                break;
            }
        }
    }
    let killed_at = Instant::now();
    child.kill().expect("hart beenden");
    let status = child.wait().unwrap();
    assert!(
        !status.success(),
        "ein harter Abbruch endet nicht mit Exit 0: {status:?}"
    );

    // Datei: konsistent, Zustand „Unterbrochen“ (der Heartbeat bleibt aus), nichts doppelt
    let file = open_ro(&path);
    assert!(file.integrity_check().unwrap(), "PRAGMA integrity_check");
    assert_eq!(
        file.meta().unwrap().state,
        CrawlState::Running,
        "kein geordnetes Ende"
    );
    let heartbeat = file.meta().unwrap().heartbeat_at.expect("Heartbeat");
    let later = ManualClock::new(heartbeat);
    later.advance(Duration::from_secs(60));
    assert_eq!(
        file.effective_state(&later).unwrap(),
        CrawlState::Incomplete
    );
    assert_eq!(
        scalar(&file, "SELECT COUNT(*) - COUNT(DISTINCT url) FROM urls"),
        0,
        "keine URL doppelt in urls"
    );
    // alle bis 2 s vor dem Abbruch gecrawlten URLs sind in der Datei
    let in_file = scalar(
        &file,
        "SELECT COUNT(*) FROM urls WHERE state = 'done' AND discovered_via != 'robots_txt'",
    ) as u64;
    if let Some((_, reported)) = progress
        .iter()
        .rev()
        .find(|(t, _)| killed_at.duration_since(*t) >= Duration::from_secs(2))
    {
        assert!(
            in_file >= *reported,
            "{in_file} in der Datei, {reported} vor 2 s gemeldet"
        );
    }
    assert!(in_file >= 100, "{in_file}");
    assert_eq!(
        scalar(
            &file,
            "SELECT COUNT(*) FROM urls WHERE state = 'queued' AND id NOT IN (SELECT url_id FROM queue)"
        ),
        0,
        "Warteschlange und Zustand stimmen überein"
    );
    drop(file);
    // Stand beim Abbruch: gespeicherte URLs (die Datei ändert sich nach dem Ende des Kindes nicht mehr) und die bis
    // hier angefragten URLs. Die Zähler erst unmittelbar vor dem Fortsetzen lesen: Ein Request, den das Kind kurz
    // vor seinem Ende abgeschickt hat, zählt die Site erst beim Einlesen; bis hier hat sie ihn sicher gesehen.
    let stored = stored_paths(&path);
    let before = site.request_counts();

    // Fortsetzen
    let cfg = resume_config(&path, &site, |_| {});
    // Der Heartbeat stammt von der Systemuhr des Kindes: das Fortsetzen läuft „eine Minute später“.
    let resumed = run_to_end(resume(cfg, &path, deps_from(later.now())).await).await;
    assert_eq!(resumed.state, CrawlState::Completed);
    assert_eq!(resumed.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(
        statuses(&path),
        statuses(&ref_path),
        "URL-Menge und Status je URL wie im ununterbrochenen Crawl"
    );
    let file = open_ro(&path);
    assert!(file.integrity_check().unwrap());
    assert_eq!(
        scalar(&file, "SELECT COUNT(*) - COUNT(DISTINCT url) FROM urls"),
        0
    );
    assert_eq!(scalar(&file, "SELECT COUNT(*) FROM queue"), 0);

    // wiederholte Abrufe: genau prüfen statt der früheren Planzahl Threads + 200 (K-49, siehe `check_repeats`)
    check_repeats(&before, &stored, &site.request_counts());
}

/// Seiten, die beim Abbruch des Ursachentests mindestens gespeichert sind (damit (a) viele URLs prüft). Ab diesem
/// Stand schreibt die Prüfsenke des Kindes nichts mehr fest; die Worker rufen weiter ab.
const STORED_BEFORE_KILL: u64 = 100;
/// Abgerufen, aber nicht gespeichert, beim Abbruch mindestens (gemeldet `crawled` − gespeicherte Seiten): klar über
/// der früheren Planzahl Threads + 200.
const GAP_AT_KILL: u64 = 300;

// Ursache der früheren roten Läufe („wiederholte Abrufe über Threads + 200“): Was beim Abbruch abgerufen, aber
// noch nicht festgeschrieben ist, liegt im Kanal und im offenen Batch und darf nach K-49 bis zu Threads +
// `CHANNEL_CAPACITY` + `BATCH_PAGES_BACKLOG` groß sein. Eine Senke, die ab einem Stand nichts mehr in die Datei schreibt
// (erst verwirft, dann anhält, `crawl_child.rs`), macht diese Lücke gezielt größer als 200; (a)–(d) gelten trotzdem, das Fortsetzen ergibt den Referenzcrawl.
// spec: CRAWL-125, PERF-005
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_a_slow_store_the_gap_at_the_kill_exceeds_200_and_only_unstored_urls_are_fetched_again(
) {
    let _serial = SERIAL.lock().await;
    let t0 = Instant::now();
    let ref_site = site().await;
    let ref_work = tempfile::tempdir().unwrap();
    let ref_path = crawl_file_in(&ref_work, "ref.ospider");
    let ref_summary =
        run_to_end(start(config_for(&ref_site, THREADS), &ref_path, deps()).await).await;
    assert_eq!(ref_summary.end_reason, Some(EndReason::QueueEmpty));
    let t_ref = t0.elapsed();

    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "slow.ospider");
    let mut child = Command::new(child_binary())
        .arg("--file")
        .arg(&path)
        .args(["--start", &start_url()])
        .args(["--resolve", &format!("*.test={}", site.addr())])
        .args(["--threads", &THREADS.to_string()])
        .args(["--hold-sink-after", &STORED_BEFORE_KILL.to_string()])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("crawl_child startet");
    let lines = lines_of(&mut child);

    // Abbruch, sobald die Senke angehalten ist (kein weiterer Commit) und das Kind mindestens GAP_AT_KILL Seiten mehr
    // abgerufen als gespeichert hat. Hängt nicht von der Abrufgeschwindigkeit ab: Solange die Senke hält, kann der
    // Crawl nicht enden (vorher eine Senke mit 5 s Verzögerung je Batch; auf langsamen macOS-Runnern war das Kind am
    // 03.12., 08.12. und 24.12.2026 fertig, bevor die Lücke groß genug war).
    let deadline = Instant::now() + CHILD_DEADLINE;
    let mut last: Option<String> = None;
    let mut crawled = 0;
    let mut stored = 0;
    let stored_at_kill = loop {
        let line = lines
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|e| {
                panic!("das Kind meldet gespeicherte Batches: {e}, zuletzt {last:?}")
            });
        assert!(
            !line.starts_with("DONE "),
            "Kind-Crawl endete vor dem Abbruch: {line}"
        );
        if let Some(pages) = line
            .strip_prefix("STORED pages=")
            .and_then(|r| r.split_whitespace().next())
            .and_then(|n| n.parse::<u64>().ok())
        {
            stored = pages;
        }
        if let Some(n) = crawled_of(&line) {
            crawled = n;
        }
        if stored >= STORED_BEFORE_KILL && crawled >= stored + GAP_AT_KILL {
            break stored;
        }
        last = Some(line);
    };
    child.kill().expect("hart beenden");
    let status = child.wait().unwrap();
    assert!(!status.success(), "{status:?}");
    let t_child = t0.elapsed() - t_ref;

    let file = open_ro(&path);
    assert!(file.integrity_check().unwrap(), "PRAGMA integrity_check");
    assert_eq!(file.meta().unwrap().state, CrawlState::Running);
    let heartbeat = file.meta().unwrap().heartbeat_at.expect("Heartbeat");
    drop(file);
    let later = ManualClock::new(heartbeat);
    later.advance(Duration::from_secs(60));
    let stored = stored_paths(&path);
    let before = site.request_counts();
    assert!(
        stored.len() as u64 >= stored_at_kill,
        "{} URLs gespeichert, {stored_at_kill} Seiten gemeldet",
        stored.len()
    );

    let cfg = resume_config(&path, &site, |_| {});
    let resumed = run_to_end(resume(cfg, &path, deps_from(later.now())).await).await;
    assert_eq!(resumed.state, CrawlState::Completed);
    assert_eq!(resumed.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(
        statuses(&path),
        statuses(&ref_path),
        "URL-Menge und Status je URL wie im ununterbrochenen Crawl"
    );
    let file = open_ro(&path);
    assert!(file.integrity_check().unwrap());
    assert_eq!(
        scalar(&file, "SELECT COUNT(*) - COUNT(DISTINCT url) FROM urls"),
        0
    );
    assert_eq!(scalar(&file, "SELECT COUNT(*) FROM queue"), 0);

    let t_resume = t0.elapsed() - t_ref - t_child;
    eprintln!(
        "lifecycle_crash (angehaltene Senke): Abbruch bei {crawled} gemeldet, {stored_at_kill} Seiten gespeichert; \
         Referenz {t_ref:.1?}, Kind {t_child:.1?}, Fortsetzen {t_resume:.1?}"
    );
    let repeats = check_repeats(&before, &stored, &site.request_counts());
    // Der Test trifft die Ursache: Lücke und Wiederholungen liegen über der früheren Planzahl.
    assert!(
        repeats.gap > 200,
        "Lücke beim Abbruch {} ≤ 200",
        repeats.gap
    );
    assert!(
        repeats.repeated > u64::from(THREADS) + 200,
        "{} wiederholte Abrufe ≤ Threads + 200",
        repeats.repeated
    );
}

// spec: CRAWL-126
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_paused_crawl_killed_before_its_wal_merge_opens_paused_and_complete() {
    let _serial = SERIAL.lock().await;
    let site = site().await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "paused.ospider");
    let mut child = Command::new(child_binary())
        .arg("--file")
        .arg(&path)
        .args(["--start", &start_url()])
        .args(["--resolve", &format!("*.test={}", site.addr())])
        .args(["--threads", &THREADS.to_string()])
        .args(["--pause-after", "200"])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("crawl_child startet");
    let lines = lines_of(&mut child);
    let deadline = Instant::now() + CHILD_DEADLINE;
    let mut done = None;
    let mut last: Option<String> = None;
    let wal = loop {
        let line = lines
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|e| {
                panic!("das Kind meldet die quittierte Pause: {e}, zuletzt {last:?}")
            });
        last = Some(line.clone());
        if line.starts_with("DONE ") {
            done = Some(line.clone());
        }
        if let Some(bytes) = line.strip_prefix("HOLDING wal=") {
            break bytes.parse::<u64>().unwrap();
        }
    };
    assert!(
        done.as_deref().is_some_and(|l| l.contains("state=Paused")),
        "{done:?}"
    );
    assert!(wal > 0, "der Leser hält Frames im WAL fest");
    child.kill().expect("hart beenden");
    let _ = child.wait();

    let file = open_ro(&path);
    assert!(file.integrity_check().unwrap(), "PRAGMA integrity_check");
    assert_eq!(file.meta().unwrap().state, CrawlState::Paused);
    let queued = scalar(&file, "SELECT COUNT(*) FROM urls WHERE state = 'queued'");
    assert!(queued > 0, "die Warteschlange ist nicht leer");
    assert!(scalar(&file, "SELECT COUNT(*) FROM queue") >= queued);
    assert_eq!(
        scalar(
            &file,
            "SELECT COUNT(*) FROM urls WHERE state = 'queued' AND id NOT IN (SELECT url_id FROM queue)"
        ),
        0,
        "Warteschlange vollständig"
    );
}
