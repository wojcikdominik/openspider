//! M4-V02 (08 AI-073): Export `Images:AI Alt Text Suggestions` auf der Kommandozeile aus einer Crawl-Datei mit
//! Alt-Text-Vorschlägen; ohne Vorschläge ist der Name unbekannt wie bisher (05 UI-004, K4-106).
mod common;

use common::{site, Env};
use os_store::ai::suggestions::{self as store, ElementRecord};
use os_store::{CrawlFile, OpenMode};

const NAME: &str = "Images:AI Alt Text Suggestions";

// spec: AI-073
// spec: OUT-203
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_images_filter_exports_once_the_crawl_has_suggestions() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let mut settings = os_model::settings::AppSettings::default();
    settings.ai_app.preview_enabled = true;
    settings.save(env.home.path()).unwrap();
    let run = env.run_async(vec!["--crawl".into(), site.base_url()]).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let path = env.crawl_files()[0].clone();
    let out = env.home.path().join("out");
    let export = || {
        env.run(&[
            "--load-crawl",
            path.to_str().unwrap(),
            "--export-tabs",
            NAME,
            "--output-folder",
            out.to_str().unwrap(),
        ])
    };
    std::fs::create_dir_all(&out).unwrap();
    assert_eq!(export().code, 2, "ohne Vorschläge unbekannt");

    let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    let logo = store::url_id_of(
        f.conn(),
        &format!("{}/assets/logo.png", site.base_url().trim_end_matches('/')),
    )
    .unwrap()
    .expect("Bild im Crawl");
    let mut record = ElementRecord::pending(logo, "alt");
    record.status = "Valid".into();
    store::save(f.conn(), &record).unwrap();
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    let run = export();
    assert_eq!(run.code, 0, "{}", run.dump());
    let files: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    let csv = std::fs::read_to_string(&files[0]).unwrap();
    assert!(csv.contains("Alt Text Suggestion 1"), "{csv}");
    assert!(csv.contains("logo.png"), "{csv}");
}
