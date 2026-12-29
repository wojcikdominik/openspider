// acceptance: independent
//! Unabhängige Abnahme S1d (OUT-275, Klärungen 7, 8, 14): Manifest-Schlüssel `private_targets` und
//! `private_targets_exceptions`, Fortsetzen eines mit `block` begonnenen Crawls im CLI und über `openspider mcp`,
//! ältere Crawl-Dateien.
//!
//! Erwartungswerte stammen aus `docs/spec/06-output-ops.md` (OUT-275, OUT-233, OUT-234); die Fundstelle steht am Test.
//! Geprüft wird von außen: das Binary `openspider` (Exit-Codes, stderr), `openspider mcp` über STDIO, das Request-Log
//! von `os-testsite` und die Leseschnittstelle `q_manifest`/`q_urls` der Crawl-Datei.
//!
//! Aufbau der geschützten Crawls: Die Fixture läuft auf Loopback. Damit ein `block`-Crawl überhaupt abrufen kann, bekommt
//! er den Hostnamen `eigen.test` (Host-Auflösung `eigen.test=127.0.0.1` ohne Port in der eingebetteten Konfiguration,
//! CRAWL-123) und den Eintrag `eigen.test:<port>` in der Positivliste (OUT-275 „Ein gelisteter Hostname darf auf Loopback
//! … auflösen“). Ohne Positivliste wird derselbe Host abgelehnt; so zeigt der Request-Zähler der Fixture, ob ein Lauf
//! geschützt war. Jeder Kindprozess erhält ein eigenes Datenverzeichnis und eine Umgebung ohne geerbte
//! `OPENSPIDER_*`- und Proxy-Variablen.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use common::{Env, Run};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

/// Langsame Fixture: 40 Seiten, 250 ms je Antwort; der Crawl endet nicht vor der Pause.
const SLOW: &str = "synthetic:n=40,links=4,seed=7,delay_ms=250";
const FAST: &str = "synthetic:n=12,links=3,seed=5";
const WAIT: Duration = Duration::from_secs(60);
const BLOCKED: &str = "Blocked (private target)";

// ---------------------------------------------------------------------------------------------------------
// Hilfen
// ---------------------------------------------------------------------------------------------------------

async fn site(spec: &str) -> TestSite {
    TestSite::start_spec(
        spec,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

/// Alle geerbten Variablen, die den Zielschutz oder einen Proxy beeinflussen könnten.
fn inherited_noise() -> Vec<OsString> {
    std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| {
            let s = k.to_string_lossy().to_ascii_uppercase();
            s.starts_with("OPENSPIDER_") || s.ends_with("_PROXY") || s == "RUST_LOG"
        })
        .collect()
}

/// Bereinigte Umgebung: eigener Datenordner, keine geerbten `OPENSPIDER_*`-/Proxy-Variablen.
fn base_command(env: &Env) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_openspider"));
    for k in inherited_noise() {
        cmd.env_remove(k);
    }
    cmd.env("OPENSPIDER_HOME", env.home.path())
        .env("OPENSPIDER_SECRET_STORE", "memory")
        .current_dir(env.work.path())
        .stdin(Stdio::null());
    cmd
}

fn run_with(env: &Env, args: &[String], vars: &[(&str, &str)]) -> Run {
    let mut cmd = base_command(env);
    cmd.args(args);
    for (k, v) in vars {
        cmd.env(k, v);
    }
    Run::from_output(cmd.output().expect("Binary startbar"))
}

async fn run_async(env: &Env, args: Vec<String>, vars: Vec<(&'static str, &'static str)>) -> Run {
    let mut cmd = base_command(env);
    cmd.args(&args);
    for (k, v) in &vars {
        cmd.env(k, v);
    }
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// Konfiguration mit Host-Auflösung `eigen.test → 127.0.0.1` (ohne Port), einem Thread und ohne Crawl-Analyse am Ende.
fn write_config(env: &Env) -> PathBuf {
    let mut cfg = os_model::CrawlConfig::default();
    cfg.network.resolve = vec!["eigen.test=127.0.0.1".into()];
    cfg.speed.threads = 1;
    cfg.analysis.auto_at_end = false;
    let path = env.work.path().join("acc-s1d.osconfig");
    cfg.save_file(&path).unwrap();
    path
}

fn own_url(site: &TestSite) -> String {
    format!("http://eigen.test:{}/", site.port())
}

fn own_entry(site: &TestSite) -> String {
    format!("eigen.test:{}", site.port())
}

/// Start eines Crawls auf `eigen.test` (mit eingebetteter Host-Auflösung) plus weitere Argumente.
fn own_crawl_args(env: &Env, site: &TestSite, extra: &[String]) -> Vec<String> {
    let cfg = write_config(env);
    let mut v = vec![
        "--crawl".to_owned(),
        own_url(site),
        "--config".to_owned(),
        cfg.display().to_string(),
    ];
    v.extend(extra.iter().cloned());
    v
}

fn block_with_list(site: &TestSite) -> Vec<String> {
    vec![
        "--private-targets".into(),
        "block".into(),
        "--allow-private-host".into(),
        own_entry(site),
    ]
}

fn resume_args(id: &str, extra: &[String]) -> Vec<String> {
    let mut v = strings(&["--load-crawl", id, "--resume"]);
    v.extend(extra.iter().cloned());
    v
}

fn page_request_count(site: &TestSite) -> usize {
    site.requests()
        .into_iter()
        .filter(|r| r.method == "GET")
        .filter(|r| {
            let p = &r.path_and_query;
            p != "/robots.txt" && !p.starts_with("/__testsite") && !p.contains("sitemap")
        })
        .count()
}

fn wait_until(what: &str, limit: Duration, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < limit, "Zeitüberschreitung: {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn only_file(env: &Env) -> (PathBuf, String) {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    let id = files[0].file_stem().unwrap().to_string_lossy().into_owned();
    (files[0].clone(), id)
}

fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// `q_manifest` mit `NULL` als `None` (OUT-233).
fn manifest_opt(path: &Path) -> BTreeMap<String, Option<String>> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare("SELECT key, value FROM q_manifest")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn manifest(path: &Path) -> BTreeMap<String, String> {
    manifest_opt(path)
        .into_iter()
        .map(|(k, v)| (k, v.unwrap_or_default()))
        .collect()
}

fn targets(path: &Path) -> (String, String) {
    let m = manifest(path);
    (
        m.get("private_targets")
            .cloned()
            .unwrap_or_else(|| panic!("private_targets fehlt: {m:?}")),
        m.get("private_targets_exceptions")
            .cloned()
            .unwrap_or_else(|| panic!("private_targets_exceptions fehlt: {m:?}")),
    )
}

/// Zeilen in `q_urls` mit Statuscode 0 und „Blocked (private target)“.
fn blocked_rows(path: &Path) -> i64 {
    open(path)
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM q_urls WHERE status = ?1 AND status_code = 0",
            [BLOCKED],
            |r| r.get(0),
        )
        .unwrap()
}

/// Gecrawlte Adressen (Leseschnittstelle) – zum Vergleich „Datei unverändert“.
fn crawled(path: &Path) -> BTreeSet<(String, Option<i64>)> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare("SELECT address, status_code FROM q_urls WHERE crawled = 1")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// Stand der Datei über die Leseschnittstelle: vollständiges Manifest und gecrawlte URLs.
type Manifest = BTreeMap<String, Option<String>>;
type Crawled = BTreeSet<(String, Option<i64>)>;

fn file_state(path: &Path) -> (Manifest, Crawled) {
    (manifest_opt(path), crawled(path))
}

fn spawn_cli(env: &Env, args: Vec<String>) -> Child {
    let mut cmd = base_command(env);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().expect("openspider startbar")
}

async fn finish(child: Child) -> Run {
    tokio::task::spawn_blocking(move || Run::from_output(child.wait_with_output().unwrap()))
        .await
        .unwrap()
}

fn send_sigint(child: &Child) {
    #[cfg(unix)]
    {
        let pid = i32::try_from(child.id()).unwrap();
        // SAFETY: `kill` mit der PID eines eigenen Kindprozesses.
        let rc = unsafe { libc::kill(pid, libc::SIGINT) };
        assert_eq!(rc, 0, "kill(SIGINT) fehlgeschlagen");
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{GenerateConsoleCtrlEvent, CTRL_BREAK_EVENT};
        // SAFETY: Prozessgruppe eines eigenen Kindprozesses (CREATE_NEW_PROCESS_GROUP in `spawn_cli`).
        let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) };
        assert_ne!(sent, 0, "Strg+Untbr nicht zustellbar");
    }
}

/// Startet einen CLI-Crawl, wartet auf `n` Seitenabrufe und pausiert ihn per SIGINT (CRAWL-126, Exit-Code 130).
async fn paused(env: &Env, site: &TestSite, args: Vec<String>, n: usize) -> (PathBuf, String) {
    let child = spawn_cli(env, args);
    wait_until("Seitenabrufe", WAIT, || page_request_count(site) >= n);
    send_sigint(&child);
    let run = finish(child).await;
    assert_eq!(run.code, 130, "{}", run.dump());
    let (file, id) = only_file(env);
    assert_eq!(
        manifest(&file)["state"],
        "Paused",
        "Voraussetzung: pausiert"
    );
    (file, id)
}

/// Pausierter Crawl, mit `block` und Positivliste auf `eigen.test` begonnen.
async fn paused_block_crawl(env: &Env, site: &TestSite) -> (PathBuf, String) {
    let args = own_crawl_args(env, site, &block_with_list(site));
    let (file, id) = paused(env, site, args, 5).await;
    assert_eq!(
        targets(&file),
        ("block".to_owned(), "1".to_owned()),
        "Voraussetzung: Crawl mit Schutz und Positivliste"
    );
    (file, id)
}

fn assert_refused_before_any_request(
    env: &Env,
    site: &TestSite,
    file: &Path,
    id: &str,
    extra: &[String],
    vars: &[(&str, &str)],
    what: &str,
) {
    let before = file_state(file);
    let requests = site.total_requests();
    let run = run_with(env, &resume_args(id, extra), vars);
    assert_eq!(run.code, 2, "{what}: {}", run.dump());
    assert!(
        !run.stderr.trim().is_empty(),
        "{what}: kein Hinweis: {}",
        run.dump()
    );
    assert_eq!(
        site.total_requests(),
        requests,
        "{what}: Request trotz Ablehnung"
    );
    assert_eq!(file_state(file), before, "{what}: Crawl-Datei verändert");
}

// ---------------------------------------------------------------------------------------------------------
// 1 Manifest
// ---------------------------------------------------------------------------------------------------------

// spec: OUT-275
// spec: OUT-233
// spec: OUT-234
// acceptance: independent
// OUT-275 Ausgabe: „private_targets – block, wenn jeder Lauf … unter Zielschutz stand …, sonst allow;
// private_targets_exceptions – 1, wenn in mindestens einem Lauf eine Positivliste galt, sonst 0“; Akzeptanz: „die Goldens
// des Manifests sind um private_targets = allow und private_targets_exceptions = 0 ergänzt“. OUT-233: „Jeder Schlüssel …
// ist immer vorhanden“; plan/serverbetrieb.md: „READ_API_VERSION bleibt 1“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_switch_the_manifest_says_allow_and_0_and_read_api_stays_1() {
    let site = site(FAST).await;
    let env = Env::new();
    let run = run_async(
        &env,
        strings(&["--crawl", &site.url("/"), "--set", "speed.threads=1"]),
        vec![],
    )
    .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(site.total_requests() > 0, "Crawl ohne Schalter ruft ab");
    let (file, _) = only_file(&env);
    let m = manifest_opt(&file);
    assert!(m.contains_key("private_targets"), "Schlüssel fehlt: {m:?}");
    assert!(
        m.contains_key("private_targets_exceptions"),
        "Schlüssel fehlt: {m:?}"
    );
    assert_eq!(m["private_targets"].as_deref(), Some("allow"), "{m:?}");
    assert_eq!(
        m["private_targets_exceptions"].as_deref(),
        Some("0"),
        "{m:?}"
    );
    assert_eq!(m["read_api_version"].as_deref(), Some("1"), "{m:?}");
    // Je Schlüssel genau eine Zeile.
    let n: i64 = open(&file)
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM q_manifest WHERE key IN ('private_targets','private_targets_exceptions')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 2);
}

// spec: OUT-275
// spec: OUT-233
// acceptance: independent
// OUT-275 Akzeptanz: „Manifest: private_targets = block für einen Crawl mit Schutz“; ohne Positivliste
// private_targets_exceptions = 0. Start-URL auf Loopback: 0 Requests, Exit-Code 0 (Akzeptanz Start-URL).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_block_crawl_without_allow_list_says_block_and_0() {
    let site = site(FAST).await;
    let env = Env::new();
    let run = run_async(
        &env,
        strings(&["--crawl", &site.url("/"), "--private-targets", "block"]),
        vec![],
    )
    .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(
        site.total_requests(),
        0,
        "Loopback-Ziel trotz block abgerufen"
    );
    let (file, _) = only_file(&env);
    assert_eq!(targets(&file), ("block".to_owned(), "0".to_owned()));
    assert_eq!(manifest(&file)["read_api_version"], "1");
}

// spec: OUT-275
// spec: OUT-233
// acceptance: independent
// OUT-275: „private_targets_exceptions – 1, wenn in mindestens einem Lauf eine Positivliste galt“; „Die Hostnamen der
// Positivliste stehen nicht im Manifest“; „Zielschutz und Positivliste sind kein Teil der Crawl-Konfiguration“.
// `zweit.test` steht nur in der Positivliste und nirgends sonst im Aufruf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn block_with_allow_list_says_block_and_1_and_the_list_is_not_in_the_file() {
    let site = site(FAST).await;
    let env = Env::new();
    let mut extra = block_with_list(&site);
    extra.extend(strings(&["--allow-private-host", "zweit.test"]));
    let run = run_async(&env, own_crawl_args(&env, &site, &extra), vec![]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        page_request_count(&site) >= 2,
        "gelisteter Host wurde nicht gecrawlt: {}",
        run.dump()
    );
    let (file, _) = only_file(&env);
    assert_eq!(targets(&file), ("block".to_owned(), "1".to_owned()));
    for (k, v) in manifest_opt(&file) {
        assert!(
            !v.unwrap_or_default().contains("zweit.test"),
            "Hostname der Positivliste im Manifest ({k})"
        );
    }
    let osconfig: String = open(&file)
        .conn()
        .query_row("SELECT osconfig FROM q_config", [], |r| r.get(0))
        .unwrap();
    assert!(
        !osconfig.contains("zweit.test"),
        "Positivliste in der eingebetteten Konfiguration"
    );
}

// spec: OUT-275
// acceptance: independent
// Klärung 14: „--allow-private-host ohne block: Die Einträge werden trotzdem geprüft (ungültiger Eintrag → Exit-Code 2);
// gültige Einträge bleiben ohne Wirkung, ein Hinweis steht auf stderr.“ Manifest: eine wirkungslose Liste „galt“ in
// keinem Lauf → private_targets_exceptions = 0 (Auslegung, siehe Bericht); ohne Schutz private_targets = allow.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn allow_list_without_block_has_no_effect_on_the_manifest_and_bad_entries_still_exit_2() {
    let site = site(FAST).await;
    let env = Env::new();
    let extra = vec!["--allow-private-host".to_owned(), own_entry(&site)];
    let run = run_async(&env, own_crawl_args(&env, &site, &extra), vec![]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        run.stderr.to_lowercase().contains("privat"),
        "kein Hinweis auf die wirkungslose Positivliste: {}",
        run.dump()
    );
    let (file, _) = only_file(&env);
    assert_eq!(targets(&file), ("allow".to_owned(), "0".to_owned()));

    // Ungültiger Eintrag ohne block: Exit-Code 2 vor dem Crawl.
    let other = self::site(FAST).await;
    let env2 = Env::new();
    let run = run_async(
        &env2,
        strings(&[
            "--crawl",
            &other.url("/"),
            "--allow-private-host",
            "localhost",
        ]),
        vec![],
    )
    .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(other.total_requests(), 0, "{}", run.dump());
    assert!(
        env2.crawl_files().is_empty(),
        "Crawl-Datei trotz Exit-Code 2"
    );
}

// ---------------------------------------------------------------------------------------------------------
// 2 Fortsetzen im CLI
// ---------------------------------------------------------------------------------------------------------

// spec: OUT-275
// acceptance: independent
// OUT-275 Fortsetzen: „im CLI (--load-crawl <id> --resume nur mit block)“; Klärung 7: „Das CLI setzt nur mit block fort
// (sonst Exit-Code 2)“; Akzeptanz: „Fortsetzen im CLI ohne block → Exit-Code 2 mit Hinweis; mit block läuft er weiter“.
// Exit-Code 2 heißt nach OUT-275 „vor dem Crawl“: kein Request, Datei unverändert und weiter fortsetzbar. Eine
// abweichende Angabe (`--private-targets allow`, `OPENSPIDER_PRIVATE_TARGETS=allow`) ist ebenfalls „ohne block“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_of_a_block_crawl_without_block_exits_2_before_any_request_and_with_block_continues()
{
    let site = site(SLOW).await;
    let env = Env::new();
    let (file, id) = paused_block_crawl(&env, &site).await;
    let list = vec!["--allow-private-host".to_owned(), own_entry(&site)];

    assert_refused_before_any_request(&env, &site, &file, &id, &[], &[], "ohne Angabe");
    assert_refused_before_any_request(&env, &site, &file, &id, &list, &[], "nur mit Positivliste");
    let mut explicit_allow = strings(&["--private-targets", "allow"]);
    explicit_allow.extend(list.clone());
    assert_refused_before_any_request(
        &env,
        &site,
        &file,
        &id,
        &explicit_allow,
        &[],
        "--private-targets allow",
    );
    assert_refused_before_any_request(
        &env,
        &site,
        &file,
        &id,
        &list,
        &[("OPENSPIDER_PRIVATE_TARGETS", "allow")],
        "OPENSPIDER_PRIVATE_TARGETS=allow",
    );
    assert_eq!(manifest(&file)["state"], "Paused");

    // Mit block (und derselben Positivliste) läuft der Crawl weiter bis zum Ende.
    let before = page_request_count(&site);
    let resumed = run_async(&env, resume_args(&id, &block_with_list(&site)), vec![]).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert!(
        page_request_count(&site) > before,
        "nicht weitergecrawlt: {}",
        resumed.dump()
    );
    let m = manifest(&file);
    assert_eq!(m["state"], "Completed", "{m:?}");
    assert_eq!(m["end_reason"], "queue_empty", "{m:?}");
    assert_eq!(targets(&file), ("block".to_owned(), "1".to_owned()));
}

// spec: OUT-275
// acceptance: independent
// OUT-275 Fortsetzen: „Die Positivliste gilt jeweils aus dem aktuellen Aufruf“; Akzeptanz: „mit block läuft er weiter und
// lehnt private Ziele weiter ab“. Fortsetzen mit OPENSPIDER_PRIVATE_TARGETS=block (Umgebung statt Schalter, OUT-275
// Eingaben) ohne Positivliste: `eigen.test` löst auf Loopback auf und ist nicht gelistet → jede weitere URL endet als
// „Blocked (private target)“, die Fixture zählt keinen weiteren Request. Manifest: alle Läufe unter Schutz → block;
// im ersten Lauf galt eine Positivliste → private_targets_exceptions bleibt 1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_with_block_from_the_environment_uses_only_the_current_allow_list() {
    let site = site(SLOW).await;
    let env = Env::new();
    let (file, id) = paused_block_crawl(&env, &site).await;
    let requests = site.total_requests();
    let resumed = run_async(
        &env,
        resume_args(&id, &[]),
        vec![("OPENSPIDER_PRIVATE_TARGETS", "block")],
    )
    .await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_eq!(
        site.total_requests(),
        requests,
        "Positivliste des ersten Laufs wirkt beim Fortsetzen weiter: {}",
        resumed.dump()
    );
    assert!(blocked_rows(&file) >= 1, "keine URL als {BLOCKED}");
    assert_eq!(manifest(&file)["state"], "Completed");
    assert_eq!(targets(&file), ("block".to_owned(), "1".to_owned()));
}

// spec: OUT-275
// acceptance: independent
// OUT-275 Akzeptanz: „nach einem Lauf mit allow und Fortsetzen mit block steht allow“ (Regel „block, wenn jeder Lauf …
// unter Zielschutz stand“). Der zweite Lauf ist trotzdem geschützt: weitere Loopback-Ziele werden abgelehnt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_begun_with_allow_and_resumed_with_block_says_allow_but_is_protected() {
    let site = site(SLOW).await;
    let env = Env::new();
    let args = strings(&["--crawl", &site.url("/"), "--set", "speed.threads=1"]);
    let (file, id) = paused(&env, &site, args, 5).await;
    assert_eq!(targets(&file), ("allow".to_owned(), "0".to_owned()));
    let requests = site.total_requests();
    let resumed = run_async(
        &env,
        resume_args(&id, &strings(&["--private-targets", "block"])),
        vec![],
    )
    .await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_eq!(
        site.total_requests(),
        requests,
        "Loopback trotz block abgerufen"
    );
    assert!(blocked_rows(&file) >= 1, "keine URL als {BLOCKED}");
    assert_eq!(targets(&file), ("allow".to_owned(), "0".to_owned()));
}

// spec: OUT-275
// acceptance: independent
// OUT-275: private_targets_exceptions „1, wenn in mindestens einem Lauf eine Positivliste galt“ – auch wenn erst ein
// späterer Lauf sie hatte; private_targets bleibt allow, weil der erste Lauf ohne Schutz war. Die Positivliste des
// aktuellen Aufrufs wirkt: der gelistete Host wird beim Fortsetzen weiter abgerufen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_allow_list_in_a_later_protected_run_sets_exceptions_to_1() {
    let site = site(SLOW).await;
    let env = Env::new();
    let args = own_crawl_args(&env, &site, &[]);
    let (file, id) = paused(&env, &site, args, 5).await;
    assert_eq!(targets(&file), ("allow".to_owned(), "0".to_owned()));
    let before = page_request_count(&site);
    let resumed = run_async(&env, resume_args(&id, &block_with_list(&site)), vec![]).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert!(
        page_request_count(&site) > before,
        "gelisteter Host nicht weiter abgerufen"
    );
    assert_eq!(manifest(&file)["end_reason"], "queue_empty");
    assert_eq!(targets(&file), ("allow".to_owned(), "1".to_owned()));
}

// spec: OUT-275
// acceptance: independent
// OUT-275 Fortsetzen: „Beim Fortsetzen im CLI gilt die Proxy-Regel wie beim Start“; Proxy: „block zusammen mit einem
// wirksamen Proxy wird … vor dem Crawl abgelehnt (Exit-Code 2)“; wirksam ist im Modus „System“ (Standard, CRAWL-122)
// eine gesetzte, nicht leere Variable HTTP_PROXY, HTTPS_PROXY oder ALL_PROXY, „jeweils auch kleingeschrieben; NO_PROXY
// ändert daran nichts“. Nach den Ablehnungen bleibt der Crawl fortsetzbar.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_with_block_and_a_proxy_variable_exits_2_before_any_request() {
    let site = site(SLOW).await;
    let env = Env::new();
    let (file, id) = paused_block_crawl(&env, &site).await;
    let list = block_with_list(&site);
    // Port 9 auf Loopback: es lauscht nichts; ein Fehlverhalten könnte also nichts erreichen.
    assert_refused_before_any_request(
        &env,
        &site,
        &file,
        &id,
        &list,
        &[("HTTPS_PROXY", "http://127.0.0.1:9")],
        "HTTPS_PROXY",
    );
    assert_refused_before_any_request(
        &env,
        &site,
        &file,
        &id,
        &list,
        &[("all_proxy", "http://127.0.0.1:9"), ("NO_PROXY", "*")],
        "all_proxy mit NO_PROXY=*",
    );
    let resumed = run_async(&env, resume_args(&id, &list), vec![]).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_eq!(manifest(&file)["state"], "Completed");
}

// ---------------------------------------------------------------------------------------------------------
// 3 Ältere Crawl-Datei
// ---------------------------------------------------------------------------------------------------------

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

// spec: OUT-275
// spec: OUT-233
// acceptance: independent
// OUT-275: „Neue Manifest-Schlüssel (additiv nach OUT-233; NULL für Dateien, die sie nicht kennen)“; Klärung 8: „Fehlt
// der Schlüssel in einer Datei von vor diesem Eintrag, gilt der frühere Lauf als allow“. OUT-233: „Jeder Schlüssel …
// ist immer vorhanden“. Nach dem Öffnen (Migration) einer Kopie steht der Schlüssel im Manifest; als Wert lässt die Spec
// NULL (OUT-233-Regel für migrierte Dateien) oder allow (Klärung 8) zu, nie block (Unklarheit im Bericht).
#[test]
fn an_older_crawl_file_never_reads_as_block_after_opening() {
    let fixtures = [
        repo_root().join("tests/fixtures/crawl-files/schema-v2.ospider"),
        repo_root().join("tests/fixtures/migrations/schema-v7/crawl.ospider"),
    ];
    for src in fixtures {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("acc-s1d-old.ospider");
        std::fs::copy(&src, &copy).unwrap();
        {
            let _migrated = CrawlFile::open(&copy, OpenMode::ReadWrite)
                .unwrap_or_else(|e| panic!("{}: {e}", src.display()));
        }
        let m = manifest_opt(&copy);
        let pt = m
            .get("private_targets")
            .unwrap_or_else(|| panic!("{}: private_targets fehlt: {m:?}", src.display()));
        let ex = m
            .get("private_targets_exceptions")
            .unwrap_or_else(|| panic!("{}: private_targets_exceptions fehlt", src.display()));
        assert!(
            matches!(pt.as_deref(), None | Some("allow")),
            "{}: private_targets = {pt:?}",
            src.display()
        );
        assert!(
            matches!(ex.as_deref(), None | Some("0")),
            "{}: private_targets_exceptions = {ex:?}",
            src.display()
        );
        assert_eq!(m["read_api_version"].as_deref(), Some("1"));
        eprintln!(
            "{}: private_targets = {pt:?}, private_targets_exceptions = {ex:?}",
            src.display()
        );
    }
}

// ---------------------------------------------------------------------------------------------------------
// 4 MCP über STDIO
// ---------------------------------------------------------------------------------------------------------

struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
    next_id: u64,
}

struct Reply {
    is_error: bool,
    text: String,
}

/// `openspider mcp --allow crawl` mit `allow_private_targets = true` in der MCP-Konfiguration, bereinigte Umgebung.
fn spawn_mcp(env: &Env) -> Mcp {
    std::fs::write(
        env.home.path().join("mcp.toml"),
        "allow_private_targets = true\n",
    )
    .unwrap();
    let mut cmd = base_command(env);
    cmd.arg("mcp")
        .arg("--crawl-dir")
        .arg(env.crawls_dir())
        .args(["--allow", "crawl"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().expect("openspider mcp startbar");
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut mcp = Mcp {
        child,
        stdin: Some(stdin),
        rx,
        next_id: 1,
    };
    let init = mcp.request(
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "abnahme-s1d", "version": "0"}}),
    );
    assert!(init.get("result").is_some(), "initialize: {init}");
    mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    mcp
}

impl Mcp {
    fn send(&mut self, v: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin offen");
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .rx
                .recv_timeout(WAIT)
                .unwrap_or_else(|_| panic!("keine Antwort auf {method}"));
            let v: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("stdout-Zeile ist kein JSON ({e}): {line}"));
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> Reply {
        let start = Instant::now();
        loop {
            let v = self.request("tools/call", json!({"name": tool, "arguments": args}));
            let result = v
                .get("result")
                .unwrap_or_else(|| panic!("JSON-RPC-Fehler statt Werkzeugergebnis: {v}"));
            let text = result["content"]
                .as_array()
                .map(|b| {
                    b.iter()
                        .filter_map(|x| x["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            let reply = Reply {
                is_error: result["isError"] == json!(true),
                text,
            };
            // „busy“ (der Crawl schließt gerade ab) ist wiederholbar.
            if !(reply.is_error && reply.text.starts_with("busy:"))
                || start.elapsed() > Duration::from_secs(30)
            {
                return reply;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn state(&mut self, id: &str) -> String {
        let r = self.call("crawl_status", json!({"crawl_id": id}));
        assert!(!r.is_error, "crawl_status: {}", r.text);
        let v: Value = serde_json::from_str(&r.text).unwrap_or_else(|e| panic!("{e}: {}", r.text));
        v["summary"]["state"].as_str().unwrap().to_owned()
    }

    fn wait_state(&mut self, id: &str, want: &str) {
        let start = Instant::now();
        loop {
            let s = self.state(id);
            if s == want {
                return;
            }
            assert!(
                start.elapsed() < WAIT,
                "Crawl {id}: {want} nicht erreicht (zuletzt {s})"
            );
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    fn close(mut self) {
        drop(self.stdin.take());
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(20) {
                let _ = self.child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.wait();
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// spec: OUT-275
// spec: AGENT-020
// acceptance: independent
// OUT-275 Fortsetzen: „über MCP (resume_crawl, unabhängig von allow_private_targets)“; Klärung 7: „MCP (STDIO und in der
// App) setzt geschützt fort, unabhängig von allow_private_targets“; Akzeptanz: „Fortsetzen … über MCP resume_crawl (auch
// mit allow_private_targets = true): private Ziele werden weiter abgelehnt … (Fixture-Server zählt 0 Requests an private
// Ziele)“. MCP hat keine Positivliste: `eigen.test` (Loopback) wird abgelehnt. Manifest: alle Läufe geschützt → block.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_resumes_a_block_crawl_protected_even_with_allow_private_targets() {
    let site = site(SLOW).await;
    let env = Env::new();
    let (file, id) = paused_block_crawl(&env, &site).await;
    let requests = site.total_requests();
    let mut mcp = spawn_mcp(&env);
    assert_eq!(mcp.state(&id), "Paused");
    let r = mcp.call("resume_crawl", json!({"crawl_id": id}));
    assert!(
        !r.is_error,
        "resume_crawl abgelehnt (Klärung 7: MCP setzt geschützt fort): {}",
        r.text
    );
    mcp.wait_state(&id, "Completed");
    mcp.close();
    assert_eq!(
        site.total_requests(),
        requests,
        "MCP hat ein privates Ziel abgerufen"
    );
    assert!(blocked_rows(&file) >= 1, "keine URL als {BLOCKED}");
    assert_eq!(targets(&file).0, "block");
}

// spec: OUT-275
// spec: AGENT-020
// acceptance: independent
// Klärung 8: „Ein MCP-Crawl mit allow_private_targets = true zählt als allow“; Akzeptanz: „nach einem Lauf mit allow und
// Fortsetzen mit block steht allow“. Das Fortsetzen im CLI mit block ist geschützt (0 weitere Requests an Loopback).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_mcp_crawl_with_allow_private_targets_counts_as_allow_after_a_block_resume() {
    let site = site(SLOW).await;
    let env = Env::new();
    let mut mcp = spawn_mcp(&env);
    let r = mcp.call(
        "start_crawl",
        json!({"url": site.url("/"), "overrides": {"speed.threads": 1}}),
    );
    assert!(!r.is_error, "start_crawl: {}", r.text);
    let v: Value = serde_json::from_str(&r.text).unwrap();
    let id = v["summary"]["crawl_id"].as_str().unwrap().to_owned();
    wait_until("Seitenabrufe", WAIT, || page_request_count(&site) >= 5);
    assert!(!mcp.call("pause_crawl", json!({"crawl_id": id})).is_error);
    mcp.wait_state(&id, "Paused");
    mcp.close();
    let (file, _) = only_file(&env);
    assert_eq!(
        targets(&file).0,
        "allow",
        "MCP-Crawl mit allow_private_targets = true"
    );
    let requests = site.total_requests();
    let resumed = run_async(
        &env,
        resume_args(&id, &strings(&["--private-targets", "block"])),
        vec![],
    )
    .await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_eq!(
        site.total_requests(),
        requests,
        "Loopback trotz block abgerufen"
    );
    assert_eq!(targets(&file), ("allow".to_owned(), "0".to_owned()));
}
