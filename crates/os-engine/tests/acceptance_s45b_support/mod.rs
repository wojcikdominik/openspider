// acceptance: independent
//! Hilfen der unabhängigen Abnahmetests zu Fallenwächter (01 CRAWL-153) und Ressourcengrenzen (01 CRAWL-157).
//!
//! Die Websites sind Funktionen „Adresse → Antwort“ im Speicher und können deshalb endlos sein. Anders als bei
//! `os_engine::testing::SimSite` trägt jede Antwort einen Hash, der vom Body abhängt; `content` braucht ihn.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use os_engine::testing::test_deps;
use os_engine::{
    resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource, CrawlSummary, EngineDeps,
    Renderer,
};
use os_fetch::{Fetch, FetchOutcome, FetchPurpose, FetchRequest, FetchResult, HttpResponse};
use os_model::{CrawlConfig, CrawlState, RenderingMode, Timestamp, UrlId};
use os_render::{RenderError, RenderOpts, RenderedPage};
use os_store::{CrawlFile, OpenMode};

/// Wartepunkt („wartet bis zu n, sonst Abbruch“), kein Budget.
const WAIT: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------
// Antworten
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub delay_ms: u64,
}

impl Reply {
    pub fn status(mut self, s: u16) -> Reply {
        self.status = s;
        self
    }
    pub fn slow(mut self, ms: u64) -> Reply {
        self.delay_ms = ms;
        self
    }
}

pub fn file(content_type: &str, body: &str) -> Reply {
    Reply {
        status: 200,
        headers: vec![("content-type".into(), content_type.into())],
        body: body.into(),
        delay_ms: 0,
    }
}

pub fn raw_html(body: impl Into<String>) -> Reply {
    file("text/html; charset=utf-8", &body.into())
}

pub fn redirect(to: &str) -> Reply {
    Reply {
        status: 302,
        headers: vec![("location".into(), to.into())],
        body: String::new(),
        delay_ms: 0,
    }
}

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
}

pub fn anchors<S: AsRef<str>>(links: &[S]) -> String {
    links
        .iter()
        .map(|l| format!("<p><a href=\"{}\">weiter</a></p>", esc(l.as_ref())))
        .collect()
}

/// HTML-Seite mit eigenem Text (weit über zehn Wörter), der `name` nennt.
pub fn page_with(name: &str, head: &str, body: &str) -> Reply {
    raw_html(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{0}</title>{head}</head><body><h1>{0}</h1>\
         <p>Auf dieser Seite steht der eigene Text zu {0} mit genug Wörtern für einen gewöhnlichen Absatz.</p>\
         {body}</body></html>",
        esc(name)
    ))
}

pub fn page<S: AsRef<str>>(name: &str, links: &[S]) -> Reply {
    page_with(name, "", &anchors(links))
}

pub fn range(prefix: &str, r: std::ops::RangeInclusive<u32>) -> Vec<String> {
    r.map(|i| format!("{prefix}{i}")).collect()
}

/// Pfad auf `https://site.test`; vollständige Adressen bleiben, wie sie sind.
pub fn u(path: &str) -> String {
    if path.contains("://") {
        path.to_owned()
    } else {
        format!("https://site.test{path}")
    }
}

pub fn full<S: AsRef<str>>(paths: &[S]) -> Vec<String> {
    paths.iter().map(|p| u(p.as_ref())).collect()
}

pub fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

pub fn set(v: &[String]) -> BTreeSet<String> {
    v.iter().cloned().collect()
}

/// Zerlegte Adresse einer Anfrage.
pub struct Ask {
    pub host: String,
    /// Pfad mit führendem Schrägstrich.
    pub path: String,
    /// Parameter in Reihenfolge der URL.
    pub query: Vec<(String, String)>,
    /// Pfad samt Query.
    pub target: String,
}

impl Ask {
    fn new(url: &url::Url) -> Ask {
        Ask {
            host: url.host_str().unwrap_or_default().to_owned(),
            path: url.path().to_owned(),
            query: url
                .query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect(),
            target: match url.query() {
                Some(q) => format!("{}?{q}", url.path()),
                None => url.path().to_owned(),
            },
        }
    }
    pub fn segments(&self) -> Vec<&str> {
        self.path.split('/').filter(|s| !s.is_empty()).collect()
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    pub fn num(&self, name: &str) -> Option<u32> {
        self.get(name).and_then(|v| v.parse().ok())
    }
}

type Answer = dyn Fn(&Ask) -> Option<Reply> + Send + Sync;

/// Eine Website; unbekannte Adressen (`None`) antworten mit 404.
#[derive(Clone)]
pub struct Site {
    answer: Arc<Answer>,
    /// Zusätzliche Verzögerung jeder Seite.
    delay_ms: u64,
}

pub fn site(f: impl Fn(&Ask) -> Option<Reply> + Send + Sync + 'static) -> Site {
    Site {
        answer: Arc::new(f),
        delay_ms: 0,
    }
}

/// Feste Website aus Paaren (Pfad samt Query oder volle Adresse, Antwort).
pub fn fixed(pages: Vec<(String, Reply)>) -> Site {
    let map: BTreeMap<String, Reply> = pages.into_iter().map(|(k, v)| (u(&k), v)).collect();
    site(move |a| map.get(&format!("https://{}{}", a.host, a.target)).cloned())
}

/// Wie [`fixed`], für Stringliterale.
pub fn site_of(pages: &[(&str, Reply)]) -> Site {
    fixed(
        pages
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect(),
    )
}

impl Site {
    pub fn delay(mut self, ms: u64) -> Site {
        self.delay_ms = ms;
        self
    }
    /// Legt Seiten über die Website.
    pub fn over(self, pages: &[(&str, Reply)]) -> Site {
        let map: BTreeMap<String, Reply> = pages.iter().map(|(k, v)| (u(k), v.clone())).collect();
        let inner = self.answer.clone();
        Site {
            answer: Arc::new(move |a: &Ask| {
                map.get(&format!("https://{}{}", a.host, a.target))
                    .cloned()
                    .or_else(|| inner(a))
            }),
            delay_ms: self.delay_ms,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Abrufer
// ---------------------------------------------------------------------------------------------------------

pub struct WebFetcher {
    site: Site,
    log: Mutex<Vec<(String, FetchPurpose)>>,
}

/// 32 Hex-Zeichen, die vom Body abhängen.
fn hash_of(body: &str) -> String {
    use std::hash::{Hash, Hasher};
    let part = |salt: u64| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        salt.hash(&mut h);
        body.hash(&mut h);
        h.finish()
    };
    format!("{:016x}{:016x}", part(1), part(2))
}

impl WebFetcher {
    pub fn new(site: Site) -> Arc<WebFetcher> {
        Arc::new(WebFetcher {
            site,
            log: Mutex::new(Vec::new()),
        })
    }
    /// Alle Anfragen außer robots.txt in Reihenfolge.
    pub fn log(&self) -> Vec<String> {
        self.all()
            .into_iter()
            .filter(|(_, p)| *p != FetchPurpose::RobotsTxt)
            .map(|(u, _)| u)
            .collect()
    }
    pub fn all(&self) -> Vec<(String, FetchPurpose)> {
        self.log.lock().unwrap().clone()
    }
    pub fn count(&self, address: &str) -> usize {
        let a = u(address);
        self.log().iter().filter(|x| **x == a).count()
    }
}

impl Fetch for WebFetcher {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            self.log
                .lock()
                .unwrap()
                .push((req.url.to_string(), req.purpose));
            let robots = req.purpose == FetchPurpose::RobotsTxt;
            // Es gibt keine robots.txt: Die Websites dürfen auf jede Adresse antworten.
            let r = (!robots)
                .then(|| (self.site.answer)(&Ask::new(&req.url)))
                .flatten()
                .unwrap_or_else(|| page::<&str>("nicht gefunden", &[]).status(404));
            let ms = if robots {
                0
            } else {
                r.delay_ms + self.site.delay_ms
            };
            if ms > 0 {
                tokio::time::sleep(Duration::from_millis(ms)).await;
            }
            let size = r.body.len() as u64;
            FetchResult {
                url: req.url,
                started_at: Timestamp::now_utc(),
                outcome: FetchOutcome::Response(HttpResponse {
                    status: r.status,
                    reason_phrase: None,
                    status_text: os_fetch::http::status_text(r.status, None),
                    http_version: "HTTP/1.1".into(),
                    headers: r.headers,
                    size_bytes: size,
                    transferred_bytes: size,
                    // fest, damit zwei Läufe dieselben Zeilen schreiben
                    response_time_ms: 1,
                    truncated: false,
                    decode_error: None,
                    md5_hex: hash_of(&r.body),
                    body: bytes::Bytes::from(r.body),
                    request_headers: Vec::new(),
                    set_cookies: Vec::new(),
                    content_length: None,
                    untruncated_bytes: None,
                    synthetic: None,
                    attempts: 1,
                }),
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------------------
// Crawls
// ---------------------------------------------------------------------------------------------------------

/// Ein Thread, alles andere Standard.
pub fn plain() -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.speed.threads = 1;
    c
}

/// Ein Thread, Fallenwächter an, Schwellen Standard.
pub fn guard() -> CrawlConfig {
    let mut c = plain();
    c.trap_guard.enabled = true;
    c
}

pub fn with(mut c: CrawlConfig, f: impl FnOnce(&mut CrawlConfig)) -> CrawlConfig {
    f(&mut c);
    c
}

pub struct Crawl {
    _dir: tempfile::TempDir,
    pub path: PathBuf,
    pub fetcher: Arc<WebFetcher>,
    pub summary: CrawlSummary,
}

pub struct Live {
    dir: tempfile::TempDir,
    path: PathBuf,
    pub fetcher: Arc<WebFetcher>,
    pub handle: CrawlHandle,
}

pub fn spider(start: &str) -> CrawlSource {
    CrawlSource::Spider {
        start_url: u(start),
    }
}

pub fn list<S: AsRef<str>>(items: &[S]) -> CrawlSource {
    CrawlSource::List {
        items: full(items),
        label: "liste.txt".into(),
    }
}

pub async fn launch(site: &Site, cfg: CrawlConfig, source: CrawlSource, deps: EngineDeps) -> Live {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let fetcher = WebFetcher::new(site.clone());
    let handle = start_crawl(
        fetcher.clone(),
        CrawlRequest {
            config: cfg,
            source,
            file: path.clone(),
            project: "s45b".into(),
            name: "s45b".into(),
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

pub async fn crawl_from(site: &Site, cfg: CrawlConfig, source: CrawlSource) -> Crawl {
    let c = launch(site, cfg, source, test_deps()).await.finish().await;
    assert_eq!(c.summary.state, CrawlState::Completed);
    c
}

pub async fn crawl(site: &Site, cfg: CrawlConfig) -> Crawl {
    crawl_from(site, cfg, spider("/")).await
}

pub async fn wait_for(what: &str, ready: impl Fn() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < WAIT, "Wartepunkt nicht erreicht: {what}");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// Startet und pausiert, sobald `ready` für den Abrufer gilt.
pub async fn paused(site: &Site, cfg: CrawlConfig, ready: impl Fn(&WebFetcher) -> bool) -> Crawl {
    launch(site, cfg, spider("/"), test_deps())
        .await
        .pause_when(ready)
        .await
}

impl Live {
    pub async fn finish(self) -> Crawl {
        let summary = self.handle.wait().await.unwrap();
        Crawl {
            _dir: self.dir,
            path: self.path,
            fetcher: self.fetcher,
            summary,
        }
    }

    pub async fn pause_when(self, ready: impl Fn(&WebFetcher) -> bool) -> Crawl {
        wait_for("Pause", || ready(&self.fetcher)).await;
        self.handle.pause();
        let c = self.finish().await;
        assert_eq!(c.summary.state, CrawlState::Paused, "Voraussetzung: Pause");
        c
    }
}

impl Crawl {
    pub async fn resume_live(self, site: &Site, change: impl FnOnce(&mut CrawlConfig)) -> Live {
        let mut cfg = open(&self.path).config().unwrap();
        change(&mut cfg);
        let fetcher = WebFetcher::new(site.clone());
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

    pub async fn resume(self, site: &Site, change: impl FnOnce(&mut CrawlConfig)) -> Crawl {
        let c = self.resume_live(site, change).await.finish().await;
        assert_eq!(c.summary.state, CrawlState::Completed);
        c
    }

    /// „Neu crawlen“ (CRAWL-131); liefert die Anfragen.
    pub async fn recrawl<S: AsRef<str>>(&self, site: &Site, addresses: &[S]) -> Vec<String> {
        let ids: Vec<UrlId> = addresses
            .iter()
            .map(|a| {
                UrlId(int(
                    &self.path,
                    &format!("SELECT id FROM urls WHERE url = '{}'", u(a.as_ref())),
                ))
            })
            .collect();
        let f = WebFetcher::new(site.clone());
        os_engine::recrawl_urls(f.clone(), &self.path, &ids, test_deps())
            .await
            .unwrap();
        f.log()
    }

    /// Abgerufene Adressen mit diesem Anfang, in Abrufreihenfolge.
    pub fn fetched(&self, prefix: &str) -> Vec<String> {
        let p = u(prefix);
        self.fetcher
            .log()
            .into_iter()
            .filter(|x| x.starts_with(&p))
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------------------
// Crawl-Datei
// ---------------------------------------------------------------------------------------------------------

pub fn open(path: &Path) -> CrawlFile {
    CrawlFile::open(path, OpenMode::ReadOnly).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn int(path: &Path, sql: &str) -> i64 {
    open(path)
        .conn()
        .query_row(sql, [], |r| r.get(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

pub fn strings(path: &Path, sql: &str) -> Vec<String> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(sql)
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

pub fn text_key(path: &Path, key: &str) -> Option<String> {
    open(path)
        .conn()
        .query_row(
            &format!("SELECT value FROM q_manifest WHERE key = '{key}'"),
            [],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| panic!("{key}: {e}"))
}

pub fn number(path: &Path, key: &str) -> i64 {
    text_key(path, key)
        .unwrap_or_else(|| panic!("{key} ist NULL"))
        .parse()
        .unwrap()
}

/// Nicht abgerufene Adressen mit diesem Grund.
pub fn rejected(path: &Path, reason: &str) -> Vec<String> {
    strings(
        path,
        &format!(
            "SELECT url FROM urls WHERE not_crawled_reason = '{reason}' AND state <> 'done' ORDER BY url"
        ),
    )
}

/// Vom Fallenwächter abgewiesene Adressen.
pub fn trapped(path: &Path) -> Vec<String> {
    rejected(path, "trap_guard")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Evidence {
    pub signal: String,
    pub pattern: String,
    pub admitted: i64,
    pub rejected: i64,
    pub detail: serde_json::Value,
    pub examples: Vec<String>,
}

impl Evidence {
    pub fn short(&self) -> (&str, &str, i64, i64) {
        (&self.signal, &self.pattern, self.admitted, self.rejected)
    }
}

pub fn evidence(path: &Path) -> Vec<Evidence> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare(
            "SELECT signal, pattern, admitted, rejected, detail, examples, braked, first_seen_at \
             FROM q_trap_evidence ORDER BY pattern, signal",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            let e = Evidence {
                signal: r.get(0)?,
                pattern: r.get(1)?,
                admitted: r.get(2)?,
                rejected: r.get(3)?,
                detail: serde_json::from_str(&r.get::<_, String>(4)?).expect("detail ist JSON"),
                examples: serde_json::from_str(&r.get::<_, String>(5)?)
                    .expect("examples ist eine JSON-Liste"),
            };
            let braked: i64 = r.get(6)?;
            assert_eq!(braked, i64::from(e.signal != "level"), "{e:?}");
            assert!(r.get::<_, String>(7)?.starts_with("20"), "{e:?}");
            Ok(e)
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

/// Belege ohne `level` und `cap`.
pub fn brakes(path: &Path) -> Vec<Evidence> {
    evidence(path)
        .into_iter()
        .filter(|e| e.signal != "level" && e.signal != "cap")
        .collect()
}

/// Der einzige Beleg der Datei.
pub fn only(path: &Path) -> Evidence {
    let mut e = evidence(path);
    assert_eq!(e.len(), 1, "genau ein Beleg erwartet: {e:#?}");
    e.remove(0)
}

/// CRAWL-153/154, Klärungen 7 und 13: Belege, Manifest, Zeilen und Anfragen sagen dasselbe.
pub fn assert_consistent(c: &Crawl) {
    let path = &c.path;
    let ev = evidence(path);
    let by = |cap: bool| -> i64 {
        ev.iter()
            .filter(|e| (e.signal == "cap") == cap)
            .map(|e| e.rejected)
            .sum()
    };
    for (key, reason, sum) in [
        ("discarded_pattern_cap", "pattern_cap", by(true)),
        ("discarded_trap_guard", "trap_guard", by(false)),
    ] {
        let rows = rejected(path, reason);
        assert_eq!(number(path, key), rows.len() as i64, "{key}: {rows:#?}");
        assert_eq!(
            sum,
            rows.len() as i64,
            "Summe rejected zu {reason}: {ev:#?}"
        );
        let log = set(&c.fetcher.log());
        for r in &rows {
            assert!(!log.contains(r), "abgewiesen und abgerufen: {r}");
        }
        if !rows.is_empty() {
            assert_eq!(number(path, "restricted"), 1);
        }
    }
    let patterns: BTreeSet<&str> = ev
        .iter()
        .filter(|e| e.signal != "level")
        .map(|e| e.pattern.as_str())
        .collect();
    assert_eq!(number(path, "trap_patterns"), patterns.len() as i64);
    let keys: BTreeSet<(&str, &str)> = ev
        .iter()
        .map(|e| (e.signal.as_str(), e.pattern.as_str()))
        .collect();
    assert_eq!(keys.len(), ev.len(), "ein Beleg je Signal und Muster");
    for e in &ev {
        assert!(e.examples.len() <= 5, "{e:?}");
        // `content` entsteht mit der Sperre und kann noch ohne Abweisung sein (Klärung 10).
        assert!(e.rejected == 0 || !e.examples.is_empty(), "{e:?}");
        assert!(e.detail.is_object(), "{e:?}");
    }
    // Klärung 13: abgewiesene URLs stehen nicht in den Tabellen, ihre Links schon.
    assert_eq!(
        int(
            path,
            "SELECT count(*) FROM q_urls WHERE url_id IN \
             (SELECT id FROM urls WHERE state <> 'done' AND not_crawled_reason IN ('trap_guard','pattern_cap'))"
        ),
        0
    );
}

pub fn assert_no_duplicates(urls: &[String]) {
    assert_eq!(set(urls).len(), urls.len(), "doppelte Abrufe: {urls:#?}");
}

/// Verschiedene Linkziele der Datei mit diesem Anfang.
pub fn link_targets(path: &Path, prefix: &str) -> BTreeSet<String> {
    let p = u(prefix);
    strings(
        path,
        "SELECT DISTINCT target_address FROM q_links WHERE target_address IS NOT NULL",
    )
    .into_iter()
    .filter(|t| t.starts_with(&p))
    .collect()
}

/// Alle Zeilen einer Sicht als Texte, ohne Zeitangaben.
pub fn dump(path: &Path, view: &str) -> Vec<String> {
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

// ---------------------------------------------------------------------------------------------------------
// Browser-Ersatz
// ---------------------------------------------------------------------------------------------------------

/// Liefert je Adresse das gerenderte HTML; `None` = die Seite bleibt leer.
pub struct Browser<F>(pub F);

impl<F: Fn(&str) -> Option<RenderedPage> + Send + Sync> Renderer for Browser<F> {
    fn render<'a>(
        &'a self,
        url: &'a str,
        _opts: &'a RenderOpts,
    ) -> BoxFuture<'a, Result<RenderedPage, RenderError>> {
        Box::pin(async move {
            let mut p = (self.0)(url).unwrap_or_default();
            p.navigation_url = Some(url.to_owned());
            p.final_url = url.to_owned();
            Ok(p)
        })
    }
}

pub fn dom(html: String) -> RenderedPage {
    RenderedPage {
        dom_html: html,
        ..Default::default()
    }
}

pub async fn crawl_rendered(
    site: &Site,
    mut cfg: CrawlConfig,
    browser: impl Fn(&str) -> Option<RenderedPage> + Send + Sync + 'static,
) -> Crawl {
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.screenshots.enabled = false;
    let mut deps = test_deps();
    deps.renderer = Some(Arc::new(Browser(browser)));
    let c = launch(site, cfg, spider("/"), deps).await.finish().await;
    assert_eq!(c.summary.state, CrawlState::Completed);
    c
}
