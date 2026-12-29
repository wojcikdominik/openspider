// acceptance: independent
//! Unabhängige Abnahme CRAWL-001, Klarstellung vom 29.12.2026 „Zugangsdaten in der Start-URL“: Kommandozeile, geplante
//! Aufgabe und `openspider mcp`.
//!
//! Erwartungen allein aus 01 CRAWL-001 und CRAWL-117, 06 OUT-187 und OUT-225. Gesucht wird das Geheimnis in allen Tabellen und in den
//! Bytes der Crawl-Datei, im ganzen Datenordner (Protokoll, Register, Aufgabenhistorie), in Exporten und in der Ausgabe.

mod acceptance_start_url_support;
mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use acceptance_start_url_support::*;
use common::{file_names, resolve, site, Env, Run};
use os_sched::history::HistoryStore;
use os_sched::tasks::{CrawlSpec, Execution, Notify, Output, Schedule, Source, Task, TaskStore};
use os_testsite::TestSite;
use serde_json::{json, Value};

/// Zeilen auf stderr, die das Entfernen der Zugangsdaten melden. Das Protokoll wiederholt dort jede Meldung mit einem
/// Zeitstempel davor; diese Zeilen zählen nicht.
fn hints(run: &Run) -> Vec<&str> {
    run.stderr
        .lines()
        .filter(|l| !l.starts_with(|c: char| c.is_ascii_digit()))
        .filter(|l| {
            let l = l.to_lowercase();
            l.contains("zugangsdaten") && l.contains("entfernt")
        })
        .collect()
}

fn assert_one_hint(run: &Run) {
    let hints = hints(run);
    assert_eq!(hints.len(), 1, "genau ein Hinweis erwartet\n{}", run.dump());
    assert!(
        hints[0].to_lowercase().contains("authentifizierung"),
        "der Hinweis nennt nicht, wo Anmeldungen eingestellt werden: {}",
        hints[0]
    );
}

fn args(source: &[&str], site: &TestSite) -> Vec<String> {
    let mut all: Vec<String> = source.iter().map(|s| (*s).to_string()).collect();
    let resolve = resolve(site);
    all.extend(
        [
            "--resolve",
            resolve.as_str(),
            "--set",
            "threads=1",
            "--set",
            "robots.retries=0",
            "--set",
            "extraction.store_html=true",
            "--set",
            "extraction.http_headers=true",
        ]
        .map(str::to_string),
    );
    all
}

struct Crawled {
    env: Env,
    site: TestSite,
    run: Run,
    file: PathBuf,
}

async fn crawl(source: &[&str]) -> Crawled {
    let env = Env::new();
    let site = site(FIXTURE).await;
    let run = env.run_async(args(source, &site)).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{}", run.dump());
    Crawled {
        file: files[0].clone(),
        env,
        site,
        run,
    }
}

impl Crawled {
    /// Kein Text aus `needles` in Datei, Datenordner, Arbeitsordner, Ausgabe und Anfragen.
    fn assert_clean(&self, needles: &[&str]) {
        assert_eq!(columns_with(&self.file, needles), Vec::<String>::new());
        for dir in [self.env.home.path(), self.env.work.path()] {
            assert_eq!(files_with(dir, needles), Vec::<String>::new());
        }
        let sent = format!("{:?}", self.site.requests());
        for needle in needles {
            assert!(!self.run.dump().contains(needle), "{}", self.run.dump());
            assert!(!sent.contains(needle), "an die Website gesendet: {sent}");
        }
    }

    fn assert_never_signed_in(&self) {
        for r in self.site.requests() {
            assert!(r.header_values("authorization").is_empty(), "{r:?}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Kommandozeile

// spec: CRAWL-001
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_reach_neither_file_nor_log_nor_exports_nor_the_website() {
    let start = with_credentials("http://site.test/");
    let c = crawl(&[
        "--crawl",
        start.as_str(),
        "--save-crawl",
        "--output-folder",
        "out",
        "--export-tabs",
        "Internal:All,Response Codes:All,Page Titles:All",
        "--bulk-export",
        "Links:All Inlinks,Links:All Outlinks",
        "--save-report",
        "Crawl Overview,Redirects:Redirect Chains",
    ])
    .await;
    assert!(
        file_names(&c.env.out()).len() >= 6,
        "Voraussetzung: Exporte\n{}",
        c.run.dump()
    );
    c.assert_clean(&NEEDLES);
    c.assert_never_signed_in();
    assert_one_hint(&c.run);
    assert_eq!(start_url(&c.file), "http://site.test/");
    // Es ist derselbe Crawl wie ohne Zugangsdaten.
    let plain = crawl(&["--crawl", "http://site.test/"]).await;
    assert_eq!(hints(&plain.run), Vec::<&str>::new());
    assert_eq!(crawled(&c.file), crawled(&plain.file));
    assert!(crawled(&c.file).contains(&"http://site.test/c.html".to_string()));
}

// spec: CRAWL-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_spelling_of_the_login_is_removed() {
    for (start, clean, needles) in [
        (
            "http://nur-name-002@site.test/a.html",
            "http://site.test/a.html",
            &["nur-name-002"][..],
        ),
        (
            "http://leer-name-003:@site.test/a.html",
            "http://site.test/a.html",
            &["leer-name-003"][..],
        ),
        (
            "http://:nur-kennwort-004@site.test/a.html",
            "http://site.test/a.html",
            &["nur-kennwort-004"][..],
        ),
        // Prozentkodiert: weder die eingegebene noch die lesbare Form.
        (
            "http://n%40me-005:ge%3Aheim%2F005@site.test/a.html",
            "http://site.test/a.html",
            &["n%40me-005", "n@me-005", "ge%3Aheim%2F005", "ge:heim/005"][..],
        ),
        // Ein unkodiertes `@` im Kennwort: Erst das letzte trennt den Host ab (WHATWG).
        (
            "http://name-006:teil-006@rest-006@site.test/a.html",
            "http://site.test/a.html",
            &["name-006", "teil-006", "rest-006"][..],
        ),
        (
            "  HTTP://Name-007:Wort-007@SITE.TEST:80/a.html  ",
            "http://site.test/a.html",
            &["Name-007", "name-007", "Wort-007", "wort-007"][..],
        ),
        // Das `@` im Pfad bleibt, das vor dem Host geht.
        (
            "http://name-008:wort-008@site.test/@profil/a@b.html",
            "http://site.test/@profil/a@b.html",
            &["name-008", "wort-008"][..],
        ),
    ] {
        let c = crawl(&["--crawl", start]).await;
        assert_eq!(start_url(&c.file), clean, "{start}");
        assert!(
            crawled(&c.file).contains(&clean.to_string()),
            "{start}: {:?}",
            crawled(&c.file)
        );
        c.assert_clean(needles);
        c.assert_never_signed_in();
        assert_one_hint(&c.run);
    }
}

// spec: CRAWL-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_at_sign_in_path_or_query_is_no_login() {
    for start in [
        "http://site.test/@profil/a@b.html",
        "http://site.test/a.html?mail=name:wort@example.com",
    ] {
        let c = crawl(&["--crawl", start]).await;
        assert_eq!(start_url(&c.file), start);
        assert_eq!(hints(&c.run), Vec::<&str>::new(), "{}", c.run.dump());
    }
}

// Ohne Schema darf `name:kennwort@host` abgewiesen werden; das Kennwort bleibt in keinem Fall liegen. Abgewiesene Eingaben legen keinen Crawl an.
// spec: CRAWL-001
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_inputs_do_not_repeat_the_password() {
    let site = site(FIXTURE).await;
    for (start, must_fail) in [
        (format!("ftp://{NAME}:{SECRET}@site.test/"), true),
        (format!("http://{NAME}:{SECRET}@/a.html"), true),
        (format!("http://{NAME}:{SECRET}@si te.test/"), true),
        (format!("http://{NAME}:{SECRET}@site.test:99999/"), true),
        (format!("{NAME}:{SECRET}@site.test/a.html"), false),
    ] {
        let env = Env::new();
        let run = env.run_async(args(&["--crawl", &start], &site)).await;
        if must_fail {
            assert_ne!(run.code, 0, "{start}: {}", run.dump());
        }
        if run.code != 0 {
            assert_eq!(env.crawl_files(), Vec::<PathBuf>::new(), "{start}");
        }
        assert!(!run.dump().contains(SECRET), "{start}: {}", run.dump());
        assert_eq!(
            files_with(env.home.path(), &[SECRET, BASIC]),
            Vec::<String>::new(),
            "{start}"
        );
    }
}

// spec: CRAWL-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_url_that_is_a_sitemap_loses_the_login_too() {
    let start = with_credentials("http://site.test/karte.xml");
    let c = crawl(&["--crawl", start.as_str()]).await;
    assert_eq!(start_url(&c.file), "http://site.test/karte.xml");
    c.assert_clean(&NEEDLES);
    c.assert_never_signed_in();
    assert_one_hint(&c.run);
    assert!(c.site.requests().iter().any(|r| r.path() == "/karte.xml"));
}

// `--crawl-sitemap` ist die Kurzform für `--crawl-list <Sitemap-URL>` (OUT-183), beide nennen dieselbe Listenquelle.
// spec: CRAWL-001
// spec: OUT-183
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sitemap_as_list_source_loses_the_login_too() {
    let source = with_credentials("http://site.test/karte.xml");
    for option in ["--crawl-sitemap", "--crawl-list"] {
        let c = crawl(&[option, source.as_str()]).await;
        c.assert_clean(&NEEDLES);
        c.assert_never_signed_in();
        assert_one_hint(&c.run);
        assert!(
            crawled(&c.file).contains(&"http://site.test/nur-karte.html".to_string()),
            "{option}: {:?}",
            crawled(&c.file)
        );
    }
}

// spec: CRAWL-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_entries_and_links_on_pages_stay_as_they_are() {
    let env = Env::new();
    let site = site(FIXTURE).await;
    let list = env.work.path().join("liste.txt");
    let entry = "http://listenname:listen-geheim-001@site.test/a.html";
    std::fs::write(&list, format!("{entry}\nhttp://site.test/b.html\n")).unwrap();
    let list = list.to_string_lossy().into_owned();
    let run = env
        .run_async(args(&["--crawl-list", list.as_str()], &site))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(hints(&run), Vec::<&str>::new(), "{}", run.dump());
    let file = env.crawl_files().remove(0);
    let found = columns_with(&file, &["listenname:listen-geheim-001@site.test/a.html"]);
    assert!(
        found.iter().any(|c| c.starts_with("urls.")),
        "Eintrag der Liste verändert: {found:?}"
    );

    // Ein Link mit Zugangsdaten bleibt, während die der Start-URL verschwinden.
    let start = with_credentials("http://site.test/mit-link.html");
    let c = crawl(&["--crawl", start.as_str()]).await;
    let found = columns_with(&c.file, &["linkname:link-geheim-001@site.test/a.html"]);
    assert!(
        found.iter().any(|c| c.starts_with("urls.")),
        "Link verändert: {found:?}"
    );
    assert_eq!(columns_with(&c.file, &NEEDLES), Vec::<String>::new());
    assert_one_hint(&c.run);
}

// spec: CRAWL-001
// spec: CRAWL-117
// spec: OUT-187
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_login_from_the_settings_still_works_and_wins_over_the_address() {
    // Base64 von `profilname:profil-geheim-001`.
    const PROFILE: &str = "Basic cHJvZmlsbmFtZTpwcm9maWwtZ2VoZWltLTAwMQ==";
    let env = Env::new();
    let site = site(FIXTURE).await;
    let profile = env.work.path().join("anmeldung.osauth");
    let sealed = os_store::auth_profiles::seal(
        &json!({
            "profile": {
                "name": "abnahme", "kind": "basic", "host": "http://site.test/",
                "username": "profilname", "secret": "profil-geheim-001"
            },
            "createdAt": "2026-12-29T00:00:00Z"
        }),
        os_store::auth_profiles::Protection::Passphrase("abnahme"),
    )
    .unwrap();
    std::fs::write(&profile, sealed).unwrap();
    let start = with_credentials("http://site.test/");
    let mut cmd = env.command();
    cmd.env("OPENSPIDER_AUTH_PASSPHRASE", "abnahme").args(args(
        &[
            "--crawl",
            start.as_str(),
            "--auth-config",
            &profile.to_string_lossy(),
        ],
        &site,
    ));
    let run = tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
        .await
        .unwrap();
    assert_eq!(run.code, 0, "{}", run.dump());
    let sent: Vec<String> = site
        .requests()
        .iter()
        .flat_map(|r| r.header_values("authorization"))
        .map(str::to_string)
        .collect();
    assert!(!sent.is_empty(), "ohne Anmeldung gecrawlt: {}", run.dump());
    assert!(sent.iter().all(|h| h == PROFILE), "{sent:?}");
    assert_one_hint(&run);
    assert_eq!(
        columns_with(&env.crawl_files()[0], &NEEDLES),
        Vec::<String>::new()
    );
}

// Der Bestand bleibt nutzbar: Eine Datei, in der die Start-URL noch Zugangsdaten trägt, wird zu Ende gecrawlt.
// spec: CRAWL-001
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_from_an_older_file_can_be_resumed() {
    let env = Env::new();
    let site = site(FIXTURE).await;
    let run = env
        .run_async(args(
            &["--crawl", "http://site.test/", "--max-urls", "2"],
            &site,
        ))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let file = env.crawl_files().remove(0);
    assert!(!crawled(&file).contains(&"http://site.test/c.html".to_string()));
    make_old(
        &file,
        "http://site.test/",
        &with_credentials("http://site.test/"),
    );
    let id = file.file_stem().unwrap().to_string_lossy().into_owned();
    let resolve = resolve(&site);
    let resumed = env
        .run_async(
            [
                "--load-crawl",
                &id,
                "--resume",
                "--max-urls",
                "1000",
                "--resolve",
                &resolve,
            ]
            .map(str::to_string)
            .to_vec(),
        )
        .await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    for page in ["a.html", "b.html", "c.html"] {
        let page = format!("http://site.test/{page}");
        assert!(crawled(&file).contains(&page), "{page} fehlt");
    }
    assert!(!resumed.stderr.contains(SECRET), "{}", resumed.dump());
}

// ---------------------------------------------------------------------------------------------------------
// Geplante Aufgabe

fn task(url: String) -> Task {
    Task {
        id: "nachts".into(),
        name: "Nachts".into(),
        project: "Shop".into(),
        description: String::new(),
        enabled: true,
        schedule: Schedule::Daily {
            time: "03:00".into(),
            from: None,
        },
        crawl: CrawlSpec {
            source: Source::Spider { url },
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
        export_options: None,
        preset: None,
        custom_summary: None,
        notify: Notify::default(),
    }
}

// Eine Aufgabe von vor der Festlegung: Ihre Datei wird nicht umgeschrieben, läuft weiter und hinterlässt sonst nirgends
// Zugangsdaten. Neu angelegte Aufgaben prüft `acceptance_start_url_app.rs`.
// spec: CRAWL-001
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_existing_task_still_runs_and_leaves_no_credentials_in_crawl_history_or_log() {
    let env = Env::new();
    let site = site(FIXTURE).await;
    let store = TaskStore::in_settings(env.home.path());
    store.save(task(site.url("/"))).unwrap();
    let definition = store.path("nachts").unwrap();
    let text = std::fs::read_to_string(&definition).unwrap();
    let old = text.replace(&site.url("/"), &with_credentials(&site.url("/")));
    assert_ne!(old, text, "Voraussetzung: Adresse in der Aufgabe");
    std::fs::write(&definition, &old).unwrap();
    let definitions: Vec<String> = files_with(env.home.path(), &NEEDLES);
    let run = env
        .run_async(vec!["--run-task".to_string(), "nachts".into()])
        .await;
    // 4 = fertig mit Warnungen (OUT-204).
    assert!([0, 4].contains(&run.code), "{}", run.dump());
    for needle in NEEDLES {
        assert!(!run.dump().contains(needle), "{}", run.dump());
    }
    assert_one_hint(&run);

    let history = HistoryStore::in_settings(env.home.path()).list(Some("nachts"), 0, 10);
    assert_eq!(history.len(), 1, "{history:?}");
    assert!(history[0].urls_crawled > Some(3), "{history:?}");
    let new: Vec<String> = files_with(env.home.path(), &NEEDLES)
        .into_iter()
        .filter(|hit| !definitions.contains(hit))
        .collect();
    assert_eq!(new, Vec::<String>::new());
    assert_eq!(std::fs::read_to_string(&definition).unwrap(), old);
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{}", run.dump());
    assert_eq!(start_url(&files[0]), site.url("/"));
    assert_eq!(columns_with(&files[0], &NEEDLES), Vec::<String>::new());
    for r in site.requests() {
        assert!(r.header_values("authorization").is_empty(), "{r:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// MCP

const WAIT: Duration = Duration::from_secs(60);

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    next_id: u64,
}

impl Mcp {
    fn spawn(env: &Env) -> Mcp {
        // Die Website läuft auf 127.0.0.1.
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
            .args(["--allow", "crawl"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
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
            child,
            stdin,
            lines,
            next_id: 1,
        };
        mcp.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "abnahme-start-url", "version": "0"}
            }),
        );
        mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        mcp
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .lines
                .recv_timeout(WAIT)
                .unwrap_or_else(|e| panic!("{method}: {e}"));
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    /// Die ganze Antwort als Text.
    fn call(&mut self, tool: &str, args: Value) -> String {
        let v = self.request("tools/call", json!({"name": tool, "arguments": args}));
        assert!(v["result"]["isError"] != json!(true), "{tool}: {v}");
        v["result"].to_string()
    }

    /// Startet einen Crawl, wartet auf sein Ende und gibt die Antworten auf Start und Zustand zurück.
    fn crawl(&mut self, env: &Env, url: &str) -> (String, Vec<String>, PathBuf) {
        let before = env.crawl_files();
        let started = self.call("start_crawl", json!({ "url": url }));
        let begin = Instant::now();
        let file = loop {
            let new = env.crawl_files().into_iter().find(|f| !before.contains(f));
            if let Some(file) = new {
                break file;
            }
            assert!(begin.elapsed() < WAIT, "keine Crawl-Datei: {started}");
            std::thread::sleep(Duration::from_millis(50));
        };
        let id = file.file_stem().unwrap().to_string_lossy().into_owned();
        let mut states = Vec::new();
        loop {
            let state = self.call("crawl_status", json!({ "crawl_id": id }));
            let done = state.contains("Completed");
            states.push(state);
            if done {
                return (started, states, file);
            }
            assert!(begin.elapsed() < WAIT, "nicht fertig: {states:?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mentions_login(reply: &str) -> bool {
    let reply = reply.to_lowercase();
    (reply.contains("credential") || reply.contains("zugangsdaten")) && reply.contains("authenti")
}

// spec: CRAWL-001
// spec: AGENT-020
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_starts_without_the_login_and_says_so_once() {
    let site = site(FIXTURE).await;
    let env = Env::new();
    let (plain, dirty) = (site.url("/"), with_credentials(&site.url("/")));
    let (env, started, states, file, control) = tokio::task::spawn_blocking(move || {
        let mut mcp = Mcp::spawn(&env);
        let (started, states, file) = mcp.crawl(&env, &dirty);
        let (control, _, _) = mcp.crawl(&env, &plain);
        drop(mcp);
        (env, started, states, file, control)
    })
    .await
    .unwrap();
    assert!(mentions_login(&started), "Hinweis fehlt: {started}");
    assert!(!mentions_login(&control), "Hinweis ohne Anlass: {control}");
    for state in &states {
        assert!(!mentions_login(state), "Hinweis wiederholt: {state}");
    }
    for needle in NEEDLES {
        assert!(!started.contains(needle), "{started}");
        assert!(!states.concat().contains(needle), "{states:?}");
    }
    assert_eq!(start_url(&file), site.url("/"));
    assert_eq!(columns_with(&file, &NEEDLES), Vec::<String>::new());
    assert_eq!(files_with(env.home.path(), &NEEDLES), Vec::<String>::new());
    assert!(crawled(&file).len() > 3, "{:?}", crawled(&file));
    for r in site.requests() {
        assert!(r.header_values("authorization").is_empty(), "{r:?}");
    }
}

// Die Suche selbst muss finden, was da ist: Sonst wären alle Prüfungen oben wertlos.
// spec: CRAWL-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_search_finds_a_login_that_is_there() {
    let c = crawl(&["--crawl", "http://site.test/a.html"]).await;
    c.assert_clean(&NEEDLES);
    make_old(
        &c.file,
        "http://site.test/a.html",
        &with_credentials("http://site.test/a.html"),
    );
    let columns = columns_with(&c.file, &[SECRET]);
    assert!(columns.iter().any(|c| c.starts_with("urls.url ")));
    assert!(columns.iter().any(|c| c.starts_with("crawl_meta.")));
    let dir: &Path = c.env.home.path();
    assert!(!files_with(dir, &[SECRET]).is_empty());
}
