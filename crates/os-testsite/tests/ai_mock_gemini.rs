//! Selbsttest des Gemini-Mocks (`/gemini/v1beta/…`, INTEG-019 [M4], 08 Konventionen).
mod common;
use common::Resp;
use os_testsite::mocks::{ai::AiMock, MockServer};
use serde_json::{json, Value};
use tokio::{io::AsyncWriteExt, net::TcpStream};

const GENERATE: &str = "/gemini/v1beta/models/gemini-3.5-flash-lite:generateContent";

async fn call(server: &MockServer, method: &str, path: &str, scenario: &str, body: Value) -> Resp {
    let body = body.to_string();
    let mut stream = TcpStream::connect(server.addr()).await.unwrap();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: gemini.mock.test\r\nConnection: close\r\nContent-Type: application/json\r\nx-goog-api-key: fixture-gemini-secret\r\nX-Scenario: {scenario}\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body.as_bytes()).await.unwrap();
    let (raw, err) = common::read_all(&mut stream).await;
    assert!(err.is_none(), "{err:?}");
    common::parse(&raw).unwrap()
}
fn value(r: &Resp) -> Value {
    serde_json::from_slice(&r.body).unwrap()
}
async fn server() -> (AiMock, MockServer) {
    let mock = AiMock::fixtures().unwrap();
    let s = MockServer::start(mock.registrations()).await.unwrap();
    (mock, s)
}
fn prompt(text: &str) -> Value {
    json!({"contents": [{"role": "user", "parts": [{"text": text}]}]})
}

// spec: INTEG-019 [M4]
#[tokio::test]
async fn the_four_required_scenarios_answer_in_the_gemini_form() {
    let (mock, s) = server().await;
    for (scenario, status, name) in [
        ("ok", 200, None),
        ("empty", 200, None),
        ("4xx", 401, Some("UNAUTHENTICATED")),
        ("throttle", 429, Some("RESOURCE_EXHAUSTED")),
        ("key-invalid", 400, Some("INVALID_ARGUMENT")),
        ("402-prepay", 402, Some("RESOURCE_EXHAUSTED")),
    ] {
        let r = call(&s, "POST", GENERATE, scenario, prompt("Hallo")).await;
        assert_eq!(r.status, status, "{scenario}");
        if let Some(name) = name {
            let error = &value(&r)["error"];
            assert_eq!(error["status"], name, "{scenario}");
            assert_eq!(error["code"], status, "{scenario}");
        }
    }
    let log = serde_json::to_string(&mock.requests()).unwrap();
    assert!(!log.contains("fixture-gemini-secret"));
}

// spec: INTEG-019 [M4]
#[tokio::test]
async fn text_images_and_limits_are_counted() {
    let (_, s) = server().await;
    let mut body = prompt(&"x".repeat(40));
    body["contents"][0]["parts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"inlineData": {"mimeType": "image/png", "data": "AAAA"}}));
    body["systemInstruction"] = json!({"parts": [{"text": "abcd"}]});
    let answer = value(&call(&s, "POST", GENERATE, "reasoning=40", body.clone()).await);
    assert_eq!(answer["usageMetadata"]["promptTokenCount"], 11 + 85);
    assert_eq!(answer["usageMetadata"]["thoughtsTokenCount"], 40);
    assert_eq!(answer["candidates"][0]["finishReason"], "STOP");
    assert_eq!(
        answer["candidates"][0]["content"]["parts"][0]["thought"],
        true
    );
    body["generationConfig"] = json!({"maxOutputTokens": 1});
    let cut = value(&call(&s, "POST", GENERATE, "ok", body.clone()).await);
    assert_eq!(cut["candidates"][0]["finishReason"], "MAX_TOKENS");
    body["generationConfig"] = json!({"thinkingConfig": {"thinkingLevel": "XHIGH"}});
    let r = call(&s, "POST", GENERATE, "ok", body).await;
    assert_eq!(r.status, 400);
}

// spec: INTEG-019 [M4]
#[tokio::test]
async fn embeddings_are_deterministic_per_text_and_check_their_input() {
    let (_, s) = server().await;
    let path = "/gemini/v1beta/models/gemini-embedding-001:batchEmbedContents";
    let item = |text: &str, dims: u64| json!({"model": "models/gemini-embedding-001", "content": {"parts": [{"text": text}]}, "embedContentConfig": {"outputDimensionality": dims}});
    let r = value(
        &call(
            &s,
            "POST",
            path,
            "ok",
            json!({"requests": [item("a", 128), item("b", 128), item("a", 128)]}),
        )
        .await,
    );
    let v = r["embeddings"].as_array().unwrap();
    assert_eq!(v.len(), 3);
    assert_eq!(v[0], v[2]);
    assert_ne!(v[0], v[1]);
    assert_eq!(v[0]["values"].as_array().unwrap().len(), 128);
    for bad in [
        json!({"requests": [item("a", 5)]}),
        json!({"requests": [{"model": "models/other", "content": {"parts": [{"text": "a"}]}}]}),
        json!({"requests": []}),
    ] {
        assert_eq!(call(&s, "POST", path, "ok", bad).await.status, 400);
    }
    let one = "/gemini/v1beta/models/gemini-embedding-001:embedContent";
    let r = value(&call(&s, "POST", one, "ok", item("a", 128)).await);
    assert_eq!(r["embedding"]["values"].as_array().unwrap().len(), 128);
}

// spec: INTEG-019 [M4]
#[tokio::test]
async fn unknown_paths_and_methods_are_rejected() {
    let (_, s) = server().await;
    let list = value(
        &call(
            &s,
            "GET",
            "/gemini/v1beta/models?pageSize=1000",
            "ok",
            json!({}),
        )
        .await,
    );
    assert_eq!(list["models"].as_array().unwrap().len(), 4);
    for (method, path, status) in [
        ("POST", "/gemini/v1beta/models", 405),
        ("GET", GENERATE, 405),
        ("POST", "/gemini/v1beta/interactions", 404),
        ("POST", "/gemini/v1beta/models/x:unknown", 404),
    ] {
        let r = call(&s, method, path, "ok", prompt("x")).await;
        assert_eq!(r.status, status, "{method} {path}");
    }
}
