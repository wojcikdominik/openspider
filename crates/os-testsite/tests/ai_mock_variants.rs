//! Selbsttests des ai-mock zu den Abweichungen von 08, die M4-N01 (Auflage B6) additiv ergänzt: `/key`-Varianten
//! (AI-005, Testfixture) und die ältere OpenAI-Kontingentform (AI-003).
mod common;
use common::Resp;
use os_testsite::mocks::{ai::AiMock, MockServer};
use serde_json::{json, Value};
use tokio::{io::AsyncWriteExt, net::TcpStream};

async fn server() -> MockServer {
    let mock = AiMock::fixtures().unwrap();
    MockServer::start(mock.registrations()).await.unwrap()
}

async fn call(server: &MockServer, method: &str, path: &str, scenario: &str, body: &str) -> Resp {
    let mut stream = TcpStream::connect(server.addr()).await.unwrap();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: mock.test\r\nConnection: close\r\nContent-Type: application/json\r\nAuthorization: Bearer fixture-secret\r\nX-Scenario: {scenario}\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body.as_bytes()).await.unwrap();
    let (raw, err) = common::read_all(&mut stream).await;
    assert!(err.is_none(), "{err:?}");
    common::parse(&raw).unwrap()
}

fn json_of(r: &Resp) -> Value {
    serde_json::from_slice(&r.body).unwrap()
}

// spec: AI-005 [M4]
// spec: INTEG-019 [M4]
// `/key`-Varianten: periodisches Limit (`limit = 10`, `usage = 42.00`, `limit_remaining = 5.80`, `limit_reset =
// "monthly"`) und ohne Limit (`limit = null`, `limit_remaining = null`); ohne Szenario die bisherige Antwort.
#[tokio::test]
async fn openrouter_key_variants_with_periodic_limit_and_without_limit() {
    let s = server().await;
    let key = "/openrouter/api/v1/key";
    let periodic = json_of(&call(&s, "GET", key, "key-periodic", "").await);
    let d = &periodic["data"];
    assert_eq!(d["limit"], json!(10));
    assert_eq!(d["limit_remaining"], json!(5.8));
    assert_eq!(d["limit_reset"], json!("monthly"));
    assert_eq!(d["usage"], json!(42.0));
    for field in ["usage_daily", "usage_weekly", "usage_monthly"] {
        assert!(d[field].is_number(), "{field}");
    }
    let unlimited = json_of(&call(&s, "GET", key, "key-unlimited", "").await);
    assert!(unlimited["data"]["limit"].is_null());
    assert!(unlimited["data"]["limit_remaining"].is_null());
    let plain = json_of(&call(&s, "GET", key, "ok", "").await);
    assert_eq!(plain["data"]["limit"], json!(100));
    assert_eq!(plain["data"]["limit_remaining"], json!(90));
}

// spec: AI-003 [M4]
// spec: INTEG-019 [M4]
// Ältere Kontingentform: HTTP 429 mit `error.code = "insufficient_quota"` (ohne `type = insufficient_quota`); die
// dokumentierte Form `insufficient-quota` bleibt unverändert.
#[tokio::test]
async fn openai_legacy_quota_form() {
    let s = server().await;
    let body = json!({"model":"gpt-6-luna","input":"x"}).to_string();
    let r = call(
        &s,
        "POST",
        "/openai/v1/responses",
        "insufficient-quota-legacy",
        &body,
    )
    .await;
    assert_eq!(r.status, 429);
    let e = &json_of(&r)["error"];
    assert_eq!(e["code"], "insufficient_quota");
    assert_ne!(e["type"], "insufficient_quota");
    let r = call(
        &s,
        "POST",
        "/openai/v1/responses",
        "insufficient-quota",
        &body,
    )
    .await;
    assert_eq!(r.status, 429);
    let e = &json_of(&r)["error"];
    assert_eq!(e["type"], "insufficient_quota");
    assert_eq!(e["code"], "credit_balance_exhausted");
}
