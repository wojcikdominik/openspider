//! Bulk-Export „AI Decisions: All Answers“ und Tab-Export nach einem Sprachwechsel (08 AI-057, Nachtrag 27.12.2026).
use os_analyze::views::ViewQuery;
use os_export::catalog::bulk_ai_decisions::long_rows;
use os_export::{export_tab, Format};
use os_model::{CrawlConfig, IdSource, SeededIds, Timestamp};
use os_store::CrawlFile;

const ID: &str = "language-matches-html-lang";

// spec: AI-057
// spec: AI-039
// Beide Exporte zeigen nur die Antwort zur aktuell deklarierten Sprache, in beide Richtungen; ohne Antwort bleibt die Zeile
// im Langformat weg und die Zelle im Tab-Export leer.
#[test]
fn exports_show_only_the_answer_for_the_current_language() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec![ID.into()];
    let at = Timestamp::UNIX_EPOCH;
    let init = os_store::CrawlInit {
        config: cfg.clone(),
        crawl_id: SeededIds::new(7).new_crawl_id(at),
        mode: os_model::CrawlMode::Spider,
        start_url: Some("https://p.test/".into()),
        list_source: None,
        project: "p".into(),
        name: "p".into(),
        created_at: at,
    };
    let path = dir.path().join("p.ospider");
    let file = CrawlFile::create(&path, &init, os_store::StorageProfile::Balanced).unwrap();
    let c = file.conn();
    c.execute_batch(
        "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code) \
         VALUES(1,'https://p.test/','https://p.test/','https://p.test',1,1,'Done','Seed',0,16,'HTML',200);",
    )
    .unwrap();
    c.execute(
        "INSERT INTO ai_questions(id, version, definition_json) VALUES(?1, '1.0.0', '{}')",
        [ID],
    )
    .unwrap();
    for (code, p) in [("de", 0.97), ("en", 0.02)] {
        c.execute(
            "INSERT INTO ai_answers(url_id, question_id, question_version, params_hash, params_json, answer_json, source, status) \
             VALUES(1, ?1, '1.0.0', 'hash-' || ?2, json_object('code', ?2), \
                    json_object('type', 'predicate', 'probability', ?3), 'decisions-api', 'Success')",
            (ID, code, p),
        )
        .unwrap();
    }
    for (code, want) in [
        ("de", Some(0.97)),
        ("en-GB", Some(0.02)),
        ("de-AT", Some(0.97)),
        ("fr", None),
    ] {
        c.execute(
            "INSERT OR REPLACE INTO page_ai_inputs(url_id, body, html_lang) VALUES(1, x'00', ?1)",
            [code],
        )
        .unwrap();
        let long = long_rows(&file, &cfg, false).unwrap();
        let got: Vec<_> = long.iter().map(|r| r.probability).collect();
        assert_eq!(
            got,
            want.map(Some).into_iter().collect::<Vec<_>>(),
            "{code}"
        );

        let q = ViewQuery::new("AI Decisions", "All");
        let out = export_tab(&file, &cfg, &q, dir.path(), Format::Csv).unwrap();
        let text = std::fs::read_to_string(&out.path).unwrap();
        let mut reader = csv::Reader::from_reader(text.trim_start_matches('\u{feff}').as_bytes());
        let header = reader.headers().unwrap().clone();
        let at = header
            .iter()
            .position(|h| h == "AI Language Matches html lang Status")
            .unwrap();
        let rows: Vec<_> = reader.records().map(Result::unwrap).collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(&rows[0][at], if want.is_some() { "Success" } else { "" });
    }
}
