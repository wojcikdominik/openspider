//! Mehrere Embedding-Sätze und Exporte (04 INTEG-185, INTEG-188; 06 OUT-025, OUT-069): Der Satz eines eigenen Prompts ist neben
//! dem mitgelieferten wählbar; Tabs, Zentroid-Sicht und Vektor-Export folgen der Wahl ohne Anfrage.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_app::{App, ErrorCode};
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::ai::prompts::embedding_prompt;
use os_model::config::{PAGE_EMBEDDING_PROMPT, PAGE_EMBEDDING_VERSION};
use os_model::CrawlConfig;
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::ai::prompt_results::version_of;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.enabled = true;
    cfg.ai.enabled = true;
    cfg.ai.auto_run = os_model::config::DefaultOn(false);
    cfg.extraction.store_html = true;
    cfg.ai.prompts = vec![
        json!({"id": "thema", "name": "Thema", "provider": "ollama", "category": "embeddings",
        "model": "nomic", "input": {"type": "pageText"}}),
    ];
    cfg
}

/// Vektoren der gemeinsamen Fixture für den mitgelieferten Prompt; der eigene hält „dehnen“ für das fernste Thema.
async fn site(dir: &Path, cfg: &CrawlConfig) -> PathBuf {
    let text = std::fs::read_to_string(repo("tests/fixtures/integ-embed/site/vectors.json"));
    let doc: Value = serde_json::from_str(&text.unwrap()).unwrap();
    let fx = crawl_fixture_with("integ-embed/cluster", "/", cfg.clone(), test_deps()).await;
    let conn = fx.file.conn();
    let version = version_of(&embedding_prompt(cfg, "thema").unwrap().def.unwrap());
    let set = |id: &str, version: &str, provider: &str, model: &str, dimensions| EmbeddingSource {
        prompt_id: id.into(),
        prompt_version: version.into(),
        provider: provider.into(),
        model: model.into(),
        dimensions,
    };
    let bundled = set(
        PAGE_EMBEDDING_PROMPT,
        PAGE_EMBEDDING_VERSION,
        "openai",
        "klein",
        8,
    );
    let own = set("thema", &version, "ollama", "nomic", 2);
    let stale = set("thema", "frueher", "ollama", "nomic", 2);
    let mut inputs = Vec::new();
    for page in doc["pages"].as_array().unwrap() {
        let name = page["address"]
            .as_str()
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap();
        let sql = "SELECT id FROM urls WHERE address LIKE '%/' || ?1 || '.html'";
        let id: i64 = conn.query_row(sql, [name], |r| r.get(0)).unwrap();
        let first: Vec<f32> = serde_json::from_value(page["vector"].clone()).unwrap();
        let second = if name == "dehnen" {
            [0.1, 1.0]
        } else {
            [1.0, 0.1]
        };
        for (source, vector) in [(&bundled, &first[..]), (&own, &second), (&stale, &second)] {
            let row = NewEmbedding {
                url_id: id,
                input_hash: name,
                vector,
            };
            embeddings::put(conn, source, &[row]).unwrap();
        }
        inputs.push((id, name.to_string()));
    }
    for prompt in [PAGE_EMBEDDING_PROMPT, "thema"] {
        embeddings::set_inputs_of(conn, prompt, &inputs).unwrap();
    }
    embeddings::select(conn, "", &bundled).unwrap();
    fx.file.checkpoint_and_truncate().unwrap();
    let target = dir.join("saetze.ospider");
    std::fs::copy(fx.file.path(), &target).unwrap();
    target
}

async fn opened(home: &Path) -> (App, PathBuf) {
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = true;
    s.save(home).unwrap();
    let app = app(home);
    let path = site(home, &config()).await;
    open_in(&app, &path);
    (app, path)
}

async fn done(app: &App, name: &str, args: Value) {
    let handle = call(app, name, args).await.unwrap();
    let op = wait_op(app, &handle).await;
    assert_eq!(op.state, os_app::dto::OpState::Done, "{name}: {op:?}");
}

async fn farthest(app: &App) -> String {
    let found = call(app, "ai.semanticSearch", json!({"view": "farthest"}))
        .await
        .unwrap();
    found["hits"][0]["address"].as_str().unwrap().to_string()
}

async fn vectors(app: &App, dir: &Path) -> Vec<Vec<String>> {
    done(
        app,
        "export.bulk",
        json!({"name": "AI:Embeddings", "dir": dir, "format": "csv", "singleWorkbook": false}),
    )
    .await;
    let file = std::fs::read_dir(dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    // Nur die letzte Spalte enthält Kommas und steht deshalb in Anführungszeichen.
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(|l| {
            l.splitn(5, ',')
                .map(|c| c.trim_matches('"').to_string())
                .collect()
        })
        .collect()
}

// spec: INTEG-188
// spec: OUT-069
#[tokio::test(flavor = "multi_thread")]
async fn a_set_of_an_own_prompt_can_be_chosen_without_a_request() {
    let home = tempfile::tempdir().unwrap();
    let (app, path) = opened(home.path()).await;
    done(&app, "analysis.start", json!({"steps": ["embeddings"]})).await;
    assert!(farthest(&app).await.contains("steuerrecht"));
    let status = call(&app, "ai.semanticStatus", Value::Null).await.unwrap();
    let sets = status["sets"].as_array().unwrap();
    // Der frühere Stand des Prompts ist nicht wählbar.
    assert_eq!(sets.len(), 2, "{status}");
    assert_eq!(
        (&sets[0]["selected"], &sets[0]["promptName"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(sets[1]["promptName"], "Thema");

    let out = home.path().join("vektoren");
    std::fs::create_dir_all(&out).unwrap();
    let rows = vectors(&app, &out).await;
    assert_eq!(
        rows[0],
        [
            "Address",
            "Prompt",
            "Embedding Model",
            "Dimensions",
            "Embedding"
        ]
    );
    assert_eq!(rows.len(), 11);
    let conn = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    for row in &rows[1..] {
        assert_eq!(row[1..4], ["system:page-embedding", "klein", "8"]);
        let exported: Vec<f32> = serde_json::from_str(&row[4]).unwrap();
        let sql = "SELECT e.vector FROM ai_embeddings e JOIN urls u ON u.id = e.url_id WHERE u.address = ?1 AND e.model = 'klein'";
        let bytes: Vec<u8> = conn.conn().query_row(sql, [&row[0]], |r| r.get(0)).unwrap();
        let stored: Vec<u8> = exported.iter().flat_map(|x| x.to_le_bytes()).collect();
        assert_eq!(stored, bytes, "bitgleich: {}", row[0]);
    }

    done(&app, "ai.semanticSelect", sets[1].clone()).await;
    for _ in 0..500 {
        let status = call(&app, "ai.semanticStatus", Value::Null).await.unwrap();
        if status["relevanceState"] == "ready" && status["sets"][1]["selected"] == true {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(farthest(&app).await.contains("dehnen"));
    let rows = vectors(&app, &out).await;
    assert_eq!(rows[1][1..4], ["Thema", "nomic", "2"]);
}

// spec: OUT-025
// spec: INTEG-185
#[tokio::test(flavor = "multi_thread")]
async fn the_shown_list_is_exported_as_csv_and_workbook() {
    let home = tempfile::tempdir().unwrap();
    let (app, _) = opened(home.path()).await;
    let args = |format: &str| {
        let path = home.path().join(format!("suche.{format}"));
        json!({"which": "semanticSearch", "path": path, "format": format})
    };
    let error = call(&app, "export.sidebar", args("csv")).await.unwrap_err();
    assert_eq!(
        (error.code, error.message_key.as_str()),
        (ErrorCode::Unsupported, "err-embeddings-no-search")
    );
    done(&app, "analysis.start", json!({"steps": ["embeddings"]})).await;
    let shown = call(&app, "ai.semanticSearch", json!({"view": "nearest"}))
        .await
        .unwrap();
    done(&app, "export.sidebar", args("csv")).await;
    let text = std::fs::read_to_string(home.path().join("suche.csv")).unwrap();
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(lines[0], "Address,Semantic Relevance Score");
    let hits = shown["hits"].as_array().unwrap();
    assert_eq!(lines.len(), hits.len() + 1);
    for (line, hit) in lines[1..].iter().zip(hits) {
        let (address, score) = line.split_once(',').unwrap();
        assert_eq!(address, hit["address"].as_str().unwrap());
        let score: f64 = score.parse().unwrap();
        assert!((score - hit["score"].as_f64().unwrap()).abs() < 1e-8);
    }
    done(&app, "export.sidebar", args("xlsx")).await;
    let book = std::fs::read(home.path().join("suche.xlsx")).unwrap();
    assert_eq!(&book[..2], b"PK");
}
