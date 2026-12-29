//! Angepasste Issues auf der Kommandozeile (UI-151): Eine unbekannte Kennung im Profil warnt und hält nichts auf.
//! Fixtures: `out-list-order` und `fx-ui-basic/issues-custom.osconfig`.
mod common;

use std::path::Path;

use common::{resolve, site, Env};

// spec: UI-151, OUT-221
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unknown_issue_id_warns_with_its_field_path_and_the_crawl_runs() {
    let site = site("out-list-order").await;
    let env = Env::new();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let path = |rel: &str| fixtures.join(rel).to_string_lossy().into_owned();
    let run = env
        .run_async(vec![
            "--crawl-list".to_string(),
            path("out-list-order/urls10.txt"),
            "--config".into(),
            path("ui/fx-ui-basic/issues-custom.osconfig"),
            "--resolve".into(),
            resolve(&site),
            "--set".into(),
            "threads=1".into(),
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        run.stderr.contains("issues.overrides[2].id") && run.stderr.contains("not-a-known-issue"),
        "{}",
        run.dump()
    );
    assert!(
        !run.stderr.contains("issues.overrides[0]"),
        "{}",
        run.dump()
    );
}
