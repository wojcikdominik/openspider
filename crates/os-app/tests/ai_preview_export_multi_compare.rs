//! M4-F02b, Nacharbeit 30.11.2026 (Befund B3 der Abnahme, owns-Zusatz): Vergleichsmodus der App,
//! `sidebar.overview {comparison: true}`, und Schalter „KI (Vorschau)“ (05 UI-004, Nachtrag 29.11.2026, K4-89).
//!
//! Fixture: zwei Crawls von `out-b3-diff/v1` und `/v2` (lokale Testsite) mit `ai.enabled = true`, also dem Ergebnis
//! einer früheren KI-Auswertung. Der Current-Crawl trägt die Marke `Invalid llms.txt` einer llms.txt-Prüfung
//! (`llms_txt::save`). Kein Netz außer der Testsite.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "../../os-analyze/tests/compare_common.rs"]
mod common;

use common::*;
use os_analyze::ai_search::llms_txt::{self, FileKind, LlmsFile, LlmsOptions, StoredLlms};
use os_app::{App, AppConfig, CallCtx};
use os_store::StorageProfile;
use serde_json::{json, Value};

fn mark_invalid_llms(path: &std::path::Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    let origins = llms_txt::internal_origins(&conn).unwrap();
    let parsed = llms_txt::check_llms(b"no heading here\n");
    let stored = StoredLlms {
        schema: llms_txt::SCHEMA,
        checked_at: "2026-11-30T00:00:00Z".into(),
        options: LlmsOptions::default(),
        files: origins
            .iter()
            .map(|o| {
                LlmsFile::checked(
                    o,
                    FileKind::Llms,
                    &format!("{o}/llms.txt"),
                    200,
                    "text/plain",
                    16,
                    16,
                    &parsed,
                )
            })
            .collect(),
    };
    llms_txt::save(&conn, &stored).unwrap();
}

fn ai_rows(rows: &Value) -> Vec<String> {
    rows.as_array()
        .unwrap()
        .iter()
        .filter(|r| os_analyze::compare::is_ai_task_tab(r["tab"].as_str().unwrap_or_default()))
        .map(|r| format!("{} / {}", r["tab"], r["filter"]))
        .collect()
}

// spec: UI-004 [M4]
// spec: OUT-143
// Nachtrag 29.11.2026 (K4-89): Schalter aus → weder Übersicht noch Issues des Vergleichs nennen einen KI-Tab;
// Schalter an → das Issue `AI Search / Invalid llms.txt` ist enthalten.
#[tokio::test(flavor = "multi_thread")]
async fn the_comparison_sidebar_hides_ai_issues_while_the_switch_is_off() {
    let mut config = cfg();
    config.ai.enabled = true;
    let old = crawl_at(
        "out-b3-diff/v1",
        "http://www.site.test/",
        config.clone(),
        "2026-01-01T00:00:00.000Z",
        71,
        StorageProfile::Balanced,
    )
    .await;
    let new = crawl_at(
        "out-b3-diff/v2",
        "http://www.site.test/",
        config,
        "2026-02-01T00:00:00.000Z",
        72,
        StorageProfile::Balanced,
    )
    .await;
    mark_invalid_llms(new.file.path());
    let home = tempfile::tempdir().unwrap();
    let app = App::new(AppConfig::new(home.path())).unwrap();
    let ctx = || CallCtx::for_window("main");
    app.dispatch(
        ctx(),
        "compare.open",
        json!({"current": new.file.path(), "previous": old.file.path(), "mapping": [], "elements": [], "contentThresholdPct": null}),
    )
    .await
    .unwrap();
    for on in [false, true] {
        app.dispatch(
            ctx(),
            "settings.set",
            json!({ "patch": { "aiApp": { "previewEnabled": on } } }),
        )
        .await
        .unwrap();
        let v = app
            .dispatch(ctx(), "sidebar.overview", json!({"comparison": true}))
            .await
            .unwrap();
        let overview = ai_rows(&v["comparison"]["overview"]);
        let issues = ai_rows(&v["comparison"]["issues"]);
        if on {
            assert!(
                issues
                    .iter()
                    .any(|r| r.contains("AI Search") && r.contains("Invalid llms.txt")),
                "{issues:?}"
            );
        } else {
            assert!(overview.is_empty(), "{overview:?}");
            assert!(issues.is_empty(), "{issues:?}");
        }
    }
}
