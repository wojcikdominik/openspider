//! Unabhängige Abnahme INTEG-085 (App-Befehle): Zähler der Übersicht, Filteroption und Spalte in Inlinks/Outlinks samt Export der
//! Detailtabelle, Trefferzahl-Vorschau und Ablehnung ungültiger Regeln vor dem Crawl.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
// acceptance: independent

#[path = "session_common.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::*;
use os_app::dto::OpState;
use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::{CancelToken, CrawlConfig, LinkPositionExclude, LinkPositionScope, RandomIds};
use os_testsite::TestSite;
use serde_json::{json, Value};

const SHOP: &str = "acceptance-link-positions/shop";
const START: &str = "http://shop.test/";
const RULE: &str = "Position Rule";

fn footer(scope: LinkPositionScope) -> LinkPositionExclude {
    LinkPositionExclude {
        name: "Kein Footer".into(),
        positions: vec!["Footer".into()],
        scope,
        ..Default::default()
    }
}

/// Shop ohne Filter-URLs.
fn config(rules: Vec<LinkPositionExclude>) -> CrawlConfig {
    let mut c = cfg();
    c.scope.exclude = vec![r".*/(schuhe|hosen)\?.*".into()];
    c.link_positions.exclude = rules;
    c
}

/// Crawlt den Shop und legt die fertige Datei ab. Jede Datei bekommt wie im Betrieb ihre eigene Crawl-Kennung; mit `test_deps` allein
/// hätten alle dieselbe.
async fn stored(dir: &Path, name: &str, cfg: CrawlConfig) -> PathBuf {
    let mut deps = test_deps();
    deps.ids = Arc::new(RandomIds);
    let fx = crawl_fixture_with(SHOP, START, cfg, deps).await;
    os_analyze::analysis::run_after_crawl(fx.file.path(), &CancelToken::new()).unwrap();
    let path = dir.join(name);
    fx.file.save_as(&path).unwrap();
    path
}

async fn url_id(app: &App, url: &str) -> i64 {
    let url = url.to_string();
    app.read_pool()
        .run_with(key(app), CancelToken::new(), move |file, _| {
            Ok(file
                .conn()
                .query_row("SELECT id FROM urls WHERE url = ?1", [&url], |r| r.get(0))
                .unwrap())
        })
        .await
        .unwrap()
}

/// Öffnet eine Linkansicht und liefert (Zeilenzahl, Werte der Spalten).
async fn view(
    app: &App,
    kind: &str,
    id: i64,
    filter: &str,
    columns: &[&str],
) -> (u64, Vec<Vec<Value>>) {
    let args = json!({"spec": {"kind": kind, "urlIds": [id], "filter": {"id": filter}, "search": null, "sort": []},
                      "columns": columns});
    let mut handle = call(app, "view.open", args.clone()).await;
    if handle["state"] == "building" {
        let op = handle["op"]["opId"].as_str().unwrap().to_string();
        app.ops().wait(&op).await;
        handle = call(app, "view.open", args).await;
    }
    assert_eq!(handle["state"], "ready", "{handle}");
    let rows = call(
        app,
        "view.rows",
        json!({"viewId": handle["viewId"], "version": handle["version"], "offset": 0, "limit": 500, "columns": columns}),
    )
    .await;
    let cells = rows["cells"].as_array().unwrap();
    let cells: Vec<Vec<Value>> = cells
        .iter()
        .map(|r| r.as_array().unwrap().clone())
        .collect();
    (handle["total"].as_u64().unwrap(), cells)
}

async fn counter(app: &App) -> Option<u64> {
    let overview = call(app, "sidebar.overview", json!({})).await;
    let summary = overview["summary"].as_array().unwrap();
    summary
        .iter()
        .find(|r| r["key"] == os_store::position_rules::COUNTER)
        .map(|r| r["count"].as_u64().unwrap())
}

// spec: INTEG-085
// spec: UI-060
// acceptance: independent
// „Crawl-Übersicht: Zähler“; er erscheint nur mit mindestens einer Regel, dann auch mit 0.
#[tokio::test]
async fn the_overview_shows_the_counter_only_with_rules() {
    let home = tempfile::tempdir().unwrap();
    let ruled = stored(
        home.path(),
        "regel.ospider",
        config(vec![footer(LinkPositionScope::Internal)]),
    )
    .await;
    let mut idle = footer(LinkPositionScope::Internal);
    idle.positions = vec!["Header".into()];
    let idle = stored(home.path(), "ohne-treffer.ospider", config(vec![idle])).await;
    let plain = stored(home.path(), "ohne-regel.ospider", config(vec![])).await;
    let app = app(home.path());

    open(&app, &ruled).await;
    let count = counter(&app).await.expect("Zähler fehlt");
    let expected: i64 = app
        .read_pool()
        .run_with(key(&app), CancelToken::new(), |file, _| {
            // Vier interne Footer-Links je Seite, die den Footer trägt.
            Ok(file
                .conn()
                .query_row(
                    "SELECT COUNT(*) FROM links l JOIN urls t ON t.id = l.target_id \
                     WHERE l.link_position = 'Footer' AND t.is_internal = 1 AND l.link_type = 'Hyperlink'",
                    [],
                    |r| r.get(0),
                )
                .unwrap())
        })
        .await
        .unwrap();
    assert!(expected > 0);
    assert_eq!(count, expected as u64);
    open(&app, &idle).await;
    assert_eq!(counter(&app).await, Some(0));
    open(&app, &plain).await;
    assert_eq!(counter(&app).await, None);
}

// spec: INTEG-085
// spec: UI-031
// acceptance: independent
// Spalte `Position Rule` und Filteroption „Durch Positionsregel nicht verfolgt“ in Outlinks und Inlinks; der Export der Detailtabelle
// enthält dieselbe Spalte.
#[tokio::test]
async fn link_views_filter_and_name_the_rule() {
    let home = tempfile::tempdir().unwrap();
    let path = stored(
        home.path(),
        "regel.ospider",
        config(vec![footer(LinkPositionScope::Internal)]),
    )
    .await;
    let app = app(home.path());
    open(&app, &path).await;
    let start = url_id(&app, START).await;
    let columns = ["To", RULE, "Follow"];
    let (all, rows) = view(&app, "outlinks", start, "All", &columns).await;
    let (hits, filtered) = view(&app, "outlinks", start, "PositionRule", &columns).await;
    assert_eq!(hits, 4, "{filtered:?}");
    assert!(all > hits);
    assert_eq!(filtered.len(), 4);
    for row in &filtered {
        let row = Value::from(row.clone()).to_string();
        assert!(row.contains("Kein Footer"), "{row}");
        assert!(!row.contains("extern.test"), "{row}");
    }
    let named = |rows: &[Vec<Value>]| {
        rows.iter()
            .filter(|r| Value::from(r.to_vec()).to_string().contains("Kein Footer"))
            .count()
    };
    assert_eq!(named(&rows), 4);

    // Ziel mit freiem und gesperrten Links: Der Filter trennt sie.
    let both = url_id(&app, "http://shop.test/beides").await;
    let (all, _) = view(&app, "inlinks", both, "All", &columns).await;
    let (hits, filtered) = view(&app, "inlinks", both, "PositionRule", &columns).await;
    assert_eq!(named(&filtered) as u64, hits);
    assert_eq!(all - hits, 1, "ein Link im Content von /ratgeber");

    let out = home.path().join("outlinks.csv");
    let status = operation(
        &app,
        "export.detail",
        json!({"spec": {"kind": "outlinks", "urlIds": [start], "filter": {"id": "PositionRule"}, "search": null, "sort": []},
               "selection": {"kind": "ids", "ids": [start]}, "path": out, "format": "csv"}),
    )
    .await;
    assert_eq!(status.state, OpState::Done, "{status:?}");
    let csv = std::fs::read_to_string(&out).unwrap();
    let mut lines = csv.trim_start_matches('\u{feff}').lines();
    assert!(lines.next().unwrap().contains(RULE), "{csv}");
    let rest: Vec<&str> = lines.collect();
    assert_eq!(rest.len(), 4, "{csv}");
    assert!(rest.iter().all(|l| l.contains("Kein Footer")), "{csv}");
}

async fn preview(app: &App, change: impl FnOnce(&mut Value)) -> Value {
    let mut dto = call(app, "config.get", Value::Null).await;
    change(&mut dto["config"]["link_positions"]);
    call(app, "config.positionRulePreview", dto).await["links"].clone()
}

fn rule_json(name: &str, positions: &[&str], paths: &[&str], allow: &str, scope: &str) -> Value {
    json!({"name": name, "positions": positions, "path_contains": paths, "allow_url": allow, "scope": scope})
}

// spec: INTEG-085
// acceptance: independent
// „Im Konfigurationsdialog je Regel die Trefferzahl des geöffneten Crawls (sofern Link-Pfade gespeichert sind) als Vorschau.“ Gerechnet
// wird mit den noch nicht übernommenen Regeln; der Crawl selbst entstand ohne Regel.
#[tokio::test]
async fn the_preview_counts_links_of_the_open_crawl() {
    let home = tempfile::tempdir().unwrap();
    let path = stored(home.path(), "vorschau.ospider", config(vec![])).await;
    let mut bare = config(vec![]);
    bare.link_positions.store = false;
    let without_paths = stored(home.path(), "ohne-pfade.ospider", bare).await;
    let app = app(home.path());
    let one = |rule: Value| move |lp: &mut Value| lp["exclude"] = json!([rule]);
    let footer_rule = || rule_json("Footer", &["Footer"], &[], "", "internal");
    assert_eq!(
        preview(&app, one(footer_rule())).await,
        Value::Null,
        "kein Crawl geöffnet"
    );

    open(&app, &path).await;
    // Zwölf interne Seiten mit Fixture-Aufbau tragen je vier interne und einen externen Footer-Link.
    let pages: i64 = app
        .read_pool()
        .run_with(key(&app), CancelToken::new(), |file, _| {
            Ok(file
                .conn()
                .query_row(
                    "SELECT COUNT(DISTINCT source_id) FROM links WHERE link_path LIKE '%/footer[1]/%'",
                    [],
                    |r| r.get(0),
                )
                .unwrap())
        })
        .await
        .unwrap();
    assert!(pages >= 8);
    let count = |n: i64| json!([n]);
    assert_eq!(preview(&app, one(footer_rule())).await, count(4 * pages));
    assert_eq!(
        preview(&app, one(rule_json("Alle", &["Footer"], &[], "", "all"))).await,
        count(5 * pages)
    );
    assert_eq!(
        preview(
            &app,
            one(rule_json(
                "Länder frei",
                &["Footer"],
                &[],
                ".*/land/.*",
                "internal"
            ))
        )
        .await,
        count(2 * pages),
        "erlaubte Ziele zählen nicht"
    );
    assert_eq!(
        preview(
            &app,
            one(rule_json(
                "Pfad",
                &[],
                &["div[@id='mega-menu']"],
                "",
                "internal"
            ))
        )
        .await,
        count(3 * pages)
    );
    assert_eq!(
        preview(
            &app,
            one(rule_json(
                "Nichts",
                &["Header"],
                &["gibt-es-nicht"],
                "",
                "all"
            ))
        )
        .await,
        count(0)
    );
    // Reihenfolge und Anzahl der Regeln bleiben; eine neue Position zählt schon vor dem Übernehmen.
    let links = preview(&app, |lp| {
        lp["rules"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!({"position": "Mega", "contains": ["mega-menu"]}));
        lp["exclude"] = json!([
            rule_json("Mega", &["Mega"], &[], "", "internal"),
            rule_json("Leer", &["Header"], &[], "", "internal"),
            footer_rule(),
        ]);
    })
    .await;
    assert_eq!(links, json!([3 * pages, 0, 4 * pages]));
    assert_eq!(preview(&app, |_| ()).await, json!([]));
    assert_eq!(
        call(&app, "config.get", Value::Null).await["config"]["link_positions"]["exclude"]
            .as_array()
            .map_or(0, Vec::len),
        0,
        "die Vorschau übernimmt nichts"
    );
    assert_eq!(counter(&app).await, None);

    open(&app, &without_paths).await;
    assert_eq!(preview(&app, one(footer_rule())).await, Value::Null);
}

// spec: INTEG-085
// spec: CRAWL-109
// acceptance: independent
// Kriterium 10 und Klarstellung: leerer oder doppelter Name, unbekannte Position, leerer Teilstring, Regel ohne Bedingung und kaputtes
// Muster werden mit Feldpfad gemeldet; gespeichert wird nichts, und es startet kein Crawl.
#[tokio::test]
async fn invalid_rules_are_named_and_nothing_starts() {
    let ok = || rule_json("Gut", &["Footer"], &[], "", "internal");
    let cases = [
        (
            "leerer Name",
            json!([rule_json("", &["Footer"], &[], "", "internal")]),
            0,
            "name",
        ),
        ("doppelter Name", json!([ok(), ok()]), 1, "name"),
        (
            "unbekannte Position",
            json!([ok(), rule_json("B", &["Kopfzeile"], &[], "", "internal")]),
            1,
            "positions",
        ),
        (
            "leerer Teilstring",
            json!([rule_json("C", &[], &["nav", ""], "", "internal")]),
            0,
            "path_contains",
        ),
        (
            "ohne Bedingung",
            json!([rule_json("D", &[], &[], "", "internal")]),
            0,
            "",
        ),
        (
            "kaputtes Muster",
            json!([rule_json("E", &["Footer"], &[], "(unzu", "internal")]),
            0,
            "allow_url",
        ),
    ];
    let home = tempfile::tempdir().unwrap();
    let site = TestSite::start(SHOP).await.unwrap();
    let app = app(home.path());
    let good = call(&app, "config.get", Value::Null).await;
    for (what, rules, index, field) in cases {
        let mut dto = good.clone();
        dto["config"]["link_positions"]["exclude"] = rules;
        let issues = call(&app, "config.validate", dto.clone()).await;
        let errors: Vec<&Value> = issues
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["warning"] == false)
            .collect();
        let path = format!("link_positions.exclude[{index}]");
        assert_eq!(errors.len(), 1, "{what}: {errors:?}");
        let got = errors[0]["path"].as_str().unwrap();
        assert!(
            got.starts_with(&path) && got.contains(field),
            "{what}: {got}"
        );
        assert_ne!(errors[0]["args"]["reason"], "", "{what}");

        let refused = app
            .dispatch(ctx(), "config.set", dto.clone())
            .await
            .expect_err(what);
        assert!(
            format!("{refused:?}").contains(&path),
            "{what}: {refused:?}"
        );
        let now = call(&app, "config.get", Value::Null).await;
        assert_eq!(now["config"], good["config"], "{what}: nichts übernommen");

        // Standardprofil mit derselben Regel: Der Start wird abgelehnt.
        let cfg: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
        let profile = home.path().join("kaputt.osconfig");
        if let Ok(text) = cfg.to_osconfig_string() {
            std::fs::write(&profile, text).unwrap();
            let mut start = serde_json::to_value(request(site.url("/").to_string())).unwrap();
            start["profile"] = json!(profile);
            let started = app.dispatch(ctx(), "crawl.start", start).await;
            assert!(started.is_err(), "{what}: {started:?}");
        }
    }
    assert!(site.requests().is_empty(), "keine Anfrage");
}
