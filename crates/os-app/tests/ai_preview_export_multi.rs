//! M4-F02b (Klärung K4-89, owns-Zusatz 30.11.2026): Multi-Export der App (`export.multi`, OUT-075/OUT-007) und
//! Schalter „KI (Vorschau)“ (05 UI-004, Nachtrag 29.11.2026). Schalter aus: Crawl Overview und Issues-Export ohne
//! KI-Tab und KI-Issue, wie `export.named`/`panel`; Schalter an: „AI Search“ und `Invalid llms.txt` enthalten.
//!
//! Fixture: `tests/fixtures/out-m2-export/crawl.sql` (synthetische Crawl-Datei, `site.test`) mit der Marke
//! `Invalid llms.txt` einer llms.txt-Prüfung (`os_analyze::ai_search::llms_txt::save`). Kein Netz.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::Path;
use std::sync::Arc;

use os_analyze::ai_search::llms_txt::{self, FileKind, LlmsFile, LlmsOptions, StoredLlms};
use os_app::dto::{ExportBatchResult, OpHandle, OpState};
use os_app::pool::CrawlKey;
use os_app::runtime::sessions::SessionInfo;
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_model::time::{IdSource, SeededIds};
use os_model::{CrawlConfig, CrawlMode, CrawlState, Timestamp};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use serde_json::json;

fn attach(app: &App, home: &Path) {
    let at = Timestamp::from_db("2026-11-30T07:00:00.000Z").unwrap();
    let cfg = CrawlConfig::default();
    let path = home.join("fixture.ospider");
    let file = CrawlFile::create(
        &path,
        &CrawlInit {
            crawl_id: SeededIds::new(89).new_crawl_id(at),
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "".into(),
            name: "Audit".into(),
            config: cfg.clone(),
            created_at: at,
        },
        StorageProfile::Balanced,
    )
    .unwrap();
    file.conn()
        .execute_batch(include_str!(
            "../../../tests/fixtures/out-m2-export/crawl.sql"
        ))
        .unwrap();
    drop(file);
    let mut conn = rusqlite::Connection::open(&path).unwrap();
    let origins = llms_txt::internal_origins(&conn).unwrap();
    assert!(!origins.is_empty());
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
    llms_txt::save(&mut conn, &stored).unwrap();
    drop(conn);
    let key = CrawlKey("f02b".into());
    app.register_crawl(key.clone(), &path);
    app.sessions().set_current(
        WindowId("main".into()),
        SessionInfo {
            key,
            path,
            config: Arc::new(cfg),
            state: CrawlState::Completed,
            writable: true,
            engine: None,
        },
    );
}

async fn call(app: &App, command: &str, args: serde_json::Value) -> serde_json::Value {
    app.dispatch(CallCtx::for_window("main"), command, args)
        .await
        .unwrap_or_else(|e| panic!("{command}: {e:?}"))
}

/// Multi-Export (Crawl Overview, Issues-Export) nach `dir`; Rückgabe aller geschriebenen Texte.
async fn export(app: &App, dir: &Path) -> String {
    let handle: OpHandle = serde_json::from_value(
        call(
            app,
            "export.multi",
            json!({
                "items": [{"kind": "report", "name": "Crawl Overview"},
                          {"kind": "bulk", "name": "Issues:All Issues"}],
                "format": "csv", "dir": dir, "singleWorkbook": false, "skipEmpty": false
            }),
        )
        .await,
    )
    .unwrap();
    let state = app.ops().wait(&handle.op_id).await.unwrap();
    assert_eq!(state.state, OpState::Done, "{:?}", state.error);
    let result: ExportBatchResult = serde_json::from_value(state.result.unwrap()).unwrap();
    assert!(!result.files.is_empty(), "{result:?}");
    result
        .files
        .iter()
        .map(|f| {
            format!(
                "== {}\n{}",
                f.path,
                String::from_utf8_lossy(&std::fs::read(&f.path).unwrap())
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// spec: UI-004 [M4]
// spec: OUT-075
// Nachtrag 29.11.2026 (K4-89): Schalter aus → `export.multi` ohne KI-Tab und KI-Issue; Schalter an → enthalten.
#[tokio::test]
async fn the_multi_export_hides_ai_tabs_while_the_switch_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::new(AppConfig::new(dir.path())).unwrap();
    attach(&app, dir.path());

    let off = export(&app, &dir.path().join("off")).await;
    assert!(off.contains("Internal"), "{off}");
    for needle in ["AI Search", "AI Suggestions", "AI Decisions", "llms.txt"] {
        assert!(!off.contains(needle), "{needle:?} im Export:\n{off}");
    }

    call(
        &app,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": true } } }),
    )
    .await;
    let on = export(&app, &dir.path().join("on")).await;
    assert!(on.contains("AI Search"), "{on}");
    assert!(on.contains("Invalid llms.txt"), "{on}");
}
