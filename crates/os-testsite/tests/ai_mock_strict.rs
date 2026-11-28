//! Selbsttests des ai-mock: Ablehnungen wie bei den echten APIs (Live-Probe Q00b vom 25.11.2026, „Nötige Nachträge“,
//! Absatz „Mock“; M4-N01 Auflage B3). Der Mock ist damit nicht nachsichtiger als die APIs bei Formen, die ein Adapter
//! nie senden darf.
mod common;
use common::Resp;
use os_testsite::mocks::{ai::AiMock, MockServer};
use serde_json::{json, Value};
use tokio::{io::AsyncWriteExt, net::TcpStream};

async fn server() -> (AiMock, MockServer) {
    let mock = AiMock::fixtures().unwrap();
    let s = MockServer::start(mock.registrations()).await.unwrap();
    (mock, s)
}

async fn post(server: &MockServer, path: &str, body: &Value) -> Resp {
    let body = body.to_string();
    let mut stream = TcpStream::connect(server.addr()).await.unwrap();
    let head = format!("POST {path} HTTP/1.1\r\nHost: mock.test\r\nConnection: close\r\nContent-Type: application/json\r\nAuthorization: Bearer fixture-secret\r\nx-api-key: fixture-anthropic-secret\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body.as_bytes()).await.unwrap();
    let (raw, err) = common::read_all(&mut stream).await;
    assert!(err.is_none(), "{err:?}");
    common::parse(&raw).unwrap()
}

fn json_of(r: &Resp) -> Value {
    serde_json::from_slice(&r.body).unwrap()
}

fn anthropic_body(model: &str, thinking: &str) -> Value {
    json!({"model":model,"max_tokens":200,"thinking":{"type":thinking},
        "messages":[{"role":"user","content":"Seite MOCK-ID:home"}]})
}

// spec: AI-002 [M4]
// spec: INTEG-019 [M4]
// Anthropic: `thinking.type = "disabled"` an ein Modell mit `thinking.types.disabled.supported = false` (Mock-Modell B)
// → 400 `invalid_request_error` mit dem Hinweis auf `adaptive` + `effort` (Form der Probe, A7); an Modell A (abschaltbar)
// und mit `adaptive` an Modell B → 200.
#[tokio::test]
async fn anthropic_disabled_thinking_is_rejected_for_a_model_without_disabled() {
    let (_, s) = server().await;
    let r = post(
        &s,
        "/anthropic/v1/messages",
        &anthropic_body("mock-claude-b", "disabled"),
    )
    .await;
    assert_eq!(r.status, 400);
    let body = json_of(&r);
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "invalid_request_error");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("thinking.type.disabled"), "{message}");
    assert!(message.contains("thinking.type.adaptive"), "{message}");
    assert!(message.contains("output_config.effort"), "{message}");

    for (model, thinking) in [("mock-claude", "disabled"), ("mock-claude-b", "adaptive")] {
        let r = post(
            &s,
            "/anthropic/v1/messages",
            &anthropic_body(model, thinking),
        )
        .await;
        assert_eq!(r.status, 200, "{model} {thinking}");
        assert_eq!(json_of(&r)["stop_reason"], "end_turn");
    }
}

// spec: AI-003 [M4]
// spec: INTEG-019 [M4]
// OpenAI Responses: `reasoning.effort` außerhalb der Werteliste des Modells (`minimal` für `gpt-6-luna`) → 400
// `unsupported_value` mit der Liste; ein unbekannter Wert (`off`) → 400 `invalid_value`; jeweils `param =
// reasoning.effort`. Werte der Liste (z. B. `none`, `xhigh`) → 200.
#[tokio::test]
async fn responses_reasoning_effort_outside_the_model_list_is_rejected() {
    let (_, s) = server().await;
    let body = |effort: &str| {
        json!({"model":"gpt-6-luna","input":"Seite MOCK-ID:home","store":false,
            "max_output_tokens":200,"reasoning":{"effort":effort}})
    };
    let r = post(&s, "/openai/v1/responses", &body("minimal")).await;
    assert_eq!(r.status, 400);
    let e = &json_of(&r)["error"];
    assert_eq!(e["code"], "unsupported_value");
    assert_eq!(e["type"], "invalid_request_error");
    assert_eq!(e["param"], "reasoning.effort");
    assert_eq!(
        e["message"],
        "Unsupported value: 'minimal' is not supported with the 'gpt-6-luna' model. Supported values are: 'none', 'low', 'medium', 'high', 'xhigh', and 'max'."
    );

    let r = post(&s, "/openai/v1/responses", &body("off")).await;
    assert_eq!(r.status, 400);
    let e = &json_of(&r)["error"];
    assert_eq!(e["code"], "invalid_value");
    assert_eq!(e["param"], "reasoning.effort");

    for effort in ["none", "low", "xhigh", "max"] {
        let r = post(&s, "/openai/v1/responses", &body(effort)).await;
        assert_eq!(r.status, 200, "{effort}");
        assert_eq!(json_of(&r)["status"], "completed", "{effort}");
    }
}

// spec: AI-004 [M4]
// spec: INTEG-019 [M4]
// OpenAI Decisions: Parameter `store` (auch `false`) → 400 `unknown_parameter` mit `param = store`; ohne `store` → 200.
#[tokio::test]
async fn decisions_reject_the_store_parameter() {
    let (mock, s) = server().await;
    let question = json!([{"name":"soft_404","type":"predicate","instructions":"Soft 404?"}]);
    for store in [json!(false), json!(true)] {
        let r = post(
            &s,
            "/openai/v1/decisions",
            &json!({"model":"gpt-6-luna","input":"Seite","questions":question,"store":store}),
        )
        .await;
        assert_eq!(r.status, 400, "{store}");
        let e = &json_of(&r)["error"];
        assert_eq!(e["code"], "unknown_parameter");
        assert_eq!(e["param"], "store");
        assert_eq!(e["type"], "invalid_request_error");
        assert_eq!(e["message"], "Unknown parameter: 'store'.");
    }
    let r = post(
        &s,
        "/openai/v1/decisions",
        &json!({"model":"gpt-6-luna","input":"Seite","questions":question}),
    )
    .await;
    assert_eq!(r.status, 200);
    assert_eq!(json_of(&r)["answers"][0]["name"], "soft_404");
    assert_eq!(mock.requests().len(), 3);
}
