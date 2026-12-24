// acceptance: independent
//! Unabhängige Abnahmetests Paket S4a von außen: Musterdeckel (01 CRAWL-152) über das Binary `openspider`, gezählt am
//! Request-Log der Testsite und an der Leseschnittstelle der Crawl-Datei (CRAWL-153, CRAWL-154).
//!
//! Erwartungswerte stammen ausschließlich aus der Spezifikation und den Fixtures dieser Datei. Die Fixtures entstehen zur
//! Laufzeit als `scenario.toml` in einem Temp-Ordner; alle Hosts liegen unter `.test` und werden per `--resolve` auf die
//! Testsite auf Loopback gelenkt.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::{resolve, Env, Run};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};

const WAIT: Duration = Duration::from_secs(60);
const CAP_50: &str = "limits.max_urls_per_pattern=50";
/// Muster von `/liste/<n>`.
const LIST: &str = "site.test/liste/{n}";

// ---------------------------------------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------------------------------------

struct Fixture {
    site: TestSite,
    _dir: tempfile::TempDir,
}

#[derive(Default)]
struct Scenario {
    toml: String,
}

impl Scenario {
    fn route(&mut self, path: &str, content_type: &str, body: &str, delay_ms: u64) {
        let body = body
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n");
        self.toml.push_str(&format!(
            "[[route]]\nhost = \"site.test\"\npath = \"{path}\"\ncontent_type = \"{content_type}\"\nbody = \"{body}\"\n"
        ));
        if delay_ms > 0 {
            self.toml.push_str(&format!("delay_ms = {delay_ms}\n"));
        }
        self.toml.push('\n');
    }

    fn page(&mut self, path: &str, links: &[String], delay_ms: u64) {
        let body: String = links
            .iter()
            .map(|l| format!("<p><a href=\"{l}\">x</a></p>"))
            .collect();
        self.route(
            path,
            "text/html; charset=utf-8",
            &format!(
                "<!doctype html><html><head><title>{path}</title></head><body>{body}</body></html>"
            ),
            delay_ms,
        );
    }

    async fn serve(self) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("scenario.toml"), self.toml).unwrap();
        let site = TestSite::start_dir_with(
            dir.path().to_path_buf(),
            SiteOptions {
                port: 0,
                log_requests: true,
            },
        )
        .await
        .expect("Testsite startbar");
        Fixture { site, _dir: dir }
    }
}

fn range(prefix: &str, r: std::ops::RangeInclusive<u32>) -> Vec<String> {
    r.map(|i| format!("{prefix}{i}")).collect()
}

fn plain_pages() -> Vec<String> {
    (b'a'..b'a' + 20)
        .map(|b| format!("/info/{}", char::from(b)))
        .collect()
}

/// 500 Seiten `/liste/<n>`, die auf die nächsten zehn verlinken, und 20 gewöhnliche Seiten.
async fn trap() -> Fixture {
    let mut s = Scenario::default();
    let mut first = range("/liste/", 1..=10);
    first.extend(plain_pages());
    s.page("/", &first, 0);
    for i in 1..=500u32 {
        s.page(
            &format!("/liste/{i}"),
            &range("/liste/", (i + 1).min(500)..=(i + 10).min(500)),
            0,
        );
    }
    for p in plain_pages() {
        s.page(&p, &["/".into()], 0);
    }
    s.serve().await
}

/// Kette `/liste/<n>` → n+1, n+2 mit Verzögerung; 90 Seiten.
async fn slow_chain(delay_ms: u64) -> Fixture {
    let mut s = Scenario::default();
    s.page("/", &["/liste/1".into()], 0);
    for i in 1..=90u32 {
        s.page(
            &format!("/liste/{i}"),
            &range("/liste/", (i + 1).min(90)..=(i + 2).min(90)),
            delay_ms,
        );
    }
    s.serve().await
}

fn requests(site: &TestSite) -> Vec<String> {
    site.requests()
        .into_iter()
        .map(|r| r.path_and_query)
        .collect()
}

fn list_requests(site: &TestSite) -> Vec<String> {
    requests(site)
        .into_iter()
        .filter(|p| p.starts_with("/liste/"))
        .collect()
}

fn distinct(v: &[String]) -> BTreeSet<String> {
    v.iter().cloned().collect()
}

// ---------------------------------------------------------------------------------------------------------
// Aufrufe
// ---------------------------------------------------------------------------------------------------------

fn scrubbed(env: &Env) -> Command {
    let mut cmd = env.command();
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy().into_owned();
        let ours = k == "OPENSPIDER_HOME" || k == "OPENSPIDER_SECRET_STORE";
        let proxy = matches!(
            k.to_ascii_uppercase().as_str(),
            "HTTP_PROXY" | "HTTPS_PROXY" | "ALL_PROXY" | "NO_PROXY"
        );
        if (k.starts_with("OPENSPIDER_") && !ours) || proxy {
            cmd.env_remove(&k);
        }
    }
    cmd
}

async fn run(env: &Env, args: Vec<String>) -> Run {
    let mut cmd = scrubbed(env);
    cmd.args(&args);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

fn with_sets(site: &TestSite, head: &[&str], sets: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = head.iter().map(|s| (*s).to_owned()).collect();
    v.push("--resolve".into());
    v.push(resolve(site));
    for s in sets {
        v.push("--set".into());
        v.push((*s).to_owned());
    }
    v
}

fn spider(site: &TestSite, sets: &[&str]) -> Vec<String> {
    with_sets(site, &["--crawl", "http://site.test/"], sets)
}

fn only_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

fn id_of(path: &Path) -> String {
    path.file_stem().unwrap().to_string_lossy().into_owned()
}

fn int(path: &Path, sql: &str) -> i64 {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .conn()
        .query_row(sql, [], |r| r.get(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn key(path: &Path, name: &str) -> Option<String> {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row(
            &format!("SELECT value FROM q_manifest WHERE key = '{name}'"),
            [],
            |r| r.get(0),
        )
        .unwrap()
}

/// Belege als (Signal, Muster, aufgenommen, abgewiesen).
fn evidence(path: &Path) -> Vec<(String, String, i64, i64)> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = file
        .conn()
        .prepare("SELECT signal, pattern, admitted, rejected FROM q_trap_evidence ORDER BY pattern")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn cap(pattern: &str, admitted: i64, rejected: i64) -> (String, String, i64, i64) {
    ("cap".into(), pattern.into(), admitted, rejected)
}

/// WARN-Zeilen aller Logdateien (JSON), die `needle` enthalten.
fn warnings(env: &Env, needle: &str) -> Vec<String> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(env.home.path().join("logs")).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        v.extend(
            text.lines()
                .filter(|l| l.to_ascii_uppercase().contains("\"WARN\"") && l.contains(needle))
                .map(str::to_owned),
        );
    }
    v
}

// ---------------------------------------------------------------------------------------------------------
// 1 Deckel gegen das Request-Log
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fifty_of_five_hundred_pages_are_requested_and_everything_else_is_crawled() {
    for threads in ["speed.threads=1", "speed.threads=10"] {
        let fx = trap().await;
        let env = Env::new();
        let mut args = spider(&fx.site, &[threads, CAP_50]);
        args.extend(["--log-format".into(), "json".into()]);
        let r = run(&env, args).await;
        assert_eq!(r.code, 0, "{}", r.dump());
        let path = only_file(&env);
        let got = list_requests(&fx.site);
        assert_eq!(got.len(), 50, "{threads}");
        assert_eq!(distinct(&got).len(), 50, "{threads}: doppelte Anfragen");
        let info: Vec<String> = requests(&fx.site)
            .into_iter()
            .filter(|p| p.starts_with("/info/"))
            .collect();
        assert_eq!(distinct(&info), distinct(&plain_pages()), "{threads}");

        let e = evidence(&path);
        assert_eq!(e.len(), 1, "{e:?}");
        let rejected = e[0].3;
        assert_eq!(e[0], cap(LIST, 50, rejected));
        assert!(rejected > 0);
        if threads == "speed.threads=1" {
            // Aufgenommen sind 1 … 50; 50 verlinkt bis 60: abgewiesen 51 … 60.
            assert_eq!(distinct(&got), distinct(&range("/liste/", 1..=50)));
            assert_eq!(rejected, 10);
        }
        assert_eq!(
            key(&path, "discarded_pattern_cap"),
            Some(rejected.to_string())
        );
        assert_eq!(key(&path, "trap_patterns").as_deref(), Some("1"));
        assert_eq!(key(&path, "restricted").as_deref(), Some("1"));
        assert_eq!(key(&path, "completeness").as_deref(), Some("complete"));
        assert_eq!(key(&path, "end_reason").as_deref(), Some("queue_empty"));

        // Nachtrag 7: je neuem Beleg eine `warn`-Zeile, kein Ereignis in der Crawl-Datei.
        let w = warnings(&env, "/liste/");
        assert_eq!(w.len(), 1, "{w:#?}");
        assert_eq!(
            int(
                &path,
                "SELECT count(*) FROM crawl_events WHERE message LIKE '%/liste/%'"
            ),
            0
        );
    }
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cap_of_zero_leaves_the_request_log_as_it_was() {
    let mut logs = Vec::new();
    for sets in [
        &["speed.threads=1"][..],
        &["speed.threads=1", "limits.max_urls_per_pattern=0"][..],
        &[
            "speed.threads=1",
            "limits.max_urls_per_pattern=0",
            "limits.pattern_rules=.*/info/.*",
            "limits.pattern_exempt_sitemap_urls=true",
        ][..],
    ] {
        let fx = trap().await;
        let env = Env::new();
        let r = run(&env, spider(&fx.site, sets)).await;
        assert_eq!(r.code, 0, "{}", r.dump());
        let path = only_file(&env);
        assert!(evidence(&path).is_empty());
        assert_eq!(key(&path, "discarded_pattern_cap").as_deref(), Some("0"));
        assert_eq!(key(&path, "restricted").as_deref(), Some("0"));
        assert_eq!(distinct(&list_requests(&fx.site)).len(), 500);
        logs.push(requests(&fx.site));
    }
    assert_eq!(logs[0], logs[1], "Deckel 0 gegen Schlüssel nicht gesetzt");
    assert_eq!(logs[0], logs[2], "Deckel 0 mit übrigen Schlüsseln");
}

// spec: CRAWL-152
// spec: CRAWL-028
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_of_two_hundred_urls_of_one_pattern_is_fetched_completely() {
    let fx = trap().await;
    let env = Env::new();
    let list = env.work.path().join("liste.txt");
    let text: String = range("http://site.test/liste/", 1..=200)
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&list, text).unwrap();
    let args = with_sets(
        &fx.site,
        &["--crawl-list", &list.to_string_lossy()],
        &[CAP_50],
    );
    let r = run(&env, args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(
        distinct(&list_requests(&fx.site)),
        distinct(&range("/liste/", 1..=200))
    );
    let path = only_file(&env);
    assert_eq!(key(&path, "discarded_pattern_cap").as_deref(), Some("0"));
    assert_eq!(key(&path, "restricted").as_deref(), Some("0"));
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_hundred_sitemap_urls_are_capped_unless_exempt() {
    for (exempt, want) in [("false", 50usize), ("true", 200)] {
        let mut s = Scenario::default();
        s.page("/", &["/info/a".into()], 0);
        s.page("/info/a", &[], 0);
        s.route("/robots.txt", "text/plain", "User-agent: *\nAllow: /\n", 0);
        let locs: String = range("http://site.test/liste/", 1..=200)
            .iter()
            .map(|l| format!("<url><loc>{l}</loc></url>"))
            .collect();
        s.route(
            "/sitemap.xml",
            "application/xml",
            &format!(
                "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{locs}</urlset>"
            ),
            0,
        );
        let fx = s.serve().await;
        let env = Env::new();
        let set = format!("limits.pattern_exempt_sitemap_urls={exempt}");
        let r = run(
            &env,
            spider(
                &fx.site,
                &[
                    CAP_50,
                    &set,
                    "sitemaps.urls=http://site.test/sitemap.xml",
                    "speed.threads=1",
                ],
            ),
        )
        .await;
        assert_eq!(r.code, 0, "{}", r.dump());
        let path = only_file(&env);
        assert_eq!(list_requests(&fx.site).len(), want, "exempt = {exempt}");
        assert_eq!(
            int(
                &path,
                "SELECT count(*) FROM q_sitemap_urls WHERE address LIKE '%/liste/%'"
            ),
            200,
            "exempt = {exempt}"
        );
        let e = evidence(&path);
        if exempt == "true" {
            assert!(e.is_empty(), "{e:?}");
        } else {
            assert_eq!(e, vec![cap(LIST, 50, 150)]);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// 2 Ungültige Werte
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-152
// spec: OUT-186
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn values_out_of_range_and_broken_patterns_exit_with_2_before_the_crawl() {
    let mut s = Scenario::default();
    s.page("/", &[], 0);
    let fx = s.serve().await;
    for bad in [
        "limits.pattern_id_min_length=4",
        "limits.pattern_id_min_length=7",
        "limits.pattern_id_min_length=65",
        "limits.max_urls_per_pattern=-1",
        "limits.max_urls_per_pattern=viele",
        "limits.pattern_rules=https://site.test/(",
        "limits.pattern_exempt_sitemap_urls=vielleicht",
    ] {
        let env = Env::new();
        let r = run(&env, spider(&fx.site, &[bad])).await;
        assert_eq!(r.code, 2, "{bad}: {}", r.dump());
        assert!(
            r.stderr.contains(bad.split('=').next().unwrap()),
            "{bad}: Meldung nennt den Schlüssel nicht: {}",
            r.dump()
        );
        assert!(env.crawl_files().is_empty(), "{bad}: Crawl-Datei angelegt");
    }
    assert_eq!(fx.site.requests().len(), 0, "Anfragen trotz Exit 2");

    // Dasselbe aus einer Konfigurationsdatei.
    let env = Env::new();
    let file = env.work.path().join("deckel.osconfig");
    std::fs::write(&file, "[limits]\npattern_id_min_length = 4\n").unwrap();
    let mut args = spider(&fx.site, &[]);
    args.extend(["--config".into(), file.to_string_lossy().into_owned()]);
    let r = run(&env, args).await;
    assert_eq!(r.code, 2, "{}", r.dump());

    for good in [
        "limits.pattern_id_min_length=8",
        "limits.pattern_id_min_length=64",
        "limits.max_urls_per_pattern=1",
    ] {
        let env = Env::new();
        let r = run(&env, spider(&fx.site, &[good])).await;
        assert_eq!(r.code, 0, "{good}: {}", r.dump());
    }
}

// ---------------------------------------------------------------------------------------------------------
// 3 Strg+C, Fortsetzen, Absturz
// ---------------------------------------------------------------------------------------------------------

fn spawn(env: &Env, args: Vec<String>) -> Child {
    let mut cmd = scrubbed(env);
    cmd.args(args).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().expect("openspider startbar")
}

fn interrupt(child: &Child) {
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
        // SAFETY: Prozessgruppe eines eigenen Kindprozesses (CREATE_NEW_PROCESS_GROUP in `spawn`).
        let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) };
        assert_ne!(sent, 0, "Strg+Untbr nicht zustellbar");
    }
}

async fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < WAIT, "Wartepunkt nicht erreicht: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_child(mut child: Child) -> Option<i32> {
    tokio::task::spawn_blocking(move || child.wait().unwrap().code())
        .await
        .unwrap()
}

fn resume(site: &TestSite, id: &str, sets: &[&str]) -> Vec<String> {
    with_sets(site, &["--load-crawl", id, "--resume"], sets)
}

// spec: CRAWL-152
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ctrl_c_and_resume_admit_fifty_in_total_or_eighty_with_a_raised_cap() {
    // Kette n → n+1, n+2. Deckel 50: aufgenommen 1 … 50, abgewiesen 51, 52. In der Pause auf 80 erhöht: aufgenommen
    // 1 … 80, abgewiesen 81, 82.
    for (raise, last) in [(None, 50u32), (Some("limits.max_urls_per_pattern=80"), 80)] {
        let fx = slow_chain(60).await;
        let env = Env::new();
        let mut args = spider(&fx.site, &["speed.threads=1", CAP_50]);
        args.extend(["--log-format".into(), "json".into()]);
        let child = spawn(&env, args);
        wait_until("20 Seiten", || list_requests(&fx.site).len() >= 20).await;
        interrupt(&child);
        assert_eq!(wait_child(child).await, Some(130));
        let path = only_file(&env);
        assert_eq!(key(&path, "state").as_deref(), Some("Paused"));
        assert!(
            list_requests(&fx.site).len() < 45,
            "Voraussetzung: vor dem Deckel pausiert"
        );

        let sets: Vec<&str> = raise.into_iter().collect();
        let mut args = resume(&fx.site, &id_of(&path), &sets);
        args.extend(["--log-format".into(), "json".into()]);
        let r = run(&env, args).await;
        assert_eq!(r.code, 0, "{}", r.dump());
        assert_eq!(
            list_requests(&fx.site),
            range("/liste/", 1..=last),
            "jede Seite genau einmal"
        );
        assert_eq!(evidence(&path), vec![cap(LIST, i64::from(last), 2)]);
        assert_eq!(key(&path, "discarded_pattern_cap").as_deref(), Some("2"));
        let w = warnings(&env, "/liste/");
        assert_eq!(w.len(), 1, "ein Beleg, eine Zeile: {w:#?}");
    }
}

// spec: CRAWL-152
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_neither_loses_nor_doubles_slots() {
    // Wie oben, aber der Prozess wird hart beendet. Seiten der letzten zwei Sekunden dürfen erneut abgerufen werden
    // (CRAWL-125); die Menge der aufgenommenen URLs bleibt 1 … 50.
    let fx = slow_chain(200).await;
    let env = Env::new();
    let mut child = spawn(&env, spider(&fx.site, &["speed.threads=1", CAP_50]));
    wait_until("25 Seiten", || list_requests(&fx.site).len() >= 25).await;
    child.kill().unwrap();
    let _ = wait_child(child).await;
    let before = list_requests(&fx.site).len();
    assert!(before < 50, "Voraussetzung: vor dem Deckel beendet");
    let path = only_file(&env);
    // OUT-228: Erst ohne aktuellen Heartbeat gilt der Crawl als unterbrochen.
    wait_until("unterbrochen", || {
        key(&path, "completeness").as_deref() == Some("interrupted")
    })
    .await;
    let stored = int(
        &path,
        "SELECT count(*) FROM q_urls WHERE crawled = 1 AND address LIKE '%/liste/%'",
    );
    assert!(stored > 0, "Voraussetzung: etwas war gespeichert");

    let r = run(&env, resume(&fx.site, &id_of(&path), &[])).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(
        distinct(&list_requests(&fx.site)),
        distinct(&range("/liste/", 1..=50))
    );
    assert_eq!(
        int(
            &path,
            "SELECT count(*) FROM q_urls WHERE crawled = 1 AND address LIKE '%/liste/%'"
        ),
        50
    );
    assert_eq!(evidence(&path), vec![cap(LIST, 50, 2)]);
    assert_eq!(key(&path, "discarded_pattern_cap").as_deref(), Some("2"));
}

// spec: CRAWL-152
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_after_the_first_rejection_keeps_one_evidence_and_the_full_pattern() {
    // `/` verlinkt `/liste/1` … `/8` (Deckel 5: 6, 7, 8 abgewiesen) und danach die langsame Kette `/s/a` … `/s/l`, deren
    // letzte Seite `/liste/7` und `/liste/9` verlinkt. Der Absturz fällt in die Kette, mehr als 2 s nach den Listen.
    let mut s = Scenario::default();
    let mut first = range("/liste/", 1..=8);
    first.push("/s/a".into());
    s.page("/", &first, 0);
    for i in 1..=9 {
        s.page(&format!("/liste/{i}"), &[], 0);
    }
    for b in b'a'..b'l' {
        s.page(
            &format!("/s/{}", char::from(b)),
            &[format!("/s/{}", char::from(b + 1))],
            500,
        );
    }
    s.page("/s/l", &["/liste/7".into(), "/liste/9".into()], 500);
    let fx = s.serve().await;
    let env = Env::new();
    let sets = ["speed.threads=1", "limits.max_urls_per_pattern=5"];
    let mut args = spider(&fx.site, &sets);
    args.extend(["--log-format".into(), "json".into()]);
    let mut child = spawn(&env, args);
    wait_until("/s/g", || requests(&fx.site).iter().any(|p| p == "/s/g")).await;
    child.kill().unwrap();
    let _ = wait_child(child).await;
    assert!(
        !requests(&fx.site).iter().any(|p| p == "/s/l"),
        "Voraussetzung: Absturz in der Kette"
    );
    let path = only_file(&env);
    wait_until("unterbrochen", || {
        key(&path, "completeness").as_deref() == Some("interrupted")
    })
    .await;
    assert_eq!(evidence(&path).len(), 1, "Beleg beim Crawl geschrieben");
    let r = run(&env, resume(&fx.site, &id_of(&path), &[])).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(list_requests(&fx.site), range("/liste/", 1..=5));
    // 6, 7, 8 und neu 9
    assert_eq!(evidence(&path), vec![cap(LIST, 5, 4)]);
    assert_eq!(key(&path, "discarded_pattern_cap").as_deref(), Some("4"));
}
