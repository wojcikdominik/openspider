//! S1c: JavaScript-Rendering unter dem Zielschutz über das Binary `openspider` (OUT-275, AGENT-020), gegen die Fixture
//! `s1c-rendering` (`os-testsite` auf Loopback, zweiter Listener als „zweiter Fixture-Server“, Request-Log je Host und Pfad).
//!
//! Mit `--private-targets block` startet die Rendering-Sitzung der Engine den Browser hinter dem Gateway des Schutzes, den
//! auch der Abruf nutzt. Hostnamen unter `.test` lenkt `--resolve *.test=127.0.0.1` (ohne Port) auf den Fixture-Server;
//! nur Hostnamen der Positivliste dürfen so auf Loopback zeigen. Kein Test verbindet nach außen.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Env, Run};
use os_analyze::views::{self, ViewQuery};
use os_model::{FilterState, UrlId, Value};
use os_store::queries::app_support::{resource_extras, selected_links, LinkSelection};
use os_store::queries::PageReq;
use os_store::{CrawlFile, OpenMode};
use os_testsite::{fixtures_root, SiteOptions, TestSite};

const BLOCKED: &str = "Blocked (private target)";
const PRIVATE_TARGET: &str = "Private target";

/// Variablen, die das Verhalten des Zielschutzes ändern; aus der Umgebung des Testprozesses nie erben.
const CLEARED: [&str; 10] = [
    "OPENSPIDER_PRIVATE_TARGETS",
    "OPENSPIDER_ALLOW_PRIVATE_HOSTS",
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
];

static CHROMIUM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn site() -> TestSite {
    TestSite::start_dir_with(
        fixtures_root().join("s1c-rendering"),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Testsite startbar")
}

async fn run(env: &Env, args: Vec<String>) -> Run {
    let mut cmd: Command = env.command();
    for name in CLEARED {
        cmd.env_remove(name);
    }
    cmd.args(&args);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

fn crawl_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// Requests an Pfade, die mit `prefix` beginnen (alle Hosts).
fn requests_below(site: &TestSite, prefix: &str) -> usize {
    site.requests()
        .iter()
        .filter(|r| r.path_and_query.starts_with(prefix))
        .count()
}

/// Ressourcenliste der Seite (UI-036): Ziel → „Blocked By“.
fn resource_list(file: &CrawlFile, page: &str) -> BTreeMap<String, Value> {
    let id: i64 = file
        .conn()
        .query_row("SELECT id FROM urls WHERE url = ?1", [page], |r| r.get(0))
        .unwrap_or_else(|e| panic!("{page} fehlt: {e}"));
    let selection = LinkSelection {
        url_ids: vec![UrlId(id)],
        resources: true,
        include_uncrawlable: true,
        ..Default::default()
    };
    let rows = selected_links(file.conn(), &selection, &PageReq::new(0, 500)).unwrap();
    let extras = resource_extras(file.conn(), &rows.keys).unwrap();
    rows.rows
        .iter()
        .zip(extras)
        .map(|(row, [_, _, blocked_by])| {
            let Value::Text(to) = &row[2] else {
                panic!("Ziel ohne Adresse: {row:?}")
            };
            (to.clone(), blocked_by)
        })
        .collect()
}

fn texts(file: &CrawlFile, sql: &str, param: &str) -> Vec<String> {
    let mut stmt = file.conn().prepare(sql).unwrap();
    let rows = stmt
        .query_map([param], |r| r.get(0))
        .unwrap()
        .collect::<Result<Vec<String>, _>>()
        .unwrap();
    rows
}

fn status(file: &CrawlFile, url: &str) -> (i64, String) {
    file.conn()
        .query_row(
            "SELECT COALESCE(status_code, -1), COALESCE(status, '') FROM urls WHERE url = ?1",
            [url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|e| panic!("{url} fehlt: {e}"))
}

fn view_is_empty(path: &Path, tab: &str, filter: &str) {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    let cfg = file.config().unwrap();
    assert_eq!(
        views::state_of(&file, &cfg, tab, filter).unwrap(),
        FilterState::Ready,
        "{tab} › {filter}"
    );
    let page = views::query_view(&file, &cfg, &ViewQuery::new(tab, filter)).unwrap();
    assert!(page.rows.is_empty(), "{tab} › {filter}: {:?}", page.rows);
}

// spec: OUT-275
// spec: UI-036
// spec: CRAWL-083
// spec: TECH-102
// Kriterium „Rendering“: Seiten des gelisteten Hosts laden Skript, Bild und `fetch` vom zweiten Fixture-Server – über
// `127.0.0.1:<port2>` und über den nicht gelisteten `fremd.test` → dort 0 Requests, die drei Ressourcen stehen mit
// „Blocked By = Private target“ in der Ressourcenliste, die Seite ist ausgewertet (gerenderter Link gefunden). Über den
// gelisteten `gelistet.test:<port2>` werden sie geladen. Die Ablehnungen zählen nicht als blockierte Ressourcen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_rendering_refuses_private_targets_with_their_own_reason() {
    let _chromium = CHROMIUM.lock().await;
    let site = site().await;
    let (port, port2) = (site.port(), site.port2());
    let env = Env::new();
    let start = format!("http://eigen.test:{port}/");
    let out = run(
        &env,
        [
            "--private-targets",
            "block",
            "--resolve",
            "*.test=127.0.0.1",
            "--allow-private-host",
            &format!("eigen.test:{port}"),
            "--allow-private-host",
            &format!("gelistet.test:{port2}"),
            "--set",
            "threads=2",
            "--set",
            "rendering.tabs=2",
            "--set",
            "robots.retries=0",
            "--set",
            "rendering.mode=javascript",
            "--set",
            "rendering.ajax_timeout_s=1.5",
            "--crawl",
            &start,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());

    // Zweiter Fixture-Server: 0 Requests an abgelehnte Ziele, die gelisteten Ressourcen lädt der Browser.
    assert_eq!(
        requests_below(&site, "/zweiter/"),
        0,
        "{:#?}",
        site.requests()
    );
    assert_eq!(
        requests_below(&site, "/fremd/"),
        0,
        "{:#?}",
        site.requests()
    );
    assert!(site
        .requests()
        .iter()
        .all(|r| r.host != "fremd.test" && r.host != "127.0.0.1"));
    // `fetch` hat keinen Link im DOM: Diesen Abruf macht nur der Browser.
    assert!(
        site.count("gelistet.test", "/gelistet/daten.json") >= 1,
        "{:#?}",
        site.requests()
    );
    assert!(site.count("gelistet.test", "/gelistet/skript.js") >= 1);

    let path = crawl_file(&env);
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let page = |p: &str| format!("http://eigen.test:{port}{p}");
    for p in ["/privat-ip", "/privat-name", "/gelistet"] {
        assert_eq!(status(&file, &page(p)).0, 200, "{p}");
        assert_eq!(
            texts(
                &file,
                "SELECT r.status FROM render_pages r JOIN urls u ON u.id = r.url_id WHERE u.url = ?1",
                &page(p),
            ),
            ["ok"],
            "{p}"
        );
    }
    // Die Seite ist ausgewertet: Der Link, den ihr Skript einfügt, wurde gefunden.
    assert_eq!(status(&file, &page("/aus-skript")).0, 200);

    for (p, host, dir) in [
        ("/privat-ip", format!("127.0.0.1:{port2}"), "zweiter"),
        ("/privat-name", format!("fremd.test:{port2}"), "fremd"),
    ] {
        let wanted: Vec<String> = ["skript.js", "bild.png", "daten.json"]
            .iter()
            .map(|f| format!("http://{host}/{dir}/{f}"))
            .collect();
        let list = resource_list(&file, &page(p));
        for target in &wanted {
            assert_eq!(
                list.get(target),
                Some(&Value::from(PRIVATE_TARGET)),
                "{p}: {list:#?}"
            );
            assert_eq!(status(&file, target), (0, BLOCKED.to_string()), "{target}");
        }
        let mut reasons = texts(
            &file,
            "SELECT b.url || ' ' || b.reason FROM render_blocked b JOIN urls u ON u.id = b.url_id WHERE u.url = ?1",
            &page(p),
        );
        reasons.sort();
        let mut expected: Vec<String> = wanted
            .iter()
            .map(|t| format!("{t} private_target"))
            .collect();
        expected.sort();
        assert_eq!(reasons, expected, "{p}");
    }
    let listed = resource_list(&file, &page("/gelistet"));
    for f in ["skript.js", "bild.png"] {
        let target = format!("http://gelistet.test:{port2}/gelistet/{f}");
        assert_eq!(listed.get(&target), Some(&Value::Null), "{listed:#?}");
    }
    assert_eq!(
        texts(
            &file,
            "SELECT COUNT(*) || '' FROM render_blocked WHERE reason <> ?1",
            "private_target",
        ),
        ["0"]
    );
    drop(file);

    // Vorläufige Festlegung (Punkt 7): keine Befunde zu blockierten Ressourcen.
    view_is_empty(&path, "JavaScript", "Pages With Blocked Resources");
    view_is_empty(&path, "Response Codes", "Blocked Resource");
}
