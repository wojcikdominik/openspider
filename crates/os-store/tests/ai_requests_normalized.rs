//! Spalte `normalized` in `ai_requests` und Kennzeichen `normalized` in `Flags` (08 AI-033, AI-014, Nachträge 26.11.2026;
//! M4-N01 Auflage B7).
use std::path::{Path, PathBuf};

use os_model::budget::MicroUsd;
use os_model::time::{IdSource, SeededIds};
use os_model::{CrawlConfig, CrawlMode, Timestamp};
use os_store::ai::requests::{
    flags_cell, insert, list, logged_flags_cell, mark_last_normalized, PriceSource, RequestDetails,
    RequestFilter, RequestRecord, FLAGS,
};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};

fn fresh(dir: &Path) -> PathBuf {
    let created = Timestamp::from_db("2026-11-28T08:00:00.000Z").unwrap();
    let path = dir.join("n01.ospider");
    let init = CrawlInit {
        crawl_id: SeededIds::new(11).new_crawl_id(created),
        mode: CrawlMode::Spider,
        start_url: Some("https://ai.test:8080/".into()),
        list_source: None,
        project: "N01".into(),
        name: "normalized".into(),
        config: CrawlConfig::default(),
        created_at: created,
    };
    let f = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    f.conn()
        .execute_batch(
            "INSERT INTO ai_runs(id, started_at, config_json) VALUES(1, '2026-11-28T08:00:00Z', '{}');",
        )
        .unwrap();
    path
}

fn row(over_reservation: bool) -> RequestRecord {
    RequestRecord {
        run_id: 1,
        timestamp: "2026-11-28T08:01:00Z".into(),
        task: "decision".into(),
        provider: "openai".into(),
        model: "gpt-6-luna".into(),
        endpoint: "decisions".into(),
        url_id: None,
        definition_version: Some("1.0.0".into()),
        reservation: MicroUsd(10),
        redactions: 0,
        input_tokens: Some(100),
        cached_input_tokens: Some(0),
        cache_write_tokens: Some(0),
        output_tokens: Some(0),
        images: 0,
        token_cost: MicroUsd(10),
        fixed_fees: MicroUsd(0),
        regional_uplift: MicroUsd(0),
        cost: MicroUsd(10),
        price_source: PriceSource::Table,
        batch_id: None,
        cache_hit: false,
        status: "Success".into(),
        http_status: Some(200),
        error_code: None,
        error_message: None,
        refusal_reason: None,
        duration_ms: 3,
        provider_request_id: Some("req_mock_1".into()),
        retries: 0,
        over_reservation,
        confidence_mismatch: false,
        estimated_input_tokens: Some(100),
    }
}

// spec: AI-033 [M4]
// spec: AI-014 [M4]
// Kriterium (AI-014, Nachtrag 26.11.2026): Decisions-Antwort mit Summe 1,03 → Protokollzeile `normalized = 1`, `Flags`
// enthält `normalized` an letzter Stelle; ohne Normierung `normalized = 0` (Standard der Spalte).
#[test]
fn normalized_is_a_column_and_the_last_flag() {
    assert_eq!(FLAGS.last(), Some(&"normalized"));
    let dir = tempfile::tempdir().unwrap();
    let f = CrawlFile::open(&fresh(dir.path()), OpenMode::ReadWrite).unwrap();
    let c = f.conn();
    insert(c, &row(false)).unwrap();
    let tx = c.unchecked_transaction().unwrap();
    insert(&tx, &row(true)).unwrap();
    mark_last_normalized(&tx).unwrap();
    tx.commit().unwrap();
    let column: Vec<i64> = c
        .prepare("SELECT normalized FROM ai_requests ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(column, [0, 1]);
    let rows = list(c, &RequestFilter::default()).unwrap();
    assert!(!rows[0].normalized);
    assert!(rows[1].normalized);
    assert_eq!(logged_flags_cell(&rows[0]), "");
    assert_eq!(logged_flags_cell(&rows[1]), "over_reservation, normalized");
    // Ohne die gelesene Spalte bleibt die bisherige Zelle unverändert.
    assert_eq!(
        flags_cell(&rows[1].record, &RequestDetails::default()),
        "over_reservation"
    );
    // Die Tabelle erzwingt 0/1.
    assert!(c
        .execute("UPDATE ai_requests SET normalized = 2 WHERE id = 1", [])
        .is_err());
}
