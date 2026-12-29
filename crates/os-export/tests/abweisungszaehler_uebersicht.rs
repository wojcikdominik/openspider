//! Die Zeilen „Durch Limits übersprungen“ der Crawl-Übersicht (OUT-080, [OS-Erweiterung]) bleiben mit den
//! Abweisungszählern im Manifest (01 CRAWL-154) unverändert: Golden über die Fixtures `tests/fixtures/crawl-limits/*`.
//! Die Übersicht zählt Ereignisse, intern und extern zusammen; die Manifest-Schlüssel zählen verschiedene interne URLs
//! (siehe `os-engine/tests/abweisungszaehler.rs`).

#[path = "reports_common.rs"]
mod common;

use std::path::Path;
use std::sync::Arc;

use common::{issue_tabs, Table};
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_export::reports::save_report_in;
use os_export::Format;
use os_model::CrawlConfig;
use os_testsite::golden::assert_golden;

/// Die Szenarien mit ihrer Konfiguration (wie in den Tests der Engine).
fn scenarios() -> Vec<(&'static str, CrawlConfig)> {
    let with = |f: fn(&mut CrawlConfig)| {
        let mut cfg = CrawlConfig::default();
        f(&mut cfg);
        cfg
    };
    vec![
        ("ohne-grenzen", CrawlConfig::default()),
        ("tiefe", with(|c| c.limits.max_depth = Some(1))),
        ("ordnertiefe", with(|c| c.limits.max_folder_depth = Some(1))),
        ("parameter", with(|c| c.limits.max_query_params = Some(1))),
        ("url-laenge", with(|c| c.limits.max_url_length = 50)),
        ("weiterleitungen", with(|c| c.limits.max_redirects = 1)),
        (
            "robots",
            with(|c| c.scope.exclude = vec![".*/ausgeschlossen".into()]),
        ),
        (
            "sitzungsschutz",
            with(|c| {
                c.auth.form = vec![os_model::config::FormLogin {
                    login_url: "http://site.test/login".into(),
                    profile: Some("konto".into()),
                    captured_at: None,
                    cookie_count: 0,
                }];
                c.auth.session_guard = vec![".*abmelden.*".into()];
            }),
        ),
    ]
}

// spec: CRAWL-154
// spec: OUT-080
#[tokio::test]
async fn the_skipped_by_rows_of_the_overview_are_unchanged_for_the_limit_fixtures() {
    let mut out = String::new();
    for (name, cfg) in scenarios() {
        let secrets = os_fetch::secrets::MemorySecretStore::new();
        secrets.set(
            "form-session/konto",
            r#"{"finalUrl":"http://site.test/","cookies":[],"storage":[]}"#,
        );
        let mut deps = test_deps();
        deps.secrets = Arc::new(secrets);
        let fx = crawl_fixture_with(
            &format!("crawl-limits/{name}"),
            "http://site.test/",
            cfg.clone(),
            deps,
        )
        .await;
        let tmp = tempfile::tempdir().unwrap();
        let result = save_report_in(
            &issue_tabs(),
            &fx.file,
            &cfg,
            "Crawl Overview",
            tmp.path(),
            Format::Csv,
        )
        .unwrap();
        let t = Table::read(&result.files[0].path);
        out.push_str(&format!("## {name}\n"));
        for row in &t.rows {
            let item = t.get(row, "Item");
            if t.get(row, "Section") == "Summary"
                && (item.starts_with("Skipped") || item == "Durch Sitzungsschutz übersprungen")
            {
                out.push_str(&format!("{item}|{}\n", t.get(row, "URLs")));
            }
        }
    }
    let golden = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/golden/crawl-limits/overview-skipped.txt");
    assert_golden(golden, &out);
}
