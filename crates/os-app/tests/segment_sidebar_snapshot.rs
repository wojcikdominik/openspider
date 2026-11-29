//! `sidebar.segments` liest Prüfung und Statistik in einem Schnappschuss (CRAWL-134: eine URL hat höchstens ein Segment;
//! die Zähler aller Segmente und „Kein Segment“ ergeben zusammen die internen URLs). Ohne Lesetransaktion besteht die
//! Statistik aus mehreren Abfragen auf verschiedenen Ständen; schreibt eine Zuordnung dazwischen, mischt ein Aufruf
//! Zähler aus zwei Ständen.
//!
//! Nicht deterministisch: Ein Haken zwischen zwei Abfragen der Statistik bräuchte einen Eingriff in den Lese-Pool
//! (`pool.rs`) oder in `os_analyze::segments::statistics`. Bester Test ohne fremde Dateien: Eine zweite Verbindung
//! ordnet ununterbrochen abwechselnd mit vertauschten Regeln zu („A“ = `/products/`, „B“ = `/guides/` und umgekehrt; je
//! Stand gleiche Summe, Mischung zweier Stände nicht), während die Seitenleiste wiederholt abgefragt wird. Mit
//! Schnappschuss kann keine Abfrage gemischt sein (Richtung „grün“ deterministisch); ohne ist eine Mischung sehr
//! wahrscheinlich, aber nicht sicher.
//! Fixture: `tests/fixtures/ai/site/` (Host `ai.test`).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use os_model::config::{SegmentCondition, SegmentConfig, SegmentGroup};
use os_model::{CancelToken, CrawlConfig, SegmentOp};
use os_store::{CrawlFile, OpenMode};
use serde_json::json;
use support::*;

/// Abfragen der Seitenleiste je Lauf.
const CALLS: usize = 200;

fn segment(name: &str, contains: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: contains.into(),
            }],
        }],
    }
}
fn rules(a: &str, b: &str) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.analysis.auto_at_end = false;
    cfg.segments.list = vec![segment("A", a), segment("B", b)];
    cfg
}

fn internal(path: &Path) -> u64 {
    CrawlFile::open(path, OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row("SELECT COUNT(*) FROM urls WHERE is_internal=1", [], |r| {
            r.get(0)
        })
        .unwrap()
}

// spec: CRAWL-134
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sidebar_counts_come_from_one_assignment_while_another_connection_reassigns() {
    let dir = tempfile::tempdir().unwrap();
    let app = app(&dir.path().join("home"));
    let first = rules("/products/", "/guides/");
    let second = rules("/guides/", "/products/");
    let path = crawled(dir.path(), &first).await;
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        os_analyze::segments::reassign(&f, &first, &CancelToken::new()).unwrap();
        f.checkpoint_and_truncate().unwrap();
    }
    let total = internal(&path);
    open_in(&app, &path);

    // Zweite Verbindung: ordnet abwechselnd mit vertauschten Regeln zu (Regeln und Zuordnung in einem Commit).
    let stop = Arc::new(AtomicBool::new(false));
    let commits = Arc::new(AtomicU64::new(0));
    let writer = {
        let (stop, commits, path) = (Arc::clone(&stop), Arc::clone(&commits), path.clone());
        std::thread::spawn(move || {
            let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
            let mut flip = false;
            while !stop.load(Ordering::SeqCst) {
                flip = !flip;
                let cfg = if flip { &second } else { &first };
                if os_analyze::segments::reassign(&f, cfg, &CancelToken::new()).is_ok() {
                    commits.fetch_add(1, Ordering::SeqCst);
                }
            }
        })
    };

    let mut mixed = Vec::new();
    // Sieht die Prüfung `rules_changed` Regeln und Definitionen aus verschiedenen Ständen, ordnet der Aufruf grundlos
    // über die Warteschlange neu zu (und kann dabei am Dauerschreiber scheitern); auch das zählt als Fehlbefund.
    let mut failed = Vec::new();
    for _ in 0..CALLS {
        let rows = match call(&app, "sidebar.segments", json!({ "view": "responseCodes" })).await {
            Ok(rows) => rows,
            Err(e) => {
                failed.push(e);
                continue;
            }
        };
        let counts: Vec<(Option<String>, u64)> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["name"].as_str().map(str::to_owned),
                    r["urls"].as_u64().unwrap(),
                )
            })
            .collect();
        let sum: u64 = counts.iter().map(|(_, n)| n).sum();
        if sum != total {
            mixed.push(counts);
        }
    }
    stop.store(true, Ordering::SeqCst);
    writer.join().unwrap();
    assert!(
        commits.load(Ordering::SeqCst) > 0,
        "Vorbedingung: die zweite Verbindung hat zugeordnet"
    );
    assert!(
        failed.is_empty() && mixed.is_empty(),
        "von {CALLS} Aufrufen gescheitert: {} (z. B. {:?}); Zähler aus zwei Zuordnungen gemischt (intern: {total}): {} \
         (z. B. {:?})",
        failed.len(),
        failed.first(),
        mixed.len(),
        mixed.first()
    );
}
