//! „Fehler erneut prüfen“ (CRAWL-131 und UI-114, Nachtrag 27.12.2026) in der App gegen os-testsite: Auswahl, Vorschau,
//! Abruf, Zusammenfassung und Abbruch.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "session_common.rs"]
mod common;
use common::*;
use os_app::{dto::*, App};
use os_testsite::TestSite;
use serde_json::{json, Value};
use std::path::Path;

fn html(dir: &Path, name: &str, links: &[&str]) {
    let links: String = links
        .iter()
        .map(|l| format!("<a href=\"{l}\">Link</a>\n"))
        .collect();
    std::fs::write(
        dir.join(name),
        format!(
            "<!doctype html><html><head><title>{name}</title></head><body>{links}</body></html>"
        ),
    )
    .unwrap();
}

struct World {
    app: App,
    site: TestSite,
    pages: tempfile::TempDir,
    _home: tempfile::TempDir,
}

/// Crawlt die Seiten in `pages` (Startseite `index.html`) mit den Routen aus `scenario` und leert das Request-Log.
async fn crawled(pages: tempfile::TempDir, scenario: &str) -> World {
    crawled_with(pages, scenario, |_| {}).await
}

async fn crawled_with(
    pages: tempfile::TempDir,
    scenario: &str,
    change: impl Fn(&mut os_model::CrawlConfig),
) -> World {
    std::fs::write(pages.path().join("scenario.toml"), scenario).unwrap();
    let site = TestSite::start_dir(pages.path(), 0).await.unwrap();
    let home = tempfile::tempdir().unwrap();
    let app = app(home.path());
    let mut config = cfg();
    config.speed.threads = 4;
    change(&mut config);
    config.save_default(&app.config().paths.settings).unwrap();
    call(
        &app,
        "crawl.start",
        serde_json::to_value(request(site.url("/"))).unwrap(),
    )
    .await;
    completed(&app).await;
    site.reset_request_log();
    World {
        app,
        site,
        pages,
        _home: home,
    }
}

impl World {
    fn args(&self, groups: [bool; 3], linking: &str) -> Value {
        json!({"crawlId": key(&self.app).0, "clientErrors": groups[0], "serverErrors": groups[1],
               "noResponse": groups[2], "linkingPages": linking})
    }
    async fn preview(&self, groups: [bool; 3], linking: &str) -> ErrorRecheckPreview {
        let args = self.args(groups, linking);
        serde_json::from_value(call(&self.app, "crawl.errorRecheckPreview", args).await).unwrap()
    }
    async fn recheck(&self, groups: [bool; 3], linking: &str) -> ErrorRecheckResult {
        let done = operation(&self.app, "crawl.errorRecheck", self.args(groups, linking)).await;
        assert_eq!(done.state, OpState::Done, "{:?}", done.error);
        serde_json::from_value(done.result.unwrap()).unwrap()
    }
    /// Abgerufene Seiten ohne robots.txt, sortiert, Wiederholungen eingeschlossen.
    fn fetched(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .site
            .requests()
            .into_iter()
            .map(|r| r.path_and_query)
            .filter(|p| p != "/robots.txt")
            .collect();
        out.sort();
        out
    }
    /// Alle Spalten der Treffer, zum Vergleich vor und nach der Prüfung.
    async fn rows(&self, sql: &'static str) -> Vec<String> {
        self.app
            .read_pool()
            .run(key(&self.app), move |f, _| {
                let mut stmt = f.conn().prepare(sql)?;
                let columns = stmt.column_count();
                let mut rows = stmt.query([])?;
                let mut out = Vec::new();
                while let Some(row) = rows.next()? {
                    let mut line = String::new();
                    for i in 0..columns {
                        line += &format!("{:?}|", row.get_ref(i)?);
                    }
                    out.push(line);
                }
                Ok(out)
            })
            .await
            .unwrap()
    }
    /// Startet die Prüfung, wartet auf `requests` Anfragen, bricht ab und liefert die Zusammenfassung.
    async fn cancelled_after(&self, requests: usize, settle_ms: u64) -> ErrorRecheckResult {
        let op: OpHandle = serde_json::from_value(
            call(&self.app, "crawl.errorRecheck", self.args(ALL, "ten")).await,
        )
        .unwrap();
        assert!(op.cancellable);
        while self.fetched().len() < requests {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(settle_ms)).await;
        assert!(self.app.ops().cancel(&op.op_id));
        let done = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            self.app.ops().wait(&op.op_id),
        )
        .await
        .expect("der Abbruch greift")
        .unwrap();
        assert_eq!(done.state, OpState::Done, "{:?}", done.error);
        serde_json::from_value(done.result.unwrap()).unwrap()
    }
    async fn number(&self, sql: &'static str) -> i64 {
        self.app
            .read_pool()
            .run(key(&self.app), move |f, _| {
                Ok(f.conn().query_row(sql, [], |r| r.get(0))?)
            })
            .await
            .unwrap()
    }
}

const ALL: [bool; 3] = [true, true, true];

fn result(checked: u64, fixed: u64, unlinked: u64, failing: u64) -> ErrorRecheckResult {
    ErrorRecheckResult {
        checked,
        fixed,
        unlinked,
        failing,
        incomplete_links: 0,
        unchecked: 0,
        cancelled: false,
    }
}

// spec: CRAWL-131
// spec: UI-114
#[tokio::test]
async fn exactly_the_error_pages_are_checked_and_the_blocked_url_is_not_requested() {
    let dir = tempfile::tempdir().unwrap();
    html(
        dir.path(),
        "index.html",
        &[
            "/weg",
            "/kaputt",
            "/stumm",
            "/gesperrt",
            "http://localhost:{{PORT2}}/extern-weg",
            "/gut.html",
        ],
    );
    html(dir.path(), "gut.html", &[]);
    std::fs::write(
        dir.path().join("robots.txt"),
        "User-agent: *\nDisallow: /gesperrt\n",
    )
    .unwrap();
    let w = crawled(
        dir,
        "[[route]]\npath = \"/kaputt\"\nstatus = 500\nbody = \"x\"\n\
         [[route]]\npath = \"/stumm\"\nabort_after_headers = true\nbody_size = 4096\n",
    )
    .await;
    assert_eq!(
        w.number("SELECT COUNT(*) FROM urls WHERE is_internal = 0 AND status_code = 404 AND url LIKE '%/extern-weg'")
            .await,
        1,
        "die externe Seite ist extern und 404"
    );
    assert_eq!(
        w.number("SELECT COUNT(*) FROM urls WHERE robots_blocked = 1")
            .await,
        1
    );
    let p = w.preview(ALL, "none").await;
    assert_eq!(
        (p.client_errors, p.server_errors, p.no_response, p.urls),
        (2, 1, 1, 4)
    );
    let r = w.recheck(ALL, "none").await;
    assert_eq!(r.checked, 4);
    assert_eq!((r.fixed, r.unlinked, r.failing), (0, 0, 4));
    let mut paths = w.fetched();
    paths.dedup(); // 5xx und Verbindungsfehler wiederholt der Abrufer nach der Konfiguration des Crawls
    assert_eq!(paths, ["/extern-weg", "/kaputt", "/stumm", "/weg"]);

    // UI-114: ohne „4xx“ sinkt die Zahl, und nur 5xx und Seiten ohne Antwort werden mit der verlinkenden Seite angefragt.
    w.site.reset_request_log();
    assert_eq!(w.preview(ALL, "ten").await.urls, 5);
    assert_eq!(w.preview([false, true, true], "ten").await.urls, 3);
    assert_eq!(w.recheck([false, true, true], "ten").await.checked, 2);
    let mut paths = w.fetched();
    paths.dedup();
    assert_eq!(paths, ["/", "/kaputt", "/stumm"]);
}

// spec: CRAWL-131
#[tokio::test]
async fn a_corrected_link_counts_as_no_longer_linked_only_when_the_linking_page_is_fetched() {
    for (linking, expected) in [
        ("ten", result(1, 0, 1, 0)),
        // „keine“ ist die Wahl des Nutzers, kein unvollständig geprüfter Link.
        ("none", result(1, 0, 0, 1)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        html(dir.path(), "index.html", &["/a.html"]);
        html(dir.path(), "a.html", &["/weg"]);
        let w = crawled(dir, "").await;
        html(w.pages.path(), "a.html", &["/"]);
        assert_eq!(w.recheck(ALL, linking).await, expected, "{linking}");
        assert_eq!(
            w.number("SELECT status_code FROM urls WHERE url LIKE '%/weg'")
                .await,
            404
        );
        // „Neu crawlen“ und diese Aktion machen die Crawl-Analyse veraltet (UI-082).
        assert_eq!(
            w.number(
                "SELECT COUNT(*) FROM crawl_meta WHERE key = 'analysis_stale' AND value <> '0'"
            )
            .await,
            1
        );
    }
}

// spec: CRAWL-131
#[tokio::test]
async fn a_page_that_answers_again_is_fixed_and_a_never_linked_error_stays_an_error() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/wechsel", "/umzug", "/weg"]);
    let w = crawled(
        dir,
        "[[route]]\npath = \"/wechsel\"\nsequence = [404, 200]\nbody = \"<html><body>da</body></html>\"\n\
         [[route]]\npath = \"/umzug\"\nsequence = [404, 301]\nlocation = \"/\"\n",
    )
    .await;
    // Eine Fehlerseite, die schon vorher niemand verlinkte (z. B. aus einer Liste).
    w.app
        .write_queue()
        .submit_file(&key(&w.app), |f| {
            f.conn()
                .execute_batch(
                    "INSERT INTO urls(url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,status_code) \
                     SELECT replace(url,'/weg','/allein'), replace(address,'/weg','/allein'), origin, 1, 'done', 'list', 0, 30, 404 \
                       FROM urls WHERE url LIKE '%/weg'",
                )
                .unwrap();
            Ok(())
        })
        .await
        .unwrap();
    let r = w.recheck(ALL, "ten").await;
    assert_eq!(r, result(4, 2, 0, 2));
    // Die Zahlen stimmen mit der Tabelle überein.
    assert_eq!(
        w.number(
            "SELECT COUNT(*) FROM urls WHERE in_tables = 1 AND status_code BETWEEN 400 AND 599"
        )
        .await,
        r.failing as i64
    );
    assert_eq!(w.preview(ALL, "ten").await.client_errors, 2);
}

// spec: CRAWL-131
#[tokio::test]
async fn the_limit_applies_per_error_page_and_the_summary_names_incomplete_links() {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<String> = (0..25).map(|i| format!("/s{i}.html")).collect();
    html(
        dir.path(),
        "index.html",
        &names.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    for name in &names {
        html(dir.path(), &name[1..], &["/weg"]);
    }
    let w = crawled(dir, "").await;
    assert_eq!(w.preview(ALL, "none").await.urls, 1);
    assert_eq!(w.preview(ALL, "ten").await.urls, 11);
    assert_eq!(w.preview(ALL, "all").await.urls, 26);
    let r = w.recheck(ALL, "ten").await;
    assert_eq!(
        r,
        ErrorRecheckResult {
            incomplete_links: 1,
            ..result(1, 0, 0, 1)
        }
    );
    let first = w.fetched();
    assert_eq!(first.len(), 11, "{first:?}");
    // Wiederholbar: dieselben zehn Seiten.
    w.site.reset_request_log();
    w.recheck(ALL, "ten").await;
    assert_eq!(w.fetched(), first);
    w.site.reset_request_log();
    assert_eq!(w.recheck(ALL, "all").await, result(1, 0, 0, 1));
    assert_eq!(w.fetched().len(), 26);
}

// spec: CRAWL-131
#[tokio::test]
async fn a_page_linking_to_three_error_pages_is_requested_once() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/a.html"]);
    html(dir.path(), "a.html", &["/weg1", "/weg2", "/weg3", "/weg1"]);
    let w = crawled(dir, "").await;
    assert_eq!(w.recheck(ALL, "ten").await, result(3, 0, 0, 3));
    assert_eq!(w.fetched(), ["/a.html", "/weg1", "/weg2", "/weg3"]);
}

// spec: CRAWL-131
/// Startseite mit `n` Links auf `/w0` …, die beim ersten Abruf 404 und danach verzögert 200 liefern.
async fn many_errors(n: usize) -> World {
    let dir = tempfile::tempdir().unwrap();
    let names: Vec<String> = (0..n).map(|i| format!("/w{i}")).collect();
    html(
        dir.path(),
        "index.html",
        &names.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let routes: String = names
        .iter()
        .map(|n| {
            format!(
                "[[route]]\npath = \"{n}\"\nsequence = [404, 200]\ndelay_ms = 50\nbody = \"da\"\n"
            )
        })
        .collect();
    crawled(dir, &routes).await
}

/// Zeilen, die ohne Abruf unverändert bleiben müssen: die URL, ihre Zähler, ihre Links, der Stand der Warteschlange.
const UNTOUCHED: [&str; 4] = [
    "SELECT * FROM urls WHERE status_code = 404 OR url LIKE '%/' ORDER BY id",
    "SELECT c.* FROM url_counters c JOIN urls u ON u.id = c.url_id WHERE u.status_code = 404 OR u.url LIKE '%/' ORDER BY 1",
    "SELECT * FROM links ORDER BY id",
    "SELECT * FROM queue ORDER BY url_id",
];

async fn a_cancelled_check(pages: usize, after: usize) -> ErrorRecheckResult {
    let w = many_errors(pages).await;
    let mut before = Vec::new();
    for sql in UNTOUCHED {
        before.push(w.rows(sql).await);
    }
    let r = w.cancelled_after(after, 0).await;
    let fetched = w.fetched();
    let n = fetched.len() as u64;
    assert!(n < pages as u64, "nach dem Abbruch beginnt kein Abruf mehr");
    assert_eq!(
        r,
        ErrorRecheckResult {
            unchecked: pages as u64 - n,
            cancelled: true,
            ..result(n, n, 0, 0)
        }
    );
    // Genau die angefragten Seiten sind ersetzt.
    let replaced: Vec<String> = w
        .rows("SELECT path FROM (SELECT substr(url, instr(url, '/w')) AS path FROM urls WHERE url LIKE '%/w%' AND status_code = 200) ORDER BY path")
        .await;
    assert_eq!(replaced.len() as u64, n);
    for path in &fetched {
        assert!(
            replaced
                .iter()
                .any(|r| r.contains(&format!("{:?}", path.as_bytes()))),
            "{path} ist abgerufen, aber nicht gespeichert"
        );
    }
    // Alle anderen sind Zeile für Zeile unverändert.
    for (sql, before) in UNTOUCHED.into_iter().zip(before) {
        let after = w.rows(sql).await;
        assert!(!sql.contains("links") || after == before, "{sql}");
        for row in &after {
            assert!(before.contains(row), "{sql}: {row}");
        }
    }
    let wrong = w
        .app
        .read_pool()
        .run(key(&w.app), |f, _| os_store::counters::verify_all(f.conn()))
        .await
        .unwrap();
    assert!(wrong.is_empty(), "{wrong:?}");
    r
}

// spec: CRAWL-131
#[tokio::test]
async fn cancelling_below_one_batch_stops_fetching_and_counts_only_replaced_pages() {
    let r = a_cancelled_check(60, 5).await;
    assert!(r.checked < 60);
}

// spec: CRAWL-131
#[tokio::test]
async fn cancelling_in_the_second_batch_keeps_the_first_and_stops_there() {
    let r = a_cancelled_check(150, 105).await;
    assert!(r.checked >= 105);
}

// spec: CRAWL-131
#[tokio::test]
async fn cancelling_while_a_page_waits_for_its_retry_keeps_its_old_data() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/spaet"]);
    let w = crawled_with(
        dir,
        "[[route]]\npath = \"/spaet\"\nsequence = [404, 503]\nbody = \"x\"\n\
         headers = { \"Retry-After\" = \"50\" }\n",
        |c| c.http.retries_5xx = 1,
    )
    .await;
    // Die verlinkende Seite ist schnell fertig; /spaet wartet danach auf die Wiederholung.
    let r = w.cancelled_after(2, 1500).await;
    assert_eq!(
        r,
        ErrorRecheckResult {
            unchecked: 1,
            cancelled: true,
            ..result(0, 0, 0, 0)
        }
    );
    assert_eq!(w.fetched(), ["/", "/spaet"]);
    assert_eq!(
        w.number("SELECT status_code FROM urls WHERE url LIKE '%/spaet'")
            .await,
        404
    );
}

// spec: CRAWL-131
#[tokio::test]
async fn a_retry_that_succeeds_replaces_the_old_data() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/spaet"]);
    let w = crawled_with(
        dir,
        "[[route]]\npath = \"/spaet\"\nsequence = [404, 503, 200]\nbody = \"da\"\n",
        |c| c.http.retries_5xx = 1,
    )
    .await;
    assert_eq!(w.recheck(ALL, "none").await, result(1, 1, 0, 0));
    assert_eq!(w.fetched(), ["/spaet", "/spaet"]);
}

// spec: CRAWL-131
// spec: UI-114
#[tokio::test]
async fn without_errors_or_with_another_crawl_nothing_is_fetched() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &[]);
    let w = crawled(dir, "").await;
    let p = w.preview(ALL, "all").await;
    assert_eq!(
        (p.client_errors, p.server_errors, p.no_response, p.urls),
        (0, 0, 0, 0)
    );
    let mut args = w.args(ALL, "ten");
    args["crawlId"] = json!("ein-anderer-crawl");
    for name in ["crawl.errorRecheckPreview", "crawl.errorRecheck"] {
        let err = w.app.dispatch(ctx(), name, args.clone()).await.unwrap_err();
        assert_eq!(err.message_key, "err-selection-other-crawl", "{name}");
    }
    call(&w.app, "crawl.clear", json!(null)).await;
    for name in ["crawl.errorRecheckPreview", "crawl.errorRecheck"] {
        let err = w.app.dispatch(ctx(), name, args.clone()).await.unwrap_err();
        assert_eq!(err.code, os_app::ErrorCode::NoCrawl, "{name}");
    }
    assert_eq!(w.fetched(), Vec::<String>::new());
}

// spec: CRAWL-131
#[tokio::test]
async fn an_error_page_linking_only_to_itself_is_no_longer_linked_once_the_other_link_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/selbst"]);
    let w = crawled(
        dir,
        "[[route]]\npath = \"/selbst\"\nstatus = 404\n\
         body = \"<html><body><a href='/selbst'>Ich</a></body></html>\"\n",
    )
    .await;
    assert_eq!(
        w.number("SELECT COUNT(*) FROM links WHERE source_id = target_id")
            .await,
        1,
        "der Link der Fehlerseite auf sich selbst ist gespeichert"
    );
    html(w.pages.path(), "index.html", &[]);
    assert_eq!(w.recheck(ALL, "ten").await, result(1, 0, 1, 0));
    // Beim nächsten Mal verlinkte sie schon vorher niemand mehr: weiterhin Fehler, nichts unvollständig.
    assert_eq!(w.recheck(ALL, "none").await, result(1, 0, 0, 1));
}

// spec: CRAWL-131
#[tokio::test]
async fn a_redirect_alone_does_not_link_an_error_page() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/alt", "/weg"]);
    let w = crawled(
        dir,
        "[[route]]\npath = \"/alt\"\nstatus = 301\nlocation = \"/weg\"\n",
    )
    .await;
    assert_eq!(
        w.number("SELECT COUNT(*) FROM links WHERE link_type = 'HTTP Redirect'")
            .await,
        1,
        "die Weiterleitung steht als Zeile in links"
    );
    // Der direkte Link fällt weg; `/alt` leitet weiter auf `/weg` und wird selbst nicht als verlinkende Seite abgerufen.
    html(w.pages.path(), "index.html", &["/alt"]);
    assert_eq!(w.recheck(ALL, "ten").await, result(1, 0, 1, 0));
    assert_eq!(w.fetched(), ["/", "/weg"]);
}

// spec: CRAWL-131
#[tokio::test]
async fn without_linking_pages_the_links_of_checked_error_pages_are_up_to_date() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/a.html"]);
    html(dir.path(), "a.html", &["/b"]);
    let w = crawled(dir, "[[route]]\npath = \"/a.html\"\nstatus = 404\n").await;
    // Nur die Fehlerseite `/a.html` verlinkte auf die Fehlerseite `/b`; jetzt nicht mehr.
    html(w.pages.path(), "a.html", &[]);
    assert_eq!(w.recheck(ALL, "none").await, result(2, 0, 1, 1));
    assert_eq!(w.fetched(), ["/a.html", "/b"]);
}

// spec: CRAWL-131
#[tokio::test]
async fn new_links_of_checked_pages_are_queued_and_crawled_when_the_crawl_continues() {
    let dir = tempfile::tempdir().unwrap();
    html(dir.path(), "index.html", &["/a.html"]);
    html(dir.path(), "a.html", &["/weg"]);
    html(dir.path(), "neu.html", &["/tiefer"]);
    let w = crawled(dir, "").await;
    html(w.pages.path(), "a.html", &["/neu.html"]);
    assert_eq!(w.recheck(ALL, "ten").await, result(1, 0, 1, 0));
    assert_eq!(w.fetched(), ["/a.html", "/weg"]);
    assert_eq!(
        w.number("SELECT COUNT(*) FROM queue q JOIN urls u ON u.id = q.url_id WHERE u.url LIKE '%/neu.html'")
            .await,
        1,
        "eingereiht, noch nicht abgerufen"
    );
    // Eine zweite Prüfung verliert den Eintrag nicht.
    w.recheck(ALL, "ten").await;
    w.site.reset_request_log();
    call(&w.app, "crawl.resume", json!(null)).await;
    completed(&w.app).await;
    assert_eq!(w.fetched(), ["/neu.html", "/tiefer"]);
    assert_eq!(w.number("SELECT COUNT(*) FROM queue").await, 0);
}
