//! Export des Tabs „AI“ (04 INTEG-174): mehrzeilige Antworten bleiben erhalten, Antworten werden im CSV nie zur Formel (06 OUT-016).
use os_analyze::views::ViewQuery;
use os_export::{export_tab, Format};
use os_model::{CrawlConfig, IdSource, SeededIds, Timestamp};
use os_store::ai::prompt_results::{commit, version_of, PromptCommit, PromptResult};
use os_store::CrawlFile;
use serde_json::json;

const ANSWERS: [&str; 3] = [
    "Zeile 1\nZeile 2, mit \"Zitat\"",
    "=HYPERLINK(\"http://evil\")",
    "<b>fett</b>",
];

fn file(dir: &std::path::Path) -> (CrawlConfig, CrawlFile) {
    let mut cfg = CrawlConfig::default();
    cfg.export.utf8_bom = false;
    cfg.ai.enabled = true;
    cfg.ai.prompts = vec![json!({"id": "s", "name": "Sprache", "provider": "openai",
        "category": "chat", "model": "m", "prompt": "x"})];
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
    let path = dir.join("p.ospider");
    let file = CrawlFile::create(&path, &init, os_store::StorageProfile::Balanced).unwrap();
    let version = version_of(&serde_json::from_value(cfg.ai.prompts[0].clone()).unwrap());
    let mut results = Vec::new();
    for (id, answer) in (1..).zip(ANSWERS) {
        file.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code) \
                 VALUES(?1,'https://p.test/' || ?1,'https://p.test/' || ?1,'https://p.test',1,1,'Done','Seed',0,16,'HTML',200)",
                [id],
            )
            .unwrap();
        results.push(PromptResult {
            url_id: id,
            prompt_id: "s".into(),
            prompt_version: version.clone(),
            result: Some(json!(answer)),
            status: "Success".into(),
            model: None,
            request_id: None,
        });
    }
    let all = PromptCommit {
        results,
        ..Default::default()
    };
    commit(file.conn(), &all).unwrap();
    (cfg, file)
}

fn answers(tab: &str, filter: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let (cfg, file) = file(dir.path());
    let q = ViewQuery::new(tab, filter);
    let out = export_tab(&file, &cfg, &q, dir.path(), Format::Csv).unwrap();
    let text = std::fs::read_to_string(&out.path).unwrap();
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let header = reader.headers().unwrap().clone();
    let at = |name: &str| header.iter().position(|h| h == name).unwrap();
    let (value, status) = (at("Sprache"), at("Sprache Status"));
    let rows: Vec<_> = reader.records().map(Result::unwrap).collect();
    assert!(rows.iter().all(|r| &r[status] == "Success"));
    rows.iter().map(|r| r[value].to_string()).collect()
}

// spec: INTEG-174
// spec: OUT-016
#[test]
fn csv_keeps_lines_and_never_starts_an_answer_with_a_formula() {
    for (tab, filter) in [("AI", "All"), ("AI", "Sprache"), ("Internal", "All")] {
        let got = answers(tab, filter);
        let masked = format!("'{}", ANSWERS[1]);
        assert_eq!(got, [ANSWERS[0], &masked, ANSWERS[2]], "{tab}:{filter}");
    }
}

// spec: INTEG-174
// spec: OUT-003
#[test]
fn xlsx_holds_the_answers_as_plain_text() {
    use calamine::Reader;
    let dir = tempfile::tempdir().unwrap();
    let (cfg, file) = file(dir.path());
    let q = ViewQuery::new("AI", "Sprache");
    let out = export_tab(&file, &cfg, &q, dir.path(), Format::Xlsx).unwrap();
    let mut book = calamine::open_workbook_auto(&out.path).unwrap();
    let sheet = book.sheet_names()[0].clone();
    let cells = book.worksheet_range(&sheet).unwrap();
    let texts: Vec<String> = cells.used_cells().map(|(_, _, c)| c.to_string()).collect();
    assert!(texts.iter().any(|t| t == ANSWERS[1]), "{texts:?}");
    let formulas = book.worksheet_formula(&sheet).unwrap();
    assert!(formulas.rows().flatten().all(String::is_empty));
}
