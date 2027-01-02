//! Unabhängige Abnahme EV-06, Kommandozeile (12-evnxt.md CLOUD-001, CLOUD-002, CLOUD-015; 06 OUT-204, OUT-205): echte Aufrufe
//! des Programms gegen den evnxt-Mock und `out-basic-site`. Lange Wartezeiten prüft `acceptance_ev06_task_runs.rs` in
//! simulierter Zeit.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{site, Env, Run};
use os_testsite::mocks::evnxt::*;
use os_testsite::mocks::MockServer;
use os_testsite::TestSite;
use serde_json::Value;

/// Keine Testdomain: `.test` gilt nach CLOUD-010 als private Adresse. `--resolve` lenkt den Namen auf die Fixture.
const HOST: &str = "kunde.example.net";
const START: &str = "http://kunde.example.net/";
const WEBSITE: &str = "77";

fn resolve(site: &TestSite) -> String {
    format!("{HOST}=127.0.0.1:{}", site.port())
}

struct Setup {
    env: Env,
    site: TestSite,
    mock: EvnxtMock,
    server: MockServer,
}

impl Setup {
    /// Website 77 des Kontos `good` ist `kunde.example.net`, der Name der Fixture.
    async fn new() -> Setup {
        let mock = EvnxtMock::default();
        mock.edit_account(ACCOUNT_GOOD, |a| {
            let mut w = a.websites[0].clone();
            w.id = WEBSITE.into();
            w.domain = HOST.into();
            w.name = "Fixture".into();
            a.websites.push(w);
        });
        Setup {
            env: Env::new(),
            site: site("out-basic-site").await,
            server: MockServer::start(vec![Arc::new(mock.clone())])
                .await
                .unwrap(),
            mock,
        }
    }

    fn command(&self, key: Option<&str>, args: &[&str]) -> std::process::Command {
        let mut cmd = self.env.command();
        cmd.env("OPENSPIDER_API_BASE_EVNXT", self.server.base_url("evnxt"))
            .env_remove("OPENSPIDER_EVNXT_KEY")
            .args(args);
        if let Some(key) = key {
            cmd.env("OPENSPIDER_EVNXT_KEY", key);
        }
        cmd
    }
    async fn run_as(&self, key: Option<&str>, args: &[&str]) -> Run {
        let mut cmd = self.command(key, args);
        let run =
            tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("startbar")))
                .await
                .unwrap();
        if let Some(key) = key {
            assert!(!run.dump().contains(key), "der Schlüssel in der Ausgabe");
        }
        run
    }
    async fn run(&self, args: &[&str]) -> Run {
        self.run_as(Some(KEY_GOOD), args).await
    }
    /// `--crawl` der Fixture mit weiteren Schaltern.
    async fn crawl(&self, more: &[&str]) -> Run {
        let r = resolve(&self.site);
        let mut args = vec!["--crawl", START, "--resolve", &r];
        args.extend(more);
        self.run(&args).await
    }
    fn file(&self) -> PathBuf {
        let files = self.env.crawl_files();
        assert_eq!(files.len(), 1, "{files:?}");
        files[0].clone()
    }
    fn writes(&self) -> usize {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.method != "GET")
            .count()
    }
    fn nothing_crawled(&self, what: &str) {
        assert_eq!(self.site.total_requests(), 0, "{what}: Website abgerufen");
        assert_eq!(self.writes(), 0, "{what}");
        assert!(self.env.crawl_files().is_empty(), "{what}: Crawl angelegt");
    }
}

/// JSON-Zeilen eines Laufs, von stdout oder stderr.
fn lines(run: &Run) -> Vec<Value> {
    run.stdout
        .lines()
        .chain(run.stderr.lines())
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v.is_object())
        .collect()
}
fn phases(run: &Run) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in lines(run) {
        if let Some(p) = l["phase"].as_str() {
            if out.last().map(String::as_str) != Some(p) {
                out.push(p.into());
            }
        }
    }
    out
}

// spec: CLOUD-015
// spec: OUT-204
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn everything_checked_before_the_crawl_ends_with_2_and_no_request_to_the_website() {
    let s = Setup::new().await;
    let r = resolve(&s.site);
    let send = |website: &'static str| {
        vec![
            "--crawl",
            START,
            "--resolve",
            &r,
            "--evnxt-consent",
            "--send-evnxt",
            website,
        ]
    };
    // Kein Schlüssel, ungültiger Schlüssel, Recht fehlt.
    for (key, what) in [
        (None, "kein Schlüssel"),
        (Some(KEY_BAD), "ungültiger Schlüssel"),
        (Some(KEY_READONLY), "Recht fehlt"),
    ] {
        let run = s.run_as(key, &send(WEBSITE)).await;
        assert_eq!(run.code, 2, "{what}: {}", run.dump());
        s.nothing_crawled(what);
    }
    // Website unbekannt (ID, Domain) und unpassend.
    for (website, what) in [
        ("999", "unbekannte ID"),
        ("fremd.test", "unbekannte Domain"),
        ("example.org", "Website passt nicht"),
        (SITE_EXAMPLE, "Website passt nicht (ID)"),
    ] {
        let run = s.run(&send(website)).await;
        assert_eq!(run.code, 2, "{what}: {}", run.dump());
        s.nothing_crawled(what);
    }
    // Einwilligung fehlt.
    let run = s.crawl(&["--send-evnxt", WEBSITE]).await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(run.stderr.contains("inwilligung"), "{}", run.dump());
    s.nothing_crawled("Einwilligung fehlt");
}

// spec: CLOUD-001
// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unclear_domain_names_the_candidates() {
    let s = Setup::new().await;
    s.mock.edit_account(ACCOUNT_GOOD, |a| {
        let mut w = a.websites.last().unwrap().clone();
        w.id = "78".into();
        w.name = "Zweite".into();
        a.websites.push(w);
    });
    let run = s.crawl(&["--evnxt-consent", "--send-evnxt", HOST]).await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(
        run.stderr.contains("77") && run.stderr.contains("78"),
        "nennt die Kandidaten: {}",
        run.dump()
    );
    s.nothing_crawled("mehrdeutig");
    // Keine passt: Die Kandidaten sind die Websites des Kontos.
    let run = s
        .crawl(&["--evnxt-consent", "--send-evnxt", "fremd.test"])
        .await;
    assert!(run.stderr.contains("example.org"), "{}", run.dump());
}

// spec: CLOUD-015
// spec: OUT-203
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn contradicting_switches_are_usage_errors() {
    let s = Setup::new().await;
    for more in [
        &["--set", "extraction.store_html=false"][..],
        &["--set", "extraction.http_headers=false"][..],
        &["--no-store"][..],
    ] {
        let mut args = vec!["--evnxt-consent", "--send-evnxt", WEBSITE];
        args.extend(more);
        let run = s.crawl(&args).await;
        assert_eq!(run.code, 2, "{more:?}: {}", run.dump());
        if let Some(key) = more.get(1) {
            let key = key.split('=').next().unwrap();
            assert!(
                run.stderr.contains(key),
                "Hinweis auf {key}: {}",
                run.dump()
            );
        }
        s.nothing_crawled(more[0]);
    }
    let run = s
        .run(&[
            "--crawl-comparison",
            "a",
            "b",
            "--evnxt-consent",
            "--send-evnxt",
            WEBSITE,
        ])
        .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(s.mock.requests().len(), 0);
}

// spec: CLOUD-015
// spec: OUT-205
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_crawl_stores_the_source_sends_it_and_reports_the_phase() {
    let s = Setup::new().await;
    let out = s.env.out();
    std::fs::create_dir_all(&out).unwrap();
    let run = s
        .crawl(&[
            "--evnxt-consent",
            "--send-evnxt",
            HOST,
            "--json-progress",
            "--output-folder",
            out.to_str().unwrap(),
            "--export-tabs",
            "Internal:All",
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let p = phases(&run);
    let at = |n: &str| p.iter().position(|x| x == n);
    assert!(at("send").is_some(), "{p:?}");
    assert!(at("export") < at("send"), "nach `export`: {p:?}");
    assert!(at("send") < at("done"), "{p:?}");
    let done = lines(&run).into_iter().rfind(|l| l["phase"] == "done");
    let done = done.expect("Zeile `done`");
    assert_eq!(done["evnxt"]["state"], "sent", "{done}");
    assert_eq!(done["evnxt"]["website"], WEBSITE);
    assert!(done["evnxt"]["error"].is_null(), "{done}");
    assert!(
        run.stderr.contains("extraction.store_html"),
        "meldet das Einschalten auf stderr: {}",
        run.dump()
    );
    let uploads = s.mock.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].website, WEBSITE);
    assert_eq!(
        uploads[0].state, "received",
        "wartet nicht auf die Auswertung"
    );
    let f = os_store::CrawlFile::open(&s.file(), os_store::OpenMode::ReadOnly).unwrap();
    let c = f.config().unwrap();
    assert!(c.extraction.store_html && c.extraction.http_headers);
}

// spec: CLOUD-002
// spec: OUT-205
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_the_switch_nothing_goes_to_evnxt_even_with_a_key() {
    let s = Setup::new().await;
    let run = s.crawl(&["--json-progress"]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(!phases(&run).contains(&"send".to_string()));
    assert_eq!(s.mock.requests().len(), 0);
    assert!(lines(&run).iter().all(|l| l["evnxt"].is_null()));
    assert!(!s.env.crawls_dir().join(".evnxt").exists());
}

// spec: CLOUD-002
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn exports_are_the_same_with_and_without_sending() {
    let mut tables = Vec::new();
    for send in [false, true] {
        let s = Setup::new().await;
        let out = s.env.out();
        std::fs::create_dir_all(&out).unwrap();
        let mut args = vec![
            "--output-folder",
            out.to_str().unwrap(),
            "--export-tabs",
            "Internal:All,Response Codes:All",
            // Beide Läufe speichern dasselbe; verglichen wird nur mit und ohne Senden.
            "--set",
            "extraction.store_html=true",
            "--set",
            "extraction.http_headers=true",
        ];
        if send {
            args.extend(["--evnxt-consent", "--send-evnxt", WEBSITE]);
        }
        let run = s.crawl(&args).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let base = s.site.base_url();
        tables.push(
            common::file_names(&out)
                .into_iter()
                .filter(|n| n.ends_with(".csv"))
                .map(|n| {
                    let rows = common::read_csv(&out.join(&n));
                    (n, common::golden_text(&rows, &[&base]))
                })
                .collect::<Vec<_>>(),
        );
    }
    assert!(!tables[0].is_empty());
    for ((name, without), (_, with)) in tables[0].iter().zip(&tables[1]) {
        let differs: Vec<_> = without
            .lines()
            .zip(with.lines())
            .filter(|(a, b)| a != b)
            .take(3)
            .collect();
        assert!(differs.is_empty(), "{name}: {differs:#?}");
        assert_eq!(without.lines().count(), with.lines().count(), "{name}");
    }
}

// spec: CLOUD-015
// spec: OUT-204
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sending_a_stored_crawl_succeeds_once_and_a_failure_is_4() {
    let s = Setup::new().await;
    // Passend gespeichert, aber (noch) nicht gesendet.
    let run = s
        .crawl(&[
            "--set",
            "extraction.store_html=true",
            "--set",
            "extraction.http_headers=true",
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let file = s.file();
    let bytes = std::fs::read(&file).unwrap();
    let load = [
        "--load-crawl",
        file.to_str().unwrap(),
        "--evnxt-consent",
        "--send-evnxt",
        WEBSITE,
        "--json-progress",
    ];
    // Ohne Einwilligung 2, nichts gesendet.
    let run = s
        .run(&["--load-crawl", load[1], "--send-evnxt", WEBSITE])
        .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(s.writes(), 0);

    s.mock.set_scenario(Scenario::QuotaExhausted);
    let run = s.run(&load).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    let last = lines(&run).into_iter().rfind(|l| l["evnxt"].is_object());
    let last = last.expect("Feld evnxt");
    assert_eq!(last["evnxt"]["error"], "quota_exhausted", "{last}");
    assert_eq!(s.mock.crawl_bytes(), 0);
    assert_eq!(s.mock.count(Endpoint::Announce), 1, "keine Wiederholung");

    s.mock.set_scenario(Scenario::Ok);
    let run = s.run(&load).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.mock.uploads().len(), 1);
    let sent = s.mock.crawl_bytes();
    let run = s.run(&load).await;
    assert_eq!(run.code, 0, "unverändert: {}", run.dump());
    assert_eq!(s.mock.crawl_bytes(), sent, "nichts übertragen");
    assert_eq!(
        s.mock.used(ACCOUNT_GOOD, WEBSITE),
        Some(4),
        "einmal gezählt"
    );
    assert_eq!(std::fs::read(&file).unwrap(), bytes, "Original byte-gleich");
}

// spec: CLOUD-015
// spec: OUT-204
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_send_after_a_new_crawl_keeps_the_exit_code_unless_strict() {
    for (strict, code) in [(false, 0), (true, 4)] {
        let s = Setup::new().await;
        s.mock.set_scenario(Scenario::QuotaExhausted);
        let mut args = vec![
            "--evnxt-consent",
            "--send-evnxt",
            WEBSITE,
            "--json-progress",
        ];
        if strict {
            args.push("--strict");
        }
        let run = s.crawl(&args).await;
        assert_eq!(run.code, code, "strict {strict}: {}", run.dump());
        let done = lines(&run).into_iter().rfind(|l| l["phase"] == "done");
        assert_eq!(done.unwrap()["evnxt"]["error"], "quota_exhausted");
        let f = os_store::CrawlFile::open(&s.file(), os_store::OpenMode::ReadOnly).unwrap();
        assert_eq!(f.meta().unwrap().state, os_model::CrawlState::Completed);
    }
}

// spec: CLOUD-010
// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_missing_confirmation_is_never_assumed() {
    let s = Setup::new().await;
    let start = s.site.url("/");
    let args = [
        "--crawl",
        &start,
        "--evnxt-consent",
        "--send-evnxt",
        SITE_LOOPBACK,
        "--json-progress",
    ];
    let run = s.run(&args).await;
    assert_eq!(run.code, 0, "der Crawl läuft durch: {}", run.dump());
    assert!(
        run.stderr.contains("--accept-publish-warning"),
        "{}",
        run.dump()
    );
    assert_eq!(s.writes(), 0);
    let file = s.file();
    let load = [
        "--load-crawl",
        file.to_str().unwrap(),
        "--evnxt-consent",
        "--send-evnxt",
        SITE_LOOPBACK,
    ];
    let run = s.run(&load).await;
    assert_eq!(run.code, 4, "{}", run.dump());
    assert_eq!(s.writes(), 0);
    let mut with = load.to_vec();
    with.push("--accept-publish-warning");
    let run = s.run(&with).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(s.mock.uploads().len(), 1);
}

// spec: CLOUD-015
// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_crawl_without_source_cannot_be_sent_and_leaves_no_pending_note() {
    let s = Setup::new().await;
    assert_eq!(s.crawl(&[]).await.code, 0);
    let file = s.file();
    let run = s
        .run(&[
            "--load-crawl",
            file.to_str().unwrap(),
            "--evnxt-consent",
            "--send-evnxt",
            WEBSITE,
        ])
        .await;
    assert_eq!(run.code, 4, "{}", run.dump());
    assert_eq!(s.writes(), 0);
    let journal = os_store::registry::evnxt::EvnxtJournal::open(&s.env.crawls_dir()).unwrap();
    assert!(journal.wishes().unwrap().is_empty());
}

// spec: CLOUD-015
// acceptance: independent
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ctrl_c_while_sending_discards_the_upload_and_ends_with_130() {
    use std::process::Stdio;
    let s = Setup::new().await;
    s.mock.set_limits(2_000_000_000, 1_024);
    s.mock
        .set_slow_part(32, std::time::Duration::from_millis(300));
    s.mock.set_scenario(Scenario::SlowPart);
    let r = resolve(&s.site);
    let child = s
        .command(
            Some(KEY_GOOD),
            &[
                "--crawl",
                START,
                "--resolve",
                &r,
                "--evnxt-consent",
                "--send-evnxt",
                WEBSITE,
            ],
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id() as i32;
    let began = std::time::Instant::now();
    while s.mock.count(Endpoint::Announce) == 0 {
        assert!(began.elapsed().as_secs() < 90, "keine Anmeldung");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    // In der Prozessliste steht der Schlüssel nicht.
    let ps = std::process::Command::new("ps")
        .args(["-ww", "-o", "args=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let ps = String::from_utf8_lossy(&ps.stdout).into_owned();
    assert!(ps.contains("--send-evnxt"), "{ps}");
    assert!(!ps.contains(KEY_GOOD));
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(unsafe { libc::kill(pid, libc::SIGINT) }, 0);
    s.mock.set_scenario(Scenario::Ok);
    let out = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap();
    let run = Run::from_output(out);
    assert_eq!(run.code, 130, "{}", run.dump());
    assert_eq!(s.mock.count(Endpoint::Complete), 0);
    assert_eq!(s.mock.uploads()[0].state, "aborted", "verworfen");
    assert_eq!(s.mock.used(ACCOUNT_GOOD, WEBSITE), Some(3));
    let root = s.env.crawls_dir();
    let journal = os_store::registry::evnxt::EvnxtJournal::open(&root).unwrap();
    assert!(journal.wishes().unwrap().is_empty(), "nichts ausstehend");
    let left = std::fs::read_dir(root.join(".evnxt/tmp"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(left, 0, "keine Zwischendatei");
    let f = os_store::CrawlFile::open(&s.file(), os_store::OpenMode::ReadOnly).unwrap();
    assert_eq!(f.meta().unwrap().state, os_model::CrawlState::Completed);
}

// spec: CLOUD-001
// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_echoed_key_reaches_neither_output_nor_files() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::EchoKey);
    let run = s
        .crawl(&[
            "--evnxt-consent",
            "--send-evnxt",
            WEBSITE,
            "--json-progress",
        ])
        .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    s.mock.set_scenario(Scenario::Ok);
    let run = s
        .crawl(&["--evnxt-consent", "--send-evnxt", WEBSITE, "--verbose"])
        .await;
    let run = if run.code == 2 {
        s.crawl(&["--evnxt-consent", "--send-evnxt", WEBSITE]).await
    } else {
        run
    };
    assert_eq!(run.code, 0, "{}", run.dump());
    let mut stack = vec![s.env.home.path().to_path_buf(), s.env.work.path().into()];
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
}

// spec: CLOUD-002
// acceptance: independent
#[test]
fn the_switches_are_documented_without_an_account() {
    let env = Env::new();
    let run = env.run(&["--help"]);
    let text = format!("{}{}", run.stdout, run.stderr);
    for switch in [
        "--send-evnxt",
        "--evnxt-consent",
        "--accept-publish-warning",
        "OPENSPIDER_EVNXT_KEY",
    ] {
        assert!(text.contains(switch), "{switch} fehlt in der Hilfe");
    }
    assert!(!text.contains("--evnxt-key"), "kein Schlüssel als Argument");
}
