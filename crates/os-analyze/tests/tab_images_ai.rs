//! M4-BILD: Antworten der Bildfrage AI-056 im Tab „Images“ (08 AI-039, AI-056). Fixture: Crawl von
//! `tests/fixtures/ai/images/`, Antworten direkt in `ai_answers`.
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::CrawlConfig;
use os_store::ai::answers::{self, AnswerRow};
use os_store::ai::prompt_results;

const ALT: &str = "alt-text-describes-image";

fn answer(url_id: i64, alt: &str, probability: Option<f64>, status: &str) -> AnswerRow {
    AnswerRow {
        answer_json: probability.map(|p| format!(r#"{{"type":"predicate","probability":{p}}}"#)),
        ..AnswerRow::status_only(
            url_id,
            ALT,
            "1.0.0",
            alt,
            &format!(r#"{{"alt":"{alt}"}}"#),
            status,
        )
    }
}

// spec: AI-039 [M4]
// spec: AI-056
// Bild mit einem passenden und einem unpassenden Alt-Text: im Filter, die Zeile zeigt das unpassende Paar; ein nur passendes
// Bild steht nicht im Filter; der Detailgrund steht in „Status Detail“.
#[tokio::test]
async fn the_filter_finds_images_with_one_bad_alt_text() {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![ALT.into()];
    let fx = crawl_fixture_with("ai/images", "http://img.ai.test/", cfg.clone(), test_deps()).await;
    let conn = fx.file.conn();
    let id = |path: &str| -> i64 {
        conn.query_row(
            "SELECT id FROM urls WHERE url = ?1",
            [format!("http://img.ai.test{path}")],
            |r| r.get(0),
        )
        .unwrap()
    };
    conn.execute(
        "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '1.0.0', '{}')",
        [ALT],
    )
    .unwrap();
    let (a, deco, noalt) = (id("/img/a.png"), id("/img/deco.png"), id("/img/noalt.png"));
    answers::upsert_all(
        conn,
        &[
            answer(a, "Alpha", Some(0.9), "Success"),
            answer(a, "alpha", Some(0.2), "Success"),
            answer(deco, "Schmuck", Some(0.8), "Success"),
        ],
    )
    .unwrap();
    answers::upsert_with_details(
        conn,
        &[answer(noalt, "x", None, "Skipped (image unavailable)")],
        Some("http_503"),
    )
    .unwrap();
    let tabs = os_analyze::tabs::configured_for_switch(&cfg, Some(&fx.file), true);
    let tab = tabs.iter().find(|t| t.id == "Images").unwrap();
    let predicate = tab
        .filters
        .iter()
        .find(|f| f.id == "Alt Text Not Describing Image (AI)")
        .unwrap()
        .predicate;
    let ids: Vec<i64> = conn
        .prepare(&format!("SELECT u.id FROM urls u WHERE {predicate}"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(ids, [a]);
    let text = |key: &str, id: i64| -> Option<String> {
        let c = tab.columns.iter().find(|c| c.key == key).unwrap();
        let os_analyze::defs::ColumnSql::Expr(sql) = c.sql else {
            panic!("{key}")
        };
        conn.query_row(
            &format!("SELECT CAST({sql} AS TEXT) FROM urls u WHERE u.id = {id}"),
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let name = "AI Alt Text Matches Image";
    assert_eq!(
        text(&format!("{name} Alt Text"), a).as_deref(),
        Some("alpha")
    );
    assert_eq!(text(name, a).as_deref(), Some("0"));
    assert_eq!(text(name, deco).as_deref(), Some("1"));
    assert_eq!(
        text(&format!("{name} Status Detail"), noalt).as_deref(),
        Some("http_503")
    );
}

// spec: INTEG-174
// spec: AI-026
// spec: AI-056
// spec: AI-073
// Externe Bilder kosten Geld, wenn ein Lauf sie einbezieht: Antworten und Alt-Texte stehen in „Images“ und „AI Suggestions“, die
// Ergebnisse eigener Prompts in „AI“ samt Filtern. Ohne Option (`Skipped (scope)`) bleibt „AI“ bei den eigenen Adressen.
#[tokio::test]
async fn results_of_external_images_are_shown_wherever_those_of_own_images_are() {
    const FOREIGN: &str = "http://cdn-extern.test/x.png";
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![ALT.into()];
    cfg.ai.prompts = vec![
        serde_json::json!({"id": "bild", "name": "Bild", "provider": "openai",
        "category": "chat", "model": "m", "prompt": "x", "input": {"type": "image"}}),
    ];
    let fx = crawl_fixture_with("ai/images", "http://img.ai.test/", cfg.clone(), test_deps()).await;
    let conn = fx.file.conn();
    let foreign: i64 = conn
        .query_row("SELECT id FROM urls WHERE url = ?1", [FOREIGN], |r| {
            r.get(0)
        })
        .unwrap();
    let shown = |tab: &str, filter: &str| {
        let mut q = os_analyze::views::ViewQuery::new(tab, filter);
        q.columns = os_analyze::views::ColumnSelection::Named(vec!["Address".into()]);
        let page = os_analyze::views::query_view(&fx.file, &cfg, &q).unwrap();
        page.rows
            .iter()
            .flatten()
            .any(|v| *v == os_model::Value::Text(FOREIGN.into()))
    };
    let result = |status: &str| {
        let def = serde_json::from_value(cfg.ai.prompts[0].clone()).unwrap();
        let row = prompt_results::PromptResult {
            url_id: foreign,
            prompt_id: "bild".into(),
            prompt_version: prompt_results::version_of(&def),
            result: (status == "Success").then(|| serde_json::json!("Ein Zelt")),
            status: status.into(),
            model: None,
            request_id: None,
        };
        let all = prompt_results::PromptCommit {
            results: vec![row],
            ..Default::default()
        };
        prompt_results::commit(conn, &all).unwrap();
    };

    assert!(!shown("AI", "All"), "ohne Lauf");
    result("Skipped (scope)");
    assert!(!shown("AI", "All"), "Option aus");
    result("Error: 400 context length");
    assert!(shown("AI", "All") && shown("AI", "Errors"));
    result("Success");
    assert!(shown("AI", "All") && shown("AI", "Bild"));

    conn.execute(
        "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '1.0.0', '{}')",
        [ALT],
    )
    .unwrap();
    answers::upsert_all(conn, &[answer(foreign, "Fremd", Some(0.1), "Success")]).unwrap();
    assert!(shown("Images", "Alt Text Not Describing Image (AI)"));
    conn.execute(
        "INSERT INTO ai_suggestions(url_id, element, candidate, status) VALUES(?1, 'alt', 0, 'Valid')",
        [foreign],
    )
    .unwrap();
    assert!(shown("Images", "AI Alt Text Suggestions"));
    assert!(shown("AI Suggestions", "Alt Text"));
}
