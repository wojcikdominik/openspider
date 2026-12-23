//! M4-R0a (docs/plan/M4.md 4.7.1): Hilfe, Listen und Aufrufe der CLI kennen keinen vorbereiteten Eintrag (05 UI-004,
//! K4-106); ein Crawl lässt die neuen Tabellen leer.

mod common;

use common::{site, Env};
use os_export::catalog::prepared::{BULK, REPORTS};
use os_model::config::is_prepared_key;
use os_store::{CrawlFile, OpenMode};

// spec: UI-004 [M4], OUT-181, OUT-203
#[test]
fn help_and_lists_name_no_prepared_entry() {
    let env = Env::new();
    let output = |args: &[&str]| {
        let run = env.run(args);
        assert_eq!(run.code, 0, "{}", run.dump());
        run.stdout
    };
    let help = output(&["--help"]).to_lowercase();
    for word in ["dataforseo", "--dfs-", "social"] {
        assert!(!help.contains(word), "{word} in --help");
    }
    let keys = output(&["--help", "set"]);
    assert!(keys
        .lines()
        .any(|k| k == "extraction.structured_data.json_ld"));
    // Seit 1.2 gebaut (08 AI-026).
    assert!(keys.lines().any(|k| k == "ai.images.include_external"));
    for key in keys.lines() {
        assert!(!is_prepared_key(key), "{key}");
    }
    let names = format!(
        "{}{}",
        output(&["--list-exports"]),
        output(&["--list-reports"])
    );
    let names: Vec<&str> = names.lines().collect();
    for e in BULK.iter().chain(REPORTS) {
        assert!(!names.contains(&e.name), "{}", e.name);
    }
    for (tab, filter, ..) in os_analyze::tabs::prepared::FILTERS {
        assert!(
            !names.contains(&format!("{tab}:{filter}").as_str()),
            "{tab}:{filter}"
        );
    }
}

// spec: UI-004 [M4], OUT-203
#[test]
fn a_prepared_name_is_rejected_like_an_unknown_one() {
    let env = Env::new();
    for (option, prepared) in [
        ("--export-tabs", "Social:All"),
        ("--export-tabs", "Images:Missing Title Attribute"),
        ("--bulk-export", "DataForSEO:All Ranked Keywords"),
        ("--save-report", "DataForSEO:Keyword Cannibalization"),
    ] {
        let run = |name: &str| {
            let run = env.run(&["--crawl", "http://127.0.0.1:1/", option, name]);
            assert_eq!(run.code, 2, "{name}: {}", run.dump());
            run.stderr.replace(name, "<Name>")
        };
        // Ein unbekannter Name derselben Gruppe ohne ähnlichen Vorschlag.
        assert_eq!(run(prepared), run("Zzzzzzzz:Qqqqqqqqqqqq"), "{prepared}");
    }
    assert!(env.crawl_files().is_empty());
}

// spec: TECH-320, D4S-017
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_with_every_prepared_key_set_leaves_the_new_tables_empty() {
    let site = site("out-basic-site").await;
    let config = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/config/r0a-werte.osconfig");
    let mut requests = Vec::new();
    for with_config in [false, true] {
        let env = Env::new();
        site.reset_request_log();
        let mut args = vec!["--crawl".to_string(), site.base_url()];
        args.extend(["--set".into(), "robots.retries=0".into()]);
        if with_config {
            args.extend(["--config".into(), config.to_string_lossy().into_owned()]);
        }
        let run = env.run_async(args).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let mut paths: Vec<String> = site
            .requests()
            .into_iter()
            .map(|r| r.path_and_query)
            .collect();
        paths.sort();
        requests.push(paths);

        let file = CrawlFile::open(&env.crawl_files()[0], OpenMode::ReadOnly).unwrap();
        let conn = file.conn();
        for table in [
            "dfs_backlinks",
            "dfs_cache",
            "dfs_cost_log",
            "dfs_llm",
            "dfs_ranked_keywords",
            "dfs_serp_results",
            "dfs_tasks",
            "semantic_pairs",
            "semantic_results",
            "semantic_runs",
            "social_images",
            "social_tags",
        ] {
            let rows: i64 = conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(rows, 0, "{table}");
        }
        let titles: i64 = conn
            .query_row(
                "SELECT count(*) FROM image_instances WHERE title_present IS NOT NULL OR title IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(titles, 0);
        assert_eq!(file.get_meta("social_captured").unwrap(), None);
    }
    assert!(!requests[0].is_empty());
    assert_eq!(requests[0], requests[1], "gleiches Request-Log");
}
