//! Gemeinsame Hilfen der unabhängigen Abnahme INTEG-085 („Links nach Position nicht verfolgen“): Testsites, Crawl, Request-Log und
//! gespeicherte Links.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use os_engine::testing::{site_fetcher, test_deps};
use os_engine::{resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource};
use os_model::{
    CrawlConfig, CrawlState, LinkPositionExclude, LinkPositionRule, LinkPositionScope, StoreCrawl,
};
use os_store::{position_rules, CrawlFile, OpenMode};
use os_testsite::TestSite;

/// Wartepunkt („wartet bis zu n, sonst Abbruch“), kein Budget.
const WAIT: Duration = Duration::from_secs(60);
/// Fixture mit Navigation, Mega-Menü, Filterleiste, Footer und externem Link (Aufbau: Kopf der `scenario.toml`).
pub const SHOP: &str = "acceptance-link-positions/shop";
pub const ON: StoreCrawl = StoreCrawl {
    store: true,
    crawl: true,
};
pub const STORE_ONLY: StoreCrawl = StoreCrawl {
    store: true,
    crawl: false,
};

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Regel mit Positionen; Geltungsbereich und Muster wie im Standard.
pub fn by_position(name: &str, positions: &[&str]) -> LinkPositionExclude {
    LinkPositionExclude {
        name: name.into(),
        positions: strings(positions),
        ..Default::default()
    }
}

/// Regel mit Teilstrings des Link-Pfads.
pub fn by_path(name: &str, path_contains: &[&str]) -> LinkPositionExclude {
    LinkPositionExclude {
        name: name.into(),
        path_contains: strings(path_contains),
        ..Default::default()
    }
}

pub fn everywhere(mut rule: LinkPositionExclude) -> LinkPositionExclude {
    rule.scope = LinkPositionScope::All;
    rule
}

pub fn allowing(mut rule: LinkPositionExclude, pattern: &str) -> LinkPositionExclude {
    rule.allow_url = pattern.into();
    rule
}

pub fn footer() -> LinkPositionExclude {
    by_position("Kein Footer", &["Footer"])
}

/// Standardkonfiguration mit diesen Regeln „Nicht verfolgen“; ein Thread.
pub fn config(rules: Vec<LinkPositionExclude>) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 1;
    cfg.link_positions.exclude = rules;
    cfg
}

/// Eigene Position `Facets` (INTEG-082, Teilstring `facets`) an erster Stelle.
pub fn with_facets(mut cfg: CrawlConfig) -> CrawlConfig {
    cfg.link_positions.rules.insert(
        0,
        LinkPositionRule {
            position: "Facets".into(),
            contains: strings(&["facets"]),
        },
    );
    cfg
}

/// Kleine Testsite aus Seiten (`Host/Pfad`); alles andere antwortet mit 404.
#[derive(Default)]
pub struct Web(String);

impl Web {
    pub fn route(mut self, host: &str, path: &str, rest: &str) -> Self {
        self.0.push_str(&format!(
            "[[route]]\nhost = \"{host}\"\npath = \"{path}\"\n{rest}\n\n"
        ));
        self
    }

    pub fn text(self, host: &str, path: &str, kind: &str, body: &str) -> Self {
        assert!(!body.contains("'''"));
        self.route(
            host,
            path,
            &format!("content_type = \"{kind}\"\nbody = '''\n{body}'''"),
        )
    }

    /// Seite auf `site.test`.
    pub fn page(self, path: &str, head: &str, body: &str) -> Self {
        self.slow_page(path, head, body, 0)
    }

    pub fn slow_page(self, path: &str, head: &str, body: &str, delay_ms: u64) -> Self {
        let html = format!(
            "<!doctype html><html><head><title>{path}</title>{head}</head><body>{body}</body></html>"
        );
        assert!(!html.contains("'''"));
        self.route(
            "site.test",
            path,
            &format!(
                "delay_ms = {delay_ms}\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''\n{html}'''"
            ),
        )
    }

    pub async fn start(&self) -> Site {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("scenario.toml"), &self.0).unwrap();
        let site = TestSite::start_dir(dir.path(), 0).await.unwrap();
        Site {
            site,
            _dir: Some(dir),
        }
    }
}

pub struct Site {
    pub site: TestSite,
    _dir: Option<tempfile::TempDir>,
}

pub async fn shop_site() -> Site {
    Site {
        site: TestSite::start(SHOP).await.unwrap(),
        _dir: None,
    }
}

pub fn links(urls: &[&str]) -> String {
    urls.iter()
        .map(|u| format!("<a href=\"{u}\">Link {u}</a>"))
        .collect()
}

pub fn main_links(urls: &[&str]) -> String {
    format!("<main>{}</main>", links(urls))
}

pub fn footer_links(urls: &[&str]) -> String {
    format!("<footer>{}</footer>", links(urls))
}

/// Gespeicherte Linkzeile.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub source: String,
    pub target: String,
    pub kind: String,
    pub rule: Option<String>,
    pub follow: bool,
    pub path: Option<String>,
    pub position: Option<String>,
}

pub struct Crawl {
    dir: tempfile::TempDir,
    pub path: PathBuf,
    pub state: CrawlState,
}

fn spider(start: &str) -> CrawlSource {
    CrawlSource::Spider {
        start_url: start.into(),
    }
}

async fn wait_until(what: &str, ready: impl Fn() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what} tritt nicht ein"));
}

impl Site {
    /// `host/pfad?query` aller Anfragen ohne robots.txt, in Eingangsreihenfolge.
    pub fn log(&self) -> Vec<String> {
        self.site
            .requests()
            .iter()
            .filter(|r| r.path_and_query != "/robots.txt")
            .map(|r| format!("{}{}", r.host, r.path_and_query))
            .collect()
    }

    /// Wie [`Site::log`] als Menge; keine Adresse wird zweimal abgerufen.
    pub fn asked(&self) -> BTreeSet<String> {
        let log = self.log();
        let set: BTreeSet<String> = log.iter().cloned().collect();
        assert_eq!(log.len(), set.len(), "doppelte Anfrage: {log:?}");
        set
    }

    pub fn has(&self, target: &str) -> bool {
        self.log().iter().any(|l| l == target)
    }

    pub async fn begin(&self, cfg: &CrawlConfig, source: CrawlSource) -> (Crawl, CrawlHandle) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crawl.ospider");
        let deps = test_deps();
        let request = CrawlRequest {
            config: cfg.clone(),
            source,
            file: path.clone(),
            project: "linkpos".into(),
            name: "linkpos".into(),
        };
        let handle = start_crawl(site_fetcher(&self.site, cfg, &deps), request, deps)
            .await
            .unwrap();
        let crawl = Crawl {
            dir,
            path,
            state: CrawlState::Running,
        };
        (crawl, handle)
    }

    pub async fn run(&self, cfg: &CrawlConfig, source: CrawlSource) -> Crawl {
        let (mut crawl, handle) = self.begin(cfg, source).await;
        crawl.state = handle.wait().await.unwrap().state;
        assert_eq!(crawl.state, CrawlState::Completed);
        crawl
    }

    pub async fn spider(&self, cfg: &CrawlConfig, start: &str) -> Crawl {
        self.run(cfg, spider(start)).await
    }

    /// Crawlt `http://site.test/` und pausiert, sobald `seen` angefragt ist.
    pub async fn paused_at(&self, cfg: &CrawlConfig, seen: &str) -> Crawl {
        let (mut crawl, handle) = self.begin(cfg, spider("http://site.test/")).await;
        wait_until(seen, || self.has(seen)).await;
        handle.pause();
        crawl.state = handle.wait().await.unwrap().state;
        assert_eq!(crawl.state, CrawlState::Paused, "Voraussetzung: Pause");
        crawl
    }

    /// Setzt mit geänderten Regeln fort, bis der Crawl fertig ist.
    pub async fn resumed(&self, mut crawl: Crawl, change: impl FnOnce(&mut CrawlConfig)) -> Crawl {
        let mut cfg = crawl.open().config().unwrap();
        change(&mut cfg);
        let deps = test_deps();
        let fetcher = site_fetcher(&self.site, &cfg, &deps);
        let handle = resume_crawl(fetcher, crawl.path.clone(), Some(cfg), deps)
            .await
            .unwrap();
        crawl.state = handle.wait().await.unwrap().state;
        assert_eq!(crawl.state, CrawlState::Completed);
        crawl
    }
}

impl Crawl {
    pub fn open(&self) -> CrawlFile {
        assert!(self.dir.path().exists());
        CrawlFile::open(&self.path, OpenMode::ReadWrite).unwrap()
    }

    /// Alle Linkzeilen in Reihenfolge von Quelle und Dokument.
    pub fn rows(&self) -> Vec<Row> {
        let file = self.open();
        let sql = format!(
            "SELECT s.url, COALESCE(t.url, l.target_raw), l.link_type, {}, l.follow, l.link_path, l.link_position \
             FROM links l JOIN urls s ON s.id = l.source_id LEFT JOIN urls t ON t.id = l.target_id \
             ORDER BY s.url, l.position, l.id",
            position_rules::RULE_SQL
        );
        let mut stmt = file.conn().prepare(&sql).unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok(Row {
                    source: r.get(0)?,
                    target: r.get(1)?,
                    kind: r.get(2)?,
                    rule: r.get(3)?,
                    follow: r.get(4)?,
                    path: r.get(5)?,
                    position: r.get(6)?,
                })
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// Regel je Link (Quelle, Ziel) nach `site.test`-Pfaden; jede Kombination darf nur einmal vorkommen.
    pub fn rule_of(&self, source: &str, target: &str) -> Option<String> {
        let full = |u: &str| match u.starts_with("http") {
            true => u.to_string(),
            false => format!("http://site.test{u}"),
        };
        let hits: Vec<Row> = self
            .rows()
            .into_iter()
            .filter(|r| {
                r.source == full(source) && r.target == full(target) && r.kind == "Hyperlink"
            })
            .collect();
        assert_eq!(hits.len(), 1, "Link {source} -> {target}: {hits:?}");
        hits[0].rule.clone()
    }

    /// Zähler der Übersicht.
    pub fn total(&self) -> u64 {
        position_rules::total(self.open().conn()).unwrap()
    }

    /// Adressen, die in den Tabellen stehen, mit Statuscode.
    pub fn tables(&self) -> BTreeMap<String, Option<i64>> {
        let file = self.open();
        let mut stmt = file
            .conn()
            .prepare("SELECT url, status_code FROM urls WHERE in_tables = 1")
            .unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(Result::unwrap).collect()
    }

    pub fn depth(&self, url: &str) -> Option<i64> {
        self.open()
            .conn()
            .query_row("SELECT crawl_depth FROM urls WHERE url = ?1", [url], |r| {
                r.get(0)
            })
            .unwrap()
    }

    /// Je Adresse in den Tabellen: Tiefe, Inlinks, eindeutige Inlinks, Outlinks, eindeutige Outlinks, externe Outlinks.
    pub fn numbers(&self) -> BTreeMap<String, (Option<i64>, [i64; 5])> {
        let file = self.open();
        let mut stmt = file
            .conn()
            .prepare(
                "SELECT u.url, u.crawl_depth, COALESCE(c.inlinks, 0), COALESCE(c.unique_inlinks, 0), \
                 COALESCE(c.outlinks, 0), COALESCE(c.unique_outlinks, 0), COALESCE(c.external_outlinks, 0) \
                 FROM urls u LEFT JOIN url_counters c ON c.url_id = u.id WHERE u.in_tables = 1",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    (
                        r.get(1)?,
                        [r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?],
                    ),
                ))
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
    }
}

pub fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}
