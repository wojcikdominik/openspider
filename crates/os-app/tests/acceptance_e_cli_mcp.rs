//! Unabhängige Abnahme E01/E02, Teil 4: Kommandozeile (`--load-crawl`) und MCP (`query_urls`) zeigen dieselben Seiten und Werte wie die
//! App; ohne Vektoren nennen sie den Grund statt einer echten Null.
//!
//! Soll nur aus `docs/spec/04-custom-integrations.md` INTEG-180 bis INTEG-182 und `06-output-ops.md` OUT-052, OUT-069.
//! Ein eigenes Testprogramm, weil die Kommandozeile im Prozess über `OPENSPIDER_HOME` läuft.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_e_support;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use std::path::Path;
use std::sync::Arc;

use acceptance_e_support::*;
use os_mcp::tools::query_urls::QueryUrls;
use os_mcp::{Tool, ToolContext};
use serde_json::{json, Value};

/// `openspider <args>` im Prozess; Rückgabe Exit-Code.
async fn cli(home: &Path, args: &[&str]) -> i32 {
    settings(|s| s.general.language = os_model::UiLanguage::En)
        .save(home)
        .unwrap();
    std::env::set_var("OPENSPIDER_HOME", home);
    std::env::set_var("OPENSPIDER_SECRET_STORE", "memory");
    let argv: Vec<String> = std::iter::once("openspider")
        .chain(args.iter().copied())
        .map(String::from)
        .collect();
    tokio::task::spawn_blocking(move || {
        std::thread::spawn(move || os_cli::main_entry(argv))
            .join()
            .expect("CLI")
    })
    .await
    .unwrap()
}

/// Alle CSV-Dateien des Ordners: Name, Kopfzeile, Zeilen.
fn files(dir: &Path) -> Vec<(String, Vec<String>, Vec<Vec<String>>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else if e.path().extension().is_some_and(|x| x == "csv") {
                let (header, rows) = table(&std::fs::read_to_string(e.path()).unwrap());
                out.push((e.file_name().to_string_lossy().into_owned(), header, rows));
            }
        }
    }
    out.sort();
    out
}

fn query(dir: &Path, id: &str, filter: &str) -> os_mcp::ToolOutput {
    let ctx = ToolContext::for_server(dir.to_path_buf(), Arc::new(|| os_ai::PreviewSwitch::ON));
    let args =
        json!({"crawl_id": id, "tab": "Content", "filter": filter, "columns": "all", "limit": 500});
    QueryUrls
        .call(&ctx, args)
        .unwrap_or_else(|e| panic!("query_urls {filter}: {e:?}"))
}

// spec: INTEG-181
// spec: INTEG-182
// spec: OUT-052
// spec: OUT-069
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn command_line_and_mcp_agree_with_the_app() {
    let server = provider(&book(shoes())).await;
    let site = Site::new(&shoe_pages()).await;
    let work = tempfile::tempdir().unwrap();
    for with_vectors in [true, false] {
        let bench = start(&openai(&server), &["openai"]);
        bench.crawl(&config(&site)).await;
        if with_vectors {
            bench.consent().await;
            bench.run().await;
        } else {
            outcome(&bench.app, "analysis.start", json!({"steps": null}))
                .await
                .unwrap();
        }
        let dir = work.path().join(format!("v{with_vectors}"));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("crawl.ospider");
        outcome(&bench.app, "crawl.saveAs", json!({"dest": copy}))
            .await
            .unwrap();
        let id = os_store::CrawlFile::open(&copy, os_store::OpenMode::ReadOnly)
            .unwrap()
            .meta()
            .unwrap()
            .crawl_id
            .to_string();
        let sent_before = server.connections();

        let scores = bench.scores().await;
        for filter in [SIMILAR, LOW] {
            let expected = bench.addresses(filter).await;
            let r = query(&dir, &id, filter);
            assert_eq!(
                r.total,
                Some(expected.len() as u64),
                "{filter}: {:?}",
                r.summary
            );
            let rows = r.untrusted.unwrap_or(Value::Null).to_string();
            assert!(
                expected.iter().all(|a| rows.contains(a)),
                "{filter}: {rows}"
            );
            let note = r
                .summary
                .get("filter_state_note")
                .map(ToString::to_string)
                .unwrap_or_default();
            assert_eq!(note.is_empty(), with_vectors, "{filter}: {note}");
        }
        if with_vectors {
            let r = query(&dir, &id, SIMILAR);
            let cols: Vec<String> = r.summary["columns"]
                .as_array()
                .unwrap()
                .iter()
                .map(text)
                .collect();
            let at = |name: &str| {
                cols.iter()
                    .position(|c| c == name)
                    .unwrap_or_else(|| panic!("{name}: {cols:?}"))
            };
            for row in r.untrusted.unwrap()["rows"].as_array().unwrap() {
                let cell = |name: &str| {
                    row.get(at(name))
                        .or_else(|| row.get(name))
                        .cloned()
                        .unwrap_or(Value::Null)
                };
                let s = &scores[&text(&cell("Address"))];
                assert_eq!(
                    text(&cell("Closest Semantically Similar Address")),
                    s.closest
                );
                assert!(
                    (number(&cell("Semantic Similarity Score")).unwrap() - s.score.unwrap()).abs()
                        < 1e-3
                );
                assert_eq!(
                    number(&cell("No. Semantically Similar")).map(|n| n as u64),
                    s.similar
                );
            }
        }

        let out = dir.join("out");
        let code = cli(
            &dir.join("home"),
            &[
                "--load-crawl",
                copy.to_str().unwrap(),
                "--export-tabs",
                "Content:Semantically Similar,Content:Low Relevance Content",
                "--bulk-export",
                "Content:Low Relevance Content,AI:Embeddings",
                "--output-folder",
                out.to_str().unwrap(),
            ],
        )
        .await;
        assert_eq!(code, 0);
        if !with_vectors {
            let rows: usize = files(&out).iter().map(|f| f.2.len()).sum();
            assert_eq!(rows, 0, "ohne Vektoren keine Zeilen");
            assert_eq!(server.connections(), sent_before);
            continue;
        }
        let exported = files(&out);
        let vectors = exported
            .iter()
            .find(|f| f.1.iter().any(|c| c == "Embedding"))
            .unwrap_or_else(|| panic!("{exported:?}"));
        assert_eq!(
            (vectors.1.clone(), vectors.2.clone()),
            bench.bulk("AI:Embeddings").await
        );
        let similar = exported
            .iter()
            .find(|f| f.1.iter().any(|c| c == "No. Semantically Similar"))
            .unwrap_or_else(|| panic!("{exported:?}"));
        let mut addresses: Vec<String> = similar.2.iter().map(|r| r[0].clone()).collect();
        addresses.sort();
        assert_eq!(addresses, bench.addresses(SIMILAR).await);

        let pairs = dir.join("pairs");
        let args = [
            "--load-crawl",
            copy.to_str().unwrap(),
            "--bulk-export",
            "Content:Semantically Similar",
            "--output-folder",
            pairs.to_str().unwrap(),
        ];
        assert_eq!(cli(&dir.join("home"), &args).await, 0);
        let exported = files(&pairs);
        assert_eq!(exported.len(), 1, "{exported:?}");
        let app = bench.bulk("Content:Semantically Similar").await;
        assert_eq!((exported[0].1.clone(), exported[0].2.clone()), app);
        assert_eq!(
            server.connections(),
            sent_before,
            "Lesen und Exportieren sendet nichts"
        );
    }
}
