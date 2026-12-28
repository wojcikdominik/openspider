//! Unabhängige Abnahme der KI-Vorlagen für Snippets (04 INTEG-069): Kommentarblock, Lizenz, Platzhalter-Warnung und die Vorlage
//! `passage-embeddings` im Browser gegen einen eigenen Server. Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use os_model::{CrawlConfig, JsSnippet, RenderingMode};
use os_render::snippets::{placeholder_warning, RunOptions};
use os_render::{LaunchOpts, RenderOpts, Renderer};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TEMPLATES: [&str; 7] = [
    "llm-alt-text-openai",
    "llm-alt-text-gemini",
    "llm-sentiment-intent-language-openai",
    "llm-sentiment-intent-language-gemini",
    "page-embedding-openai",
    "page-embedding-gemini",
    "passage-embeddings",
];
const PLACEHOLDER: &str = "YOUR_API_KEY";
const OPENAI_EMBEDDINGS: &str = "https://api.openai.com/v1/embeddings";

fn code(id: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/snippets/library")
        .join(format!("{id}.js"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn config(snippets: Vec<JsSnippet>) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.custom_js.snippets = snippets;
    cfg
}

fn snippet(name: &str, code: String) -> JsSnippet {
    JsSnippet {
        name: name.into(),
        code,
        timeout_s: 20,
        ..JsSnippet::default()
    }
}

// spec: INTEG-069
// acceptance: independent
// Jede Vorlage beginnt mit einem Kommentarblock mit `Zweck`, `Typ`, `Anzupassen` und `Benötigt`, je mit Inhalt; alle sieben sind
// Extraktionen, enthalten den Platzhalter und stehen unter Apache-2.0.
#[test]
fn every_template_starts_with_the_comment_block() {
    for id in TEMPLATES {
        let code = code(id);
        assert!(code.starts_with("/*") || code.starts_with("//"), "{id}");
        let block: String = if code.starts_with("/*") {
            code[..code.find("*/").expect("Ende des Kommentars")].to_string()
        } else {
            code.lines()
                .take_while(|l| l.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let field = |name: &str| {
            block
                .lines()
                .map(|l| l.trim_start_matches(['/', '*', ' ']))
                .find_map(|l| l.strip_prefix(name)?.trim_start().strip_prefix(':'))
                .map(|v| v.trim().to_string())
                .unwrap_or_else(|| panic!("{id}: Feld {name} fehlt"))
        };
        for name in ["Zweck", "Anzupassen", "Benötigt"] {
            assert!(!field(name).is_empty(), "{id}: {name}");
        }
        assert!(field("Typ").starts_with("Extraktion"), "{id}");
        assert!(code.contains(PLACEHOLDER), "{id}");
        assert!(block.contains("Apache-2.0"), "{id}: Lizenz");
    }
}

// spec: INTEG-069
// acceptance: independent
// Ein nicht ersetzter Platzhalter warnt mit dem Namen des Snippets, je Snippet einmal, auch ohne eigenen Namen; ersetzt oder ohne
// Platzhalter entsteht keine Warnung.
#[test]
fn the_placeholder_warning_names_the_snippet() {
    for id in TEMPLATES {
        let cfg = config(vec![
            snippet("Mit Lücke „ä“", code(id)),
            snippet("Fertig", code(id).replace(PLACEHOLDER, "sk-TEST-PB")),
            snippet("", code(id)),
            snippet("Ohne", "return openspider.data(1);".into()),
        ]);
        let messages: Vec<String> = placeholder_warning(&cfg)
            .into_iter()
            .map(|i| i.message)
            .collect();
        assert_eq!(messages.len(), 2, "{id}: {messages:?}");
        assert!(messages[0].contains("Mit Lücke „ä“"), "{id}: {messages:?}");
        assert!(messages[1].contains("Snippet 3"), "{id}: {messages:?}");
        assert!(messages.iter().all(|m| !m.contains("sk-TEST-PB")));
    }
    assert!(placeholder_warning(&config(Vec::new())).is_empty());
}

/// Seite mit drei Abschnitten und einer Navigation, die nicht zum Hauptinhalt gehört.
fn page(sections: &[(&str, String)]) -> String {
    let body: String = sections
        .iter()
        .map(|(h, p)| format!("<h2>{h}</h2><p>{p}</p>"))
        .collect();
    format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Passagen</title></head><body>\
         <nav><a href=\"/x\">MARK-NAV</a></nav><main>{body}</main><footer>MARK-FOOTER</footer></body></html>"
    )
}

/// Server auf dem eigenen Rechner: `GET` liefert die Seite, `POST` je Eingabetext einen Vektor `[laufende Nummer, Zeichenzahl]`.
struct Server {
    origin: String,
    bodies: Arc<Mutex<Vec<Value>>>,
}

async fn serve(html: String) -> Server {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let bodies: Arc<Mutex<Vec<Value>>> = Arc::default();
    let log = bodies.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let (log, html) = (log.clone(), html.clone());
            tokio::spawn(async move {
                let mut data = Vec::new();
                let mut chunk = [0u8; 16 * 1024];
                let end = loop {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    data.extend_from_slice(&chunk[..n]);
                    if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        break end;
                    }
                };
                let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                while data.len() < end + 4 + length {
                    let n = socket.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    data.extend_from_slice(&chunk[..n]);
                }
                let (kind, reply) = if head.starts_with("post") {
                    let body: Value = serde_json::from_slice(&data[end + 4..]).unwrap();
                    let texts: Vec<String> = match &body["input"] {
                        Value::Array(a) => {
                            a.iter().map(|t| t.as_str().unwrap().to_string()).collect()
                        }
                        other => vec![other.as_str().unwrap().to_string()],
                    };
                    log.lock().unwrap().push(body);
                    let rows: Vec<Value> = texts
                        .iter()
                        .enumerate()
                        .map(|(i, t)| json!({"object": "embedding", "index": i, "embedding": [i + 1, t.chars().count()]}))
                        .collect();
                    (
                        "application/json",
                        json!({"object": "list", "data": rows, "model": "m",
                               "usage": {"prompt_tokens": 1, "total_tokens": 1}})
                        .to_string(),
                    )
                } else {
                    ("text/html; charset=utf-8", html)
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    reply.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    Server { origin, bodies }
}

/// Führt `passage-embeddings` auf `html` aus; nur Schlüssel und Endpunkt sind angepasst.
async fn passages(html: String) -> (Vec<Value>, Vec<Value>) {
    let server = serve(html).await;
    let template = code("passage-embeddings");
    assert!(
        template.contains(OPENAI_EMBEDDINGS),
        "Endpunkt oben im Code"
    );
    let adapted = template.replace(PLACEHOLDER, "TEST-KEY").replace(
        OPENAI_EMBEDDINGS,
        &format!("{}/v1/embeddings", server.origin),
    );
    let cfg = config(vec![snippet("Passagen", adapted)]);
    let renderer = Renderer::launch(LaunchOpts::default())
        .await
        .expect("requires_chromium: install Chrome or set OPENSPIDER_CHROMIUM");
    let opts = RenderOpts {
        snippets: RunOptions::for_response(&cfg, true, 200, "text/html"),
        ajax_timeout_ms: 100,
        screenshots: false,
        ..RenderOpts::default()
    };
    let page = renderer
        .render(&format!("{}/passagen", server.origin), &opts)
        .await
        .unwrap();
    let result = &page.snippets[0];
    assert_eq!(result.error, None);
    let values = result
        .values
        .iter()
        .map(|v| serde_json::from_str(v.as_deref().expect("Wert")).expect("Objekt als JSON"))
        .collect();
    let bodies = server.bodies.lock().unwrap().clone();
    (values, bodies)
}

// spec: INTEG-069
// acceptance: independent
// Drei Abschnitte → drei Werte `{passage, heading, vector}` in Seitenreihenfolge, jeder mit seiner Überschrift und seinem Vektor;
// Navigation und Fußzeile gehen nicht hinaus.
#[tokio::test]
async fn requires_chromium_three_sections_give_three_passages() {
    let sections = [
        ("Zelte", "MARK-EINS Zelte halten Regen ab.".to_string()),
        ("Schlafsäcke", "MARK-ZWEI Schlafsäcke wärmen.".to_string()),
        ("Kocher", "MARK-DREI Kocher machen Wasser heiß.".to_string()),
    ];
    let (values, bodies) = passages(page(&sections)).await;
    assert_eq!(values.len(), 3, "{values:?}");
    for (value, (heading, text)) in values.iter().zip(&sections) {
        let mut keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, ["heading", "passage", "vector"]);
        assert_eq!(value["heading"], json!(heading));
        assert!(value["passage"].as_str().unwrap().contains(text.as_str()));
        assert_eq!(value["vector"].as_array().unwrap().len(), 2);
    }
    let vectors: std::collections::BTreeSet<String> =
        values.iter().map(|v| v["vector"].to_string()).collect();
    assert_eq!(vectors.len(), 3, "je Passage ein eigener Vektor");
    let sent = format!("{bodies:?}");
    assert!(sent.contains("MARK-EINS") && sent.contains("MARK-DREI"));
    assert!(!sent.contains("MARK-NAV") && !sent.contains("MARK-FOOTER"));
}

// spec: INTEG-069
// acceptance: independent
// Ein langer Abschnitt ergibt mehrere Passagen mit höchstens 1.000 Zeichen; kein Wort geht verloren, die Überschrift bleibt.
#[tokio::test]
async fn requires_chromium_long_sections_are_split_at_1000_characters() {
    let words: Vec<String> = (0..500).map(|i| format!("Wört{i}")).collect();
    let (values, _) = passages(page(&[("Lang", words.join(" "))])).await;
    assert!(values.len() > 1, "{}", values.len());
    let mut found = String::new();
    for v in &values {
        let passage = v["passage"].as_str().unwrap();
        assert!(passage.chars().count() <= 1_000);
        assert_eq!(v["heading"], json!("Lang"));
        found.push_str(passage);
        found.push(' ');
    }
    let have: std::collections::BTreeSet<&str> = found.split_whitespace().collect();
    for w in &words {
        assert!(have.contains(w.as_str()), "{w} fehlt");
    }
}
