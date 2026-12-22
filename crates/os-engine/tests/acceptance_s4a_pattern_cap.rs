// acceptance: independent
//! Unabhängige Abnahmetests Paket S4a: Musterschlüssel und Musterdeckel (01 CRAWL-152 samt Nachtrag vom 22.12.2026),
//! Beleg `cap` und Sicht `q_trap_evidence` (CRAWL-153), Zähler im Manifest (CRAWL-154) sowie die „Klärungen vor dem Bau
//! von S4 und S5“, soweit sie den Deckel betreffen.
//!
//! Erwartungswerte stammen ausschließlich aus der Spezifikation und aus den Websites dieser Datei; jede erwartete Zahl
//! ist am Test vorgerechnet. Der Musterschlüssel wird von außen geprüft: Mit Deckel 1 erzeugt jedes verfolgte Muster ab
//! der zweiten URL einen Beleg, dessen Spalte `pattern` der Schlüssel ist.
//!
//! Die Websites liegen im Speicher (`SimSite`), nur der HSTS-Test nutzt die Testsite über TLS. Unbekannte Adressen
//! antworten mit 404; auch sie sind aufgenommen und abgerufen.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use os_engine::testing::{crawl_dir_with, test_deps, SimFetcher, SimPage, SimSite};
use os_engine::{
    resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource, CrawlSummary, EngineDeps,
    Renderer,
};
use os_model::{CrawlConfig, CrawlState, RenderingMode, StoreCrawl, UrlId};
use os_render::{RenderError, RenderOpts, RenderedPage};
use os_store::{CrawlFile, OpenMode};

const WAIT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------
// Hilfen: Seiten, Crawl, Datei
// ---------------------------------------------------------------------------------------------------------

/// Pfad auf `https://site.test`; vollständige Adressen bleiben, wie sie sind.
fn u(path: &str) -> String {
    if path.contains("://") {
        path.to_owned()
    } else {
        format!("https://site.test{path}")
    }
}

fn anchors<S: AsRef<str>>(links: &[S]) -> String {
    links
        .iter()
        .enumerate()
        .map(|(i, l)| {
            format!(
                "<p><a href=\"{}\">Link {i}</a></p>",
                l.as_ref().replace('&', "&amp;")
            )
        })
        .collect()
}

fn html(head: &str, body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>t</title>{head}</head><body>{body}</body></html>"
    )
}

fn links<S: AsRef<str>>(l: &[S]) -> String {
    html("", &anchors(l))
}

fn range(prefix: &str, r: std::ops::RangeInclusive<u32>) -> Vec<String> {
    r.map(|i| format!("{prefix}{i}")).collect()
}

fn sim_page(body: String, headers: &[(&str, &str)], delay_ms: u64) -> SimPage {
    let mut h = vec![(
        "content-type".to_string(),
        "text/html; charset=utf-8".to_string(),
    )];
    h.extend(
        headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string())),
    );
    SimPage {
        status: 200,
        headers: h,
        body,
        delay: (delay_ms > 0).then(|| Duration::from_millis(delay_ms)),
        ..SimPage::default()
    }
}

/// Seite, die 1,5 s braucht: Wartepunkt, an dem ein Crawl mit einem Thread sicher pausiert werden kann.
fn slow(site: SimSite, path: &str, l: &[String]) -> SimSite {
    site.with(&u(path), sim_page(links(l), &[], 1_500))
}

fn config(cap: u64) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.speed.threads = 1;
    c.limits.max_urls_per_pattern = cap;
    c
}

struct Crawl {
    _dir: tempfile::TempDir,
    path: PathBuf,
    fetcher: Arc<SimFetcher>,
    summary: CrawlSummary,
}

struct Live {
    dir: tempfile::TempDir,
    path: PathBuf,
    fetcher: Arc<SimFetcher>,
    handle: CrawlHandle,
}

async fn launch(site: SimSite, cfg: CrawlConfig, source: CrawlSource, deps: EngineDeps) -> Live {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let fetcher = SimFetcher::new(site);
    let handle = start_crawl(
        fetcher.clone(),
        CrawlRequest {
            config: cfg,
            source,
            file: path.clone(),
            project: "s4a".into(),
            name: "s4a".into(),
        },
        deps,
    )
    .await
    .unwrap();
    Live {
        dir,
        path,
        fetcher,
        handle,
    }
}

impl Live {
    async fn finish(self) -> Crawl {
        let summary = self.handle.wait().await.unwrap();
        Crawl {
            _dir: self.dir,
            path: self.path,
            fetcher: self.fetcher,
            summary,
        }
    }

    /// Wartet, bis `ready` gilt, und pausiert dann.
    async fn pause_when(self, what: &str, ready: impl Fn(&SimFetcher) -> bool) -> Crawl {
        wait_for(what, || ready(&self.fetcher)).await;
        self.handle.pause();
        let c = self.finish().await;
        assert_eq!(c.summary.state, CrawlState::Paused, "Voraussetzung: {what}");
        c
    }
}

async fn wait_for(what: &str, ready: impl Fn() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < WAIT, "Wartepunkt nicht erreicht: {what}");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

fn spider(start: &str) -> CrawlSource {
    CrawlSource::Spider {
        start_url: u(start),
    }
}

async fn start(site: SimSite, cfg: CrawlConfig) -> Live {
    launch(site, cfg, spider("/"), test_deps()).await
}

async fn crawl_source(site: SimSite, cfg: CrawlConfig, source: CrawlSource) -> Crawl {
    let c = launch(site, cfg, source, test_deps()).await.finish().await;
    assert_eq!(c.summary.state, CrawlState::Completed);
    c
}

async fn crawl(site: SimSite, cfg: CrawlConfig) -> Crawl {
    crawl_source(site, cfg, spider("/")).await
}

impl Crawl {
    /// Setzt mit einem frischen Abrufer derselben Website fort; `change` ändert die Konfiguration in der Pause.
    async fn resume_live(self, site: SimSite, change: impl FnOnce(&mut CrawlConfig)) -> Live {
        let mut cfg = open(&self.path).config().unwrap();
        change(&mut cfg);
        let fetcher = SimFetcher::new(site);
        let handle = resume_crawl(fetcher.clone(), self.path.clone(), Some(cfg), test_deps())
            .await
            .unwrap();
        Live {
            dir: self._dir,
            path: self.path,
            fetcher,
            handle,
        }
    }

    async fn resume(self, site: SimSite, change: impl FnOnce(&mut CrawlConfig)) -> Crawl {
        let c = self.resume_live(site, change).await.finish().await;
        assert_eq!(c.summary.state, CrawlState::Completed);
        c
    }

    /// Abgerufene Adressen, die mit `prefix` beginnen, in Abrufreihenfolge.
    fn fetched(&self, prefix: &str) -> Vec<String> {
        fetched(&self.fetcher, prefix)
    }
}

fn fetched(f: &SimFetcher, prefix: &str) -> Vec<String> {
    let p = u(prefix);
    f.page_requests()
        .into_iter()
        .map(|r| r.url)
        .filter(|x| x.starts_with(&p))
        .collect()
}

fn full(paths: &[String]) -> Vec<String> {
    paths.iter().map(|p| u(p)).collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn int(path: &Path, sql: &str) -> i64 {
    open(path)
        .conn()
        .query_row(sql, [], |r| r.get(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn strings(path: &Path, sql: &str) -> Vec<String> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(sql)
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn manifest(path: &Path) -> BTreeMap<String, Option<String>> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare("SELECT key, value FROM q_manifest")
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

fn number(path: &Path, key: &str) -> i64 {
    let m = manifest(path);
    m[key]
        .as_deref()
        .unwrap_or_else(|| panic!("{key} ist NULL"))
        .parse()
        .unwrap()
}

#[derive(Debug, Clone, PartialEq)]
struct Evidence {
    signal: String,
    pattern: String,
    braked: i64,
    admitted: i64,
    rejected: i64,
    detail: serde_json::Value,
    examples: Vec<String>,
}

fn evidence(path: &Path) -> Vec<Evidence> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT signal, pattern, braked, admitted, rejected, detail, examples, first_seen_at \
             FROM q_trap_evidence ORDER BY pattern, signal",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            let seen: String = r.get(7)?;
            assert!(seen.starts_with("20"), "first_seen_at: {seen}");
            let detail: String = r.get(5)?;
            let examples: String = r.get(6)?;
            Ok(Evidence {
                signal: r.get(0)?,
                pattern: r.get(1)?,
                braked: r.get(2)?,
                admitted: r.get(3)?,
                rejected: r.get(4)?,
                detail: serde_json::from_str(&detail).expect("detail ist JSON"),
                examples: serde_json::from_str(&examples).expect("examples ist eine JSON-Liste"),
            })
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// Der einzige Beleg der Datei.
fn only(path: &Path) -> Evidence {
    let mut e = evidence(path);
    assert_eq!(e.len(), 1, "genau ein Beleg erwartet: {e:#?}");
    e.remove(0)
}

/// Am Deckel abgewiesene, nicht abgerufene interne URLs laut Zeilen der Datei.
fn rejected(path: &Path) -> Vec<String> {
    strings(
        path,
        "SELECT url FROM urls WHERE not_crawled_reason = 'pattern_cap' AND state <> 'done' \
         AND is_internal = 1 ORDER BY url",
    )
}

/// CRAWL-153/154: Manifest, Sicht und Zeilen der Datei sagen dasselbe; alle Belege sind `cap` und gebremst.
fn assert_consistent(path: &Path) {
    let ev = evidence(path);
    let rows = rejected(path);
    let sum: i64 = ev.iter().map(|e| e.rejected).sum();
    assert_eq!(
        number(path, "discarded_pattern_cap"),
        rows.len() as i64,
        "Manifest gegen Zeilen: {rows:#?}"
    );
    assert_eq!(
        sum,
        rows.len() as i64,
        "Summe rejected gegen Zeilen: {ev:#?}"
    );
    let patterns: BTreeSet<&str> = ev.iter().map(|e| e.pattern.as_str()).collect();
    assert_eq!(number(path, "trap_patterns"), patterns.len() as i64);
    assert_eq!(number(path, "discarded_trap_guard"), 0);
    if !rows.is_empty() {
        assert_eq!(number(path, "restricted"), 1);
    }
    for e in &ev {
        assert_eq!((e.signal.as_str(), e.braked), ("cap", 1), "{e:?}");
        assert!(e.examples.len() <= 5, "{e:?}");
    }
}

/// CRAWL-003/126: keine Adresse wurde doppelt abgerufen.
fn assert_no_duplicates(urls: &[String]) {
    let set: BTreeSet<&String> = urls.iter().collect();
    assert_eq!(set.len(), urls.len(), "doppelte Abrufe: {urls:#?}");
}

// ---------------------------------------------------------------------------------------------------------
// 1 Musterschlüssel
// ---------------------------------------------------------------------------------------------------------

/// Crawlt eine Startseite mit allen Adressen der Gruppen unter Deckel 1. Je Gruppe (Schlüssel, Adressen) wird genau die
/// erste Adresse abgerufen, alle weiteren sind unter dem Beleg des Schlüssels abgewiesen; `untracked` wird vollständig
/// abgerufen und hat keinen Beleg.
async fn assert_keys(cfg: CrawlConfig, groups: &[(&str, &[&str])], untracked: &[&str]) {
    let mut l: Vec<String> = Vec::new();
    for (_, urls) in groups {
        l.extend(urls.iter().map(|x| (*x).to_owned()));
    }
    l.extend(untracked.iter().map(|x| (*x).to_owned()));
    let c = crawl(SimSite::new().page(&u("/"), &links(&l)), cfg).await;
    let got: BTreeMap<String, (i64, i64)> = evidence(&c.path)
        .into_iter()
        .map(|e| (e.pattern, (e.admitted, e.rejected)))
        .collect();
    let want: BTreeMap<String, (i64, i64)> = groups
        .iter()
        .map(|(k, urls)| ((*k).to_owned(), (1, urls.len() as i64 - 1)))
        .collect();
    let wrong: Vec<String> = want
        .iter()
        .filter(|(k, v)| got.get(*k) != Some(v))
        .map(|(k, v)| format!("erwartet {k} {v:?}, gelesen {:?}", got.get(k)))
        .chain(
            got.iter()
                .filter(|(k, _)| !want.contains_key(*k))
                .map(|(k, v)| format!("unerwarteter Beleg {k} {v:?}")),
        )
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // Startseite, je Gruppe eine, alle nicht verfolgten.
    assert_eq!(
        c.fetcher.page_requests().len(),
        1 + groups.len() + untracked.len(),
        "{:#?}",
        c.fetched("http")
    );
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test]
async fn numbers_dates_and_identifiers_become_placeholders() {
    assert_keys(
        config(1),
        &[
            // nur Ziffern, gleich wie lang (30 Ziffern sind {n}, nicht {id}); mit und ohne Schrägstrich am Ende
            (
                "site.test/n/{n}",
                &[
                    "/n/1",
                    "/n/0",
                    "/n/007",
                    "/n/1/",
                    "/n/123456789012345678901234567890",
                ],
            ),
            ("site.test/{n}", &["/5", "/6/"]),
            (
                "site.test/tag/{n}/{n}/{n}",
                &["/tag/2026/12/22", "/tag/1999/1/1/"],
            ),
            // Datum mit Uhrzeit, 20 Zeichen aus Ziffern und Bindestrichen
            (
                "site.test/zeit/{id}",
                &["/zeit/2026-12-22-10-30-590", "/zeit/2025-01-01-00-00-001"],
            ),
            // UUID klein, groß, gemischt
            (
                "site.test/u/{id}",
                &[
                    "/u/550e8400-e29b-41d4-a716-446655440000",
                    "/u/F47AC10B-58CC-4372-A567-0E02B2C3D479",
                    "/u/f47ac10b-58CC-4372-a567-0e02b2c3d470/",
                ],
            ),
            // MD5, SHA-1, SHA-256, genau 20 Zeichen, nur Buchstaben
            (
                "site.test/h/{id}",
                &[
                    "/h/9e107d9d372bb6826bd81d3542a419d6",
                    "/h/2fd4e1c67a2d28fced849ee1bb76e7391b93eb12",
                    "/h/d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592",
                    "/h/0123456789abcdef0123",
                    "/h/DEADBEEFdeadbeefDEADBEEF",
                ],
            ),
            // ein Hexadezimalzeichen genügt
            (
                "site.test/s/{id}",
                &["/s/-------------------a", "/s/7-------------------"],
            ),
            (
                "site.test/a/{n}/b/{id}/c",
                &[
                    "/a/1/b/0123456789abcdef0123/c",
                    "/a/2/b/abcdefabcdefabcdefabcdef/c/",
                ],
            ),
        ],
        &[
            "/seite-12",
            "/seite-13",
            "/12.html",
            "/13.html",
            "/v1.2",
            // 10 bzw. 19 Zeichen
            "/d/2026-12-22",
            "/d/2026-12-23",
            "/h/0123456789abcdef012",
            "/h/0123456789abcdef013",
            // nur Bindestriche
            "/s/------------------------",
            // 24 Zeichen mit einem Buchstaben außerhalb von a–f
            "/h/abcdefabcdefabcdefabcdeg",
            "/h/abcdefabcdefabcdefabcdeh",
            // Vorzeichen, Unterstrich und Dezimalpunkt sind keine Ziffern
            "/k/-1",
            "/k/-2",
            "/k/1_0",
            "/k/3.5",
        ],
    )
    .await;
}

// spec: CRAWL-152
#[tokio::test]
async fn letter_case_and_percent_encoding_stay_in_the_key() {
    assert_keys(
        config(1),
        &[
            ("site.test/Seite/{n}", &["/Seite/1", "/Seite/2"]),
            ("site.test/seite/{n}", &["/seite/1", "/seite/2"]),
            // kodierte Schreibweise: roh und kodiert verlinkt sind dieselbe URL-Form (CRAWL-003)
            (
                "site.test/k%C3%A4se/{n}",
                &["/käse/1", "/k%C3%A4se/2", "/käse/3/"],
            ),
            ("site.test/a%20b/{n}", &["/a b/1", "/a%20b/2"]),
            // kodierte unreservierte Zeichen werden vor dem Schlüssel dekodiert (CRAWL-003)
            ("site.test/enc/{n}", &["/enc/%31", "/enc/%32%33", "/enc/4"]),
        ],
        &[
            "/Statisch",
            "/statisch",
            // kodierter Schrägstrich trennt keine Segmente
            "/teil/1%2F2",
            "/teil/1%2F3",
            // arabisch-indische Ziffern sind kodiert keine Ziffern
            "/ar/٣",
            "/ar/٤",
        ],
    )
    .await;
}

// spec: CRAWL-152
#[tokio::test]
async fn parameter_names_are_sorted_distinct_and_without_values() {
    assert_keys(
        config(1),
        &[
            (
                "site.test/q?a&b",
                &[
                    "/q?b=1&a=2",
                    "/q?a=2&b=1",
                    "/q?a=&b=",
                    "/q?a&b",
                    "/q?a=1&a=2&b=3&a",
                    "/q/?b=9&a=9",
                ],
            ),
            ("site.test/q?a", &["/q?a=1", "/q?a=2", "/q?a=b=c"]),
            ("site.test/q?druck", &["/q?druck", "/q?druck=1"]),
            // die Schreibweise der Namen zählt
            ("site.test/q?Seite", &["/q?Seite=1", "/q?Seite=2"]),
            ("site.test/q?seite", &["/q?seite=1", "/q?seite=2"]),
            // kodierte Schreibweise der Namen
            (
                "site.test/q?gr%C3%B6%C3%9Fe",
                &["/q?größe=m", "/q?gr%C3%B6%C3%9Fe=l"],
            ),
            // Ziffern in Namen und Werten sind keine Platzhalter
            ("site.test/q?2024", &["/q?2024=1", "/q?2024=2"]),
            // die Wurzel
            ("site.test/?p", &["/?p=1", "/?p=2"]),
            // Beispiel der Spezifikation
            (
                "site.test/produkte/{n}/bilder?farbe&groesse",
                &[
                    "/produkte/4711/bilder/?groesse=l&farbe=rot",
                    "/produkte/12/bilder?farbe=blau&groesse=s",
                ],
            ),
        ],
        &["/q"],
    )
    .await;
}

// spec: CRAWL-152
// spec: CRAWL-070
#[tokio::test]
async fn empty_pairs_and_an_empty_query_add_no_parameter_name() {
    // `/leer?` hat keinen Parameter und damit kein verfolgtes Muster. Leere Paare (`&&`) sind keine Parameter (CRAWL-070).
    assert_keys(
        config(1),
        &[(
            "site.test/q?a&b",
            &["/q?a=1&b=2", "/q?a=1&&b=3", "/q?&a=1&b=4&"],
        )],
        &["/leer?", "/leer"],
    )
    .await;
}

// spec: CRAWL-152
#[tokio::test]
async fn an_empty_segment_inside_the_path_is_kept() {
    assert_keys(
        config(1),
        &[
            ("site.test/x//{n}", &["/x//1", "/x//2"]),
            ("site.test/x/{n}", &["/x/1", "/x/2"]),
        ],
        &[],
    )
    .await;
}

// spec: CRAWL-152
// spec: CRAWL-008
#[tokio::test]
async fn host_and_port_belong_to_the_key_and_the_scheme_does_not() {
    // Start auf der Stammdomain: alle Subdomains und Ports sind intern (CRAWL-006, CRAWL-007).
    assert_keys(
        config(1),
        &[
            (
                "site.test/n/{n}",
                &[
                    "https://site.test/n/1",
                    "http://site.test/n/1",
                    "http://site.test:80/n/2",
                    "https://site.test:443/n/3",
                    "HTTPS://SITE.TEST/n/4",
                ],
            ),
            (
                "site.test:8443/n/{n}",
                &["https://site.test:8443/n/1", "http://site.test:8443/n/2"],
            ),
            // 443 ist für http kein Standardport
            (
                "site.test:443/n/{n}",
                &["http://site.test:443/n/1", "http://site.test:443/n/2"],
            ),
            (
                "blog.site.test/n/{n}",
                &["https://blog.site.test/n/1", "http://BLOG.site.test/n/2"],
            ),
            (
                "xn--mller-kva.site.test/n/{n}",
                &[
                    "https://müller.site.test/n/1",
                    "https://müller.site.test/n/2",
                ],
            ),
        ],
        &[],
    )
    .await;
}

// spec: CRAWL-152
#[tokio::test]
async fn the_minimum_length_of_identifiers_is_configurable_at_both_ends() {
    let hex = |n: usize, last: char| {
        let mut s: String = "0123456789abcdef".chars().cycle().take(n - 1).collect();
        s.push(last);
        format!("/h/{s}")
    };
    for min in [8usize, 16, 64] {
        let mut cfg = config(1);
        cfg.limits.pattern_id_min_length = min as u32;
        let (a, b) = (hex(min, 'a'), hex(min, 'b'));
        let (c, d) = (hex(min - 1, 'a'), hex(min - 1, 'b'));
        assert_keys(cfg, &[("site.test/h/{id}", &[&a, &b])], &[&c, &d]).await;
    }
}

// ---------------------------------------------------------------------------------------------------------
// 2 Vorrangregeln
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-152
#[tokio::test]
async fn a_priority_rule_merges_a_family_and_leaves_the_detail_empty() {
    let l = [
        "/filter/rot/",
        "/filter/blau/gross?x=1",
        "/filter/2024/12/?page=3",
        "/filter/gelb",
    ];
    let site = SimSite::new().page(&u("/"), &links(&l));
    let mut cfg = config(2);
    let rule = r"https?://site\.test/filter/.*";
    cfg.limits.pattern_rules = vec![rule.into()];
    let c = crawl(site.clone(), cfg).await;
    let e = only(&c.path);
    assert_eq!(e.pattern, rule);
    assert_eq!((e.admitted, e.rejected), (2, 2));
    assert_eq!(e.examples, vec![u(l[2]), u(l[3])]);
    // Nachtrag 5: auch mit Zählparameter und zwei Ziffernsegmenten bleibt `detail` leer.
    assert_eq!(e.detail, serde_json::json!({}));
    assert_eq!(c.fetched("/filter/"), vec![u(l[0]), u(l[1])]);
    assert_consistent(&c.path);

    // Ohne die Regel sind es verschiedene bzw. nicht verfolgte Muster: alles wird abgerufen.
    let c = crawl(site, config(2)).await;
    assert_eq!(c.fetched("/filter/").len(), 4);
    assert!(evidence(&c.path).is_empty());
}

// spec: CRAWL-152
#[tokio::test]
async fn the_first_matching_rule_wins_in_list_order() {
    let l = ["/f/rot/1", "/f/rot/2", "/f/rot/3", "/f/blau/1", "/f/blau/2"];
    let wide = r"https://site\.test/f/.*";
    let narrow = r"https://site\.test/f/rot/.*";
    // Eng zuerst: rot 3 URLs (1 auf, 2 ab), blau über die weite Regel (1 auf, 1 ab). Weit zuerst: ein Muster, 1 auf, 4 ab.
    for (rules, want) in [
        ([narrow, wide], vec![(wide, 1, 1), (narrow, 1, 2)]),
        ([wide, narrow], vec![(wide, 1, 4)]),
    ] {
        let mut cfg = config(1);
        cfg.limits.pattern_rules = rules.iter().map(|r| (*r).to_owned()).collect();
        let c = crawl(SimSite::new().page(&u("/"), &links(&l)), cfg).await;
        let got: BTreeSet<(String, i64, i64)> = evidence(&c.path)
            .into_iter()
            .map(|e| (e.pattern, e.admitted, e.rejected))
            .collect();
        let want: BTreeSet<(String, i64, i64)> = want
            .into_iter()
            .map(|(p, a, r)| (p.to_owned(), a, r))
            .collect();
        assert_eq!(got, want, "Regeln {rules:?}");
        assert_consistent(&c.path);
    }
}

// spec: CRAWL-152
// spec: CRAWL-109
#[tokio::test]
async fn rules_match_the_whole_encoded_url_and_respect_letter_case() {
    // Ohne Treffer gilt der gewöhnliche Schlüssel: Die statischen Adressen sind dann nicht verfolgt.
    let l = ["/filter/a", "/filter/b", "/k%C3%A4se/a", "/k%C3%A4se/b"];
    for (rule, hits) in [
        ("/filter/", 0),
        (r"https://site\.test/filter/", 0),
        (r"https://site\.test/Filter/.*", 0),
        (r"https://site\.test/käse/.*", 0),
        (r"https://site\.test/k%C3%A4se/.*", 1),
        (r"(?i).*/FILTER/.*", 1),
    ] {
        let mut cfg = config(1);
        cfg.limits.pattern_rules = vec![rule.into()];
        let c = crawl(SimSite::new().page(&u("/"), &links(&l)), cfg).await;
        let e = evidence(&c.path);
        assert_eq!(e.len(), hits, "{rule}: {e:#?}");
        if hits == 1 {
            assert_eq!((e[0].pattern.as_str(), e[0].rejected), (rule, 1));
        }
        assert_eq!(c.fetcher.page_requests().len(), 5 - hits, "{rule}");
    }
}

// spec: CRAWL-152
#[tokio::test]
async fn one_rule_covering_two_hosts_is_one_pattern() {
    let l = [
        "https://site.test/p/a",
        "https://blog.site.test/p/b",
        "https://blog.site.test/p/c",
    ];
    let mut cfg = config(2);
    cfg.limits.pattern_rules = vec![r"https?://[^/]+/p/.*".into()];
    let c = crawl(SimSite::new().page(&u("/"), &links(&l)), cfg).await;
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (2, 1));
    assert_eq!(c.fetcher.count(l[2]), 0);
}

// ---------------------------------------------------------------------------------------------------------
// 3 Deckel am Grenzwert, Beleg, Zähler
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-152
// spec: CRAWL-153
// spec: CRAWL-154
#[tokio::test]
async fn the_cap_bites_exactly_after_the_limit() {
    for n in [4u32, 5, 6] {
        let l = range("/liste/", 1..=n);
        let c = crawl(SimSite::new().page(&u("/"), &links(&l)), config(5)).await;
        let admitted = n.min(5);
        assert_eq!(
            c.fetched("/liste/"),
            full(&range("/liste/", 1..=admitted)),
            "n = {n}"
        );
        assert_consistent(&c.path);
        assert_eq!(
            number(&c.path, "discarded_pattern_cap"),
            i64::from(n - admitted)
        );
        assert_eq!(number(&c.path, "restricted"), i64::from(n > 5));
        assert_eq!(number(&c.path, "trap_patterns"), i64::from(n > 5));
        assert_eq!(
            manifest(&c.path)["completeness"].as_deref(),
            Some("complete")
        );
        if n <= 5 {
            assert!(evidence(&c.path).is_empty(), "n = {n}");
        } else {
            let e = only(&c.path);
            assert_eq!((e.admitted, e.rejected), (5, 1));
        }
    }
}

// spec: CRAWL-152
// spec: CRAWL-153
#[tokio::test]
async fn the_evidence_names_the_first_five_rejected_urls_in_order() {
    // Deckel 2: aufgenommen 9, 4; abgewiesen in dieser Reihenfolge 7, 1, 8, 3, 6 und 2, 5. `/liste/7` ist zweimal verlinkt.
    let order = [9, 4, 7, 1, 7, 8, 3, 6, 2, 5];
    let l: Vec<String> = order.iter().map(|i| format!("/liste/{i}")).collect();
    let c = crawl(SimSite::new().page(&u("/"), &links(&l)), config(2)).await;
    let e = only(&c.path);
    assert_eq!(e.pattern, "site.test/liste/{n}");
    assert_eq!((e.admitted, e.rejected), (2, 7));
    let want: Vec<String> = [7, 1, 8, 3, 6]
        .iter()
        .map(|i| u(&format!("/liste/{i}")))
        .collect();
    assert_eq!(e.examples, want);
    assert_consistent(&c.path);
    // Wirkung: Die abgewiesenen URLs bleiben Outlinks der Quellseite, erscheinen aber nicht als abgerufene Zeilen.
    let out = strings(
        &c.path,
        "SELECT DISTINCT target_address FROM q_links WHERE source_address = 'https://site.test/'",
    );
    assert_eq!(out.len(), 9, "{out:?}");
    assert_eq!(
        int(
            &c.path,
            "SELECT count(*) FROM q_urls WHERE crawled = 1 AND address LIKE '%/liste/%'"
        ),
        2
    );
    assert_eq!(
        int(
            &c.path,
            "SELECT count(*) FROM urls WHERE in_tables = 1 AND not_crawled_reason = 'pattern_cap'"
        ),
        0,
        "Klärung 13: abgewiesene URLs stehen nicht in den Tabellen"
    );
}

// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test]
async fn a_rejected_url_linked_from_many_pages_counts_once() {
    let hubs: Vec<String> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|x| format!("/hub/{x}"))
        .collect();
    let mut site = SimSite::new().page(&u("/"), &links(&hubs));
    for h in &hubs {
        site = site.page(&u(h), &links(&["/liste/1", "/liste/2", "/liste/3"]));
    }
    let c = crawl(site, config(2)).await;
    assert_eq!(rejected(&c.path), vec![u("/liste/3")]);
    assert_eq!(only(&c.path).rejected, 1);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-153
#[tokio::test]
async fn the_detail_marks_counters_and_calendars() {
    // (Adressen, Muster, counter_name, numeric_pair)
    type Case = (fn(u32) -> String, &'static str, Option<&'static str>, bool);
    let cases: [Case; 8] = [
        (
            |i| format!("/kalender?monat={i}"),
            "site.test/kalender?monat",
            Some("monat"),
            false,
        ),
        // Vergleich ohne Groß-/Kleinschreibung, Schreibweise der URL (Nachtrag 5)
        (
            |i| format!("/gross?PAGE={i}"),
            "site.test/gross?PAGE",
            Some("PAGE"),
            false,
        ),
        (
            |i| format!("/mix?farbe=x&offset={i}"),
            "site.test/mix?farbe&offset",
            Some("offset"),
            false,
        ),
        // nicht in der Liste; ein Name, der nur einen Listennamen enthält, zählt nicht
        (|i| format!("/x?nr={i}"), "site.test/x?nr", None, false),
        (
            |i| format!("/x?pages={i}"),
            "site.test/x?pages",
            None,
            false,
        ),
        (
            |i| format!("/archiv/2024/{i}/"),
            "site.test/archiv/{n}/{n}",
            None,
            true,
        ),
        // Ziffernsegmente nicht hintereinander
        (
            |i| format!("/a/{i}/b/{i}"),
            "site.test/a/{n}/b/{n}",
            None,
            false,
        ),
        (
            |i| format!("/k/2024/{i}?week={i}"),
            "site.test/k/{n}/{n}?week",
            Some("week"),
            true,
        ),
    ];
    for (url, pattern, counter, pair) in cases {
        let l: Vec<String> = (1..=4).map(url).collect();
        let c = crawl(SimSite::new().page(&u("/"), &links(&l)), config(2)).await;
        let e = only(&c.path);
        assert_eq!(e.pattern, pattern);
        assert_eq!(
            e.detail.get("counter_name").and_then(|v| v.as_str()),
            counter,
            "{pattern}: {}",
            e.detail
        );
        assert_eq!(
            e.detail.get("numeric_pair").and_then(|v| v.as_bool()) == Some(true),
            pair,
            "{pattern}: {}",
            e.detail
        );
    }

    // Eigene Liste ersetzt die Vorgabe.
    let mut cfg = config(1);
    cfg.limits.pattern_counter_names = vec!["Blatt".into()];
    let l = ["/b?blatt=1", "/b?blatt=2", "/b?page=1", "/b?page=2"];
    let c = crawl(SimSite::new().page(&u("/"), &links(&l)), cfg).await;
    let e = evidence(&c.path);
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].detail["counter_name"], "blatt");
    assert!(e[1].detail.get("counter_name").is_none_or(|v| v.is_null()));
}

// spec: CRAWL-152
#[tokio::test]
async fn many_threads_never_admit_more_than_the_cap() {
    // 200 Seiten, die sich gegenseitig verlinken; 20 gewöhnliche Seiten. Deckel 50, 10 Threads.
    let plain: Vec<String> = (b'a'..b'a' + 20)
        .map(|b| format!("/info/{}", b as char))
        .collect();
    let mut first = plain.clone();
    first.extend(range("/liste/", 1..=10));
    let mut site = SimSite::new()
        .delay(Duration::from_millis(2))
        .page(&u("/"), &links(&first));
    for i in 1..=200u32 {
        site = site.page(
            &u(&format!("/liste/{i}")),
            &links(&range("/liste/", (i + 1)..=(i + 12).min(200))),
        );
    }
    let mut cfg = config(50);
    cfg.speed.threads = 10;
    let c = crawl(site, cfg).await;
    let got = c.fetched("/liste/");
    assert_no_duplicates(&got);
    assert_eq!(got.len(), 50);
    assert_eq!(sorted(c.fetched("/info/")), full(&plain));
    assert_eq!(only(&c.path).admitted, 50);
    assert_consistent(&c.path);
}

// spec: CRAWL-153
#[tokio::test]
async fn the_view_is_described_in_q_columns() {
    let c = crawl(SimSite::new().page(&u("/"), &links::<&str>(&[])), config(1)).await;
    let got: BTreeSet<String> = strings(
        &c.path,
        "SELECT \"column\" FROM q_columns WHERE \"view\" = 'q_trap_evidence'",
    )
    .into_iter()
    .collect();
    let want: BTreeSet<String> = [
        "signal",
        "pattern",
        "braked",
        "admitted",
        "rejected",
        "detail",
        "examples",
        "first_seen_at",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    assert_eq!(got, want);
}

// ---------------------------------------------------------------------------------------------------------
// 4 Reihenfolge der Prüfungen
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test]
async fn urls_failing_an_earlier_check_take_no_slot_and_keep_their_reason() {
    type Tweak = fn(&mut CrawlConfig);
    type Case = (
        &'static str,
        Tweak,
        [&'static str; 3],
        [&'static str; 3],
        Option<&'static str>,
    );
    // Je Fall: drei Adressen, die an einer bestehenden Grenze scheitern, davor und nach dem Vollwerden desselben Musters
    // verlinkt; dazwischen drei gewöhnliche Adressen des Musters. Deckel 2: zwei werden aufgenommen, eine abgewiesen.
    let cases: [Case; 5] = [
        (
            "Ordnertiefe",
            |c| c.limits.max_folder_depth = Some(1),
            ["/l/1/", "/l/2/", "/l/3/"],
            ["/l/4", "/l/5", "/l/6"],
            Some("discarded_folder_depth"),
        ),
        (
            "Parameterzahl",
            |c| c.limits.max_query_params = Some(1),
            ["/l/1?a=1&a=2", "/l/2?a=1&a=2", "/l/3?a=1&a=2"],
            ["/l/4?a=1", "/l/5?a=1", "/l/6?a=1"],
            Some("discarded_query_params"),
        ),
        (
            "URL-Länge",
            |c| c.limits.max_url_length = 30,
            [
                "/l/11111111111111111111",
                "/l/22222222222222222222",
                "/l/33333333333333333333",
            ],
            ["/l/4", "/l/5", "/l/6"],
            Some("discarded_url_length"),
        ),
        (
            "Exclude",
            |c| c.scope.exclude = vec![".*/l/9.*".into()],
            ["/l/91", "/l/92", "/l/93"],
            ["/l/4", "/l/5", "/l/6"],
            None,
        ),
        (
            "Include",
            |c| c.scope.include = vec![".*/l/[4-6]".into()],
            ["/l/1", "/l/2", "/l/3"],
            ["/l/4", "/l/5", "/l/6"],
            None,
        ),
    ];
    for (name, tweak, failing, normal, key) in cases {
        let l = [
            failing[0], failing[1], normal[0], normal[1], normal[2], failing[2],
        ];
        let mut cfg = config(2);
        tweak(&mut cfg);
        let c = crawl(SimSite::new().page(&u("/"), &links(&l)), cfg).await;
        assert_eq!(c.fetched("/l/"), vec![u(normal[0]), u(normal[1])], "{name}");
        assert_eq!(rejected(&c.path), vec![u(normal[2])], "{name}");
        let e = only(&c.path);
        assert_eq!((e.admitted, e.rejected), (2, 1), "{name}");
        if let Some(key) = key {
            assert_eq!(number(&c.path, key), 3, "{name}: {key}");
        }
        assert_consistent(&c.path);
    }
}

// spec: CRAWL-152
// spec: CRAWL-067
#[tokio::test]
async fn the_crawl_depth_is_checked_before_the_cap() {
    // Tiefe 1, Deckel 1: `/l/1` aufgenommen, `/l/2` abgewiesen. `/l/1` (Tiefe 1) verlinkt `/l/3`, `/l/4` (Tiefe 2) im
    // vollen Muster: Grund ist die Tiefe.
    let site = SimSite::new()
        .page(&u("/"), &links(&["/l/1", "/l/2"]))
        .page(&u("/l/1"), &links(&["/l/3", "/l/4"]));
    let mut cfg = config(1);
    cfg.limits.max_depth = Some(1);
    let c = crawl(site, cfg).await;
    assert_eq!(rejected(&c.path), vec![u("/l/2")]);
    assert_eq!(number(&c.path, "discarded_depth_limit"), 2);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test]
async fn nofollow_takes_no_slot_and_a_later_rejection_replaces_the_reason() {
    // `/l/1` nur als nofollow gefunden: kein Platz. `/l/2`, `/l/3` füllen Deckel 2. `/z` verlinkt `/l/1` ohne nofollow:
    // jetzt weist der Deckel ab, und nach Klärung 7 gilt der neue Grund.
    let body = format!(
        "<a rel=\"nofollow\" href=\"/l/1\">n</a>{}",
        anchors(&["/l/2", "/l/3", "/z"])
    );
    let site = SimSite::new()
        .page(&u("/"), &html("", &body))
        .page(&u("/z"), &links(&["/l/1"]));
    let c = crawl(site, config(2)).await;
    assert_eq!(c.fetched("/l/"), vec![u("/l/2"), u("/l/3")]);
    assert_eq!(rejected(&c.path), vec![u("/l/1")]);
    assert_eq!(only(&c.path).examples, vec![u("/l/1")]);
    assert_consistent(&c.path);
}

// ---------------------------------------------------------------------------------------------------------
// 5 Fundwege
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-152
#[tokio::test]
async fn the_start_url_counts_for_its_pattern() {
    // Start `/liste/1` belegt einen von drei Plätzen: `/liste/2`, `/liste/3` folgen, 4 und 5 werden abgewiesen.
    let site = SimSite::new().page(&u("/liste/1"), &links(&range("/liste/", 1..=5)));
    let c = crawl_source(site, config(3), spider("/liste/1")).await;
    assert_eq!(c.fetched("/liste/"), full(&range("/liste/", 1..=3)));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (3, 2));
}

// spec: CRAWL-152
// spec: CRAWL-028
#[tokio::test]
async fn list_urls_are_never_rejected_but_count() {
    // Liste mit 10 URLs, Deckel 4, Tiefe 1: alle 10 werden abgerufen. `/liste/1` verlinkt `/liste/50` und `/frei/1`:
    // `/liste/50` trifft auf ein volles Muster (10 ≥ 4), `/frei/1` nicht.
    let mut items = full(&range("/liste/", 1..=10));
    items.push("https://andere.test/liste/1".into());
    let site = SimSite::new().page(
        &u("/liste/1"),
        &links(&["/liste/50", "/frei/1", "https://andere.test/liste/2"]),
    );
    let mut cfg = config(4);
    cfg.limits.max_depth = Some(1);
    let list = |items: &[String]| CrawlSource::List {
        items: items.to_vec(),
        label: "liste.txt".into(),
    };
    let c = crawl_source(site.clone(), cfg.clone(), list(&items)).await;
    assert_eq!(
        sorted(c.fetched("/liste/")),
        sorted(full(&range("/liste/", 1..=10)))
    );
    assert_eq!(c.fetched("/frei/").len(), 1);
    // eigener Host, eigener Zähler
    assert_eq!(c.fetched("https://andere.test/").len(), 2);
    let e = only(&c.path);
    assert_eq!(
        (e.pattern.as_str(), e.admitted, e.rejected),
        ("site.test/liste/{n}", 10, 1)
    );
    assert_consistent(&c.path);

    // Reine Liste ohne Folgelinks: nichts abgewiesen, kein Beleg.
    cfg.limits.max_depth = None;
    let c = crawl_source(site, cfg, list(&items)).await;
    assert_eq!(c.fetcher.page_requests().len(), 11);
    assert!(evidence(&c.path).is_empty());
    assert_eq!(number(&c.path, "restricted"), 0);
}

fn sitemap_site(entries: &str, late: &[String]) -> SimSite {
    // `late` ist erst nach fünf Stufen verlinkt, damit die Sitemap vorher gelesen ist.
    let mut site = SimSite::new()
        .asset(
            &u("/sitemap.xml"),
            "application/xml",
            &format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" \
                 xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">{entries}</urlset>"
            ),
        )
        .page(&u("/"), &links(&["/s/a"]));
    for (a, b) in [("a", "b"), ("b", "c"), ("c", "d"), ("d", "e")] {
        site = site.with(
            &u(&format!("/s/{a}")),
            sim_page(links(&[format!("/s/{b}")]), &[], 50),
        );
    }
    site.page(&u("/s/e"), &links(late))
}

fn locs(prefix: &str, n: u32) -> String {
    range(prefix, 1..=n)
        .iter()
        .map(|p| format!("<url><loc>{}</loc></url>", u(p)))
        .collect()
}

// spec: CRAWL-152
#[tokio::test]
async fn sitemap_urls_are_capped_by_default() {
    let mut cfg = config(3);
    cfg.sitemaps.urls = vec![u("/sitemap.xml")];
    let c = crawl(sitemap_site(&locs("/p/", 8), &[]), cfg).await;
    assert_eq!(c.fetched("/p/").len(), 3);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (3, 5));
    assert_eq!(
        int(
            &c.path,
            "SELECT count(DISTINCT url_id) FROM q_sitemap_urls WHERE address LIKE '%/p/%'"
        ),
        8,
        "abgewiesene Einträge bleiben Sitemap-Einträge"
    );
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test]
async fn exempt_sitemap_urls_are_all_fetched_and_still_count() {
    // Nachtrag 1: 8 Sitemap-URLs füllen das Muster (Deckel 3); der später gefundene Link `/p/100` wird abgewiesen.
    let mut cfg = config(3);
    cfg.sitemaps.urls = vec![u("/sitemap.xml")];
    cfg.limits.pattern_exempt_sitemap_urls = true;
    let c = crawl(sitemap_site(&locs("/p/", 8), &["/p/100".into()]), cfg).await;
    assert_eq!(sorted(c.fetched("/p/")), full(&range("/p/", 1..=8)));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (8, 1));
    assert_eq!(e.examples, vec![u("/p/100")]);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test]
async fn hreflang_targets_in_exempt_sitemaps_stay_capped() {
    // Klärung 8: Die Ausnahme gilt nur für `<loc>`.
    let entries: String = (1..=4)
        .map(|i| {
            format!(
                "<url><loc>{}</loc><xhtml:link rel=\"alternate\" hreflang=\"en\" href=\"{}\"/></url>",
                u(&format!("/de/{i}")),
                u(&format!("/en/{i}"))
            )
        })
        .collect();
    let mut cfg = config(2);
    cfg.sitemaps.urls = vec![u("/sitemap.xml")];
    cfg.limits.pattern_exempt_sitemap_urls = true;
    cfg.spider.hreflang = StoreCrawl::ON;
    let c = crawl(sitemap_site(&entries, &[]), cfg).await;
    assert_eq!(c.fetched("/de/").len(), 4);
    assert_eq!(c.fetched("/en/").len(), 2);
    let e = only(&c.path);
    assert_eq!(
        (e.pattern.as_str(), e.admitted, e.rejected),
        ("site.test/en/{n}", 2, 2)
    );
}

// spec: CRAWL-152
// spec: CRAWL-072
#[tokio::test]
async fn http_redirect_targets_are_exempt_and_count() {
    // `/r/1` → … → `/r/9` (acht Weiterleitungen, alle 3xx-Arten), Deckel 3: alle neun Schritte werden abgerufen. Danach
    // ist das Muster voll: der Link `/r/50` auf der letzten Seite wird abgewiesen.
    let mut site = SimSite::new().page(&u("/"), &links(&["/r/1"]));
    for (i, code) in [301, 302, 303, 307, 308, 301, 302, 307].iter().enumerate() {
        site = site.redirect(
            &u(&format!("/r/{}", i + 1)),
            *code,
            &format!("/r/{}", i + 2),
        );
    }
    site = site.page(&u("/r/9"), &links(&["/r/50"]));
    let c = crawl(site, config(3)).await;
    assert_eq!(c.fetched("/r/"), full(&range("/r/", 1..=9)));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (9, 1));
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test]
async fn a_rejected_url_reached_by_redirect_is_fetched_and_no_longer_rejected() {
    // Deckel 2: 1, 2 aufgenommen, 3 und 4 abgewiesen. `/weiter` leitet auf 3 um: 3 wird abgerufen. Übrig bleibt 4.
    let site = SimSite::new()
        .page(
            &u("/"),
            &links(&["/l/1", "/l/2", "/l/3", "/l/4", "/weiter"]),
        )
        .redirect(&u("/weiter"), 302, "/l/3");
    let c = crawl(site, config(2)).await;
    assert_eq!(c.fetched("/l/"), full(&range("/l/", 1..=3)));
    assert_eq!(rejected(&c.path), vec![u("/l/4")]);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (3, 1));
    assert_eq!(number(&c.path, "discarded_pattern_cap"), 1);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-015
#[tokio::test]
async fn meta_and_http_refresh_chains_end_at_the_cap() {
    let mut site = SimSite::new().page(&u("/"), &links(&["/m/1", "/h/1"]));
    for i in 1..=8 {
        site = site
            .page(
                &u(&format!("/m/{i}")),
                &html(
                    &format!(
                        "<meta http-equiv=\"refresh\" content=\"0; url=/m/{}\">",
                        i + 1
                    ),
                    "",
                ),
            )
            .with(
                &u(&format!("/h/{i}")),
                sim_page(
                    html("", ""),
                    &[("refresh", &format!("0; url=/h/{}", i + 1))],
                    0,
                ),
            );
    }
    // Voraussetzung ohne Deckel: beide Ketten laufen durch.
    let c = crawl(site.clone(), config(0)).await;
    assert_eq!((c.fetched("/m/").len(), c.fetched("/h/").len()), (9, 9));
    let c = crawl(site, config(3)).await;
    assert_eq!(c.fetched("/m/"), full(&range("/m/", 1..=3)));
    assert_eq!(c.fetched("/h/"), full(&range("/h/", 1..=3)));
    let e = evidence(&c.path);
    assert_eq!(
        e.iter()
            .map(|e| (e.admitted, e.rejected))
            .collect::<Vec<_>>(),
        vec![(3, 1), (3, 1)]
    );
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test]
async fn every_other_link_type_is_capped() {
    type Tweak = fn(&mut CrawlConfig);
    type Make = fn(u32) -> SimPage;
    // Je Fundweg fünf Seiten `/q/a` … `/q/e`, jede nennt ein Ziel `/ziel/<i>`; Deckel 2 → zwei Abrufe, drei abgewiesen.
    let cases: [(&str, Tweak, Make); 9] = [
        (
            "Canonical",
            |_| {},
            |i| {
                sim_page(
                    html(&format!("<link rel=\"canonical\" href=\"/ziel/{i}\">"), ""),
                    &[],
                    0,
                )
            },
        ),
        (
            "HTTP-Canonical",
            |_| {},
            |i| {
                sim_page(
                    html("", ""),
                    &[("link", &format!("</ziel/{i}>; rel=\"canonical\""))],
                    0,
                )
            },
        ),
        (
            "Canonicals immer folgen",
            |c| {
                c.advanced.always_follow_canonicals = true;
                c.limits.max_depth = Some(1);
            },
            |i| {
                sim_page(
                    html(&format!("<link rel=\"canonical\" href=\"/ziel/{i}\">"), ""),
                    &[],
                    0,
                )
            },
        ),
        (
            "hreflang",
            |c| c.spider.hreflang = StoreCrawl::ON,
            |i| {
                sim_page(
                    html(
                        &format!("<link rel=\"alternate\" hreflang=\"en\" href=\"/ziel/{i}\">"),
                        "",
                    ),
                    &[],
                    0,
                )
            },
        ),
        (
            "rel next",
            |c| c.spider.pagination = StoreCrawl::ON,
            |i| {
                sim_page(
                    html(&format!("<link rel=\"next\" href=\"/ziel/{i}\">"), ""),
                    &[],
                    0,
                )
            },
        ),
        (
            "rel prev",
            |c| c.spider.pagination = StoreCrawl::ON,
            |i| {
                sim_page(
                    html(&format!("<link rel=\"prev\" href=\"/ziel/{i}\">"), ""),
                    &[],
                    0,
                )
            },
        ),
        (
            "iframe (Klärung 8)",
            |_| {},
            |i| {
                sim_page(
                    html("", &format!("<iframe src=\"/ziel/{i}\"></iframe>")),
                    &[],
                    0,
                )
            },
        ),
        (
            "Meta-Refresh",
            |_| {},
            |i| {
                sim_page(
                    html(
                        &format!("<meta http-equiv=\"refresh\" content=\"0;url=/ziel/{i}\">"),
                        "",
                    ),
                    &[],
                    0,
                )
            },
        ),
        (
            "Mobile Alternate",
            |c| c.spider.mobile_alternate = StoreCrawl::ON,
            |i| {
                sim_page(
                    html(
                        &format!("<link rel=\"alternate\" media=\"only screen and (max-width: 640px)\" href=\"/ziel/{i}\">"),
                        "",
                    ),
                    &[],
                    0,
                )
            },
        ),
    ];
    let pages = ["/q/a", "/q/b", "/q/c", "/q/d", "/q/e"];
    let mut bad = Vec::new();
    for (name, tweak, make) in cases {
        let mut site = SimSite::new().page(&u("/"), &links(&pages));
        for (i, p) in pages.iter().enumerate() {
            site = site.with(&u(p), make(i as u32 + 1));
        }
        for (cap, want) in [(0, 5), (2, 2)] {
            let mut cfg = config(cap);
            tweak(&mut cfg);
            let c = crawl(site.clone(), cfg).await;
            let n = c.fetched("/ziel/").len();
            let r = rejected(&c.path).len();
            if (n, r) != (want, 5 - want) {
                bad.push(format!(
                    "{name}, Deckel {cap}: {n} abgerufen, {r} abgewiesen"
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// spec: CRAWL-152
#[tokio::test]
async fn resources_and_their_redirect_targets_are_exempt_and_take_no_slot() {
    // Bilder, CSS, JavaScript und Medien unter `/r/<n>` (gleiches Muster), Bild 1 leitet auf `/r/101` um. Deckel 2: alle
    // Ressourcen werden abgerufen; danach passen noch genau zwei gewöhnliche Links des Musters.
    let head = "<link rel=\"stylesheet\" href=\"/r/11\"><link rel=\"stylesheet\" href=\"/r/12\">\
                <script src=\"/r/21\"></script><script src=\"/r/22\"></script>";
    let body = "<img src=\"/r/1\" alt=\"\"><img src=\"/r/2\" alt=\"\"><img src=\"/r/3\" alt=\"\">\
                <video src=\"/r/31\"></video><audio src=\"/r/32\"></audio>\
                <a href=\"/s/a\">weiter</a>";
    let mut site = SimSite::new()
        .page(&u("/"), &html(head, body))
        .page(&u("/s/a"), &links(&["/s/b"]))
        .page(&u("/s/b"), &links(&range("/r/", 201..=203)))
        .redirect(&u("/r/1"), 302, "/r/101")
        .asset(&u("/r/101"), "image/png", "PNG")
        .asset(&u("/r/2"), "image/png", "PNG")
        .asset(&u("/r/3"), "image/png", "PNG");
    for (p, t) in [
        ("/r/11", "text/css"),
        ("/r/12", "text/css"),
        ("/r/21", "application/javascript"),
        ("/r/22", "application/javascript"),
        ("/r/31", "video/mp4"),
        ("/r/32", "audio/mpeg"),
    ] {
        site = site.asset(&u(p), t, "");
    }
    let c = crawl(site, config(2)).await;
    let mut want = vec![1, 2, 3, 11, 12, 21, 22, 31, 32, 101, 201, 202]
        .into_iter()
        .map(|i| u(&format!("/r/{i}")))
        .collect::<Vec<_>>();
    want.sort();
    assert_eq!(sorted(c.fetched("/r/")), want);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (2, 1));
    assert_eq!(e.examples, vec![u("/r/203")]);
}

// spec: CRAWL-152
// spec: CRAWL-010
#[tokio::test]
async fn external_urls_and_urls_outside_the_start_folder_have_no_pattern() {
    let mut l = range("/shop/", 1..=4);
    l.extend(range("/blog/", 1..=4));
    l.extend(range("https://fremd.example/x/", 1..=4));
    let mut cfg = config(2);
    cfg.scope.subfolder_only = true;
    let c = crawl_source(
        SimSite::new().page(&u("/shop/"), &links(&l)),
        cfg,
        spider("/shop/"),
    )
    .await;
    assert_eq!(c.fetched("/shop/").len(), 3, "Start und zwei des Musters");
    assert_eq!(c.fetched("/blog/").len(), 4, "Nachtrag 6");
    assert_eq!(c.fetched("https://fremd.example/").len(), 4);
    assert_eq!(only(&c.path).pattern, "site.test/shop/{n}");
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test]
async fn hosts_have_separate_caps() {
    let mut l = Vec::new();
    for h in [
        "https://site.test",
        "https://a.site.test",
        "https://b.site.test",
    ] {
        l.extend(range(&format!("{h}/l/"), 1..=3));
    }
    let c = crawl(SimSite::new().page(&u("/"), &links(&l)), config(2)).await;
    let e: Vec<(String, i64, i64)> = evidence(&c.path)
        .into_iter()
        .map(|e| (e.pattern, e.admitted, e.rejected))
        .collect();
    assert_eq!(
        e,
        ["a.site.test", "b.site.test", "site.test"]
            .iter()
            .map(|h| (format!("{h}/l/{{n}}"), 2, 1))
            .collect::<Vec<_>>()
    );
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-004
#[tokio::test]
async fn a_url_with_a_fragment_takes_one_slot() {
    let l = ["/l/1#a", "/l/2#a", "/l/3#a", "/l/4#a"];
    // Option an: vier eigene URLs, Deckel 3 → drei aufgenommen (Klärung 9: höchstens ein Platz je URL).
    let mut cfg = config(3);
    cfg.advanced.crawl_fragments = true;
    let c = crawl(SimSite::new().page(&u("/"), &links(&l)), cfg).await;
    assert_eq!(c.fetched("/l/").len(), 3);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (3, 1));
    // Manifest und Beleg zählen die Adresse einmal. Ob die Datei dafür eine Zeile führt oder je eine mit und ohne
    // Fragment, legt die Spezifikation nicht fest; verglichen wird deshalb die Adresse ohne Fragment.
    assert_eq!(number(&c.path, "discarded_pattern_cap"), 1);
    let addresses: BTreeSet<String> = rejected(&c.path)
        .iter()
        .map(|r| r.split('#').next().unwrap().to_owned())
        .collect();
    assert_eq!(addresses, BTreeSet::from([u("/l/4")]));

    // Option aus: `/l/1`, `/l/1#a`, `/l/1#b` sind eine URL und belegen einen Platz.
    let l = ["/l/1#a", "/l/1#b", "/l/1", "/l/2#x", "/l/3"];
    let c = crawl(SimSite::new().page(&u("/"), &links(&l)), config(2)).await;
    assert_eq!(c.fetched("/l/"), vec![u("/l/1"), u("/l/2")]);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (2, 1));
}

// spec: CRAWL-152
// spec: CRAWL-018
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hsts_upgrades_are_exempt_like_http_redirects() {
    // `https://site.test/` sendet HSTS und verlinkt `http://site.test/x/1` … `/3`. Deckel 2: 1 und 2 aufgenommen, 3
    // abgewiesen. Die Umleitungen auf `https` (gleiches Muster) werden trotz vollem Muster abgerufen und zählen mit.
    let dir = tempfile::tempdir().unwrap();
    let body = links(&range("http://site.test/x/", 1..=3)).replace('"', "\\\"");
    let mut toml = format!(
        "[[route]]\npath = \"/\"\ncontent_type = \"text/html; charset=utf-8\"\nbody = \"{body}\"\n\
         [route.headers]\nStrict-Transport-Security = \"max-age=31536000\"\n"
    );
    for i in 1..=3 {
        toml.push_str(&format!(
            "\n[[route]]\npath = \"/x/{i}\"\ncontent_type = \"text/html\"\nbody = \"ok\"\n"
        ));
    }
    std::fs::write(dir.path().join("scenario.toml"), toml).unwrap();
    let fx = crawl_dir_with(dir.path(), "https://site.test/", config(2), test_deps()).await;
    let path = fx.file.path().to_path_buf();
    let x: Vec<(String, bool)> = fx
        .site
        .requests()
        .into_iter()
        .filter(|r| r.path().starts_with("/x/"))
        .map(|r| (r.path_and_query, r.tls))
        .collect();
    assert_eq!(x, vec![("/x/1".into(), true), ("/x/2".into(), true)]);
    let e = only(&path);
    assert_eq!(
        (e.pattern.as_str(), e.admitted, e.rejected),
        ("site.test/x/{n}", 4, 1)
    );
    assert_eq!(rejected(&path), vec!["http://site.test/x/3".to_string()]);
    assert_consistent(&path);
}

// ---------------------------------------------------------------------------------------------------------
// 6 JavaScript-Rendering
// ---------------------------------------------------------------------------------------------------------

/// Browser-Ersatz: je Adresse Ziel der Navigation und gerendertes HTML.
#[derive(Default)]
struct FakeBrowser {
    pages: HashMap<String, (Option<String>, String)>,
}

impl Renderer for FakeBrowser {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _opts: &'a RenderOpts,
    ) -> BoxFuture<'a, Result<RenderedPage, RenderError>> {
        Box::pin(async move {
            let (nav, dom) = self.pages.get(url).cloned().unwrap_or((None, html("", "")));
            Ok(RenderedPage {
                dom_html: dom,
                navigation_url: Some(nav.unwrap_or_else(|| url.to_owned())),
                ..Default::default()
            })
        })
    }
}

async fn crawl_rendered(site: SimSite, cap: u64, browser: FakeBrowser) -> Crawl {
    let mut cfg = config(cap);
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.screenshots.enabled = false;
    let mut deps = test_deps();
    deps.renderer = Some(Arc::new(browser));
    let c = launch(site, cfg, spider("/"), deps).await.finish().await;
    assert_eq!(c.summary.state, CrawlState::Completed);
    c
}

// spec: CRAWL-152
// spec: CRAWL-016
#[tokio::test]
async fn a_chain_of_javascript_redirects_ends_at_the_cap() {
    let first = links(&["/j/1"]);
    let mut site = SimSite::new().page(&u("/"), &first);
    let browser = || {
        let mut b = FakeBrowser::default();
        b.pages.insert(u("/"), (None, first.clone()));
        for i in 1..=6 {
            b.pages.insert(
                u(&format!("/j/{i}")),
                (Some(u(&format!("/j/{}", i + 1))), html("", "")),
            );
        }
        b
    };
    for i in 1..=7 {
        site = site.page(&u(&format!("/j/{i}")), &html("", ""));
    }
    let c = crawl_rendered(site.clone(), 0, browser()).await;
    assert_eq!(c.fetched("/j/").len(), 7, "Voraussetzung ohne Deckel");
    let c = crawl_rendered(site, 3, browser()).await;
    assert_eq!(c.fetched("/j/"), full(&range("/j/", 1..=3)));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (3, 1));
}

// spec: CRAWL-152
#[tokio::test]
async fn links_from_raw_and_rendered_html_share_the_cap() {
    // Roh: 1, 2. Gerendert: 1 … 5. Deckel 3 → 3 Abrufe, 2 abgewiesen; doppelt gefundene URLs zählen einmal.
    let mut b = FakeBrowser::default();
    b.pages.insert(u("/"), (None, links(&range("/l/", 1..=5))));
    let site = SimSite::new().page(&u("/"), &links(&range("/l/", 1..=2)));
    let c = crawl_rendered(site, 3, b).await;
    let got = c.fetched("/l/");
    assert_no_duplicates(&got);
    assert_eq!(got.len(), 3);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (3, 2));
    assert_consistent(&c.path);
}

// ---------------------------------------------------------------------------------------------------------
// 7 Deckel aus
// ---------------------------------------------------------------------------------------------------------

/// Website mit allen Fundwegen, damit ein Unterschied im Verhalten auffällt.
fn mixed_site() -> SimSite {
    let mut first = range("/liste/", 1..=8);
    first.extend(
        [
            "/kalender?monat=1",
            "/kalender?monat=2",
            "/f/rot",
            "/f/blau",
            "/r/1",
            "/m/1",
            "/canon",
            "http://site.test/liste/1",
            "https://blog.site.test/liste/1",
            "https://fremd.example/1",
            "/liste/1#oben",
        ]
        .iter()
        .map(|s| (*s).to_owned()),
    );
    let mut body = anchors(&first);
    body.push_str("<img src=\"/bild/1\" alt=\"\"><img src=\"/bild/2\" alt=\"\">");
    SimSite::new()
        .page(
            &u("/"),
            &html("<link rel=\"stylesheet\" href=\"/css/1\">", &body),
        )
        .page(&u("/liste/8"), &links(&range("/liste/", 9..=14)))
        .redirect(&u("/r/1"), 301, "/r/2")
        .redirect(&u("/r/2"), 302, "/r/3")
        .page(
            &u("/m/1"),
            &html("<meta http-equiv=\"refresh\" content=\"0;url=/m/2\">", ""),
        )
        .page(
            &u("/canon"),
            &html("<link rel=\"canonical\" href=\"/liste/99\">", ""),
        )
        .asset(&u("/bild/1"), "image/png", "PNG")
        .asset(&u("/css/1"), "text/css", "a{}")
        .asset(
            &u("/sitemap.xml"),
            "application/xml",
            &format!(
                "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{}</urlset>",
                locs("/karte/", 5)
            ),
        )
}

/// Alle Zeilen einer Sicht als JSON-Texte, ohne Zeitangaben.
fn dump(path: &Path, view: &str) -> Vec<String> {
    let columns: Vec<String> = strings(
        path,
        &format!("SELECT name FROM pragma_table_info('{view}')"),
    )
    .into_iter()
    .filter(|c| !c.contains("time") && !c.contains("date") && !c.ends_with("_at"))
    .collect();
    assert!(columns.len() > 3, "{view}: {columns:?}");
    let list = columns
        .iter()
        .map(|c| format!("quote(\"{c}\")"))
        .collect::<Vec<_>>()
        .join(" || ',' || ");
    sorted(strings(path, &format!("SELECT {list} FROM {view}")))
}

// spec: CRAWL-152
// spec: CRAWL-153
#[tokio::test]
async fn switched_off_nothing_changes() {
    let run = |cfg: CrawlConfig| async move {
        let mut cfg = cfg;
        cfg.speed.threads = 1;
        cfg.sitemaps.urls = vec![u("/sitemap.xml")];
        let c = crawl(mixed_site(), cfg).await;
        let log: Vec<String> = c
            .fetcher
            .requests()
            .into_iter()
            .map(|r| format!("{:?} {}", r.purpose, r.url))
            .collect();
        assert!(evidence(&c.path).is_empty());
        for k in ["discarded_pattern_cap", "trap_patterns", "restricted"] {
            assert_eq!(number(&c.path, k), 0, "{k}");
        }
        (
            log,
            dump(&c.path, "q_urls"),
            dump(&c.path, "q_links"),
            dump(&c.path, "q_sitemap_urls"),
        )
    };
    let reference = run(CrawlConfig::default()).await;
    assert!(reference.0.len() > 35, "{:#?}", reference.0);

    // Deckel 0, alle übrigen Schlüssel gesetzt.
    let mut off = config(0);
    off.limits.pattern_rules = vec![".*/f/.*".into(), ".*".into()];
    off.limits.pattern_id_min_length = 8;
    off.limits.pattern_exempt_sitemap_urls = true;
    off.limits.pattern_counter_names = vec!["monat".into()];
    assert_eq!(run(off).await, reference, "Deckel 0");
    // Ein Deckel, der nie greift, ändert ebenfalls nichts an Anfragen und Zeilen.
    assert_eq!(run(config(1_000_000)).await, reference, "hoher Deckel");
}

// ---------------------------------------------------------------------------------------------------------
// 8 Pausieren und Fortsetzen
// ---------------------------------------------------------------------------------------------------------

/// `/` → `/liste/1`; Seite i verlinkt i+1 und i+2.
fn chain(delay_ms: u64) -> SimSite {
    let mut site = SimSite::new()
        .delay(Duration::from_millis(delay_ms))
        .page(&u("/"), &links(&["/liste/1"]));
    for i in 1..=120u32 {
        site = site.page(
            &u(&format!("/liste/{i}")),
            &links(&range("/liste/", i + 1..=i + 2)),
        );
    }
    site
}

// spec: CRAWL-152
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_pauses_neither_lose_nor_double_slots() {
    // Ein Thread, Breitensuche: aufgenommen sind genau 1 … 50; 49 verlinkt 51, 50 verlinkt 51 und 52.
    let reference = crawl(chain(0), config(50)).await;
    let want = full(&range("/liste/", 1..=50));
    assert_eq!(reference.fetched("/liste/"), want);
    assert_eq!(rejected(&reference.path), full(&range("/liste/", 51..=52)));
    let ev = evidence(&reference.path);

    let mut all: Vec<String> = Vec::new();
    let mut c = start(chain(40), config(50))
        .await
        .pause_when("10 Seiten", |f| fetched(f, "/liste/").len() >= 10)
        .await;
    all.extend(c.fetched("/liste/"));
    for _ in 0..3 {
        c = c
            .resume_live(chain(40), |_| {})
            .await
            .pause_when("5 weitere", |f| fetched(f, "/liste/").len() >= 5)
            .await;
        all.extend(c.fetched("/liste/"));
        assert_consistent(&c.path);
    }
    assert!(
        all.len() < 50,
        "Voraussetzung: vor dem Ende pausiert ({})",
        all.len()
    );
    let c = c.resume(chain(0), |_| {}).await;
    all.extend(c.fetched("/liste/"));
    assert_eq!(all, want, "gleich einem Lauf ohne Pause, nichts doppelt");
    assert_eq!(evidence(&c.path), ev);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pause_with_many_threads_keeps_the_cap() {
    let build = |ms: u64| {
        let mut site = SimSite::new()
            .delay(Duration::from_millis(ms))
            .page(&u("/"), &links(&range("/liste/", 1..=5)));
        for i in 1..=150u32 {
            site = site.page(
                &u(&format!("/liste/{i}")),
                &links(&range("/liste/", i + 1..=i + 6)),
            );
        }
        site
    };
    let mut cfg = config(50);
    cfg.speed.threads = 8;
    let c = start(build(150), cfg)
        .await
        .pause_when("20 Seiten", |f| fetched(f, "/liste/").len() >= 20)
        .await;
    let mut all = c.fetched("/liste/");
    let c = c.resume(build(1), |_| {}).await;
    all.extend(c.fetched("/liste/"));
    assert_no_duplicates(&all);
    assert_eq!(all.len(), 50);
    assert_eq!(only(&c.path).admitted, 50);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiting_urls_keep_their_slots_across_a_pause() {
    // `/` verlinkt zuerst `/warte`, dann `/liste/1` … `/8`; Deckel 10. Pause, während alle acht noch warten. Danach
    // verlinkt `/liste/8` 9 … 13: Es passen noch zwei.
    let mut l = vec!["/warte".to_string()];
    l.extend(range("/liste/", 1..=8));
    let site = slow(SimSite::new().page(&u("/"), &links(&l)), "/warte", &[])
        .page(&u("/liste/8"), &links(&range("/liste/", 9..=13)));
    let c = start(site.clone(), config(10))
        .await
        .pause_when("/warte", |f| f.count(&u("/warte")) == 1)
        .await;
    assert!(c.fetched("/liste/").is_empty(), "Voraussetzung");
    assert_eq!(number(&c.path, "queue_remaining"), 8);
    assert!(evidence(&c.path).is_empty());
    let c = c.resume(site, |_| {}).await;
    assert_eq!(c.fetched("/liste/"), full(&range("/liste/", 1..=10)));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (10, 3));
    assert_consistent(&c.path);
}

/// Phase 1: `/` → `/liste/1` … `/6`, `/warte`. Phase 2: `/warte` → `/h` → `/liste/5`, `/liste/7` … `/12`.
/// Mit Deckel 4 sind vor der Pause 1 … 4 abgerufen, 5 und 6 abgewiesen.
fn two_phases() -> SimSite {
    let mut l = range("/liste/", 1..=6);
    l.push("/warte".into());
    let mut late = vec!["/liste/5".to_string()];
    late.extend(range("/liste/", 7..=12));
    slow(
        SimSite::new().page(&u("/"), &links(&l)),
        "/warte",
        &["/h".into()],
    )
    .page(&u("/h"), &links(&late))
}

async fn paused_after_phase_one(cap: u64) -> Crawl {
    let c = start(two_phases(), config(cap))
        .await
        .pause_when("/warte", |f| f.count(&u("/warte")) == 1)
        .await;
    assert_eq!(c.fetcher.count(&u("/h")), 0, "Voraussetzung");
    c
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cap_raised_in_the_pause_admits_only_newly_found_urls() {
    let c = paused_after_phase_one(4).await;
    assert_eq!(c.fetched("/liste/"), full(&range("/liste/", 1..=4)));
    assert_eq!(rejected(&c.path), full(&range("/liste/", 5..=6)));
    assert_consistent(&c.path);
    // 4 → 7: 7, 8, 9 passen noch; 5 bleibt abgewiesen, obwohl `/h` es erneut verlinkt; 10 … 12 neu abgewiesen.
    let c = c
        .resume(two_phases(), |cfg| cfg.limits.max_urls_per_pattern = 7)
        .await;
    assert_eq!(c.fetched("/liste/"), full(&range("/liste/", 7..=9)));
    assert_eq!(
        rejected(&c.path),
        sorted(full(
            &[5, 6, 10, 11, 12]
                .iter()
                .map(|i| format!("/liste/{i}"))
                .collect::<Vec<_>>()
        ))
    );
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (7, 5));
    assert_eq!(number(&c.path, "discarded_pattern_cap"), 5);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cap_switched_off_in_the_pause_does_not_bring_rejected_urls_back() {
    // Nachtrag 4: 7 … 12 werden abgerufen, 5 und 6 bleiben abgewiesen und zählen weiter.
    let c = paused_after_phase_one(4).await;
    let c = c
        .resume(two_phases(), |cfg| cfg.limits.max_urls_per_pattern = 0)
        .await;
    assert_eq!(c.fetched("/liste/"), full(&range("/liste/", 7..=12)));
    assert_eq!(rejected(&c.path), full(&range("/liste/", 5..=6)));
    assert_eq!(number(&c.path, "discarded_pattern_cap"), 2);
    assert_eq!(number(&c.path, "restricted"), 1);
    assert_eq!(only(&c.path).rejected, 2);
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cap_switched_on_in_the_pause_counts_what_is_already_admitted() {
    // Vor der Pause ohne Deckel: 1 … 6 abgerufen. Danach Deckel 8: 7 und 8 passen, 9 … 12 nicht.
    let c = paused_after_phase_one(0).await;
    assert_eq!(c.fetched("/liste/").len(), 6);
    let c = c
        .resume(two_phases(), |cfg| cfg.limits.max_urls_per_pattern = 8)
        .await;
    assert_eq!(c.fetched("/liste/"), full(&range("/liste/", 7..=8)));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (8, 4));
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_restores_the_slots_of_every_way_of_finding_a_url() {
    // Deckel 4, vor der Pause: Start `/a/1` (1 Platz); `/r/1` → `/r/2` → `/r/3` (3); Bilder `/i/1` → `/i/51`, `/i/2`,
    // `/i/3` (0); Links `/l/1`, `/l/2` (2); Meta-Refresh `/m/1` → `/m/2` (2). Nach der Pause verlinkt `/h` je Muster
    // sechs neue URLs: Es passen 3, 1, 4, 2 und 2.
    let mut late = Vec::new();
    for p in ["/a/", "/r/", "/i/", "/l/", "/m/"] {
        late.extend(range(p, 101..=106));
    }
    let body = format!(
        "{}{}",
        "<img src=\"/i/1\" alt=\"\"><img src=\"/i/2\" alt=\"\"><img src=\"/i/3\" alt=\"\">",
        anchors(&["/r/1", "/l/1", "/l/2", "/m/1", "/v/a"])
    );
    let build = || {
        let mut s = SimSite::new()
            .page(&u("/a/1"), &html("", &body))
            .redirect(&u("/r/1"), 301, "/r/2")
            .redirect(&u("/r/2"), 302, "/r/3")
            .redirect(&u("/i/1"), 302, "/i/51")
            .page(
                &u("/m/1"),
                &html("<meta http-equiv=\"refresh\" content=\"0;url=/m/2\">", ""),
            )
            // Umweg, damit alle Ketten vor `/warte` abgerufen sind
            .page(&u("/v/a"), &links(&["/v/b"]))
            .page(&u("/v/b"), &links(&["/v/c"]))
            .page(&u("/v/c"), &links(&["/warte"]))
            .page(&u("/h"), &links(&late));
        for i in [2, 3, 51] {
            s = s.asset(&u(&format!("/i/{i}")), "image/png", "PNG");
        }
        slow(s, "/warte", &["/h".into()])
    };
    let want: BTreeMap<&str, usize> =
        BTreeMap::from([("/a/", 3), ("/r/", 1), ("/i/", 4), ("/l/", 2), ("/m/", 2)]);
    let late_counts = |c: &Crawl| -> BTreeMap<&'static str, usize> {
        ["/a/", "/r/", "/i/", "/l/", "/m/"]
            .into_iter()
            .map(|p| (p, c.fetched(&format!("{p}10")).len()))
            .collect()
    };
    let whole = crawl_source(build(), config(4), spider("/a/1")).await;
    assert_eq!(late_counts(&whole), want, "ohne Pause");

    let c = launch(build(), config(4), spider("/a/1"), test_deps())
        .await
        .pause_when("/warte", |f| f.count(&u("/warte")) == 1)
        .await;
    assert_eq!(
        (c.fetched("/r/").len(), c.fetched("/i/").len()),
        (3, 4),
        "Voraussetzung: Ketten vor der Pause fertig"
    );
    let c = c.resume(build(), |_| {}).await;
    assert_eq!(late_counts(&c), want, "nach dem Fortsetzen");
    assert_eq!(evidence(&c.path), evidence(&whole.path));
    assert_consistent(&c.path);
}

// spec: CRAWL-152
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejection_from_before_the_pause_is_lifted_by_a_redirect_afterwards() {
    let build = || {
        slow(
            SimSite::new().page(&u("/"), &links(&["/l/1", "/l/2", "/l/3", "/warte"])),
            "/warte",
            &["/weiter".into()],
        )
        .redirect(&u("/weiter"), 301, "/l/2")
    };
    let c = start(build(), config(1))
        .await
        .pause_when("/warte", |f| f.count(&u("/warte")) == 1)
        .await;
    assert_eq!(only(&c.path).rejected, 2);
    let c = c.resume(build(), |_| {}).await;
    assert_eq!(c.fetched("/l/"), vec![u("/l/2")]);
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (2, 1));
    assert_eq!(rejected(&c.path), vec![u("/l/3")]);
    assert_consistent(&c.path);
}

// ---------------------------------------------------------------------------------------------------------
// 9 Von Hand hinzugefügt, neu gecrawlt
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-152
// spec: CRAWL-131
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urls_added_by_hand_in_the_pause_take_no_slot_and_lift_a_rejection() {
    // Deckel 4 → 5, 6 abgewiesen. Von Hand: 5 (abgewiesen, kein Duplikat), 90 (neu), 1 (Duplikat). Danach Deckel 6:
    // 7 und 8 passen, weil 5 und 90 keinen Platz belegen.
    let c = paused_after_phase_one(4).await;
    {
        let mut file = CrawlFile::open(&c.path, OpenMode::ReadWrite).unwrap();
        let cfg = file.config().unwrap();
        let s = os_engine::lifecycle::add_urls_to_file(
            &mut file,
            &full(&["/liste/5".into(), "/liste/90".into(), "/liste/1".into()]),
            &cfg,
        )
        .unwrap();
        assert_eq!((s.added, s.duplicates, s.excluded), (2, 1, 0));
    }
    let c = c
        .resume(two_phases(), |cfg| cfg.limits.max_urls_per_pattern = 6)
        .await;
    assert_eq!(
        sorted(c.fetched("/liste/")),
        sorted(full(&[
            "/liste/5".into(),
            "/liste/90".into(),
            "/liste/7".into(),
            "/liste/8".into()
        ]))
    );
    // 6 (alt), 9 … 12
    assert_eq!(rejected(&c.path).len(), 5);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-131
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urls_added_by_hand_to_a_running_crawl_ignore_the_cap() {
    let live = start(two_phases(), config(4)).await;
    let f = live.fetcher.clone();
    wait_for("/warte", || f.count(&u("/warte")) == 1).await;
    let s = os_engine::add_urls(
        &live.handle,
        &full(&["/liste/6".into(), "/liste/90".into()]),
    )
    .await
    .unwrap();
    assert_eq!((s.added, s.duplicates), (2, 0));
    let c = live.finish().await;
    assert_eq!(c.summary.state, CrawlState::Completed);
    let mut want = range("/liste/", 1..=4);
    want.extend(["/liste/6".into(), "/liste/90".into()]);
    assert_eq!(sorted(c.fetched("/liste/")), sorted(full(&want)));
    // 5, 7 … 12
    assert_eq!(rejected(&c.path).len(), 7);
    assert_consistent(&c.path);
}

// spec: CRAWL-152
// spec: CRAWL-131
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recrawling_ignores_the_cap_and_fetches_a_rejected_url() {
    let site = SimSite::new().page(&u("/"), &links(&range("/l/", 1..=4)));
    let c = crawl(site.clone(), config(2)).await;
    assert_eq!(rejected(&c.path), full(&range("/l/", 3..=4)));
    let ids: Vec<UrlId> = ["/l/1", "/l/3"]
        .iter()
        .map(|p| {
            UrlId(int(
                &c.path,
                &format!("SELECT id FROM urls WHERE url = '{}'", u(p)),
            ))
        })
        .collect();
    let f = SimFetcher::new(site);
    os_engine::recrawl_urls(f.clone(), &c.path, &ids, test_deps())
        .await
        .unwrap();
    assert_eq!(sorted(fetched(&f, "/l/")), vec![u("/l/1"), u("/l/3")]);
    assert_eq!(rejected(&c.path), vec![u("/l/4")]);
    assert_eq!(only(&c.path).rejected, 1);
}

// ---------------------------------------------------------------------------------------------------------
// 10 Ältere Dateien
// ---------------------------------------------------------------------------------------------------------

fn old_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/migrations");
    let mut v: Vec<PathBuf> = (1..=10)
        .map(|i| root.join(format!("schema-v{i}/crawl.ospider")))
        .collect();
    let mut rel: Vec<PathBuf> = std::fs::read_dir(root.join("releases"))
        .unwrap()
        .map(|e| e.unwrap().path().join("crawl.ospider"))
        .filter(|p| p.is_file())
        .collect();
    assert!(!rel.is_empty());
    rel.sort();
    v.extend(rel);
    v
}

// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_of_every_older_schema_open_and_continue_with_and_without_the_cap() {
    // Je Datei: öffnen (Migration), Seite `/neu-s4a` von Hand hinzufügen, fortsetzen. Sie verlinkt `/alt/1` … `/5`:
    // ohne Deckel alle fünf, mit Deckel 2 zwei und ein Beleg.
    for src in old_files() {
        for (cap, want) in [(0u64, 5usize), (2, 2)] {
            let name = format!("{} mit Deckel {cap}", src.display());
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("crawl.ospider");
            std::fs::copy(&src, &path).unwrap_or_else(|e| panic!("{name}: {e}"));
            let page = "https://compat.test/neu-s4a";
            let mut file = CrawlFile::open(&path, OpenMode::ReadWrite)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(evidence(&path).is_empty(), "{name}");
            let mut cfg = file.config().unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(cfg.limits.max_urls_per_pattern, 0, "{name}: Standard aus");
            cfg.limits.max_urls_per_pattern = cap;
            cfg.speed.threads = 1;
            let s = os_engine::lifecycle::add_urls_to_file(&mut file, &[page.to_string()], &cfg)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(s.added, 1, "{name}");
            drop(file);
            let site = SimSite::new().page(page, &links(&range("https://compat.test/alt/", 1..=5)));
            let f = SimFetcher::new(site);
            let end = resume_crawl(f.clone(), path.clone(), Some(cfg), test_deps())
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .wait()
                .await
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(end.state, CrawlState::Completed, "{name}");
            assert_eq!(
                fetched(&f, "https://compat.test/alt/").len(),
                want,
                "{name}"
            );
            assert_eq!(rejected(&path).len(), 5 - want, "{name}");
            if cap == 0 {
                assert!(evidence(&path).is_empty(), "{name}");
            } else {
                let e = only(&path);
                assert_eq!(
                    (e.pattern.as_str(), e.admitted, e.rejected),
                    ("compat.test/alt/{n}", 2, 3),
                    "{name}"
                );
            }
            assert_consistent(&path);
        }
    }
}

// spec: CRAWL-152
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn paused_files_of_the_first_schemas_resume_with_the_slots_already_taken() {
    // Die pausierten Dateien (Schema 1 und 2) enthalten nur aufgenommene URLs `https://site.test/p<n>`. Eine Vorrangregel
    // macht sie zu einem Muster; Deckel = Bestand + 2. Eine von Hand hinzugefügte Seite verlinkt fünf
    // neue Adressen des Musters: Zwei passen, drei werden abgewiesen. Ohne Deckel werden alle fünf abgerufen.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/crawl-files");
    for name in ["schema-v1.ospider", "schema-v2.ospider"] {
        for capped in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("crawl.ospider");
            std::fs::copy(root.join(name), &path).unwrap();
            let mut file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
            assert_eq!(manifest(&path)["state"].as_deref(), Some("Paused"));
            let taken = int(
                &path,
                "SELECT count(*) FROM urls WHERE state IN ('done', 'queued') AND is_internal = 1 \
                 AND url GLOB 'https://site.test/p[0-9]*'",
            );
            assert!(taken > 0, "{name}: Voraussetzung");
            let rule = r"https://site\.test/p\d+";
            let mut cfg = file.config().unwrap();
            cfg.speed.threads = 1;
            cfg.limits.pattern_rules = vec![rule.into()];
            cfg.limits.max_urls_per_pattern = if capped { taken as u64 + 2 } else { 0 };
            let page = u("/neu-s4a");
            os_engine::lifecycle::add_urls_to_file(&mut file, std::slice::from_ref(&page), &cfg)
                .unwrap();
            drop(file);
            let site = SimSite::new().page(&page, &links(&range("/p", 900_001..=900_005)));
            let f = SimFetcher::new(site);
            let end = resume_crawl(f.clone(), path.clone(), Some(cfg), test_deps())
                .await
                .unwrap()
                .wait()
                .await
                .unwrap();
            assert_eq!(end.state, CrawlState::Completed, "{name}");
            let new = fetched(&f, "/p90000").len();
            if capped {
                assert_eq!(new, 2, "{name}: Bestand {taken}");
                let e = only(&path);
                assert_eq!(
                    (e.pattern.as_str(), e.admitted, e.rejected),
                    (rule, taken + 2, 3),
                    "{name}"
                );
            } else {
                assert_eq!(new, 5, "{name}");
                assert!(evidence(&path).is_empty(), "{name}");
            }
            assert_consistent(&path);
        }
    }
}
