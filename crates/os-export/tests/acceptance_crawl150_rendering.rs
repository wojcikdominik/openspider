//! Unabhängige Abnahme CRAWL-150 „Rendering: Warten auf Netzwerkruhe“ mit echtem Chromium.
//!
//! Erwartungen nur aus `docs/spec/01-crawl.md` (CRAWL-150 samt Klarstellung vom 29.12.2026, CRAWL-077, 078, 080, 126) und TECH-101.
//! Gelesen wird das Ergebnis über den CSV-Export des Tabs „JavaScript“ (`Render Wait (ms)`, `Render Wait Result`, Filter
//! „Render Wait Limit Reached“). Die Seiten unter `tests/fixtures/acceptance-crawl150` hängen an den Titel eine Marke je
//! eingetroffenem Inhalt; der gerenderte Titel zeigt also, was beim Übernehmen des DOM da war.
//!
//! Aussagen über Inhalt und Ergebnis stehen im Hauptlauf, gemessene Wartezeiten im Modul `zeitbudget`. Viele Fälle setzen
//! `idle_ignore_open_s = 60`: Dann verhindert jede Anfrage, die der Renderer fälschlich weiter für offen hält, das Ergebnis `Idle`.
// acceptance: independent

#[path = "reports_common.rs"]
mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Table;
use os_analyze::views::{ColumnSelection, ViewQuery};
use os_engine::testing::{crawl_fixture_with, site_fetcher, test_deps, FixtureCrawl};
use os_engine::{resume_crawl, start_crawl, CrawlRequest, CrawlSource};
use os_export::{export_tab, save_report, Format};
use os_model::{CrawlConfig, CrawlState, RenderWaitStrategy, RenderingMode, UrlId};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const FIXTURE: &str = "acceptance-crawl150";
const LIMIT: &str = "Render Wait Limit Reached";
/// Wartepunkt: Der Crawl muss überhaupt enden, sonst Abbruch. Keine Zeitgrenze aus der Spec.
const MUST_END: Duration = Duration::from_secs(180);

static BROWSER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn fixed(ajax_timeout_s: f64) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.rendering.mode = RenderingMode::JavaScript;
    c.rendering.ajax_timeout_s = ajax_timeout_s;
    c.rendering.screenshots.enabled = false;
    c.limits.max_depth = Some(0);
    c
}

/// Netzwerkruhe mit den Standardwerten: Fenster 500 ms, Obergrenze 10 s, offene Anfragen zählen 2 s.
fn idle() -> CrawlConfig {
    let mut c = fixed(5.0);
    c.rendering.wait_strategy = RenderWaitStrategy::NetworkIdle;
    c
}

fn idle_with(window_ms: u32, max_s: u32, ignore_open_s: u32) -> CrawlConfig {
    let mut c = idle();
    c.rendering.idle_window_ms = window_ms;
    c.rendering.idle_max_s = max_s;
    c.rendering.idle_ignore_open_s = ignore_open_s;
    c
}

async fn crawl(path: &str, cfg: CrawlConfig) -> FixtureCrawl {
    tokio::time::timeout(
        MUST_END,
        crawl_fixture_with(FIXTURE, path, cfg, test_deps()),
    )
    .await
    .unwrap_or_else(|_| panic!("{path}: der Crawl endet nicht"))
}

fn tab(file: &CrawlFile, filter: &str) -> (Table, Vec<u8>) {
    let tmp = tempfile::tempdir().unwrap();
    let mut q = ViewQuery::new("JavaScript", filter);
    q.columns = ColumnSelection::All;
    let info = export_tab(file, &file.config().unwrap(), &q, tmp.path(), Format::Csv).unwrap();
    (Table::read(&info.path), std::fs::read(&info.path).unwrap())
}

/// Eine Zeile des Tabs „JavaScript“.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    title: String,
    wait_ms: i64,
    result: String,
    /// Steht die Seite im Filter „Render Wait Limit Reached“?
    limited: bool,
}

fn row(file: &CrawlFile, path: &str) -> Row {
    let (all, _) = tab(file, "All");
    let hit = all.row("Address", path);
    let row = Row {
        title: all.get(hit, "Rendered HTML Title").to_string(),
        wait_ms: all
            .get(hit, "Render Wait (ms)")
            .parse()
            .unwrap_or_else(|e| panic!("{path}: Render Wait (ms): {e}")),
        result: all.get(hit, "Render Wait Result").to_string(),
        limited: tab(file, LIMIT).0.find("Address", path).is_some(),
    };
    println!("CRAWL-150 {path}: {row:?}");
    // Der Filter ist genau das Ergebnis `Max Reached`.
    assert_eq!(row.limited, row.result == "Max Reached", "{path}: {row:?}");
    row
}

/// Crawlt genau eine Seite und liefert ihre Zeile.
async fn render(path: &str, cfg: CrawlConfig) -> Row {
    let fx = crawl(path, cfg).await;
    row(&fx.file, path)
}

fn has(row: &Row, mark: &str) -> bool {
    row.title.split(' ').any(|m| m == mark)
}

fn status(file: &CrawlFile, path: &str) -> (String, String) {
    file.conn()
        .query_row(
            "SELECT status, COALESCE(title_1, '') FROM urls WHERE in_tables = 1 AND url LIKE '%' || ?1",
            [path],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn rendered_html(file: &CrawlFile, path: &str) -> String {
    let id: i64 = file
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE in_tables = 1 AND url LIKE '%' || ?1",
            [path],
            |r| r.get(0),
        )
        .unwrap();
    let html = os_store::queries::stored_rendered_html(file, UrlId(id))
        .unwrap()
        .expect("gerendertes HTML gespeichert");
    String::from_utf8(html.bytes).unwrap()
}

// ------------------------------------------------------------------------------------------------------------------
// Kriterien: Inhalt und Ergebnis

// Kriterium 1 (Inhalt): Inhalt per Anfrage 2 s nach `load`. Mit den Standardwerten zählt die Anfrage ab 2 s nicht mehr als offen;
// das Ruhefenster muss danach trotzdem ganz verstreichen, die Antwort trifft also noch rechtzeitig ein. Dasselbe gilt für 2,3 s.
// spec: CRAWL-150
#[tokio::test]
async fn content_that_arrives_two_seconds_after_load_is_present() {
    let _guard = BROWSER.lock().await;
    for ms in [2000, 2300] {
        let r = render(&format!("/delayed.html?ms={ms}"), idle()).await;
        assert!(has(&r, &format!("spaet-{ms}")), "{r:?}");
        assert_eq!(r.result, "Idle");
    }
}

// `idle_ignore_open_s`: Eine Anfrage über 3,5 s verhindert die Ruhe nur so lange, wie sie als offen zählt.
// spec: CRAWL-150
#[tokio::test]
async fn a_slow_answer_is_awaited_only_while_it_counts_as_open() {
    let _guard = BROWSER.lock().await;
    let path = "/delayed.html?ms=3500";
    let patient = render(path, idle_with(500, 10, 10)).await;
    assert!(has(&patient, "spaet-3500"), "{patient:?}");
    assert_eq!(patient.result, "Idle");
    let impatient = render(path, idle_with(500, 10, 1)).await;
    assert!(!has(&impatient, "spaet-3500"), "{impatient:?}");
    assert_eq!(impatient.result, "Idle");
}

// Kriterium 2: drei nacheinander ausgelöste Anfragen à 400 ms.
// spec: CRAWL-150
#[tokio::test]
async fn a_chain_of_three_requests_is_complete() {
    let _guard = BROWSER.lock().await;
    let r = render("/chain3.html", idle()).await;
    assert_eq!(
        (r.title.as_str(), r.result.as_str()),
        ("eins zwei drei", "Idle")
    );
}

// Kriterium 3 (Ergebnis) und die leere Seite: nichts lädt nach, also ruhig. Kurze Timer ohne DOM-Änderung und ohne Netz zählen nicht.
// spec: CRAWL-150
#[tokio::test]
async fn static_empty_and_merely_ticking_pages_are_idle() {
    let _guard = BROWSER.lock().await;
    for path in ["/static.html", "/empty.html", "/ticks.html", "/csr.html"] {
        assert_eq!(render(path, idle()).await.result, "Idle", "{path}");
    }
}

// Randfall „leere Seite“ mit 0 Byte Inhalt: `text/html`, Status 200, also gerendert (TECH-101 Population) und ruhig.
// spec: CRAWL-150
// spec: TECH-101
#[tokio::test]
async fn a_page_without_a_single_byte_is_idle() {
    let _guard = BROWSER.lock().await;
    assert_eq!(render("/zero.html", idle()).await.result, "Idle");
}

// Kriterium 4: Abfrage alle 200 ms ohne Ende → `Max Reached` und im Filter; der Stand bis dahin wird übernommen.
// spec: CRAWL-150
#[tokio::test]
async fn endless_polling_reaches_the_limit() {
    let _guard = BROWSER.lock().await;
    let r = render("/polling.html", idle_with(500, 3, 2)).await;
    assert_eq!(r.result, "Max Reached");
    assert!(r.limited && r.wait_ms >= 3000, "{r:?}");
    assert!(has(&r, "poll"), "{r:?}");
}

// Definition 2: Hauptthread-Aufgaben über 50 ms (120 ms Rechnen alle 200 ms, ohne DOM-Änderung und ohne Netz) sind keine Ruhe.
// spec: CRAWL-150
#[tokio::test]
async fn long_main_thread_tasks_prevent_quiet() {
    let _guard = BROWSER.lock().await;
    let r = render("/busy.html", idle_with(500, 3, 2)).await;
    assert_eq!(r.result, "Max Reached");
}

// Kriterium 6 mit Klarstellung: Ruhefenster 5.000 ms → `Max Reached`; mit dem Standardfenster ist die Seite vorher ruhig.
// spec: CRAWL-150
#[tokio::test]
async fn the_clock_page_depends_on_the_quiet_window() {
    let _guard = BROWSER.lock().await;
    assert_eq!(
        render("/clock.html", idle_with(5000, 10, 2)).await.result,
        "Max Reached"
    );
    assert_eq!(render("/clock.html", idle()).await.result, "Idle");
}

// Definition 1: Eine nie beantwortete Anfrage zählt nach `idle_ignore_open_s` nicht mehr; zählt sie länger als `idle_max_s`, greift
// die Obergrenze.
// spec: CRAWL-150
#[tokio::test]
async fn a_hanging_request_stops_counting_or_the_limit_ends_the_wait() {
    let _guard = BROWSER.lock().await;
    let ignored = render("/hang.html", idle_with(500, 10, 2)).await;
    assert_eq!(
        (ignored.title.as_str(), ignored.result.as_str()),
        ("vorher", "Idle")
    );
    let counted = render("/hang.html", idle_with(500, 3, 60)).await;
    assert_eq!(
        (counted.title.as_str(), counted.result.as_str()),
        ("vorher", "Max Reached")
    );
}

// Weitergeleitete Nachladeanfrage (302 → 307 → 301 → 200): eine Anfrage, die erst mit der letzten Antwort endet.
// spec: CRAWL-150
#[tokio::test]
async fn redirected_requests_are_followed_and_then_closed() {
    let _guard = BROWSER.lock().await;
    let r = render("/redirect.html", idle_with(500, 10, 60)).await;
    assert_eq!(
        (r.title.as_str(), r.result.as_str()),
        ("spaet-1200", "Idle")
    );
}

// Fehlgeschlagene Anfragen (404, 500, Verbindungsabriss, Weiterleitungsschleife, robots.txt, gesperrter Port, CORS, Abbruch durch die
// Seite, defektes Bild) sowie `data:` und `blob:` bleiben nicht als „offen“ hängen.
// spec: CRAWL-150
#[tokio::test]
async fn failed_requests_do_not_stay_open() {
    let _guard = BROWSER.lock().await;
    let r = render("/failing.html", idle_with(1000, 30, 60)).await;
    assert_eq!(r.result, "Idle", "{r:?}");
    for mark in [
        "schleife-fehler",
        "robots-fehler",
        "port-fehler",
        "cors-fehler",
        "abbruch-fehler",
        "bild-fehler",
        "fertig",
    ] {
        assert!(has(&r, mark), "Voraussetzung {mark}: {r:?}");
    }
}

// Definition 1: „keine offene Anfrage des Dokuments und seiner Frames“ – Rahmen vom selben Ursprung.
// spec: CRAWL-150
#[tokio::test]
async fn requests_of_a_same_origin_frame_count() {
    let _guard = BROWSER.lock().await;
    let r = render("/frame.html", idle_with(500, 10, 60)).await;
    assert_eq!(
        (r.title.as_str(), r.result.as_str()),
        ("rahmen-spaet-1200", "Idle")
    );
}

// Wird ein noch ladender Rahmen entfernt, ist seine Anfrage beendet und darf die Ruhe nicht weiter verhindern.
// spec: CRAWL-150
#[tokio::test]
async fn a_removed_frame_leaves_no_open_request_behind() {
    let _guard = BROWSER.lock().await;
    let r = render("/frame-removed.html", idle_with(500, 8, 60)).await;
    assert_eq!((r.title.as_str(), r.result.as_str()), ("entfernt", "Idle"));
}

// Kriterium 5 und Definition 1: WebSocket- und EventSource-Verbindungen zählen nie als offene Anfrage, auch nicht innerhalb von
// `idle_ignore_open_s` (hier 60 s) und auch nicht, wenn darüber Nachrichten eintreffen, die das DOM nicht ändern.
// spec: CRAWL-150
#[tokio::test]
async fn open_websocket_and_eventsource_connections_do_not_prevent_quiet() {
    let _guard = BROWSER.lock().await;
    let side = SideServer::start().await;
    for (page, target) in [("websocket", "/ws"), ("eventsource", "/sse")] {
        for beat in ["", "-takt"] {
            let path = format!("/{page}.html?side={}&takt={beat}", side.port);
            let r = render(&path, idle_with(1000, 8, 60)).await;
            assert!(side.saw(&format!("{target}{beat}")), "nicht verbunden");
            assert_eq!(
                (r.title.as_str(), r.result.as_str()),
                ("offen", "Idle"),
                "{path}"
            );
        }
    }
}

// Seite lädt sich nach `load` einmal selbst neu und holt erst danach ihren Inhalt: Es zählt das neue Dokument.
// spec: CRAWL-150
#[tokio::test]
async fn a_page_that_reloads_itself_once_is_taken_after_the_reload() {
    let _guard = BROWSER.lock().await;
    let r = render("/reload-once.html", idle_with(500, 10, 60)).await;
    assert_eq!(
        (r.title.as_str(), r.result.as_str()),
        ("zweiter-eins", "Idle")
    );
}

// Lädt sie sich endlos neu, beendet die Obergrenze das Warten; die Seite wird trotzdem verarbeitet.
// spec: CRAWL-150
#[tokio::test]
async fn a_page_that_reloads_itself_forever_ends_at_the_limit() {
    let _guard = BROWSER.lock().await;
    let r = render("/reload-forever.html", idle_with(500, 3, 2)).await;
    assert_eq!(r.result, "Max Reached", "{r:?}");
}

// Endlosschleife im Skript: Das Warten endet, der Crawl läuft zu Ende, und die Seite erscheint wie in CRAWL-078 (`crash.html`) mit
// „Rendering fehlgeschlagen“ und den Rohdaten.
// spec: CRAWL-150
// spec: CRAWL-078
#[tokio::test]
async fn an_endless_script_loop_does_not_hold_the_crawl() {
    let _guard = BROWSER.lock().await;
    let mut c = idle_with(500, 2, 2);
    c.advanced.response_timeout_s = 5;
    c.rendering.page_timeout_s = 15;
    let fx = crawl("/endless.html", c).await;
    assert_eq!(fx.summary.state, CrawlState::Completed);
    assert_eq!(
        status(&fx.file, "/endless.html"),
        ("Rendering fehlgeschlagen".to_string(), "roh".to_string())
    );
}

// `load` feuert nie: wie in CRAWL-080 wird das bis dahin vorliegende DOM verarbeitet.
// spec: CRAWL-150
// spec: CRAWL-080
#[tokio::test]
async fn without_a_load_event_the_dom_so_far_is_used() {
    let _guard = BROWSER.lock().await;
    let mut c = idle_with(500, 2, 60);
    c.advanced.response_timeout_s = 2;
    let r = render("/never-load.html", c).await;
    assert_eq!(r.title, "skript");
}

// Mehrere Tabs gleichzeitig: Jede Seite bekommt ihr eigenes Ergebnis, eine unruhige Seite hält die anderen nicht auf.
// spec: CRAWL-150
#[tokio::test]
async fn parallel_tabs_are_judged_separately() {
    let _guard = BROWSER.lock().await;
    let mut c = idle_with(500, 5, 60);
    c.limits.max_depth = Some(1);
    c.speed.threads = 8;
    c.rendering.tabs = Some(4);
    let fx = crawl("/tabs.html", c).await;
    for (path, title, result) in [
        ("/tabs.html", "tabs", "Idle"),
        ("/static.html?n=1", "Statisch", "Idle"),
        ("/static.html?n=2", "Statisch", "Idle"),
        ("/static.html?n=3", "Statisch", "Idle"),
        ("/polling.html", "poll", "Max Reached"),
        ("/busy.html", "busy", "Max Reached"),
        ("/chain3.html", "eins zwei drei", "Idle"),
        ("/delayed.html?ms=1200", "spaet-1200", "Idle"),
        ("/redirect.html", "spaet-1200", "Idle"),
    ] {
        let r = row(&fx.file, path);
        assert_eq!(
            (r.title.as_str(), r.result.as_str()),
            (title, result),
            "{path}"
        );
    }
    assert_eq!(tab(&fx.file, LIMIT).0.rows.len(), 2);
}

// ------------------------------------------------------------------------------------------------------------------
// Feste Wartezeit

// Kriterium 7 und CRAWL-080: Inhalt nach 2 s ist bei 5 s da, bei 1 s nicht; die Spalten zeigen `Fixed` und die feste Wartezeit.
// spec: CRAWL-150
// spec: CRAWL-080
#[tokio::test]
async fn the_fixed_wait_is_unchanged_and_named_in_the_columns() {
    let _guard = BROWSER.lock().await;
    let path = "/delayed.html?ms=2000";
    let long = render(path, fixed(5.0)).await;
    assert_eq!(
        (long.title.as_str(), long.wait_ms, long.result.as_str()),
        ("spaet-2000", 5000, "Fixed")
    );
    let short = render(path, fixed(1.0)).await;
    assert_eq!(
        (short.title.as_str(), short.wait_ms, short.result.as_str()),
        ("roh", 1000, "Fixed")
    );
    // Auch eine nie ruhige Seite erreicht hier keine „Wartegrenze“.
    let busy = render("/polling.html", fixed(1.0)).await;
    assert_eq!((busy.wait_ms, busy.result.as_str()), (1000, "Fixed"));
}

// Kriterium 7: Mit `fixed` sind die Werte der Netzwerkruhe ohne jede Wirkung (Tab-Export Byte für Byte gleich), und das übernommene
// DOM ist genau das der Seite. Auch die Beobachtung bei `network_idle` hinterlässt darin keine Spur.
// spec: CRAWL-150
#[tokio::test]
async fn neither_strategy_leaves_a_trace_in_the_document() {
    let _guard = BROWSER.lock().await;
    let source = std::fs::read_to_string(
        os_testsite::fixtures_root()
            .join(FIXTURE)
            .join("static.html"),
    )
    .unwrap();
    let html = &source[source.find("<html").unwrap()..];
    let mut odd = idle_with(100, 1, 1);
    odd.rendering.wait_strategy = RenderWaitStrategy::Fixed;
    odd.rendering.ajax_timeout_s = 1.0;
    let mut exports = Vec::new();
    for mut c in [fixed(1.0), odd, idle()] {
        c.extraction.store_rendered_html = true;
        // Hostname statt Port in der Adresse, damit die Exporte vergleichbar sind.
        let fx = crawl("http://site.test/static.html", c).await;
        let got = rendered_html(&fx.file, "/static.html");
        assert!(got.trim_end().ends_with(html), "{got}");
        exports.push(tab(&fx.file, "All").1);
    }
    assert_eq!(exports[0], exports[1]);
    assert_ne!(
        exports[0], exports[2],
        "Voraussetzung: der Export zeigt die Strategie"
    );
}

// ------------------------------------------------------------------------------------------------------------------
// Wechsel der Strategie in der Pause

/// Startet die Kette mit `before`, pausiert nach mindestens zwei Seiten, wechselt zu `after` und läuft zu Ende.
/// Rückgabe: Ergebnisse vor dem Fortsetzen und am Ende, je Seite.
async fn switched(before: CrawlConfig, after: &CrawlConfig) -> (Table, Table) {
    let site = TestSite::start(FIXTURE).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let mut cfg = before;
    cfg.limits.max_depth = None;
    cfg.speed.threads = 1;
    cfg.network.resolve = vec![format!("*.test={}", site.addr())];
    let deps = test_deps();
    let handle = start_crawl(
        site_fetcher(&site, &cfg, &deps),
        CrawlRequest {
            config: cfg,
            source: CrawlSource::Spider {
                start_url: "http://site.test/kette/1.html".into(),
            },
            file: path.clone(),
            project: "crawl150".into(),
            name: "crawl150".into(),
        },
        deps,
    )
    .await
    .unwrap();
    tokio::time::timeout(MUST_END, async {
        while handle.progress().crawled < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("zwei Seiten gecrawlt");
    handle.pause();
    assert_eq!(handle.wait().await.unwrap().state, CrawlState::Paused);

    let open = |path: &Path| CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut cfg = open(&path).config().unwrap();
    let first = tab(&open(&path), "All").0;
    cfg.rendering.wait_strategy = after.rendering.wait_strategy;
    cfg.rendering.ajax_timeout_s = after.rendering.ajax_timeout_s;
    let deps = test_deps();
    let handle = resume_crawl(
        site_fetcher(&site, &cfg, &deps),
        path.clone(),
        Some(cfg),
        deps,
    )
    .await
    .expect("Der Wechsel der Strategie ist in der Pause erlaubt");
    let summary = tokio::time::timeout(MUST_END, handle.wait())
        .await
        .expect("der fortgesetzte Crawl endet")
        .unwrap();
    assert_eq!(summary.state, CrawlState::Completed);
    let last = tab(&open(&path), "All").0;
    (first, last)
}

// Der Wechsel wirkt auf die noch nicht abgerufenen Seiten; die Angaben der fertigen Seiten bleiben (CRAWL-126).
// spec: CRAWL-150
// spec: CRAWL-126
// spec: CRAWL-077
#[tokio::test]
async fn the_strategy_can_be_switched_while_paused_in_both_directions() {
    let _guard = BROWSER.lock().await;
    for (before, after, old, new) in [
        (fixed(1.0), idle(), "Fixed", "Idle"),
        (idle(), fixed(1.0), "Idle", "Fixed"),
    ] {
        let (first, last) = switched(before, &after).await;
        assert!((1..8).contains(&first.rows.len()), "{:?}", first.rows);
        assert_eq!(last.rows.len(), 8);
        for r in &last.rows {
            let address = last.get(r, "Address");
            let (result, wait) = (
                last.get(r, "Render Wait Result"),
                last.get(r, "Render Wait (ms)"),
            );
            match first.find("Address", address) {
                Some(f) => {
                    assert_eq!(result, old, "{address}");
                    assert_eq!(wait, first.get(f, "Render Wait (ms)"), "{address}");
                }
                None => assert_eq!(result, new, "{address}"),
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Export, Katalog

// Spalten und Filter im Tab „JavaScript“; kein Befund, also weder im Issue-Katalog noch im Export des Issues-Panels.
// spec: CRAWL-150
// spec: TECH-101
#[tokio::test]
async fn the_export_has_both_columns_and_the_filter_but_no_issue() {
    let _guard = BROWSER.lock().await;
    let mut c = idle_with(500, 2, 2);
    c.limits.max_depth = Some(1);
    let fx = crawl("/columns.html", c).await;
    let limited = tab(&fx.file, LIMIT).0;
    assert_eq!(limited.rows.len(), 1);
    assert!(limited.find("Address", "/polling.html").is_some());
    assert_eq!(limited.column("Render Wait Result"), ["Max Reached"]);
    let all = tab(&fx.file, "All").0;
    assert_eq!(all.rows.len(), 3);

    assert!(os_analyze::issues::catalog()
        .iter()
        .all(|e| e.filter != LIMIT));
    let tmp = tempfile::tempdir().unwrap();
    let cfg = fx.file.config().unwrap();
    save_report(&fx.file, &cfg, "Sidebar:Issues", tmp.path(), Format::Csv).unwrap();
    let files: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().collect();
    assert_eq!(files.len(), 1);
    for f in files {
        let text = String::from_utf8(std::fs::read(f.unwrap().path()).unwrap()).unwrap();
        assert!(!text.contains(LIMIT), "{text}");
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Gemessene Wartezeiten

/// Läuft ohne parallele Last (`scripts/ci/zeitbudget.sh`); der Hauptlauf überspringt das Modul.
mod zeitbudget {
    use super::*;

    /// Zuschlag aus den Akzeptanzkriterien.
    const SLACK: i64 = 300;

    // Kriterium 1: zwischen 2.000 und 2.000 + Ruhefenster + 300.
    // spec: CRAWL-150
    #[tokio::test]
    async fn a_late_answer_costs_its_delay_plus_the_quiet_window() {
        let _guard = BROWSER.lock().await;
        let r = render("/delayed.html?ms=2000", idle()).await;
        assert!((2000..=2000 + 500 + SLACK).contains(&r.wait_ms), "{r:?}");
    }

    // Kriterium 3: höchstens Ruhefenster + 300 ms, für das kleinste, das Standard- und ein größeres Fenster; nie kürzer als das Fenster.
    // spec: CRAWL-150
    #[tokio::test]
    async fn a_static_page_waits_for_the_quiet_window_only() {
        let _guard = BROWSER.lock().await;
        for window in [100, 500, 2000] {
            let r = render("/static.html", idle_with(window, 10, 2)).await;
            let window = i64::from(window);
            assert!((window..=window + SLACK).contains(&r.wait_ms), "{r:?}");
            assert_eq!(r.result, "Idle");
        }
    }

    // Kriterium 3: Summe der Wartezeiten über die Seiten der Fixture unter 50 % der Summe mit fester Wartezeit (5 s).
    // spec: CRAWL-150
    #[tokio::test]
    async fn all_pages_together_wait_less_than_half_as_long() {
        let _guard = BROWSER.lock().await;
        let mut sums = Vec::new();
        for mut c in [idle(), fixed(5.0)] {
            c.limits.max_depth = Some(1);
            c.rendering.tabs = Some(2);
            let fx = crawl("/mean.html", c).await;
            let all = tab(&fx.file, "All").0;
            assert_eq!(all.rows.len(), 9);
            let waits = all.column("Render Wait (ms)");
            println!("CRAWL-150 Summe: {waits:?}");
            sums.push(waits.iter().map(|w| w.parse::<i64>().unwrap()).sum::<i64>());
        }
        assert_eq!(sums[1], 9 * 5000);
        assert!(sums[0] * 2 < sums[1], "{sums:?}");
    }

    // Kriterien 4 und 6: Übernahme zu `idle_max_s`; für die Uhr mit `idle_max_s = 4` nach 4 s.
    // spec: CRAWL-150
    #[tokio::test]
    async fn the_limit_ends_the_wait_on_time() {
        let _guard = BROWSER.lock().await;
        for (path, window, max_s) in [
            ("/polling.html", 500, 3),
            ("/busy.html", 500, 3),
            ("/clock.html", 5000, 4),
            ("/clock.html", 5000, 10),
            ("/reload-forever.html", 500, 3),
        ] {
            let r = render(path, idle_with(window, max_s, 2)).await;
            let max = i64::from(max_s) * 1000;
            assert_eq!(r.result, "Max Reached", "{path}");
            assert!((max..=max + SLACK).contains(&r.wait_ms), "{path}: {r:?}");
        }
    }

    // Definition 1: „länger als `idle_ignore_open_s` offen“ zählt ab Beginn der Anfrage, nicht ab `load`. Die hängende Anfrage beginnt
    // hier rund 2,5 s vor `load`: Mit 3 s zählt sie danach noch etwa 0,5 s, dann folgt das Ruhefenster von 0,5 s. Ab `load`
    // gerechnet wären es 3,5 s.
    // spec: CRAWL-150
    #[tokio::test]
    async fn the_age_of_an_open_request_starts_with_the_request() {
        let _guard = BROWSER.lock().await;
        let r = render("/hang-before-load.html", idle_with(500, 10, 3)).await;
        assert_eq!(r.result, "Idle");
        assert!((500..=2000).contains(&r.wait_ms), "{r:?}");
        let after = render("/hang.html", idle_with(500, 10, 2)).await;
        assert!(
            (2500..=2500 + SLACK).contains(&after.wait_ms),
            "nach `load` begonnen: {after:?}"
        );
    }

    // `load` feuert nie: Antwort-Timeout + `idle_max_s`. Eine Sekunde Zuschlag für das Auslesen der Seite (Festlegung des Tests; die Spec
    // nennt keinen Zuschlag).
    // spec: CRAWL-150
    // spec: CRAWL-080
    #[tokio::test]
    async fn without_a_load_event_the_time_is_bounded() {
        let _guard = BROWSER.lock().await;
        let mut c = idle_with(500, 2, 60);
        c.advanced.response_timeout_s = 3;
        let fx = crawl("/never-load.html", c).await;
        let total: i64 = fx
            .file
            .conn()
            .query_row("SELECT total_ms FROM render_pages", [], |r| r.get(0))
            .unwrap();
        println!("CRAWL-150 never-load: {total} ms");
        assert!(total <= 3000 + 2000 + 1000, "{total} ms");
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Gegenstelle für WebSocket und EventSource (die Testsite kennt beides nicht)

struct SideServer {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for SideServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl SideServer {
    async fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let shared = seen.clone();
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(answer(stream, shared.clone()));
            }
        });
        SideServer { port, seen, task }
    }

    /// Wurde die Verbindung zu `path` aufgebaut?
    fn saw(&self, path: &str) -> bool {
        self.seen.lock().unwrap().iter().any(|p| p == path)
    }
}

async fn answer(stream: TcpStream, seen: Arc<Mutex<Vec<String>>>) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let (mut path, mut key) = (String::new(), String::new());
    loop {
        let mut line = String::new();
        if read.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if path.is_empty() {
            path = line.split(' ').nth(1).unwrap_or("/").to_string();
        } else if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("sec-websocket-key") {
                key = value.trim().to_string();
            }
        }
    }
    let (head, beat): (String, &[u8]) = if path.starts_with("/ws") {
        let accept = accept_key(&key);
        (
            format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"),
            b"\x81\x01x",
        )
    } else if path.starts_with("/sse") {
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\n\r\ndata: x\n\n"
                .to_string(),
            b"data: x\n\n",
        )
    } else {
        let _ = write
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
        return;
    };
    if write.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    let beats = path.ends_with("-takt");
    seen.lock().unwrap().push(path);
    // Offen halten, bis der Browser schließt.
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if beats && write.write_all(beat).await.is_err() {
            return;
        }
    }
}

/// `Sec-WebSocket-Accept` (RFC 6455, 4.2.2): Base64 von SHA-1 über Schlüssel und feste Kennung.
fn accept_key(key: &str) -> String {
    let digest = sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes());
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in digest.chunks(3) {
        let n = chunk
            .iter()
            .chain([0u8, 0].iter())
            .take(3)
            .fold(0u32, |n, b| (n << 8) | u32::from(*b));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend((data.len() as u64 * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w: Vec<u32> = block
            .chunks(4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        for i in 16..80 {
            w.push((w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1));
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5A827999),
                1 => (b ^ c ^ d, 0x6ED9EBA1),
                2 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0; 20];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Beispiel aus RFC 6455, 1.3: sichert die Gegenstelle ab, damit ein Fehler dort nicht als Befund erscheint.
#[test]
fn the_side_server_answers_the_websocket_handshake() {
    assert_eq!(
        accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}
