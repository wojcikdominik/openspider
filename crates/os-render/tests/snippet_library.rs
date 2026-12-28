//! KI-Vorlagen der mitgelieferten Snippet-Bibliothek (04 INTEG-069) gegen den ai-mock.
use std::path::Path;

use os_model::{ConfigIssueKind, CrawlConfig, JsSnippet, JsSnippetKind, RenderingMode};
use os_render::snippets::{placeholder_warning, RunOptions, SnippetResult};
use os_render::{LaunchOpts, RenderOpts, Renderer};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};

const TEMPLATES: [&str; 7] = [
    "llm-alt-text-openai",
    "llm-alt-text-gemini",
    "llm-sentiment-intent-language-openai",
    "llm-sentiment-intent-language-gemini",
    "page-embedding-openai",
    "page-embedding-gemini",
    "passage-embeddings",
];

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn template(id: &str) -> String {
    let path = root().join(format!("crates/os-render/src/snippets/library/{id}.js"));
    std::fs::read_to_string(path).unwrap()
}

fn snippet(name: &str, code: String) -> JsSnippet {
    JsSnippet {
        name: name.into(),
        code,
        timeout_s: 30,
        ..Default::default()
    }
}

// spec: INTEG-069
#[test]
fn every_template_explains_itself_and_asks_for_the_key() {
    let mut cfg = CrawlConfig::default();
    cfg.rendering.mode = RenderingMode::JavaScript;
    for id in TEMPLATES {
        let code = template(id);
        let head = code
            .strip_prefix("/*\n")
            .and_then(|c| c.split_once("*/"))
            .unwrap()
            .0;
        for field in ["Zweck", "Typ", "Anzupassen", "Benötigt"] {
            let line = head
                .lines()
                .find_map(|l| l.strip_prefix(&format!(" * {field}:")));
            assert!(line.is_some_and(|l| !l.trim().is_empty()), "{id}: {field}");
        }
        assert!(head.contains("Typ:        Extraktion"), "{id}");
        assert_eq!(code.matches("YOUR_API_KEY").count(), 1, "{id}");
        cfg.custom_js.snippets = vec![snippet(id, code.clone())];
        let warnings = placeholder_warning(&cfg);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].kind, ConfigIssueKind::Warning);
        assert!(warnings[0].message.contains(id), "nennt das Snippet");
        cfg.custom_js.snippets[0].code = code.replace("YOUR_API_KEY", "schluessel-TEST");
        assert!(placeholder_warning(&cfg).is_empty(), "{id}");
    }
}

/// Führt eine Vorlage auf der Fixture `passages.html` aus. Die Adresse gehört zum ai-mock, damit die Anfragen dessen Herkunft
/// haben; ihren Inhalt setzt ein Aktions-Snippet.
async fn run(renderer: &Renderer, server: &MockServer, code: String) -> SnippetResult {
    let html = std::fs::read_to_string(root().join("tests/fixtures/integ-custom-js/passages.html"))
        .unwrap();
    let action = format!(
        "document.body.innerHTML = {html}; document.title = document.body.querySelector('title').textContent;
         const canvas = document.createElement('canvas'); canvas.width = canvas.height = 64;
         canvas.getContext('2d').fillRect(0, 0, 64, 64);
         for (const alt of [null, 'Vorhanden']) {{
           const img = new Image(); img.src = canvas.toDataURL(); if (alt) img.alt = alt;
           await img.decode(); document.body.append(img);
         }}",
        html = json!(html)
    );
    let mut place = snippet("seite", action);
    place.kind = JsSnippetKind::Action;
    place.timeout_s = 1;
    let base = format!("http://{}", server.addr());
    let code = code
        .replace("https://api.openai.com", &format!("{base}/openai"))
        .replace(
            "https://generativelanguage.googleapis.com",
            &format!("{base}/gemini"),
        );
    assert!(!code.contains("https://"), "nur der Mock");
    let mut snippets = RunOptions::default();
    snippets.snippets = vec![(0, place), (1, snippet("vorlage", code))];
    snippets.rendering_timeout_ms = 30_000;
    let opts = RenderOpts {
        snippets,
        ajax_timeout_ms: 100,
        screenshots: false,
        ..Default::default()
    };
    let page = renderer
        .render(&format!("{base}/openai/v1/models"), &opts)
        .await
        .unwrap();
    let mut results = page.snippets;
    assert_eq!(results[0].error, None);
    results.remove(1)
}

fn values(r: &SnippetResult) -> Vec<&str> {
    assert_eq!(r.error, None);
    r.values.iter().map(|v| v.as_deref().unwrap()).collect()
}

// spec: INTEG-069
#[tokio::test]
async fn requires_chromium_ai_templates_return_their_values() {
    let mock = AiMock::fixtures().unwrap();
    let server = MockServer::start(mock.registrations()).await.unwrap();
    let renderer = Renderer::launch(LaunchOpts::default()).await.unwrap();
    // Ohne Schlüssel geht nichts hinaus.
    for id in TEMPLATES {
        let r = run(&renderer, &server, template(id)).await;
        assert_eq!(r.error.as_deref(), Some("Kein API-Schlüssel eingetragen"));
    }
    assert!(mock.requests().iter().all(|r| r.method != "POST"));

    let ready = |id: &str| template(id).replace("YOUR_API_KEY", "schluessel-TEST");
    for provider in ["openai", "gemini"] {
        let id = format!("llm-sentiment-intent-language-{provider}");
        let r = run(&renderer, &server, ready(&id)).await;
        assert_eq!(values(&r), ["neutral", "informational", "en"], "{id}");

        let id = format!("llm-alt-text-{provider}");
        let code = ready(&id).replace(
            "${document.title}",
            "${document.title.replace('page', 'image')}",
        );
        let r = run(&renderer, &server, code).await;
        let found = values(&r);
        assert_eq!(found.len(), 1, "{id}: nur das Bild ohne Alternativtext");
        let entry: Value = serde_json::from_str(found[0]).unwrap();
        // Der Mock gibt Text als JSON-Zeichenkette aus.
        assert_eq!(entry["alt"], "\"A green square.\"", "{id}");
        let requests = mock.requests();
        let sent = &requests.iter().rfind(|r| r.method == "POST").unwrap().body;
        assert!(sent.contains("image/png"), "{id}: Bild gesendet");

        let id = format!("page-embedding-{provider}");
        let r = run(&renderer, &server, ready(&id)).await;
        let found = values(&r);
        assert_eq!(found.len(), 1, "{id}: ein Vektor je Seite");
        let vector: Vec<f64> = serde_json::from_str(found[0]).unwrap();
        assert!(vector.len() > 100, "{id}");
    }

    let r = run(&renderer, &server, ready("passage-embeddings")).await;
    let found: Vec<Value> = values(&r)
        .iter()
        .map(|v| serde_json::from_str(v).unwrap())
        .collect();
    let of = |field: &str| found.iter().map(|v| v[field].clone()).collect::<Vec<_>>();
    assert_eq!(of("heading"), ["Choosing a tent", "Pitching it", "Care"]);
    assert_eq!(
        of("passage")[1],
        "Look for flat ground.\nPut the pegs in at an angle."
    );
    assert!(found
        .iter()
        .all(|v| v["vector"].as_array().is_some_and(|v| v.len() > 100)));

    // Lange Abschnitte zerfallen in Passagen höchstens der eingestellten Länge, ohne Text zu verlieren.
    let short =
        ready("passage-embeddings").replace("MAX_PASSAGE_CHARS = 1000", "MAX_PASSAGE_CHARS = 40");
    let r = run(&renderer, &server, short).await;
    let mut text = String::new();
    for v in values(&r) {
        let v: Value = serde_json::from_str(v).unwrap();
        let passage = v["passage"].as_str().unwrap();
        assert!(passage.chars().count() <= 40, "{passage}");
        text.push_str(passage);
        text.push(' ');
    }
    for word in ["three", "square", "metres.", "Large", "angle.", "store"] {
        assert!(text.contains(word), "{word}");
    }
    renderer.close().await;
}
