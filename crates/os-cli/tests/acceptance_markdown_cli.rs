//! Unabhängige Abnahme OUT-289 auf der Kommandozeile: Prüfung vor dem Crawl, Export nach dem Crawl und aus einem geladenen
//! Crawl. Quellen: 06 OUT-289, OUT-203, OUT-204.
// acceptance: independent
mod common;
use common::{column, file_names, read_csv, resolve, site, Env, Run};
use os_testsite::TestSite;

const NAME: &str = "Web:All Page Markdown";
const START: &str = "http://md-abnahme.test/";

async fn run(env: &Env, args: &[&str]) -> Run {
    env.run_async(args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
        .await
}

async fn crawl(env: &Env, site: &TestSite, extra: &[&str]) -> Run {
    let resolve = resolve(site);
    let mut args = vec![
        "--crawl",
        START,
        "--resolve",
        &resolve,
        "--output-folder",
        "out",
    ];
    args.extend(extra);
    run(env, &args).await
}

fn documents(env: &Env, folder: &str) -> Vec<String> {
    let mut names = file_names(&env.work.path().join(folder).join("page_markdown"));
    names.retain(|n| n.ends_with(".md"));
    names
}

// spec: OUT-289
// spec: OUT-203
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_html_storage_the_call_fails_before_any_request() {
    let site = site("acceptance-markdown").await;
    let env = Env::new();
    std::fs::write(env.work.path().join("liste.txt"), format!("{START}\n")).unwrap();
    let resolve = resolve(&site);
    let list = [
        "--crawl-list",
        "liste.txt",
        "--resolve",
        &resolve,
        "--output-folder",
        "out",
        "--bulk-export",
        NAME,
    ];
    let several = format!("Links:All Inlinks,{NAME}");
    for result in [
        crawl(&env, &site, &["--bulk-export", NAME]).await,
        crawl(&env, &site, &["--bulk-export", &several]).await,
        crawl(
            &env,
            &site,
            &[
                "--bulk-export",
                NAME,
                "--set",
                "extraction.store_html=false",
            ],
        )
        .await,
        // Gerendertes HTML zählt nur mit JavaScript-Rendering.
        crawl(
            &env,
            &site,
            &[
                "--bulk-export",
                NAME,
                "--set",
                "extraction.store_rendered_html=true",
            ],
        )
        .await,
        run(&env, &list).await,
    ] {
        assert_eq!(result.code, 2, "{}", result.dump());
        assert!(
            result.stderr.contains(NAME) && result.stderr.contains("HTML"),
            "{}",
            result.dump()
        );
    }
    assert_eq!(site.total_requests(), 0);
    assert!(env.crawl_files().is_empty());
}

// spec: OUT-289
// spec: OUT-184
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_and_the_loaded_crawl_write_the_same_files_without_a_request() {
    let site = site("acceptance-markdown").await;
    let env = Env::new();
    let first = crawl(
        &env,
        &site,
        &["--set", "extraction.store_html=true", "--bulk-export", NAME],
    )
    .await;
    assert_eq!(first.code, 0, "{}", first.dump());
    let names = documents(&env, "out");
    assert_eq!(names.len(), 5, "{names:?}");
    let index = read_csv(&env.out().join("page_markdown/index.csv"));
    assert_eq!(index[0], ["Address", "File", "Source Type"]);
    assert_eq!(index.len() - 1, names.len());
    let mut listed = column(&index, "File");
    listed.sort();
    assert_eq!(listed, names);
    let read = |folder: &str, name: &str| {
        std::fs::read(
            env.work
                .path()
                .join(folder)
                .join("page_markdown")
                .join(name),
        )
        .unwrap()
    };
    for name in &names {
        assert!(read("out", name).starts_with(b"---\nurl: "), "{name}");
    }

    let requests = site.total_requests();
    let file = env.crawl_files().remove(0);
    let loaded = run(
        &env,
        &[
            "--load-crawl",
            file.to_str().unwrap(),
            "--output-folder",
            "geladen",
            "--bulk-export",
            NAME,
        ],
    )
    .await;
    assert_eq!(loaded.code, 0, "{}", loaded.dump());
    assert_eq!(documents(&env, "geladen"), names);
    for name in &names {
        assert_eq!(read("geladen", name), read("out", name), "{name}");
    }
    assert_eq!(site.total_requests(), requests);
}

// spec: OUT-289
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_loaded_crawl_without_html_exports_no_page_and_says_why() {
    let site = site("acceptance-markdown").await;
    let env = Env::new();
    let first = crawl(&env, &site, &[]).await;
    assert_eq!(first.code, 0, "{}", first.dump());
    let requests = site.total_requests();
    let file = env.crawl_files().remove(0);
    let loaded = run(
        &env,
        &[
            "--load-crawl",
            file.to_str().unwrap(),
            "--output-folder",
            "geladen",
            "--bulk-export",
            NAME,
        ],
    )
    .await;
    // Den Exit-Code für diesen Fall nennt die Spec nicht; ohne Hinweis darf es nicht bleiben.
    assert!(documents(&env, "geladen").is_empty());
    assert!(loaded.stderr.contains("HTML"), "{}", loaded.dump());
    assert_eq!(site.total_requests(), requests);
}

// spec: OUT-289
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn profile_keys_switch_front_matter_and_content_area() {
    let site = site("acceptance-markdown").await;
    let env = Env::new();
    let run = crawl(
        &env,
        &site,
        &[
            "--set",
            "extraction.store_html=true",
            "--set",
            "export.markdown.front_matter=false",
            "--set",
            "export.markdown.content_area=false",
            "--bulk-export",
            NAME,
        ],
    )
    .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let texts: Vec<String> = documents(&env, "out")
        .iter()
        .map(|n| std::fs::read_to_string(env.out().join("page_markdown").join(n)).unwrap())
        .collect();
    assert!(texts.iter().all(|t| !t.starts_with("---")));
    assert!(texts
        .iter()
        .any(|t| t.contains("NAVI") && t.contains("FUSS")));
}
