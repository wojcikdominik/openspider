//! M4-F02b, Nacharbeit 30.11.2026 (Weg „Google-Sheets-Export der App“, `export.sheets`): Die Tabellen für die Blätter
//! bildet `os_export::target_gsheet::stage_batch_in` aus der übergebenen Tab-Liste; die App übergibt ihre sichtbaren
//! Tabs (`ai_preview::visible_tabs`). Ohne Netz: geprüft wird die Bereitstellung der Blätter, nicht das Hochladen.
//!
//! Fixture: `out-basic-site` (lokale Testsite) mit der Marke `Invalid llms.txt` einer llms.txt-Prüfung.
#[path = "ai_preview_exports_support.rs"]
mod support;

use support::common::Env;
use support::{crawl, mark_invalid_llms, site};

/// Inhalt aller Blätter, die `stage` bereitstellt.
fn staged_text(
    file: &os_store::CrawlFile,
    cfg: &os_model::CrawlConfig,
    tabs: Option<&[os_analyze::TabDef]>,
) -> String {
    let dir = tempfile::tempdir().unwrap();
    let cancel = os_model::CancelToken::new();
    let mut ctx = os_export::types::ExportCtx {
        cancel: &cancel,
        progress: &|_| {},
        skip_empty: false,
        workbook: None,
        skipped: Vec::new(),
    };
    let selections = [
        os_export::types::ExportSelection {
            kind: "report".into(),
            name: "Crawl Overview".into(),
        },
        os_export::types::ExportSelection {
            kind: "bulk".into(),
            name: "Issues:All Issues".into(),
        },
    ];
    let staged = os_export::pipeline::snapshot(file, || match tabs {
        Some(tabs) => os_export::target_gsheet::stage_batch_in(
            tabs,
            file,
            cfg,
            &selections,
            dir.path(),
            &mut ctx,
        ),
        None => os_export::target_gsheet::stage_batch(file, cfg, &selections, dir.path(), &mut ctx),
    })
    .unwrap();
    assert!(!staged.tables.is_empty());
    staged
        .tables
        .iter()
        .map(|(name, info)| {
            format!(
                "== {name}\n{}",
                String::from_utf8_lossy(&std::fs::read(&info.path).unwrap())
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// spec: UI-004 [M4]
// spec: OUT-007
// Nachtrag 29.11.2026 (K4-89): Mit allen Tabs (bisheriger Weg, Schalter an) enthalten die Blätter „AI Search“ und
// `Invalid llms.txt`; mit den Tabs ohne KI-Tabs (Schalter aus) keinen KI-Tab und kein KI-Issue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sheets_staging_hides_ai_tabs_with_the_visible_tab_list() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let path = crawl(&env, &site, &[]).await;
    mark_invalid_llms(&path);
    let file = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadOnly).unwrap();
    let cfg = file.config().unwrap();

    let shown = staged_text(&file, &cfg, None);
    assert!(shown.contains("AI Search"), "{shown}");
    assert!(shown.contains("Invalid llms.txt"), "{shown}");
    let all = os_analyze::tabs::configured_for_file(&cfg, &file);
    assert_eq!(
        staged_text(&file, &cfg, Some(&all)),
        shown,
        "Schalter an: unverändert"
    );

    let visible = os_analyze::tabs::without_ai(os_analyze::tabs::configured_for_file(&cfg, &file));
    let hidden = staged_text(&file, &cfg, Some(&visible));
    assert!(hidden.contains("Internal"), "{hidden}");
    for needle in ["AI Search", "AI Suggestions", "AI Decisions", "llms.txt"] {
        assert!(!hidden.contains(needle), "{needle:?}: {hidden}");
    }
}
