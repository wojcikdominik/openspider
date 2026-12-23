//! M4-BILD: Antworten der Bildfrage AI-056 im Tab „Images“ (08 AI-039, AI-056). Fixture: Crawl von
//! `tests/fixtures/ai/images/`, Antworten direkt in `ai_answers`.
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::CrawlConfig;
use os_store::ai::answers::{self, AnswerRow};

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
