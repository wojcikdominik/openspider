// acceptance: independent
//! Unabhängige Abnahme CRAWL-148 „Relative Sitemap-Angaben bei manueller Eingabe“ über das Binary `openspider`.
//!
//! Erwartungen allein aus der Spec (01 CRAWL-148, CRAWL-059, 03 TECH-210, 06 OUT-182, OUT-221). Gezählt wird am
//! Request-Log der Testsite, an der Lesesicht `q_sitemaps` (OUT-277) und am Crawl-Log (`crawl_events`) der Crawl-Datei.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use common::{resolve, site, Env, Run};
use os_model::CrawlConfig;
use os_store::ai::suggestions::Connection;
use os_testsite::TestSite;

const FIXTURE: &str = "acceptance-crawl148";
const SECRET: &str = "geheim-148-acc";

/// Konfiguration mit den Einträgen in „Diese Sitemaps crawlen“; robots.txt-Sitemaps sind aus, damit nur diese zählen.
fn config(entries: &[&str]) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.robots.retries = 0;
    cfg.robots.retry_delay_s = 0;
    cfg.sitemaps.auto_discover_robots = false;
    cfg.sitemaps.urls = entries.iter().map(|e| (*e).to_string()).collect();
    cfg
}

struct Crawled {
    env: Env,
    site: TestSite,
    run: Run,
    file: PathBuf,
}

impl Crawled {
    fn conn(&self) -> Connection {
        open(&self.file)
    }

    /// Texte aller Ereignisse im Crawl-Log.
    fn events(&self) -> Vec<String> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT message FROM crawl_events ORDER BY id")
            .unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// `(sitemap_url, found_via)` aller Sitemaps der Crawl-Datei.
    fn sitemaps(&self) -> BTreeSet<(String, String)> {
        let conn = self.conn();
        let mut stmt = conn
            .prepare("SELECT sitemap_url, found_via FROM q_sitemaps")
            .unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// Alle Abrufe als `host/pfad`, ohne robots.txt, in Eingangsreihenfolge.
    fn requests(&self) -> Vec<String> {
        requests(&self.site)
    }

    /// Nur Abrufe von XML-Dateien, sortiert.
    fn xml_requests(&self) -> Vec<String> {
        let mut all: Vec<String> = self
            .requests()
            .into_iter()
            .filter(|r| r.contains(".xml"))
            .collect();
        all.sort();
        all
    }

    /// Genau eine Warnung je Eintrag im Crawl-Log und mindestens eine auf stderr, mit `needle` als Wortlaut.
    fn assert_warned_once(&self, needle: &str) {
        let hits = self.events().iter().filter(|m| m.contains(needle)).count();
        assert_eq!(hits, 1, "Crawl-Log zu {needle:?}: {:?}", self.events());
        assert!(
            self.run.stderr.contains(needle),
            "stderr ohne {needle:?}\n{}",
            self.run.dump()
        );
    }
}

fn requests(site: &TestSite) -> Vec<String> {
    site.requests()
        .into_iter()
        .filter(|r| r.path() != "/robots.txt")
        .map(|r| {
            let host = r.host.split(':').next().unwrap_or_default().to_string();
            format!("{host}{}", r.path_and_query)
        })
        .collect()
}

fn open(path: &Path) -> Connection {
    let path = std::path::absolute(path).unwrap();
    let uri = reqwest::Url::from_file_path(&path).expect("absoluter Pfad");
    Connection::open(format!("{uri}?mode=ro")).unwrap()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

fn write_profile(env: &Env, cfg: &CrawlConfig) -> PathBuf {
    let path = env.work.path().join("profil.osconfig");
    std::fs::write(&path, cfg.to_osconfig_string().unwrap()).unwrap();
    path
}

async fn crawl_profile(env: Env, site: TestSite, source: &[&str], profile: &Path) -> Crawled {
    let mut args = strings(source);
    args.extend([
        "--config".to_string(),
        profile.to_string_lossy().into_owned(),
        "--resolve".to_string(),
        resolve(&site),
    ]);
    let before: BTreeSet<PathBuf> = env.crawl_files().into_iter().collect();
    let run = env.run_async(args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let new: Vec<PathBuf> = env
        .crawl_files()
        .into_iter()
        .filter(|f| !before.contains(f))
        .collect();
    assert_eq!(new.len(), 1, "genau eine neue Crawl-Datei\n{}", run.dump());
    Crawled {
        env,
        site,
        run,
        file: new[0].clone(),
    }
}

async fn crawl_with(source: &[&str], cfg: &CrawlConfig) -> Crawled {
    let env = Env::new();
    let profile = write_profile(&env, cfg);
    crawl_profile(env, site(FIXTURE).await, source, &profile).await
}

async fn crawl(source: &[&str], entries: &[&str]) -> Crawled {
    crawl_with(source, &config(entries)).await
}

fn list_file(env: &Env) -> String {
    let path = env.work.path().join("liste.txt");
    std::fs::write(&path, "http://site.test/a.html\nhttp://site.test/shop/\n").unwrap();
    path.to_string_lossy().into_owned()
}

async fn crawl_list(entries: &[&str]) -> Crawled {
    let env = Env::new();
    let list = list_file(&env);
    let profile = write_profile(&env, &config(entries));
    crawl_profile(
        env,
        site(FIXTURE).await,
        &["--crawl-list", list.as_str()],
        &profile,
    )
    .await
}

// ---------------------------------------------------------------------------------------------------------
// Auflösung gegen die Start-URL

// spec: CRAWL-148
// spec: CRAWL-058
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn entries_resolve_against_the_start_folder_and_are_listed_as_config() {
    let c = crawl(
        &["--crawl", "http://site.test/shop/"],
        &["/sitemap.xml", "extra.xml", "sitemaps/news.xml"],
    )
    .await;
    assert_eq!(
        c.xml_requests(),
        [
            "site.test/shop/extra.xml",
            "site.test/shop/sitemaps/news.xml",
            "site.test/sitemap.xml"
        ]
    );
    let expected: BTreeSet<(String, String)> = [
        "http://site.test/sitemap.xml",
        "http://site.test/shop/extra.xml",
        "http://site.test/shop/sitemaps/news.xml",
    ]
    .map(|u| (u.to_string(), "config".to_string()))
    .into();
    assert_eq!(c.sitemaps(), expected);
    // Die Einträge der Sitemaps kommen in den Crawl.
    for page in [
        "site.test/shop/nur-extra.html",
        "site.test/shop/nur-news.html",
    ] {
        assert!(c.requests().contains(&page.to_string()), "{page} fehlt");
    }
    // Aufgelöst: keine Warnung.
    assert!(!c.run.stderr.contains("Sitemap-Angabe"), "{}", c.run.dump());
}

// spec: CRAWL-148
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fixtures_named_in_the_spec_behave_as_written() {
    let env = Env::new();
    let profile = write_profile(&env, &config(&["/sitemap.xml", "extra.xml"]));
    let c = crawl_profile(
        env,
        site("crawl-sitemaps").await,
        &["--crawl", "http://site.test/shop/"],
        &profile,
    )
    .await;
    assert_eq!(
        c.xml_requests(),
        ["site.test/shop/extra.xml", "site.test/sitemap.xml"]
    );

    let env = Env::new();
    let list = os_testsite::fixtures_root().join("out-list-order/urls10.txt");
    let list = list.to_string_lossy().into_owned();
    let profile = write_profile(&env, &config(&["/sitemap.xml"]));
    let c = crawl_profile(
        env,
        site("out-list-order").await,
        &["--crawl-list", list.as_str()],
        &profile,
    )
    .await;
    assert_eq!(c.xml_requests(), Vec::<String>::new());
    c.assert_warned_once("relative Sitemap-Angabe ohne Start-URL: /sitemap.xml");
    assert!(c.requests().contains(&"site.test/p1.html".to_string()));
}

// WHATWG-Auflösung wie bei Links (CRAWL-002): Datei, Query und Fragment der Start-URL zählen nicht als Ordner, `..` steigt
// höchstens bis zur Wurzel, ohne Schrägstrich am Ende ist das letzte Segment kein Ordner.
// spec: CRAWL-148
// spec: CRAWL-002
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn file_query_and_missing_slash_of_the_start_url_follow_the_link_rules() {
    for (start, entry, expected) in [
        (
            "http://site.test/shop/liste.html?ordner=/x/#teil",
            "extra.xml",
            "site.test/shop/extra.xml",
        ),
        ("http://site.test/shop", "extra.xml", "site.test/extra.xml"),
        (
            "http://site.test/shop/",
            "../extra.xml",
            "site.test/extra.xml",
        ),
        (
            "http://site.test/shop/",
            "../../../extra.xml",
            "site.test/extra.xml",
        ),
        (
            "http://site.test/shop/",
            "./extra.xml",
            "site.test/shop/extra.xml",
        ),
        (
            "http://site.test/shop/",
            "  extra.xml\t",
            "site.test/shop/extra.xml",
        ),
        (
            "http://site.test/shop/",
            "extra.xml?teil=1",
            "site.test/shop/extra.xml?teil=1",
        ),
    ] {
        let c = crawl(&["--crawl", start], &[entry]).await;
        assert_eq!(c.xml_requests(), [expected], "{start} + {entry:?}");
    }
}

// `//host/pfad` hat keinen `http`/`https`-Teil und gilt damit als relativ: Schema der Start-URL, Host des Eintrags.
// spec: CRAWL-148
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scheme_relative_entry_takes_the_scheme_of_the_start_url_and_its_own_host() {
    let c = crawl(
        &["--crawl", "http://site.test/shop/"],
        &["//cdn.test/karten/seiten.xml"],
    )
    .await;
    assert_eq!(c.xml_requests(), ["cdn.test/karten/seiten.xml"]);
    let expected = (
        "http://cdn.test/karten/seiten.xml".to_string(),
        "config".to_string(),
    );
    assert_eq!(c.sitemaps(), BTreeSet::from([expected]));
}

// spec: CRAWL-148
// spec: OUT-182
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_url_without_scheme_is_completed_before_resolving() {
    let c = crawl(&["--crawl", "site.test/shop/"], &["/sitemap.xml"]).await;
    let expected = (
        "http://site.test/sitemap.xml".to_string(),
        "config".to_string(),
    );
    assert_eq!(c.sitemaps(), BTreeSet::from([expected]));
}

// spec: CRAWL-148
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirecting_start_url_stays_the_base() {
    let c = crawl(
        &["--crawl", "http://alt.test/start/"],
        &["/sitemap.xml", "extra.xml"],
    )
    .await;
    assert!(
        c.requests().contains(&"alt.test/start/".to_string()),
        "Voraussetzung: Start-URL abgerufen"
    );
    assert_eq!(
        c.xml_requests(),
        ["alt.test/sitemap.xml", "alt.test/start/extra.xml"],
        "die Sitemap gehört zur eingegebenen Website, nicht zum Weiterleitungsziel"
    );
}

// ---------------------------------------------------------------------------------------------------------
// Doppelte Angaben

// spec: CRAWL-148
// spec: CRAWL-059
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn different_spellings_of_one_sitemap_are_fetched_once() {
    let mut cfg = config(&[
        "/sitemap.xml",
        "http://site.test/sitemap.xml",
        "../sitemap.xml",
        "//site.test/sitemap.xml",
        "HTTP://SITE.TEST:80/sitemap.xml",
        "/sitemap.xml",
    ]);
    // Zusätzlich nennt die robots.txt der Fixture dieselbe Datei (CRAWL-059: manuell + robots.txt = ein Abruf).
    cfg.sitemaps.crawl_linked = true;
    cfg.sitemaps.auto_discover_robots = true;
    let c = crawl_with(&["--crawl", "http://site.test/shop/"], &cfg).await;
    assert_eq!(c.xml_requests(), ["site.test/sitemap.xml"]);
    assert_eq!(c.sitemaps().len(), 1, "{:?}", c.sitemaps());
}

// ---------------------------------------------------------------------------------------------------------
// Listenmodus und verworfene Einträge

// spec: CRAWL-148
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_mode_reports_each_relative_entry_and_still_crawls() {
    let relative = [
        "/sitemap.xml",
        "sitemaps/news.xml",
        "//cdn.test/karten/seiten.xml",
    ];
    let mut entries = relative.to_vec();
    entries.push("http://site.test/shop/extra.xml");
    let c = crawl_list(&entries).await;
    for entry in relative {
        c.assert_warned_once(&format!("relative Sitemap-Angabe ohne Start-URL: {entry}"));
    }
    // Der absolute Eintrag wird weiter verarbeitet (TECH-210), und ohne Warnung.
    assert_eq!(c.xml_requests(), ["site.test/shop/extra.xml"]);
    assert!(
        !c.events()
            .iter()
            .any(|m| m.contains("Sitemap-Angabe") && m.contains("shop/extra.xml")),
        "{:?}",
        c.events()
    );
    for page in ["site.test/a.html", "site.test/shop/"] {
        assert!(c.requests().contains(&page.to_string()), "{page} fehlt");
    }
}

// Der Host der ersten Listen-URL darf nicht als Basis einspringen, auch nicht bei einer Liste mit nur einer URL.
// spec: CRAWL-148
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_with_a_single_url_has_no_start_url_either() {
    let env = Env::new();
    let list = env.work.path().join("eine.txt");
    std::fs::write(&list, "http://site.test/shop/\n").unwrap();
    let list = list.to_string_lossy().into_owned();
    let profile = write_profile(&env, &config(&["/sitemap.xml"]));
    let c = crawl_profile(
        env,
        site(FIXTURE).await,
        &["--crawl-list", list.as_str()],
        &profile,
    )
    .await;
    assert_eq!(c.xml_requests(), Vec::<String>::new());
    c.assert_warned_once("relative Sitemap-Angabe ohne Start-URL: /sitemap.xml");
}

// spec: CRAWL-148
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn other_schemes_and_unreadable_lines_are_reported_instead_of_vanishing() {
    let bad = [
        "ftp://site.test/sitemap.xml",
        "file:///srv/sitemap.xml",
        "data:application/xml,karte",
        "http://",
        "http://[kaputt/sitemap.xml",
    ];
    let mut entries = bad.to_vec();
    entries.extend(["", "   ", "/sitemap.xml"]);
    let c = crawl(&["--crawl", "http://site.test/shop/"], &entries).await;
    // `http://` ist Teil anderer Zeilen; gezählt wird deshalb die Zeile, die mit dem Eintrag endet.
    let warnings: Vec<String> = c
        .events()
        .into_iter()
        .filter(|m| m.contains("Sitemap-Angabe"))
        .collect();
    for entry in bad {
        let hits = warnings.iter().filter(|m| m.ends_with(entry)).count();
        assert_eq!(hits, 1, "Crawl-Log zu {entry:?}: {warnings:?}");
        assert!(
            c.run.stderr.lines().any(|l| l.trim_end().ends_with(entry)),
            "stderr ohne {entry:?}\n{}",
            c.run.dump()
        );
    }
    // Leere Zeilen sind keine Angaben, die lesbare Zeile wird abgerufen.
    assert_eq!(warnings.len(), bad.len(), "{warnings:?}");
    assert_eq!(c.xml_requests(), ["site.test/sitemap.xml"]);
}

// ---------------------------------------------------------------------------------------------------------
// Dasselbe Profil auf zwei Websites

// spec: CRAWL-148
// spec: OUT-221
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_profile_serves_two_websites_and_keeps_the_entry_as_typed() {
    let env = Env::new();
    let profile = write_profile(&env, &config(&["/sitemap.xml"]));
    let before = std::fs::read(&profile).unwrap();
    let first = crawl_profile(
        env,
        site(FIXTURE).await,
        &["--crawl", "http://site.test/"],
        &profile,
    )
    .await;
    assert_eq!(first.xml_requests(), ["site.test/sitemap.xml"]);
    let first_file = first.file.clone();
    let second = crawl_profile(
        first.env,
        site(FIXTURE).await,
        &["--crawl", "http://andere.test/"],
        &profile,
    )
    .await;
    assert_eq!(second.xml_requests(), ["andere.test/sitemap.xml"]);
    assert!(second
        .requests()
        .contains(&"andere.test/nur-andere.html".to_string()));
    assert_eq!(std::fs::read(&profile).unwrap(), before, "Profil verändert");
    // Auch die in der Crawl-Datei eingebettete Konfiguration (OUT-230) trägt die Angabe wie eingegeben.
    for file in [&first_file, &second.file] {
        let stored = os_store::CrawlFile::open(file, os_store::OpenMode::ReadOnly).unwrap();
        assert_eq!(stored.config().unwrap().sitemaps.urls, ["/sitemap.xml"]);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Gleiche Regeln wie für absolute Einträge

async fn pages_with(entry: &str, change: impl Fn(&mut CrawlConfig)) -> Vec<String> {
    let mut cfg = config(&[entry]);
    change(&mut cfg);
    crawl_with(&["--crawl", "http://site.test/"], &cfg)
        .await
        .requests()
}

// spec: CRAWL-148
// spec: CRAWL-059
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn include_exclude_robots_and_limits_apply_as_for_absolute_entries() {
    let absolute = "http://site.test/regeln.xml";
    let rules = |cfg: &mut CrawlConfig| cfg.scope.exclude = vec![".*/privat/.*".into()];
    let seen = pages_with("regeln.xml", rules).await;
    let has = |page: &str| seen.contains(&format!("site.test{page}"));
    assert!(has("/erlaubt.html"), "{seen:?}");
    assert!(!has("/privat/x.html"), "Exclude übergangen: {seen:?}");
    assert!(!has("/gesperrt/x.html"), "robots.txt übergangen: {seen:?}");
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    assert_eq!(sorted(seen), sorted(pages_with(absolute, rules).await));

    // Verlinkt erreichbar sind sechs Seiten; mit Limit 6 bleibt für die Sitemap-Einträge kein Platz (CRAWL-059: hinten).
    let limit = |cfg: &mut CrawlConfig| cfg.limits.max_urls = 6;
    let limited = pages_with("regeln.xml", limit).await;
    assert!(
        limited.contains(&"site.test/regeln.xml".to_string()),
        "{limited:?}"
    );
    assert_eq!(
        sorted(limited),
        sorted(pages_with(absolute, limit).await),
        "gleiches Limit, gleiche Seiten"
    );
}

// spec: CRAWL-148
// spec: CRAWL-059
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sitemap_entries_queue_behind_linked_pages() {
    let seen = pages_with("sitemap.xml", |_| {}).await;
    let at = |page: &str| {
        seen.iter()
            .position(|r| r == &format!("site.test{page}"))
            .unwrap_or_else(|| panic!("{page} fehlt: {seen:?}"))
    };
    for linked in [
        "/a.html",
        "/b.html",
        "/shop/",
        "/shop/a.html",
        "/shop/b.html",
    ] {
        assert!(at(linked) < at("/nur-wurzel.html"), "{linked}: {seen:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Zugangsdaten

/// Alles, was der Lauf meldet: beide Ströme, das Crawl-Log und die Protokolldateien im Datenordner.
fn reported(c: &Crawled) -> String {
    fn logs(dir: &Path, out: &mut String) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                logs(&path, out);
            } else if path.extension().is_some_and(|e| e == "log" || e == "jsonl") {
                out.push_str(&String::from_utf8_lossy(&std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut all = format!("{}\n{}", c.run.dump(), c.events().join("\n"));
    logs(c.env.home.path(), &mut all);
    all
}

// spec: CRAWL-148
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn warnings_never_show_credentials_of_an_entry() {
    let entries = [
        format!("//nutzer:{SECRET}@cdn.test/karten/seiten.xml"),
        format!("ftp://nutzer:{SECRET}@site.test/ftp-karte.xml"),
        format!("http://nutzer:{SECRET}@[kaputt/kaputt-karte.xml"),
    ];
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    let c = crawl_list(&entries).await;
    let all = reported(&c);
    assert!(!all.contains(SECRET), "Kennwort in einer Meldung:\n{all}");
    // Der Eintrag bleibt trotzdem erkennbar.
    for name in ["karten/seiten.xml", "ftp-karte.xml", "kaputt-karte.xml"] {
        assert!(c.run.stderr.contains(name), "{name}\n{}", c.run.dump());
    }
}

// Die URL-Auflösung (WHATWG) liest auch `\\\\host` und `https:host` als Adresse mit Host, also auch deren Zugangsdaten.
// spec: CRAWL-148
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unusual_spellings_do_not_leak_credentials_either() {
    let entries = [
        format!("\\\\nutzer:{SECRET}@cdn.test\\karten\\rueck.xml"),
        format!("/\\nutzer:{SECRET}@cdn.test/karten/misch.xml"),
        format!("https:nutzer:{SECRET}@"),
    ];
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    let all = reported(&crawl_list(&entries).await);
    assert!(!all.contains(SECRET), "Kennwort in einer Meldung:\n{all}");
}

// Steht das Kennwort in der Start-URL, darf es über die Auflösung nicht in Meldungen oder den Sitemaps-Bereich gelangen.
// spec: CRAWL-148
// spec: OUT-225
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credentials_of_the_start_url_do_not_reach_the_resolved_sitemap() {
    let env = Env::new();
    let profile = write_profile(
        &env,
        &config(&["/sitemap.xml", "ftp://site.test/x.xml", "fehlt.xml"]),
    );
    let site = site(FIXTURE).await;
    let run = env
        .run_async(vec![
            "--crawl".to_string(),
            format!("http://nutzer:{SECRET}@site.test/shop/"),
            "--config".to_string(),
            profile.to_string_lossy().into_owned(),
            "--resolve".to_string(),
            resolve(&site),
        ])
        .await;
    assert!(!run.dump().contains(SECRET), "{}", run.dump());
    // Ob eine solche Start-URL angenommen wird, legt CRAWL-148 nicht fest; entsteht ein Crawl, gilt die Regel auch dort.
    for file in env.crawl_files() {
        let c = Crawled {
            env: Env::new(),
            site: common::site(FIXTURE).await,
            run: run.clone(),
            file,
        };
        assert!(!reported(&c).contains(SECRET), "{}", reported(&c));
        assert!(
            !format!("{:?}", c.sitemaps()).contains(SECRET),
            "{:?}",
            c.sitemaps()
        );
    }
}
