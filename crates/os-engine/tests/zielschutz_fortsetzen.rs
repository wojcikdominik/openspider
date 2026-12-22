//! S1d (06 OUT-275, Klärungen 7 und 8): Zielschutz über mehrere Läufe eines Crawls.
//!
//! * Manifest: `private_targets`/`private_targets_exceptions` nach Start, Fortsetzen und Neu crawlen in jeder
//!   Kombination aus ungeschützt, `block` und `block` mit Positivliste; ein geschützter Abrufer im Modus `allow` (MCP mit
//!   `allow_private_targets = true`) zählt als `allow`.
//! * Rückfall der Engine: Fortsetzen, URLs hinzufügen und Neu crawlen eines mit `block` begonnenen Crawls ohne
//!   geschützten Abrufer werden abgewiesen, bevor etwas abgerufen oder geschrieben wird.
//! * Ältere Datei (Schlüssel fehlen): gilt als `allow`, wird also ohne Schutz fortgesetzt; danach steht `allow`.
//!
//! Alle Ziele liegen auf Loopback (`*.test` → Testsite); im geschützten Lauf stuft die Testschnittstelle
//! [`TestNetwork`] `127.0.0.1` als öffentlich ein, damit `allow` und `block` dieselbe Fixture erreichen.

#[path = "lifecycle_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;

use os_engine::lifecycle::{add_urls_to_file, add_urls_to_file_for};
use os_engine::rescan::recrawl_urls;
use os_engine::{resume_crawl, start_crawl, CrawlRequest, CrawlSource, EngineDeps, EngineError};
use os_fetch::guard::{
    AllowList, GuardRule, PrivateTargets, ProtectedFetcher, TargetProtection, TestNetwork,
};
use os_fetch::{Fetch, FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, EndReason, UrlId};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use support::*;

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Wie ein Lauf abruft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    /// Normaler Abruf ohne Schutz (App, CLI ohne Schalter).
    Plain,
    /// Geschützter Abruf im Modus `allow` (MCP mit `allow_private_targets = true`).
    GuardedAllow,
    /// Zielschutz `block` ohne Positivliste.
    Block,
    /// Zielschutz `block` mit Positivliste.
    BlockListed,
}

impl Run {
    fn manifest_block(self) -> bool {
        matches!(self, Run::Block | Run::BlockListed)
    }
}

/// Abrufer eines Laufs: ungeschützt oder über den geschützten Abruf.
enum Built {
    Plain(HttpFetcher),
    Guarded(ProtectedFetcher),
}

fn build(run: Run, cfg: &CrawlConfig, deps: &EngineDeps) -> Built {
    let fetch_cfg =
        FetchConfig::from_crawl_config(cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    let inner = HttpFetcher::new(fetch_cfg).unwrap();
    let rule = match run {
        Run::Plain => return Built::Plain(inner),
        Run::GuardedAllow => GuardRule::new(PrivateTargets::Allow),
        Run::Block => GuardRule::new(PrivateTargets::Block),
        Run::BlockListed => GuardRule::new(PrivateTargets::Block)
            .with_allow_list(AllowList::parse(["intern.test"]).unwrap()),
    };
    let test = TestNetwork::new();
    test.treat_as_public(LOOPBACK);
    let guarded = ProtectedFetcher::with_test_network(inner, rule, test).unwrap();
    assert_eq!(
        guarded.target_protection().blocks_private_targets(),
        run.manifest_block()
    );
    Built::Guarded(guarded)
}

/// Führt `$body` mit dem Abrufer des Laufs als `$f: Arc<_>` aus (die Engine-Einstiege sind generisch).
macro_rules! with_fetcher {
    ($run:expr, $cfg:expr, $deps:expr, |$f:ident| $body:expr) => {
        match build($run, $cfg, $deps) {
            Built::Plain(inner) => {
                let $f = Arc::new(inner);
                $body
            }
            Built::Guarded(inner) => {
                let $f = Arc::new(inner);
                $body
            }
        }
    };
}

async fn start_with(run: Run, cfg: CrawlConfig, file: &Path) -> os_engine::CrawlSummary {
    let d = deps();
    let request = CrawlRequest {
        config: cfg.clone(),
        source: CrawlSource::Spider {
            start_url: start_url(),
        },
        file: file.to_path_buf(),
        project: "s1d".into(),
        name: "s1d".into(),
    };
    let handle =
        with_fetcher!(run, &cfg, &d, |f| start_crawl(f, request, d.clone()).await).unwrap();
    run_to_end(handle).await
}

async fn resume_with(
    run: Run,
    cfg: CrawlConfig,
    file: &Path,
) -> Result<os_engine::CrawlSummary, EngineError> {
    let d = deps();
    let handle = with_fetcher!(run, &cfg, &d, |f| {
        resume_crawl(f, file.to_path_buf(), Some(cfg.clone()), d.clone()).await
    })?;
    Ok(run_to_end(handle).await)
}

async fn recrawl_with(run: Run, cfg: &CrawlConfig, file: &Path) -> Result<(), EngineError> {
    let d = deps();
    with_fetcher!(run, cfg, &d, |f| recrawl_urls(
        f,
        file,
        &[UrlId(1)],
        d.clone()
    )
    .await)
}

/// (`private_targets`, `private_targets_exceptions`) aus dem Manifest.
fn protection(path: &Path) -> (Option<String>, Option<String>) {
    let m: BTreeMap<String, Option<String>> =
        open_ro(path).manifest().unwrap().into_iter().collect();
    (
        m["private_targets"].clone(),
        m["private_targets_exceptions"].clone(),
    )
}

fn expected(block: bool, exceptions: bool) -> (Option<String>, Option<String>) {
    (
        Some(if block { "block" } else { "allow" }.to_string()),
        Some(if exceptions { "1" } else { "0" }.to_string()),
    )
}

/// Alle `crawl_meta`-Einträge (zum Vergleich „nichts geschrieben“).
fn meta_dump(path: &Path) -> BTreeMap<String, String> {
    let file = open_ro(path);
    let mut stmt = file
        .conn()
        .prepare("SELECT key, value FROM crawl_meta ORDER BY key")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .collect::<Result<BTreeMap<_, _>, _>>()
        .unwrap();
    rows
}

/// Testsite (crawl-site-100) mit Request-Log und ein Crawl, der nach 5 URLs mit „Limit erreicht“ endet.
async fn limited_crawl(
    run: Run,
) -> (
    tempfile::TempDir,
    TestSite,
    tempfile::TempDir,
    std::path::PathBuf,
) {
    let dir = slow_site_dir(0);
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = config_for(&site, 1);
    cfg.limits.max_urls = 5;
    let first = start_with(run, cfg, &path).await;
    assert_eq!(first.end_reason, Some(EndReason::LimitReached), "{run:?}");
    assert_eq!(first.crawled, 5, "{run:?}");
    (dir, site, work, path)
}

// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_run_stores_its_protection_in_the_manifest() {
    for (run, block, exceptions) in [
        (Run::Plain, false, false),
        (Run::GuardedAllow, false, false),
        (Run::Block, true, false),
        (Run::BlockListed, true, true),
    ] {
        let (_dir, _site, _work, path) = limited_crawl(run).await;
        assert_eq!(protection(&path), expected(block, exceptions), "{run:?}");
        // Die Hostnamen der Positivliste stehen nirgends in der Datei (Manifest, Meta, Konfiguration).
        let file = open_ro(&path);
        let manifest = format!("{:?}", file.manifest().unwrap());
        let meta = format!("{:?}", meta_dump(&path));
        let config = file.config().unwrap().to_toml_string().unwrap();
        for text in [manifest, meta, config] {
            assert!(!text.contains("intern.test"), "{run:?}: {text}");
        }
    }
}

// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_continues_the_protection_in_every_allowed_combination() {
    // Kombinationen, die die Engine fortsetzt; `block` → ungeschützt weist sie ab (eigener Test).
    let pairs = [
        (Run::Plain, Run::Plain),
        (Run::Plain, Run::Block),
        (Run::Plain, Run::BlockListed),
        (Run::GuardedAllow, Run::Block),
        (Run::Block, Run::Block),
        (Run::Block, Run::BlockListed),
        (Run::BlockListed, Run::Block),
        (Run::BlockListed, Run::BlockListed),
    ];
    for (first, second) in pairs {
        let (_dir, site, _work, path) = limited_crawl(first).await;
        let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 8);
        let summary = resume_with(second, cfg, &path).await.unwrap();
        assert_eq!(summary.crawled, 8, "{first:?} → {second:?}");
        let block = first.manifest_block() && second.manifest_block();
        let exceptions = first == Run::BlockListed || second == Run::BlockListed;
        assert_eq!(
            protection(&path),
            expected(block, exceptions),
            "{first:?} → {second:?}"
        );
    }
}

// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_run_with_allow_the_crawl_stays_allow_even_when_resumed_with_block() {
    let (_dir, site, _work, path) = limited_crawl(Run::Block).await;
    // Fortsetzen über MCP mit `allow_private_targets = true` wäre abgewiesen; ein geschützter Abrufer im Modus `allow`
    // ist kein Zielschutz – die Engine verlangt `block`.
    let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 8);
    let err = resume_with(Run::GuardedAllow, cfg, &path)
        .await
        .unwrap_err();
    assert!(matches!(err, EngineError::PrivateTargetsRequired), "{err}");

    let (_dir2, site2, _work2, path2) = limited_crawl(Run::Plain).await;
    let cfg = resume_config(&path2, &site2, |c| c.limits.max_urls = 8);
    resume_with(Run::Block, cfg, &path2).await.unwrap();
    assert_eq!(protection(&path2), expected(false, false));
    let cfg = resume_config(&path2, &site2, |c| c.limits.max_urls = 11);
    resume_with(Run::BlockListed, cfg, &path2).await.unwrap();
    assert_eq!(
        protection(&path2),
        expected(false, true),
        "allow bleibt, Ausnahme kommt hinzu"
    );
}

/// Zahl der Requests an die Testsite und Zustand der Datei vor einem abgewiesenen Weg.
fn state(site: &TestSite, path: &Path) -> (usize, Vec<String>, BTreeMap<String, String>) {
    (site.requests().len(), snapshot(path), meta_dump(path))
}

// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_engine_rejects_every_unprotected_continuation_of_a_block_crawl() {
    for first in [Run::Block, Run::BlockListed] {
        let (_dir, site, _work, path) = limited_crawl(first).await;
        let before = state(&site, &path);

        // Fortsetzen
        for second in [Run::Plain, Run::GuardedAllow] {
            let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 8);
            let err = resume_with(second, cfg, &path).await.unwrap_err();
            assert!(
                matches!(err, EngineError::PrivateTargetsRequired),
                "{first:?} → {second:?}: {err}"
            );
            assert_eq!(
                state(&site, &path),
                before,
                "{first:?} → {second:?}: nichts abgerufen oder geschrieben"
            );
        }

        // Neu crawlen
        for second in [Run::Plain, Run::GuardedAllow] {
            let cfg = resume_config(&path, &site, |_| {});
            let err = recrawl_with(second, &cfg, &path).await.unwrap_err();
            assert!(
                matches!(err, EngineError::PrivateTargetsRequired),
                "{first:?} → {second:?}: {err}"
            );
            assert_eq!(
                state(&site, &path),
                before,
                "{first:?} → {second:?}: nichts abgerufen oder geschrieben"
            );
        }

        // URLs hinzufügen ohne Abrufer (App-Weg)
        {
            let cfg = resume_config(&path, &site, |_| {});
            let mut file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
            let err = add_urls_to_file(&mut file, &[url("/page-90.html")], &cfg).unwrap_err();
            assert!(
                matches!(err, EngineError::PrivateTargetsRequired),
                "{first:?}: {err}"
            );
        }
        assert_eq!(state(&site, &path).0, before.0);
        assert_eq!(
            state(&site, &path).1,
            before.1,
            "{first:?}: keine URL eingereiht"
        );

        // Mit Schutz geht es weiter.
        let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 8);
        let summary = resume_with(Run::Block, cfg, &path).await.unwrap();
        assert_eq!(summary.crawled, 8);
        assert_eq!(protection(&path), expected(true, first == Run::BlockListed));
        let cfg = resume_config(&path, &site, |_| {});
        recrawl_with(Run::Block, &cfg, &path).await.unwrap();
        assert_eq!(protection(&path), expected(true, first == Run::BlockListed));
    }
}

// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recrawling_is_a_run_and_continues_the_protection() {
    for (first, second, block, exceptions) in [
        (Run::Plain, Run::Plain, false, false),
        (Run::Plain, Run::BlockListed, false, true),
        (Run::Block, Run::BlockListed, true, true),
        (Run::BlockListed, Run::Block, true, true),
    ] {
        let (_dir, site, _work, path) = limited_crawl(first).await;
        let requests = site.requests().len();
        let cfg = resume_config(&path, &site, |_| {});
        recrawl_with(second, &cfg, &path).await.unwrap();
        assert!(
            site.requests().len() > requests,
            "{first:?} → {second:?}: neu abgerufen"
        );
        assert_eq!(
            protection(&path),
            expected(block, exceptions),
            "{first:?} → {second:?}"
        );
    }
}

// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adding_urls_without_a_fetcher_keeps_working_for_a_crawl_without_protection() {
    let (_dir, site, _work, path) = limited_crawl(Run::Plain).await;
    let cfg = resume_config(&path, &site, |_| {});
    let mut file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    add_urls_to_file(&mut file, &[url("/page-90.html")], &cfg).unwrap();
}

// spec: OUT-275
// S1e (Klärung 7, Fassung vom 14.12.2026): Die Desktop-App reiht URLs in einen mit `block` begonnenen Crawl ein, wenn sie
// sie mit einem geschützten Abrufer (`block`) weiterführt; meldet der Aufrufer keinen Schutz oder `allow`, weist die Engine
// das Einreihen ab und ändert nichts. Das anschließende geschützte Fortsetzen ruft die URL ab und lässt den Crawl `block`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn adding_urls_to_a_block_crawl_needs_a_protected_caller() {
    // Eine Adresse, die kein Link der Fixture enthält: Abgerufen wird sie nur, weil sie eingereiht wurde.
    const ADDED: &str = "/page-90.html?s1e=hinzugefuegt";
    let (_dir, site, _work, path) = limited_crawl(Run::Block).await;
    let before = state(&site, &path);
    for protection in [
        TargetProtection::Unprotected,
        TargetProtection::Guarded {
            private_targets: PrivateTargets::Allow,
            exceptions: false,
        },
    ] {
        let cfg = resume_config(&path, &site, |_| {});
        let mut file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let err = add_urls_to_file_for(&mut file, &[url(ADDED)], &cfg, protection).unwrap_err();
        assert!(
            matches!(err, EngineError::PrivateTargetsRequired),
            "{protection:?}: {err}"
        );
        drop(file);
        assert_eq!(
            state(&site, &path).1,
            before.1,
            "{protection:?}: keine URL eingereiht"
        );
    }
    let cfg = resume_config(&path, &site, |_| {});
    {
        let mut file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        let added = add_urls_to_file_for(
            &mut file,
            &[url(ADDED)],
            &cfg,
            TargetProtection::Guarded {
                private_targets: PrivateTargets::Block,
                exceptions: false,
            },
        )
        .unwrap();
        assert_eq!(added.added, 1);
    }
    assert_eq!(state(&site, &path).0, before.0, "Einreihen ruft nichts ab");
    let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 1_000);
    resume_with(Run::Block, cfg, &path).await.unwrap();
    assert!(
        site.count(HOST, ADDED) > 0,
        "eingereihte URL geschützt abgerufen"
    );
    assert_eq!(protection(&path), expected(true, false));
}

// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_without_the_keys_counts_as_allow_and_stays_allow_after_a_protected_run() {
    let (_dir, site, _work, path) = limited_crawl(Run::Block).await;
    // Wie eine Datei von vor Schema 8, die eine ältere Version geschrieben hat (Klärung 8).
    {
        let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        file.conn()
            .execute(
                "DELETE FROM crawl_meta WHERE key IN ('private_targets', 'private_targets_exceptions')",
                [],
            )
            .unwrap();
    }
    assert_eq!(protection(&path), (None, None));
    // Ohne die Schlüssel ist der Crawl nicht als geschützt bekannt: ungeschütztes Fortsetzen ist zulässig …
    let cfg = resume_config(&path, &site, |c| c.limits.max_urls = 8);
    resume_with(Run::Plain, cfg, &path).await.unwrap();
    assert_eq!(protection(&path), expected(false, false));

    // … und nach einem Lauf mit `block` steht `allow`.
    let (_dir2, site2, _work2, path2) = limited_crawl(Run::Block).await;
    {
        let file = CrawlFile::open(&path2, OpenMode::ReadWrite).unwrap();
        file.conn()
            .execute(
                "DELETE FROM crawl_meta WHERE key IN ('private_targets', 'private_targets_exceptions')",
                [],
            )
            .unwrap();
    }
    let cfg = resume_config(&path2, &site2, |c| c.limits.max_urls = 8);
    resume_with(Run::BlockListed, cfg, &path2).await.unwrap();
    assert_eq!(protection(&path2), expected(false, true));
}
