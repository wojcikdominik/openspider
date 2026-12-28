//! Unabhängige Abnahmetests OUT-286: Läufe der Kommandozeile und des MCP-Servers über STDIO von außen pausieren und
//! fortsetzen. Erwartungen nur aus der Spec (OUT-286 mit Klarstellung vom 29.12.2026, OUT-205, OUT-206, CRAWL-125, CRAWL-126,
//! AGENT-020). Geprüft wird von außen: echte Prozesse, Request-Log der Testsite, Exit-Codes, Ausgaben und Crawl-Metadaten.

mod acceptance_fernpause_support;
mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acceptance_fernpause_support::*;
use common::{column, file_names, read_csv, Env, Run};
use os_model::{Clock, SystemClock};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use serde_json::{json, Value};

const SLOW: &str = "synthetic:n=40,links=4,seed=7,delay_ms=250";
const FAST: &str = "synthetic:n=40,links=4,seed=7";

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

fn crawl_args(site: &TestSite, extra: &[&str]) -> Vec<String> {
    let mut args = strings(&[
        "--crawl",
        &site.url("/"),
        "--set",
        "speed.threads=1",
        "--set",
        "robots.retries=0",
    ]);
    args.extend(strings(extra));
    args
}

/// Kindprozess, der beim Verlassen des Tests nicht liegen bleibt.
struct Process(Option<Child>);

impl Process {
    fn spawn(env: &Env, args: &[String]) -> Process {
        let mut cmd = env.command();
        cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        Process(Some(cmd.spawn().expect("openspider startbar")))
    }

    fn pid(&self) -> String {
        self.0.as_ref().unwrap().id().to_string()
    }

    fn alive(&mut self) -> bool {
        self.0.as_mut().unwrap().try_wait().unwrap().is_none()
    }

    async fn finish(mut self) -> Run {
        let child = self.0.take().unwrap();
        tokio::task::spawn_blocking(move || Run::from_output(child.wait_with_output().unwrap()))
            .await
            .unwrap()
    }

    #[cfg(unix)]
    fn signal(&self, signal: i32) {
        let pid = i32::try_from(self.0.as_ref().unwrap().id()).unwrap();
        // SAFETY: `kill` mit der PID eines eigenen, noch nicht abgeholten Kindprozesses.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn only_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// Wartet, bis der Crawl des Prozesses läuft, `n` Seiten abgerufen hat und Steuerung anbietet.
fn await_crawl(env: &Env, site: &TestSite, n: usize) -> PathBuf {
    wait_until("Crawl läuft und meldet control = 1", || {
        page_requests(site).len() >= n
            && env.crawl_files().first().is_some_and(|f| {
                try_meta(f).is_some_and(|m| {
                    m.get("control").map(String::as_str) == Some("1")
                        && m.get("state").map(String::as_str) == Some("Running")
                })
            })
    });
    only_file(env)
}

fn listed(env: &Env, id: &str) -> Value {
    let run = env.run(&["--list-crawls", "--json"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let rows: Value = serde_json::from_str(&run.stdout).unwrap();
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(id))
        .unwrap_or_else(|| panic!("{id} fehlt: {rows}"))
        .clone()
}

async fn reference_of(site: &TestSite) -> UrlSet {
    let env = Env::new();
    let run = env.run_async(crawl_args(site, &[])).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    crawled_set(&only_file(&env))
}

/// Während `quiet` kommt keine neue Anfrage; der Prozess lebt.
fn assert_holds(process: &mut Process, site: &TestSite, quiet: Duration) {
    let before = page_requests(site).len();
    std::thread::sleep(quiet);
    assert_eq!(
        page_requests(site).len(),
        before,
        "in der Pause startete eine neue Anfrage"
    );
    assert!(
        process.alive(),
        "der Besitzerprozess hat sich in der Pause beendet"
    );
}

/// Hauptablauf: Pausieren, warten, Fortsetzen; Ergebnis wie ohne Unterbrechung. Mit Statuscodes 200, 301 und 404.
// spec: OUT-286
// spec: CRAWL-126
// spec: OUT-205
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_cli_crawl_keeps_its_process_and_ends_like_an_uninterrupted_one() {
    let reference = {
        let site = common::site("out-basic-site").await;
        reference_of(&site).await
    };
    assert!(
        reference.iter().any(|(_, status, _)| *status == 404)
            && reference.iter().any(|(_, status, _)| *status == 301),
        "Voraussetzung: mehrere Statuscodes, {reference:?}"
    );
    let (site, _dir) = slow_basic_site(600).await;
    let env = Env::new();
    let mut process = Process::spawn(
        &env,
        &crawl_args(
            &site,
            &[
                "--progress",
                "json",
                "--export-tabs",
                "Internal:All",
                "--output-folder",
                "out",
            ],
        ),
    );
    let crawl = await_crawl(&env, &site, 3);
    pause(&crawl);

    let m = meta(&crawl);
    assert_eq!(m["owner_pid"], process.pid(), "owner_pid bleibt gesetzt");
    assert_eq!(m["owner_kind"], "cli");
    assert_eq!(m["control"], "1", "wartende Besitzer bleiben erreichbar");
    assert!(m.get("ended_at").map_or("", String::as_str).is_empty());
    let queued: i64 = CrawlFile::open(&crawl, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row("SELECT COUNT(*) FROM queue", [], |r| r.get(0))
        .unwrap();
    assert!(queued > 0, "die Warteschlange ist dauerhaft gespeichert");
    let stored = crawled_set(&crawl);
    assert!(stored.len() < reference.len(), "Pause kam zu spät");
    assert_eq!(listed(&env, &id_of(&crawl))["status"], "Paused");
    await_two_heartbeats(&crawl);
    assert_holds(&mut process, &site, Duration::from_millis(1500));
    assert!(
        !env.out().join("internal_all.csv").exists(),
        "keine Exporte in der Pause"
    );

    resume(&crawl);
    let run = process.finish().await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(crawled_set(&crawl), reference);
    assert_eq!(
        duplicated(&site),
        std::collections::BTreeSet::new(),
        "keine URL doppelt"
    );
    assert_released(&crawl, "Completed");
    assert_eq!(only_file(&env), crawl, "gleiche Crawl-Datei");

    // Genau der angeforderte Export, mit dem vollständigen Ergebnis.
    assert_eq!(file_names(&env.out()), ["internal_all.csv"]);
    let exported: std::collections::BTreeSet<String> =
        column(&read_csv(&env.out().join("internal_all.csv")), "Address")
            .iter()
            .map(|a| path_of(a))
            .filter(|p| p != "/robots.txt")
            .collect();
    for (path, _, _) in &reference {
        assert!(exported.contains(path), "{path} fehlt im Export");
    }

    // OUT-205: Phase `paused` zwischen zwei Abschnitten `crawl`, danach die üblichen Phasen.
    assert!(run.stdout.is_empty(), "stdout bleibt Nutzdaten vorbehalten");
    let mut phases: Vec<String> = run
        .stderr
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v["phase"].as_str().map(str::to_owned))
        .collect();
    phases.dedup();
    let paused = phases
        .iter()
        .position(|p| p == "paused")
        .unwrap_or_else(|| panic!("Phase paused fehlt: {phases:?}"));
    assert!(phases[..paused].contains(&"crawl".to_owned()), "{phases:?}");
    assert!(
        phases[paused + 1..].contains(&"crawl".to_owned()),
        "nach dem Fortsetzen wieder crawl: {phases:?}"
    );
    assert!(
        phases[paused + 1..].contains(&"export".to_owned()),
        "{phases:?}"
    );
    assert_eq!(phases.last().unwrap(), "done", "{phases:?}");
}

/// Textausgabe: je eine Zeile auf stderr bei Pause und Fortsetzen; mehrere Pausen in einem Lauf.
// spec: OUT-286
// spec: OUT-205
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn several_pauses_in_one_run_are_reported_on_stderr_and_change_nothing_in_the_result() {
    let reference = {
        let site = start_site(FAST).await;
        reference_of(&site).await
    };
    let site = start_site(SLOW).await;
    let env = Env::new();
    let mut process = Process::spawn(&env, &crawl_args(&site, &[]));
    let mut crawl = PathBuf::new();
    for round in 1..=2 {
        crawl = await_crawl(&env, &site, page_requests(&site).len() + 3);
        pause(&crawl);
        assert!(process.alive(), "Runde {round}");
        assert_holds(&mut process, &site, Duration::from_millis(600));
        resume(&crawl);
    }
    let run = process.finish().await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(crawled_set(&crawl), reference);
    assert!(duplicated(&site).is_empty());
    let lines: Vec<String> = run.stderr.lines().map(str::to_lowercase).collect();
    let paused = lines
        .iter()
        .position(|l| l.contains("paus") || l.contains("angehalten"))
        .unwrap_or_else(|| panic!("keine Zeile zur Pause: {}", run.dump()));
    assert!(
        lines[paused + 1..].iter().any(|l| l.contains("fortgesetzt")
            || l.contains("setzt fort")
            || l.contains("fortsetzung")
            || l.contains("weiter")),
        "keine Zeile zum Fortsetzen: {}",
        run.dump()
    );
}

/// Ungültige Steuerdateien: abgelaufen → gelöscht und nie ausgeführt; kaputt, übergroß, unbekannte Anforderung, fremder
/// Crawl → keine Wirkung. Der Lauf nimmt danach weiter gültige Anforderungen an.
// spec: OUT-286
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_control_files_have_no_effect_and_do_not_block_later_requests() {
    // Kette mit reichlich Seiten: Der Crawl darf während der Prüfungen nicht enden.
    let site = start_site("synthetic:n=400,links=4,seed=7,delay_ms=250").await;
    let env = Env::new();
    let mut process = Process::spawn(&env, &crawl_args(&site, &[]));
    let crawl = await_crawl(&env, &site, 2);
    let goes_on = |what: &str, ack: &str| {
        let before = page_requests(&site).len();
        wait_until(&format!("{what}: der Crawl läuft weiter"), || {
            page_requests(&site).len() >= before + 8
        });
        let m = meta(&crawl);
        assert_eq!(m["state"], "Running", "{what}");
        assert_eq!(
            m.get("control_ack").map(String::as_str).unwrap_or_default(),
            ack,
            "{what}: darf nicht quittiert werden"
        );
    };

    // Abgelaufen: der Besitzer löscht die Datei und führt sie nicht aus.
    let old = Clock::now(&SystemClock).unix_millis() - 1_000;
    place(
        &crawl,
        &order(
            "pause",
            "abgelaufen",
            os_model::Timestamp::from_unix_millis(old),
        ),
    );
    wait_until("abgelaufene Steuerdatei gelöscht", || {
        !control_path(&crawl).exists()
    });
    goes_on("abgelaufen", "");

    let later = Clock::now(&SystemClock).plus(Duration::from_secs(3600));
    let mut oversized = order("pause", "uebergross", later);
    oversized.pop();
    oversized.extend_from_slice(b",\"fill\":\"");
    oversized.resize(8 * 1024 * 1024, b'x');
    oversized.extend_from_slice(b"\"}");
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("leer", Vec::new()),
        ("abgeschnitten", b"{\"request\":\"pause\",".to_vec()),
        ("kein UTF-8", vec![0xff, 0xfe, 0x00, 0x80]),
        ("anderer Typ", b"[\"pause\"]".to_vec()),
        ("unbekannte Anforderung", order("stop", "stopp", later)),
        (
            "ohne Ablaufzeit",
            br#"{"request":"pause","request_id":"ohne-ablauf"}"#.to_vec(),
        ),
        (
            "ohne Kennung",
            json!({"request": "pause", "valid_until": later.to_db()})
                .to_string()
                .into_bytes(),
        ),
        (
            "kaputte Ablaufzeit",
            br#"{"request":"pause","request_id":"zeit","valid_until":"morgen"}"#.to_vec(),
        ),
        ("übergroß", oversized),
    ];
    for (what, body) in cases {
        place(&crawl, &body);
        goes_on(what, "");
        assert!(process.alive(), "{what}");
    }

    // Steuerdatei eines anderen Crawls im selben Ordner: weder ausgeführt noch angefasst.
    let foreign = crawl.with_file_name("0199f000-0000-7000-8000-0000000c0286.control");
    let body = order("pause", "fremd", later);
    std::fs::write(&foreign, &body).unwrap();
    goes_on("fremder Crawl", "");
    assert_eq!(std::fs::read(&foreign).unwrap(), body);

    pause(&crawl);
    assert_holds(&mut process, &site, Duration::from_millis(600));
}

/// Doppelte und widersprüchliche Anforderungen kurz hintereinander: Es gilt die letzte, nichts wird doppelt abgerufen.
// spec: OUT-286
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn duplicate_and_contradicting_requests_end_in_the_last_requested_state() {
    let reference = {
        let site = start_site(FAST).await;
        reference_of(&site).await
    };
    let site = start_site(SLOW).await;
    let env = Env::new();
    let mut process = Process::spawn(
        &env,
        &crawl_args(
            &site,
            &["--export-tabs", "Internal:All", "--output-folder", "out"],
        ),
    );
    let crawl = await_crawl(&env, &site, 3);

    // Doppelt und mit einem Widerspruch dazwischen.
    ask(&crawl, "pause");
    ask(&crawl, "pause");
    ask(&crawl, "resume");
    let last = ask(&crawl, "pause");
    await_ack(&crawl, &last, "Paused");
    assert_holds(&mut process, &site, Duration::from_millis(1500));
    assert_eq!(value(&crawl, "state"), "Paused");

    // Noch einmal „pause“ auf dem wartenden Crawl ändert nichts.
    let again = ask(&crawl, "pause");
    await_ack(&crawl, &again, "Paused");
    assert_holds(&mut process, &site, Duration::from_millis(600));
    assert_eq!(value(&crawl, "owner_pid"), process.pid());

    ask(&crawl, "resume");
    ask(&crawl, "pause");
    ask(&crawl, "resume");
    let last = ask(&crawl, "resume");
    wait_until("letztes Fortsetzen quittiert", || {
        try_meta(&crawl).is_some_and(|m| m.get("control_ack") == Some(&last))
    });
    let run = process.finish().await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(crawled_set(&crawl), reference);
    assert!(duplicated(&site).is_empty(), "{:?}", duplicated(&site));
    assert_eq!(file_names(&env.out()), ["internal_all.csv"]);
    assert_released(&crawl, "Completed");
}

/// Ein wartender Crawl gehört weiter seinem Prozess: kein zweites Fortsetzen, kein Löschen, kein Verschieben; Umbenennen geht
/// (Klarstellung 29.12.2026, OUT-287) und übersteht das Ende des Laufs.
// spec: OUT-286
// spec: OUT-287
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_crawl_is_protected_from_other_processes_but_can_be_renamed() {
    // Langsamer als sonst: Die ersten Aufrufe müssen den Crawl noch laufend antreffen.
    let site = start_site("synthetic:n=40,links=4,seed=7,delay_ms=500").await;
    let env = Env::new();
    assert_eq!(env.run(&["--create-project", "Ziel"]).code, 0);
    let mut process = Process::spawn(&env, &crawl_args(&site, &[]));
    let crawl = await_crawl(&env, &site, 3);
    let id = id_of(&crawl);

    // Läuft: `running`.
    let refused = env.run(&["--delete-crawl", &id, "--yes", "--json"]);
    assert_eq!(refused.code, 2, "{}", refused.dump());
    let v: Value = serde_json::from_str(&refused.stdout).unwrap();
    assert_eq!(v["results"][0]["reason"], "running", "{v}");
    let renamed = env.run(&["--rename-crawl", &id, "Im Lauf"]);
    assert_eq!(renamed.code, 0, "{}", renamed.dump());
    assert_eq!(listed(&env, &id)["name"], "Im Lauf");

    pause(&crawl);
    for args in [
        vec!["--delete-crawl", id.as_str(), "--yes", "--json"],
        vec![
            "--move-crawl",
            id.as_str(),
            "--to-project",
            "Ziel",
            "--json",
        ],
    ] {
        let refused = env.run(&args);
        assert_eq!(refused.code, 2, "{args:?}: {}", refused.dump());
        let v: Value = serde_json::from_str(&refused.stdout).unwrap();
        assert_eq!(v["ok"], false, "{v}");
        assert_eq!(v["results"][0]["reason"], "owner_waiting", "{args:?}: {v}");
    }
    let before = page_requests(&site).len();
    let second = env.run(&["--load-crawl", &id, "--resume"]);
    assert_eq!(second.code, 1, "{}", second.dump());
    assert_eq!(page_requests(&site).len(), before);
    assert_eq!(value(&crawl, "owner_pid"), process.pid());
    assert!(process.alive());
    let renamed = env.run(&["--rename-crawl", &id, "In der Pause"]);
    assert_eq!(renamed.code, 0, "{}", renamed.dump());

    resume(&crawl);
    let run = process.finish().await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let row = listed(&env, &id);
    assert_eq!(row["name"], "In der Pause", "{row}");
    assert_eq!(row["status"], "Completed");
}

/// SIGINT während der Pause: gewöhnlicher pausierter Crawl, 130, keine Exporte; mit `--resume` fortsetzbar, und auch dieser
/// fortgesetzte Lauf lässt sich wieder von außen pausieren.
// spec: OUT-286
// spec: OUT-206
// spec: CRAWL-126
// acceptance: independent
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_signal_during_the_pause_ends_the_owner_and_leaves_an_ordinary_paused_crawl() {
    let reference = {
        let site = start_site(FAST).await;
        reference_of(&site).await
    };
    let site = start_site(SLOW).await;
    let env = Env::new();
    let process = Process::spawn(
        &env,
        &crawl_args(
            &site,
            &["--export-tabs", "Internal:All", "--output-folder", "out"],
        ),
    );
    let crawl = await_crawl(&env, &site, 3);
    pause(&crawl);
    process.signal(libc::SIGINT);
    let run = process.finish().await;
    assert_eq!(run.code, 130, "{}", run.dump());
    assert_released(&crawl, "Paused");
    assert!(!env.out().join("internal_all.csv").exists());

    let id = id_of(&crawl);
    let mut process = Process::spawn(&env, &strings(&["--load-crawl", &id, "--resume"]));
    let crawl = await_crawl(&env, &site, page_requests(&site).len() + 3);
    pause(&crawl);
    assert_eq!(value(&crawl, "owner_pid"), process.pid());
    assert_holds(&mut process, &site, Duration::from_millis(600));
    resume(&crawl);
    let run = process.finish().await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(crawled_set(&crawl), reference);
    assert!(duplicated(&site).is_empty());
    assert_released(&crawl, "Completed");
}

/// SIGKILL während der Pause: Der Crawl bleibt `Paused` (nicht „Unterbrochen“) und ist nach Ablauf des Heartbeats
/// fortsetzbar. Den Teil „in der App“ prüft `os-app/tests/acceptance_fernpause_app.rs`.
// spec: OUT-286
// spec: CRAWL-125
// acceptance: independent
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_killed_owner_leaves_a_paused_crawl_that_another_process_can_resume() {
    let reference = {
        let site = start_site(FAST).await;
        reference_of(&site).await
    };
    let site = start_site(SLOW).await;
    let env = Env::new();
    let process = Process::spawn(&env, &crawl_args(&site, &[]));
    let crawl = await_crawl(&env, &site, 3);
    let id = id_of(&crawl);
    pause(&crawl);
    process.signal(libc::SIGKILL);
    let _ = process.finish().await;
    assert_eq!(value(&crawl, "state"), "Paused");

    // Wartepunkt: bis der letzte Heartbeat abgelaufen ist, darf das Fortsetzen noch abgewiesen werden.
    let start = Instant::now();
    let run = loop {
        assert_eq!(listed(&env, &id)["status"], "Paused");
        let run = env
            .run_async(strings(&["--load-crawl", &id, "--resume"]))
            .await;
        if run.code == 0 {
            break run;
        }
        assert_eq!(run.code, 1, "{}", run.dump());
        assert!(start.elapsed() < WAIT, "nie fortsetzbar: {}", run.dump());
        tokio::time::sleep(Duration::from_millis(500)).await;
    };
    assert_eq!(crawled_set(&crawl), reference, "{}", run.dump());
    assert!(duplicated(&site).is_empty());
    assert_released(&crawl, "Completed");
}

// spec: OUT-286
// spec: OUT-203
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_invalid_pause_limit_is_a_usage_error_before_any_request() {
    let site = start_site(FAST).await;
    let env = Env::new();
    for bad in ["abc", "-1", "1.5", ""] {
        let run = env
            .run_async(crawl_args(&site, &[&format!("--max-pause-h={bad}")]))
            .await;
        assert_eq!(run.code, 2, "{bad:?}: {}", run.dump());
    }
    assert_eq!(site.total_requests(), 0);
    assert!(env.crawl_files().is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// MCP-Server über STDIO
// ---------------------------------------------------------------------------------------------------------

struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next: u64,
}

impl Mcp {
    fn spawn(env: &Env, args: &[&str]) -> Mcp {
        // Die Testsite läuft auf 127.0.0.1 (Zielschutz, AGENT-020).
        std::fs::write(
            env.home.path().join("mcp.toml"),
            "allow_private_targets = true\n",
        )
        .unwrap();
        let mut child = env
            .command()
            .arg("mcp")
            .arg("--crawl-dir")
            .arg(env.crawls_dir())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("openspider mcp startbar");
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut mcp = Mcp {
            stdin: child.stdin.take(),
            child,
            lines,
            next: 1,
        };
        let init = mcp.request(
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {},
                   "clientInfo": {"name": "abnahme-fernpause", "version": "0"}}),
        );
        assert!(init.get("result").is_some(), "{init}");
        mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        mcp
    }

    fn send(&mut self, v: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .lines
                .recv_timeout(WAIT)
                .unwrap_or_else(|_| panic!("keine Antwort auf {method}"));
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    /// `Ok` mit der Zusammenfassung, `Err` mit dem Fehlertext (Werkzeugfehler oder JSON-RPC-Fehler).
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let v = self.request("tools/call", json!({"name": tool, "arguments": args}));
        let Some(result) = v.get("result") else {
            return Err(v["error"].to_string());
        };
        let text: Vec<&str> = result["content"]
            .as_array()
            .map(|blocks| blocks.iter().filter_map(|b| b["text"].as_str()).collect())
            .unwrap_or_default();
        let text = text.join("\n");
        if result["isError"] == json!(true) {
            return Err(text);
        }
        let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        Ok(v["summary"].clone())
    }

    fn state(&mut self, id: &str) -> String {
        self.call("crawl_status", json!({"crawl_id": id})).unwrap()["state"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn wait_state(&mut self, id: &str, want: &str) {
        let start = Instant::now();
        loop {
            let state = self.state(id);
            if state == want {
                return;
            }
            assert!(start.elapsed() < WAIT, "{want} erwartet, zuletzt {state}");
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    /// Der Client geht: stdin schließen, der Server beendet sich.
    fn close(mut self) {
        drop(self.stdin.take());
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(
                start.elapsed() < WAIT,
                "der Server endet nicht mit seinem Client"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Beobachtet, ob im Crawl-Ordner während `during` irgendwann eine Steuerdatei liegt.
fn control_file_seen(dir: PathBuf, during: impl FnOnce()) -> bool {
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (stop, seen) = (Arc::clone(&stop), Arc::clone(&seen));
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                if file_names(&dir).iter().any(|n| n.contains(".control")) {
                    seen.store(true, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    };
    during();
    stop.store(true, Ordering::SeqCst);
    watcher.join().unwrap();
    seen.load(Ordering::SeqCst)
}

/// Mit der Werkzeugklasse `crawl` steuert ein STDIO-Server den Lauf der Kommandozeile; Stoppen bleibt ausgeschlossen.
// spec: OUT-286
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_mcp_server_with_the_crawl_class_pauses_and_resumes_a_cli_crawl() {
    let reference = {
        let site = start_site(FAST).await;
        reference_of(&site).await
    };
    let site = start_site(SLOW).await;
    let env = Env::new();
    let mut process = Process::spawn(&env, &crawl_args(&site, &[]));
    let crawl = await_crawl(&env, &site, 3);
    let id = id_of(&crawl);
    let mut mcp = Mcp::spawn(&env, &["--allow", "crawl"]);

    let stop = mcp.call("stop_crawl", json!({"crawl_id": id})).unwrap_err();
    assert!(
        stop.contains("cli") && stop.contains(&process.pid()),
        "Stoppen fremder Crawls nennt den Besitzer: {stop}"
    );
    mcp.call("pause_crawl", json!({"crawl_id": id})).unwrap();
    mcp.wait_state(&id, "Paused");
    assert_eq!(value(&crawl, "owner_pid"), process.pid());
    assert_holds(&mut process, &site, Duration::from_millis(1500));
    // Doppelte Steuerbefehle sind Fehler (AGENT-020).
    assert!(mcp.call("pause_crawl", json!({"crawl_id": id})).is_err());
    assert!(process.alive());

    mcp.call("resume_crawl", json!({"crawl_id": id})).unwrap();
    let run = process.finish().await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(value(&crawl, "owner_kind"), "cli", "Besitzer war die CLI");
    assert_eq!(crawled_set(&crawl), reference);
    assert!(duplicated(&site).is_empty());
    assert_released(&crawl, "Completed");
    mcp.close();
}

/// Ohne die Klasse `crawl`: Fehler wie bisher, keine Steuerdatei, der fremde Lauf merkt nichts.
// spec: OUT-286
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_mcp_server_without_the_crawl_class_cannot_control_a_foreign_crawl() {
    let site = start_site("synthetic:n=400,links=4,seed=7,delay_ms=250").await;
    let env = Env::new();
    let mut process = Process::spawn(&env, &crawl_args(&site, &[]));
    let crawl = await_crawl(&env, &site, 3);
    let id = id_of(&crawl);
    for args in [&[][..], &["--allow", "read"][..], &["--read-only"][..]] {
        let mut mcp = Mcp::spawn(&env, args);
        let seen = control_file_seen(env.crawls_dir(), || {
            for tool in ["pause_crawl", "resume_crawl"] {
                assert!(
                    mcp.call(tool, json!({"crawl_id": id})).is_err(),
                    "{tool} mit {args:?}"
                );
            }
        });
        assert!(!seen, "Steuerdatei geschrieben mit {args:?}");
        mcp.close();
    }
    assert_eq!(value(&crawl, "state"), "Running");
    assert!(process.alive());
}

/// Auch der Crawl eines STDIO-Servers lässt sich von außen steuern. Sein eigenes `resume_crawl` hebt eine fremde Pause auf;
/// geht der Client in der Pause, bleibt ein gewöhnlicher pausierter Crawl.
// spec: OUT-286
// spec: AGENT-020
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_of_an_mcp_server_is_controllable_and_becomes_ordinary_when_the_client_leaves() {
    let reference = {
        let site = start_site(FAST).await;
        reference_of(&site).await
    };
    // Der Server crawlt mit der Standardzahl an Threads; 1,5 s je Antwort lassen Platz für zwei Pausen.
    let site = start_site("synthetic:n=40,links=4,seed=7,delay_ms=1500").await;
    let env = Env::new();
    std::fs::create_dir_all(env.crawls_dir()).unwrap();
    let mut mcp = Mcp::spawn(&env, &["--allow", "crawl"]);
    let pid = mcp.child.id().to_string();
    let id = mcp
        .call("start_crawl", json!({"url": site.url("/")}))
        .unwrap()["crawl_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let crawl = await_crawl(&env, &site, 1);
    assert_eq!(id_of(&crawl), id);
    pause(&crawl);
    let m = meta(&crawl);
    assert_eq!(m["owner_kind"], "mcp-stdio");
    assert_eq!(m["owner_pid"], pid, "wartet im Server");
    mcp.wait_state(&id, "Paused");
    await_two_heartbeats(&crawl);

    mcp.call("resume_crawl", json!({"crawl_id": id})).unwrap();
    wait_until("läuft wieder", || value(&crawl, "state") == "Running");
    let crawl = await_crawl(&env, &site, page_requests(&site).len() + 1);
    pause(&crawl);
    assert!(
        crawled_set(&crawl).len() < reference.len(),
        "Voraussetzung: der Crawl ist vor der zweiten Pause nicht fertig"
    );
    mcp.close();
    assert_released(&crawl, "Paused");

    let run = env
        .run_async(strings(&["--load-crawl", &id, "--resume"]))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(crawled_set(&crawl), reference);
    assert!(duplicated(&site).is_empty());
}

/// Zeitbudget-Spur (CLAUDE.md): gemessene Wanduhr-Grenzen laufen getrennt und ohne parallele Last.
mod zeitbudget {
    use super::*;

    /// „Innerhalb von 3 s startet keine neue Anfrage“: gemessen vom Schreiben der Steuerdatei bis zur letzten Anfrage.
    // spec: OUT-286
    // acceptance: independent
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn no_request_starts_later_than_three_seconds_after_the_pause_was_requested() {
        let site = start_site("synthetic:n=400,links=4,seed=7,delay_ms=100").await;
        let env = Env::new();
        let mut process = Process::spawn(&env, &crawl_args(&site, &[]));
        let crawl = await_crawl(&env, &site, 5);
        ask(&crawl, "pause");
        std::thread::sleep(Duration::from_secs(3));
        let after = page_requests(&site).len();
        assert_eq!(value(&crawl, "state"), "Paused");
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(
            page_requests(&site).len(),
            after,
            "Anfrage nach mehr als 3 s"
        );
        assert!(process.alive());
    }
}
