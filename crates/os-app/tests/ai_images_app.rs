//! M4-BILD: Bildfrage AI-056 über die Commands der App (08 AI-012, AI-018, AI-026, AI-056) gegen den ai-mock und die
//! Fixture-Site `tests/fixtures/ai/site/` (6 Bilder).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps, FixtureCrawl};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const ALT: &str = "alt-text-describes-image";

struct Home {
    _dir: tempfile::TempDir,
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
    cfg.ai.active_questions = vec![ALT.into()];
    edit(&mut cfg);
    let fx = crawl_fixture_with("ai/site", "http://ai.test/", cfg, test_deps()).await;
    fx.file.checkpoint_and_truncate().unwrap();
    let path = dir.path().join("crawl.ospider");
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
    fx.site.reset_request_log();
    open_in(&app, &path);
    Home {
        _dir: dir,
        mock,
        app,
        path,
        fx,
    }
}

impl Home {
    async fn grant_shown(&self) -> Value {
        let view = call(&self.app, "ai.consentStatus", Value::Null)
            .await
            .unwrap();
        let keys: Vec<Value> = view["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        call(&self.app, "ai.consentGrant", json!({ "grant": keys }))
            .await
            .unwrap();
        view
    }
    async fn run(&self, confirmed: bool) -> Value {
        let op = call(
            &self.app,
            "ai.decisionsRun",
            json!({"tasks": [], "confirmed": confirmed}),
        )
        .await
        .unwrap();
        let status = wait_op(&self.app, &op).await;
        status
            .result
            .clone()
            .unwrap_or_else(|| panic!("{status:?}"))
    }
    fn counts(&self) -> std::collections::BTreeMap<String, u64> {
        let f = CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap();
        os_store::ai::answers::status_counts(f.conn(), ALT, "1.0.0").unwrap()
    }
    fn urls(&self) -> Vec<(i64, String, Option<i64>, String)> {
        let f = CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap();
        let mut stmt = f
            .conn()
            .prepare("SELECT id, url, status_code, state FROM urls ORDER BY id")
            .unwrap();
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap();
        rows.map(Result::unwrap).collect()
    }
}

// spec: AI-056
// spec: AI-026
// spec: AI-012
// spec: AI-018
// Der ganze Weg: Datenfluss nennt Bilder und Hosts; Voranschlag zählt 3 Bilder ohne Abruf; ohne Bestätigung kein Abruf;
// danach je benötigtem Bild ein Abruf und einmal robots.txt, keine Seite; die übrigen Crawl-Daten bleiben gleich.
#[tokio::test]
async fn alt_text_question_runs_from_consent_to_answers() {
    let h = home(|_| {}).await;
    let view = h.grant_shown().await;
    let key = &view["requests"][0]["row"]["key"];
    assert_eq!(key["task"], "decision-vision");
    assert_eq!(key["fields"], json!(["image", "alt", "image_context"]));
    // Ohne SVG, dekoratives Bild und Bild ohne Alt-Attribut, wie im Voranschlag.
    assert_eq!(
        view["images"],
        json!({ "count": 3, "hosts": 1, "external": 0 })
    );

    let estimate = call(&h.app, "ai.costEstimate", Value::Null).await.unwrap();
    let row = &estimate["sections"][0]["rows"][0];
    assert_eq!(
        (&row["task"], &row["items"]),
        (&json!("decision-vision"), &json!(3))
    );
    assert_eq!(estimate["images"]["count"], 3);
    assert_eq!(estimate["images"]["hosts"], 1);
    assert_eq!(estimate["images"]["roughTokens"], json!(true));
    assert!(estimate["images"]["bytes"].as_u64().unwrap() > 0);
    assert_eq!(estimate["confirmationRequired"], json!(true));

    let waiting = h.run(false).await;
    assert_eq!(waiting["end"], "NeedsConfirmation");
    assert_eq!(
        h.fx.site.total_requests(),
        0,
        "kein Abruf vor der Bestätigung"
    );

    let before = h.urls();
    let result = h.run(true).await;
    assert_eq!(result["end"], "Completed", "{result}");
    let c = h.counts();
    assert_eq!(c.get("Success"), Some(&3), "{c:?}");
    assert_eq!(c.get("Skipped (empty input)"), Some(&2));
    assert_eq!(c.get("Skipped (unsupported format)"), Some(&1));
    let mut paths: Vec<String> =
        h.fx.site
            .requests()
            .into_iter()
            .map(|r| r.path_and_query)
            .collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "/images/boots.webp",
            "/images/pack.png",
            "/images/trail.jpg",
            "/robots.txt"
        ]
    );
    assert_eq!(h.mock.decisions(), 3);
    assert_eq!(h.urls(), before);
    assert_eq!(result["images"]["loaded"], 3);
    let notice = &result["notices"][0];
    assert!(notice["de"]
        .as_str()
        .unwrap()
        .starts_with("Bilder: 3 geladen ("));
    assert!(notice["en"]
        .as_str()
        .unwrap()
        .starts_with("Images: 3 loaded ("));
}

// spec: AI-018
// spec: AI-026
// Externe Bilder nachträglich eingeschaltet → erneute Anfrage mit genau dem neuen Feld, vorher kein Abruf.
#[tokio::test]
async fn switching_on_external_images_asks_again() {
    let h = home(|cfg| cfg.ai.images.include_external = false).await;
    h.grant_shown().await;
    let mut cfg = CrawlFile::open(&h.path, OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    cfg.ai.images.include_external = true;
    let view = os_app::commands::ai_consent::profile_question_fields(&cfg);
    assert_eq!(
        view[0].fields.ids(),
        ["image", "alt", "image_context", "external_image"]
    );
    call(
        &h.app,
        "config.set",
        json!({
            "schemaVersion": cfg.schema_version,
            "generator": cfg.generator,
            "config": serde_json::to_value(&cfg).unwrap(),
        }),
    )
    .await
    .unwrap();
    let view = call(&h.app, "ai.consentStatus", Value::Null).await.unwrap();
    assert_eq!(
        view["requests"][0]["addedFields"],
        json!(["external_image"])
    );
    // Der Dialog unterscheidet externe Bilder im Crawl von möglichen Weiterleitungen eigener Bilder.
    assert!(view["images"]["external"].is_u64(), "{view}");
    assert_eq!(h.fx.site.total_requests(), 0);
}

// spec: AI-039 [M4]
// spec: AI-056
// spec: UI-004 [M4]
// Tab „Images“: Spalten und Filter der aktiven Bildfrage an der Bild-URL, mit dem schlechtesten Paar vorn; „Internal“
// und „AI Decisions“ ohne Spalten der Bildfrage; Schalter aus → weder Spalte noch Filter.
#[tokio::test]
async fn images_tab_shows_answers_and_the_filter_only_with_the_switch_on() {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![ALT.into()];
    let tabs = |on| os_analyze::tabs::configured_for_switch(&cfg, None, on);
    let find =
        |tabs: &[os_analyze::defs::TabDef], id: &str| -> (Vec<&'static str>, Vec<&'static str>) {
            let t = tabs.iter().find(|t| t.id == id).unwrap();
            (
                t.columns.iter().map(|c| c.key).collect(),
                t.filters.iter().map(|f| f.id).collect(),
            )
        };
    let on = tabs(true);
    let (columns, filters) = find(&on, "Images");
    for c in [
        "AI Alt Text Matches Image Alt Text",
        "AI Alt Text Matches Image",
        "AI Alt Text Matches Image Probability",
        "AI Alt Text Matches Image Status",
        "AI Alt Text Matches Image Status Detail",
    ] {
        assert!(columns.contains(&c), "{c}: {columns:?}");
    }
    assert!(filters.contains(&"Alt Text Not Describing Image (AI)"));
    for tab in ["Internal", "AI Decisions"] {
        let (columns, _) = find(&on, tab);
        assert!(
            !columns.iter().any(|c| c.contains("Alt Text Matches")),
            "{tab}"
        );
    }
    let (columns, filters) = find(&tabs(false), "Images");
    assert!(!columns.iter().any(|c| c.contains("Alt Text Matches")));
    assert!(!filters
        .iter()
        .any(|f| f.contains("(AI)") || f.contains("Alt Text Matches")));
    cfg.ai.active_questions.clear();
    let (_, filters) = find(
        &os_analyze::tabs::configured_for_switch(&cfg, None, true),
        "Images",
    );
    assert!(!filters.contains(&"Alt Text Not Describing Image (AI)"));
}
