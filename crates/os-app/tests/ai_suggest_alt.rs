//! M4-V02: Alt-Text-, H1-Vorschläge und Umsetzungskontrolle über die Commands der App (08 AI-070, AI-073, AI-074, AI-078,
//! AI-012, AI-018, AI-026) gegen den ai-mock und die Fixture-Site `tests/fixtures/ai/alt/`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::collections::BTreeMap;

use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps, FixtureCrawl};
use os_model::CrawlConfig;
use os_store::ai::suggestions::{self as store, ElementRecord};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

struct Home {
    dir: tempfile::TempDir,
    mock: Mock,
    app: App,
    path: std::path::PathBuf,
    fx: FixtureCrawl,
}

async fn home(edit: impl FnOnce(&mut CrawlConfig)) -> Home {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir.path().join("home"), &mock, true, 1);
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    edit(&mut cfg);
    let fx = crawl_fixture_with("ai/alt", "http://ai.test/", cfg, test_deps()).await;
    fx.file.checkpoint_and_truncate().unwrap();
    let path = dir.path().join("crawl.ospider");
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
    fx.site.reset_request_log();
    open_in(&app, &path);
    Home {
        dir,
        mock,
        app,
        path,
        fx,
    }
}

impl Home {
    async fn call(&self, name: &str, args: Value) -> Value {
        call(&self.app, name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    /// Planung und Einwilligung wie im Dialog „Vorschläge erzeugen“; liefert (Planung, Datenfluss).
    async fn plan(&self, args: &Value) -> (Value, Value) {
        let plan = self.call("ai.suggestPlan", args.clone()).await;
        let view = self.call("ai.consentStatus", Value::Null).await;
        let keys: Vec<Value> = view["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        self.call("ai.consentGrant", json!({ "grant": keys })).await;
        (plan, view)
    }
    async fn run(&self, args: &Value) -> Value {
        self.plan(args).await;
        let mut args = args.clone();
        args["confirmed"] = json!(true);
        let op = self.call("ai.suggestRun", args).await;
        let status = wait_op(&self.app, &op).await;
        status
            .result
            .clone()
            .unwrap_or_else(|| panic!("{status:?}"))
    }
    fn file(&self) -> CrawlFile {
        CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap()
    }
    fn id(&self, url: &str) -> i64 {
        store::url_id_of(self.file().conn(), url).unwrap().unwrap()
    }
    fn image(&self, name: &str) -> i64 {
        self.id(&format!("http://ai.test/images/{name}"))
    }
    fn records(&self) -> BTreeMap<i64, ElementRecord> {
        store::load_all(self.file().conn(), "alt")
            .unwrap()
            .into_iter()
            .map(|r| (r.url_id, r))
            .collect()
    }
    fn paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = self
            .fx
            .site
            .requests()
            .into_iter()
            .map(|r| r.path_and_query)
            .collect();
        paths.sort();
        paths
    }
}

fn alt(scope: &str) -> Value {
    json!({ "tasks": ["suggest-alt"], "elements": ["alt"], "scope": { "kind": scope } })
}

// spec: AI-073
// spec: AI-070
// spec: AI-012
// spec: AI-018
// spec: AI-026
// Der ganze Weg: Standard-Geltungsbereich = Bilder mit fehlendem bzw. leerem Alt-Text (ohne SVG, fremde und passende),
// Datenfluss und Voranschlag zählen 3 Bilder ohne Abruf, danach je Bild ein Abruf und ein KI-Request.
#[tokio::test]
async fn alt_text_suggestions_run_from_plan_to_export() {
    let h = home(|_| {}).await;
    let args = alt("default");
    let (plan, view) = h.plan(&args).await;
    let element = &plan["elements"][0];
    assert_eq!(
        (&element["entries"], &element["excluded"]),
        (&json!(3), &json!(1))
    );
    let row = view["requests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["row"]["key"]["task"] == "suggest-alt")
        .unwrap();
    assert_eq!(
        row["row"]["key"]["fields"],
        json!(["url", "title", "html_lang", "image", "alt", "image_context"])
    );
    assert_eq!(
        view["images"],
        json!({ "count": 3, "hosts": 1, "external": 0 })
    );
    let estimate = h
        .call("ai.costEstimate", json!({ "tasks": ["suggest-alt"] }))
        .await;
    assert_eq!(estimate["sections"][0]["rows"][0]["items"], 3);
    assert_eq!(estimate["images"]["count"], 3);
    assert!(h.paths().is_empty(), "Voranschlag lädt nichts");

    let result = h.run(&args).await;
    assert_eq!(result["end"], "Completed", "{result}");
    assert_eq!(result["requests"], 3);
    assert_eq!(
        h.paths(),
        [
            "/images/linie.png",
            "/images/rucksack.png",
            "/images/zelt.png",
            "/robots.txt"
        ]
    );
    let records = h.records();
    let tent = &records[&h.image("zelt.png")];
    assert_eq!(tent.status, "Valid");
    let subject = tent.subject.as_ref().unwrap();
    assert_eq!((subject.pages, subject.more), (2, 1));
    assert_eq!(subject.page, "http://ai.test/");
    let bag = &records[&h.image("rucksack.png")];
    assert_eq!(bag.candidates[0].violations, ["prefix:foto von"]);
    assert_eq!(
        bag.selected_candidate().unwrap().value,
        "Roter Rucksack mit dunklen Trageriemen"
    );
    let line = h.image("linie.png");
    assert_eq!(records[&line].decorative, Some(true));
    let svg = h.image("karte.svg");
    assert_eq!(records[&svg].status, "Skipped (unsupported format)");
    assert_eq!(records.len(), 4);
    let notice = &result["notices"][0];
    assert!(notice["de"]
        .as_str()
        .unwrap()
        .starts_with("Bilder: 3 geladen ("));

    // Prüfen: Massenaktion ohne das dekorative Bild, dieses einzeln; bearbeiteter Text wird live geprüft.
    let ids: Vec<i64> = records.keys().copied().collect();
    let bulk = h
        .call(
            "ai.suggestReview",
            json!({ "urlIds": ids, "element": "alt", "action": "acceptFirst" }),
        )
        .await;
    assert_eq!(
        (&bulk["accepted"], &bulk["skipped"], &bulk["decorative"]),
        (&json!(2), &json!(2), &json!(1))
    );
    h.call(
        "ai.suggestReview",
        json!({ "urlIds": [line], "element": "alt", "action": "accept" }),
    )
    .await;
    let detail = h.call("ai.suggestDetail", json!({ "urlId": line })).await;
    let shown = &detail["elements"][0];
    assert_eq!(detail["elements"].as_array().unwrap().len(), 1);
    assert_eq!(
        (
            &shown["element"],
            &shown["review"],
            &shown["accepted"]["value"]
        ),
        (&json!("alt"), &json!("Accepted"), &json!(""))
    );
    let check = |value: &'static str| {
        h.call(
            "ai.suggestCheck",
            json!({ "urlId": h.image("zelt.png"), "element": "alt", "value": value }),
        )
    };
    assert_eq!(
        check("Bild von einem Zelt").await["violations"],
        json!(["prefix:bild von"])
    );
    assert_eq!(check("zelt.png").await["violations"], json!(["filename"]));

    // Übernommene Bilder nimmt der nächste Lauf nicht wieder auf.
    let (plan, _) = h.plan(&args).await;
    assert_eq!(plan["elements"][0]["entries"], 0);

    let exported = os_export::catalog::bulk_ai_suggestions::ACCEPTED;
    let out = h.dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    os_export::pipeline::export_bulk(
        &h.file(),
        &h.file().config().unwrap(),
        exported,
        &out,
        os_export::Format::Csv,
    )
    .unwrap();
    let csv = std::fs::read_to_string(out.join("ai_suggestions_accepted_suggestions.csv")).unwrap();
    let line = csv
        .lines()
        .find(|l| l.contains("linie.png"))
        .unwrap_or_else(|| panic!("{csv}"));
    assert!(
        line.contains("\"alt\"") || line.contains(",alt,"),
        "Element: {line}"
    );
}

// spec: AI-070
// Nachtrag 22.12.2026: Title und Alt-Text im selben Lauf; „alle“ meint für Alt-Texte alle Bilder nach AI-026.
// spec: AI-073
// Nur ein Modell ohne Bildfähigkeit → `Skipped (no capable model)`, 0 Abrufe; die Title-Vorschläge entstehen.
#[tokio::test]
async fn titles_and_alt_texts_share_a_run_but_not_their_fate() {
    let h = home(|cfg| {
        cfg.ai.tasks.insert(
            "suggest-alt".into(),
            os_model::config::TaskModelConfig {
                model: Some(os_model::config::ModelChoice {
                    provider: "anthropic".into(),
                    model: "claude-haiku-5-5".into(),
                    endpoint: "messages".into(),
                }),
                ..Default::default()
            },
        );
    })
    .await;
    let args = json!({
        "tasks": ["suggest-title", "suggest-alt"],
        "elements": ["title", "alt"],
        "scope": { "kind": "all" }
    });
    let (plan, _) = h.plan(&args).await;
    let entries: Vec<&Value> = plan["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["entries"])
        .collect();
    assert_eq!(entries, [&json!(3), &json!(4)]);
    let result = h.run(&args).await;
    assert!(h.paths().is_empty(), "{:?}", h.paths());
    assert_eq!(result["elements"][0]["entries"], 3);
    let tent = &h.records()[&h.image("zelt.png")];
    assert!(
        tent.status.starts_with("Error: Missing API key") || tent.status.starts_with("Skipped")
    );
    assert_eq!(tent.subject.as_ref().unwrap().pages, 2);
    let titles = store::load_all(h.file().conn(), "title").unwrap();
    assert!(titles.iter().all(|r| !r.candidates.is_empty()));
}

// spec: AI-026
// „Bild anzeigen“: Prüfansicht ohne Abruf, der Klick lädt genau dieses Bild (und robots.txt); ein fremdes Bild bleibt ohne
// Option ungeladen; ein nicht darstellbares Format nennt den Grund.
#[tokio::test]
async fn the_preview_loads_exactly_one_image_on_request() {
    let h = home(|_| {}).await;
    let tent = h.image("zelt.png");
    h.call("ai.suggestDetail", json!({ "urlId": tent })).await;
    assert!(h.paths().is_empty());
    let shown = h.call("ai.suggestImage", json!({ "urlId": tent })).await;
    assert!(shown["dataUrl"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    assert_eq!(
        (&shown["width"], &shown["height"]),
        (&json!(480), &json!(300))
    );
    assert_eq!(h.paths(), ["/images/zelt.png", "/robots.txt"]);

    h.fx.site.reset_request_log();
    let foreign = h.id("http://bilder-extern.test/fremd.png");
    let refused = h.call("ai.suggestImage", json!({ "urlId": foreign })).await;
    assert_eq!(refused["detail"], "external");
    assert!(h.paths().is_empty());
    let svg = h.image("karte.svg");
    let refused = h.call("ai.suggestImage", json!({ "urlId": svg })).await;
    assert_eq!(refused["status"], "Skipped (unsupported format)");
    assert_eq!(h.mock.log().len(), 0, "kein KI-Request");
}

// spec: AI-073
// spec: UI-004
// Tab „Images“: Filter `AI Alt Text Suggestions` und Spalten an der Bild-URL; Schalter aus → weder Filter noch Spalten.
#[tokio::test]
async fn images_tab_lists_the_suggestions() {
    let h = home(|_| {}).await;
    // Die Tab-Liste der App nennt den Filter, sobald die Crawl-Datei Vorschläge hat.
    let offered = |tabs: Value| {
        let images = tabs
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == "Images")
            .unwrap()
            .clone();
        images["filters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "AI Alt Text Suggestions")
    };
    let visible = |columns: Value| -> Vec<String> {
        columns
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["defaultVisible"] == true)
            .map(|c| c["key"].as_str().unwrap().to_string())
            .collect()
    };
    let images = json!({ "tab": "Images" });
    let before = visible(h.call("catalog.columns", images.clone()).await);
    assert!(!before.iter().any(|k| k.contains("Suggest")), "{before:?}");
    assert!(!offered(h.call("catalog.tabs", Value::Null).await));
    h.run(&alt("default")).await;
    assert!(offered(h.call("catalog.tabs", Value::Null).await));
    // Mit Vorschlägen sind ihre Spalten sichtbar, beginnend mit dem aktuellen Alt-Text.
    let after = visible(h.call("catalog.columns", images).await);
    let at = after.iter().position(|k| k == "Alt Text").unwrap();
    assert_eq!(after[..at], before[..at]);
    // Reihenfolge nach AI-073: Vorschläge, dann dekorativ und Seiten, danach Status und Prüfung.
    let block: Vec<&str> = after[at + 1..]
        .iter()
        .map(String::as_str)
        .filter(|k| !k.ends_with(" Length"))
        .take(6)
        .collect();
    assert_eq!(
        block,
        [
            "Alt Text Suggestion 1",
            "Alt Text Suggestion 2",
            "Alt Text Suggestion 3",
            "Decorative Suggested",
            "Pages",
            "Alt Text Suggestion Status"
        ]
    );
    let cfg = h.file().config().unwrap();
    let tabs = os_analyze::tabs::configured_for_switch(&cfg, Some(&h.file()), true);
    for (tab, filter) in [
        ("Images", "AI Alt Text Suggestions"),
        ("AI Suggestions", "Alt Text"),
    ] {
        let def = tabs.iter().find(|t| t.id == tab).unwrap();
        let rows = |sql: &str| -> Vec<Option<String>> {
            let f = def.filters.iter().find(|f| f.id == filter).unwrap();
            let file = h.file();
            let mut stmt = file
                .conn()
                .prepare(&format!(
                    "SELECT CAST({sql} AS TEXT) FROM urls u WHERE {} ORDER BY u.address",
                    f.predicate
                ))
                .unwrap();
            let rows = stmt
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>();
            rows.unwrap()
        };
        let column = |key: &str| {
            let c = def.columns.iter().find(|c| c.key == key);
            match c.unwrap_or_else(|| panic!("{tab}: {key}")).sql {
                os_analyze::defs::ColumnSql::Expr(sql) => rows(sql),
                _ => panic!("{key}"),
            }
        };
        let text = |list: &[&str]| -> Vec<Option<String>> {
            list.iter()
                .map(|s| (*s != "-").then(|| s.to_string()))
                .collect()
        };
        // karte.svg, linie.png, rucksack.png, zelt.png
        assert_eq!(column("Alt Text"), text(&["-", "", "-", "(+1)"]), "{tab}");
        assert_eq!(column("Pages"), text(&["1", "1", "1", "2"]), "{tab}");
        assert_eq!(column("Decorative Suggested"), text(&["-", "1", "0", "0"]));
        assert_eq!(
            column("Alt Text Suggestion 1"),
            text(&[
                "-",
                "",
                "Roter Rucksack mit dunklen Trageriemen",
                "Grünes Zelt am Seeufer vor zwei Bergen"
            ])
        );
        assert_eq!(
            column("Alt Text Suggestion Status")[0].as_deref(),
            Some("Skipped (unsupported format)")
        );
    }
    let off = os_analyze::tabs::configured_for_switch(&cfg, Some(&h.file()), false);
    let images = off.iter().find(|t| t.id == "Images").unwrap();
    assert!(!images
        .filters
        .iter()
        .any(|f| f.id == "AI Alt Text Suggestions"));
    assert!(!images.columns.iter().any(|c| c.key.contains("Suggest")));
}

// spec: AI-074
// H1: Standard-Geltungsbereich = `Missing`, `Duplicate`, `Over 70 Characters`, `Multiple`; mit „H1 darf Title gleichen“ aus
// ist ein Kandidat wie der Title ein Verstoß.
#[tokio::test]
async fn h1_suggestions_cover_the_problem_filters() {
    let h = home(|cfg| cfg.ai.suggestions.h1_may_equal_title = os_model::config::DefaultOn(false))
        .await;
    let args = json!({
        "tasks": ["suggest-h1"], "elements": ["h1"], "scope": { "kind": "default" }
    });
    let (plan, _) = h.plan(&args).await;
    assert_eq!(
        plan["elements"][0]["urlIds"],
        json!([h.id("http://ai.test/b/")])
    );
    h.run(&args).await;
    let r = store::load(h.file().conn(), h.id("http://ai.test/b/"), "h1")
        .unwrap()
        .unwrap();
    assert_eq!(r.candidates[0].violations, ["same_as_title"]);
    assert_eq!(
        r.selected_candidate().unwrap().value,
        "Zelten am See: Plätze, Regeln und Tipps"
    );
    let detail = h
        .call(
            "ai.suggestDetail",
            json!({ "urlId": h.id("http://ai.test/b/") }),
        )
        .await;
    let ids: Vec<&Value> = detail["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["element"])
        .collect();
    assert_eq!(ids, ["title", "meta_description", "h1"]);
}

// spec: AI-078
// Umsetzungskontrolle: übernommene Werte des früheren Crawls gegen den geöffneten; der frühere bleibt unverändert.
#[tokio::test]
async fn accepted_values_are_checked_against_a_later_crawl() {
    let h = home(|_| {}).await;
    h.run(&alt("default")).await;
    let (tent, bag, line) = (
        h.image("zelt.png"),
        h.image("rucksack.png"),
        h.image("linie.png"),
    );
    for id in [tent, bag, line] {
        h.call(
            "ai.suggestReview",
            json!({ "urlIds": [id], "element": "alt", "action": "accept" }),
        )
        .await;
    }
    // Der „neue“ Crawl: Zelt umgesetzt, Rucksack unverändert, Linie nicht mehr eingebunden.
    let now = h.dir.path().join("now.ospider");
    CrawlFile::open(&h.path, OpenMode::ReadWrite)
        .unwrap()
        .checkpoint_and_truncate()
        .unwrap();
    std::fs::copy(&h.path, &now).unwrap();
    let f = CrawlFile::open(&now, OpenMode::ReadWrite).unwrap();
    f.conn()
        .execute(
            "UPDATE image_instances SET alt_present = 1, alt = 'Grünes Zelt am  Seeufer vor zwei Bergen' \
             WHERE image_id = ?1 AND COALESCE(alt, '') = ''",
            [tent],
        )
        .unwrap();
    f.conn()
        .execute("DELETE FROM image_instances WHERE image_id = ?1", [line])
        .unwrap();
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    open_in(&h.app, &now);
    let before = std::fs::read(&h.path).unwrap();
    let result = h
        .call(
            "ai.suggestImplementation",
            json!({ "previous": h.path.to_string_lossy() }),
        )
        .await;
    let rows: BTreeMap<String, String> = result["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let name = r["address"].as_str().unwrap().rsplit('/').next().unwrap();
            (name.to_string(), r["status"].as_str().unwrap().to_string())
        })
        .collect();
    assert_eq!(rows["zelt.png"], "Implemented");
    assert_eq!(rows["rucksack.png"], "Not Implemented");
    // Nicht mehr eingebunden: Der Alt-Text zählt als leerer Wert, übernommen war „leer lassen“.
    assert_eq!(rows["linie.png"], "Implemented");
    assert_eq!(std::fs::read(&h.path).unwrap(), before);
}

// spec: AI-078
// Ein Bild mit zwei verschiedenen betroffenen Alt-Texten (fehlt auf /, leer auf /a/): umgesetzt erst, wenn beide geändert sind.
#[tokio::test]
async fn a_partly_changed_image_is_not_implemented() {
    let h = home(|_| {}).await;
    h.run(&alt("default")).await;
    let tent = h.image("zelt.png");
    h.call(
        "ai.suggestReview",
        json!({ "urlIds": [tent], "element": "alt", "action": "accept" }),
    )
    .await;
    let new = "Grünes Zelt am Seeufer vor zwei Bergen";
    for (left, status) in [
        (None, "Implemented"),
        (Some(Some("")), "Not Implemented"),
        (Some(Some("Etwas anderes")), "Changed Differently"),
    ] {
        let now = h.dir.path().join(format!("{status}.ospider"));
        CrawlFile::open(&h.path, OpenMode::ReadWrite)
            .unwrap()
            .checkpoint_and_truncate()
            .unwrap();
        std::fs::copy(&h.path, &now).unwrap();
        let f = CrawlFile::open(&now, OpenMode::ReadWrite).unwrap();
        f.conn()
            .execute(
                "UPDATE image_instances SET alt_present = 1, alt = ?2 \
                 WHERE image_id = ?1 AND COALESCE(alt, '') = ''",
                (tent, new),
            )
            .unwrap();
        if let Some(text) = left {
            f.conn()
                .execute(
                    "UPDATE image_instances SET alt = ?2 WHERE image_id = ?1 AND page_id = ?3",
                    (tent, text, h.id("http://ai.test/a/")),
                )
                .unwrap();
        }
        f.checkpoint_and_truncate().unwrap();
        drop(f);
        open_in(&h.app, &now);
        let result = h
            .call(
                "ai.suggestImplementation",
                json!({ "previous": h.path.to_string_lossy() }),
            )
            .await;
        assert_eq!(result["rows"][0]["status"], status, "{left:?}");
    }
}

// spec: AI-078
// Klarstellung 23.12.2026: vorhandene URL ohne Status 200 bzw. fehlende URL; ein fehlendes Element zählt als leerer Wert.
#[tokio::test]
async fn unavailable_urls_and_missing_elements_have_their_own_status() {
    let h = home(|_| {}).await;
    let args =
        json!({ "tasks": ["suggest-title"], "elements": ["title"], "scope": { "kind": "all" } });
    h.run(&args).await;
    let page = h.id("http://ai.test/a/");
    let review = h
        .call(
            "ai.suggestReview",
            json!({ "urlIds": [page], "element": "title", "action": "accept" }),
        )
        .await;
    assert_eq!(review["errors"], json!([]));
    for (sql, status) in [
        ("UPDATE urls SET status_code = 404 WHERE id = ?1", "URL not available (404)"),
        ("UPDATE urls SET title_1 = NULL WHERE id = ?1", "Changed Differently"),
        ("UPDATE urls SET url = 'http://ai.test/neu/', address = 'http://ai.test/neu/' WHERE id = ?1", "URL not found"),
    ] {
        CrawlFile::open(&h.path, OpenMode::ReadWrite)
            .unwrap()
            .checkpoint_and_truncate()
            .unwrap();
        let now = h.dir.path().join(format!("{}.ospider", status.len()));
        std::fs::copy(&h.path, &now).unwrap();
        let f = CrawlFile::open(&now, OpenMode::ReadWrite).unwrap();
        f.conn().execute(sql, [page]).unwrap();
        f.checkpoint_and_truncate().unwrap();
        drop(f);
        open_in(&h.app, &now);
        let result = h
            .call(
                "ai.suggestImplementation",
                json!({ "previous": h.path.to_string_lossy() }),
            )
            .await;
        assert_eq!(result["rows"][0]["status"], status);
    }
}
