//! `--bulk-export "Web:All Page Markdown"` (OUT-289): Exit-Code 2 vor dem Crawl ohne „HTML speichern“, sonst eine Datei je
//! Seite.
mod common;

use common::{read_csv, resolve, site, Env};

const NAME: &str = "Web:All Page Markdown";

// spec: OUT-289
// spec: OUT-203
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn markdown_export_needs_stored_html_before_the_crawl_starts() {
    let site = site("out-markdown").await;
    let env = Env::new();
    let out = env.out();
    let args = |extra: &[&str]| -> Vec<String> {
        let mut args: Vec<String> = [
            "--crawl",
            "http://markdown.test/index.html",
            "--bulk-export",
            NAME,
            "--output-folder",
            out.to_str().unwrap(),
            "--set",
            "spider.external.crawl=false",
            "--resolve",
        ]
        .map(String::from)
        .to_vec();
        args.push(resolve(&site));
        args.extend(extra.iter().map(|s| (*s).to_string()));
        args
    };
    let run = env.run_async(args(&[])).await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(
        run.dump().contains("extraction.store_html"),
        "{}",
        run.dump()
    );
    assert!(site.requests().is_empty(), "kein Abruf vor dem Fehler");
    assert!(env.crawl_files().is_empty());

    let run = env
        .run_async(args(&["--set", "extraction.store_html=true"]))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let rows = read_csv(&out.join("page_markdown").join("index.csv"));
    assert_eq!(rows[0], ["Address", "File", "Source Type"]);
    assert_eq!(rows.len(), 1 + 7);
    for row in &rows[1..] {
        let text = std::fs::read_to_string(out.join("page_markdown").join(&row[1])).unwrap();
        assert!(
            text.starts_with(&format!("---\nurl: \"{}\"\ntitle: \"", row[0])),
            "{text}"
        );
    }
}
