//! Eigene Endpunkte (04 INTEG-161, Nachtrag 22.12.2026): Prüfung der Definition, Netzregel, Schlüsselbindung, Adapter,
//! Verbinden, Fähigkeiten prüfen und Embeddings. Gegenstelle ist der ai-mock (`/compat`), Namen löst ein Testauflöser.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
mod custom_support;

use std::collections::BTreeMap;

use custom_support::*;
use os_ai::adapters::custom::{strip_fence, CHECK_CAPABILITIES_HINT};
use os_ai::catalog::{plan_task, ModelRef, TaskDefaults, TaskSettings, TaskType};
use os_ai::custom::probe::{check_capabilities, connect, ConnectError, MAX_CHECK_REQUESTS};
use os_ai::custom::{origin_of, usable, validate, validate_among, EndpointExt};
use os_ai::embeddings::{embed_texts, EmbeddingSettings, NoEmbeddingCache};
use os_ai::keys::custom::{account, CustomSecrets};
use os_ai::keys::{AiKeyStore, KeySource};
use os_ai::limits::{Limiter, TokioClock, TransportCause};
use os_ai::provider::{AiProvider, Input, ProviderError, Request};
use os_fetch::secrets::{MemorySecretStore, SecretStore};
use os_model::ai::AiStatus;
use os_model::config::{
    AiAppSettings, CustomBilling, CustomEndpoint, CustomHeader, CustomLimitParam, StructuredMode,
};
use rs::Mock;
use serde_json::json;
use std::sync::Arc;

fn request(e: &CustomEndpoint, model: &str) -> Request {
    let found = e
        .available()
        .into_iter()
        .find(|m| m.model.id == model)
        .unwrap()
        .model;
    Request {
        model: found,
        required: Default::default(),
        input: vec![Input::Text {
            text: "Seite".into(),
        }],
        instructions: "Return JSON".into(),
        questions: vec![],
        response_schema: Some(json!({
            "type": "object",
            "properties": {"ok": {"type": "boolean"}},
            "required": ["ok"],
            "additionalProperties": false
        })),
        max_tokens: Some(50),
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    }
}

fn with_key(e: &CustomEndpoint) -> AiKeyStore {
    let store = keys();
    store
        .save_custom(e, Some(KEY), &BTreeMap::new(), true)
        .unwrap();
    store
}

fn codes(e: &CustomEndpoint) -> Vec<(String, &'static str)> {
    validate(e).into_iter().map(|x| (x.field, x.code)).collect()
}

// spec: INTEG-161
#[test]
fn address_and_paths_are_checked_per_field() {
    for url in [
        "https://gateway.example.test/openai/v1",
        "http://localhost:1234/v1",
        "http://[::1]:8080",
        "https://h.example.test/@tenant/v1",
    ] {
        assert_valid(&endpoint("a", url, vec![]));
    }
    for (url, code) in [
        ("https://user:pass@h.example.test/v1", "url-userinfo"),
        ("https://user@h.example.test/v1", "url-userinfo"),
        ("https://@h.example.test/v1", "url-userinfo"),
        ("https://h.example.test/v1?x=1", "url-query"),
        ("https://h.example.test/v1#x", "url-fragment"),
        ("ftp://h.example.test/", "url-scheme"),
        ("file:///etc/passwd", "url-scheme"),
        ("h.example.test/v1", "url-invalid"),
        ("", "url-invalid"),
    ] {
        assert_eq!(
            codes(&endpoint("a", url, vec![])),
            [("baseUrl".to_string(), code)],
            "{url}"
        );
    }
    for path in [
        "//evil.test/x",
        "https://evil.test/x",
        "\\\\evil.test\\x",
        "/a b",
    ] {
        let e = CustomEndpoint {
            chat_path: path.into(),
            ..endpoint("a", "https://h.example.test/v1", vec![])
        };
        assert_eq!(codes(&e), [("chatPath".to_string(), "path-host")], "{path}");
    }
    // Ältere Azure-Form: Query und `{model}`, prozentkodiert ersetzt.
    let e = endpoint("a", "https://h.example.test", vec![]);
    let url = e
        .path_url(
            "/openai/deployments/{model}/chat/completions?api-version=X",
            "mein modell/1",
        )
        .unwrap();
    assert_eq!(
        url.as_str(),
        "https://h.example.test/openai/deployments/mein%20modell%2F1/chat/completions?api-version=X"
    );
}

// spec: INTEG-161
#[test]
fn identifiers_headers_and_count_are_limited() {
    for id in ["", "A", "a_b", "ä", &"x".repeat(33)] {
        assert_eq!(
            codes(&endpoint(id, "https://h.test", vec![])),
            [("id".to_string(), "id-invalid")]
        );
    }
    let header = |name: &str, secret| CustomHeader {
        name: name.into(),
        value: String::new(),
        secret,
    };
    for name in [
        "Host",
        "content-length",
        "Content-Type",
        "transfer-encoding",
        "Connection",
        "Cookie",
        "a b",
        "",
    ] {
        let e = CustomEndpoint {
            headers: vec![header(name, false)],
            ..endpoint("a", "https://h.test", vec![])
        };
        assert_eq!(codes(&e), [("headers.0".to_string(), "header-invalid")]);
    }
    // Wiederholung des Schlüssel-Headers.
    let e = CustomEndpoint {
        key_header: "api-key".into(),
        headers: vec![header("API-Key", true)],
        ..endpoint("a", "https://h.test", vec![])
    };
    assert_eq!(codes(&e), [("headers.0".to_string(), "header-duplicate")]);
    let e = CustomEndpoint {
        headers: (0..11).map(|i| header(&format!("x-{i}"), false)).collect(),
        ..endpoint("a", "https://h.test", vec![])
    };
    assert_eq!(codes(&e), [("headers".to_string(), "headers-count")]);
    // Der sechste Endpunkt und eine doppelte Kennung.
    let five: Vec<CustomEndpoint> = (0..5)
        .map(|i| endpoint(&format!("e{i}"), "https://h.test", vec![]))
        .collect();
    let refs: Vec<&CustomEndpoint> = five.iter().collect();
    let sixth = validate_among(&endpoint("e6", "https://h.test", vec![]), &refs);
    assert_eq!(sixth[0].code, "endpoint-count");
    let twice = validate_among(&endpoint("e0", "https://h.test", vec![]), &refs[..1]);
    assert_eq!(twice[0].code, "id-duplicate");
    // Von Hand geänderte Datei: Der ungültige Endpunkt entfällt mit Meldung ohne Adresse.
    let settings = AiAppSettings {
        custom_endpoints: vec![
            endpoint("ok", "https://h.test", vec![]),
            endpoint("bad", "https://user:geheim@h.test", vec![]),
        ],
        ..AiAppSettings::default()
    };
    let (ok, notes) = usable(&settings);
    assert_eq!(ok.len(), 1);
    assert!(notes[0].contains("bad") && !notes[0].contains("geheim"));
}

// spec: INTEG-161
// spec: AI-001
#[test]
fn a_new_model_is_text_only_until_checked_and_the_user_statement_wins() {
    let mut e = endpoint("a", "https://h.test", vec![]);
    e.models.push(os_model::config::CustomModel {
        name: "gpt-6-luna-vision-embedding".into(),
        ..Default::default()
    });
    let models = e.available();
    assert_eq!(models.len(), 1);
    let caps = models[0].model.capabilities;
    assert!(caps.text && !caps.vision && !caps.embeddings && !caps.decisions && !caps.batch);
    assert!(!caps.local && !caps.prices_via_api);
    e.models[0].checked.vision = Some(true);
    assert!(e.available()[0].model.capabilities.vision);
    // Eigene Angabe nach positiver Prüfung: Bildaufgaben sind nicht zuweisbar.
    e.models[0].stated.vision = Some(false);
    let model = &e.available()[0].model;
    assert!(os_ai::catalog::validate_assignment(TaskType::SuggestAlt, model).is_err());
    assert!(os_ai::catalog::validate_assignment(TaskType::SuggestTitle, model).is_ok());
}

// spec: INTEG-161
// Tabelle der Adressen; je abgelehntem Fall 0 Verbindungen (der Fehler entsteht vor dem Senden).
#[tokio::test]
async fn http_is_only_allowed_to_loopback_and_private_networks() {
    let mock = Mock::start().await;
    let port = mock.addr().port();
    let names = Names::new(&[
        ("private.test", &["192.168.1.5"]),
        ("mixed.test", &["192.168.1.5", "203.0.113.10"]),
        ("public.test", &["203.0.113.10"]),
        ("compat.mock.test", &["127.0.0.1"]),
    ]);
    let blocked = |url: String| {
        let names = names.clone();
        async move {
            let e = endpoint("a", &url, vec![model("full", StructuredMode::Schema)]);
            let failure = adapter(&e, &keys(), names)
                .send(&request(&e, "full"), None)
                .await
                .unwrap_err();
            assert_eq!(failure.cause, Some(TransportCause::Connect), "{url}");
            assert!(failure.error.to_string().contains("http nur"), "{url}");
            assert_eq!(failure.http_status, None);
        }
    };
    for host in [
        "203.0.113.10",
        "100.64.0.1",
        "169.254.1.1",
        "[::ffff:203.0.113.10]",
        "[fe80::1]",
        "mixed.test",
        "public.test",
    ] {
        blocked(format!("http://{host}:{port}/v1")).await;
    }
    use os_ai::custom::net::{is_local_network, is_loopback};
    for ip in ["127.0.0.1", "127.8.8.8", "::1", "::ffff:127.0.0.1"] {
        assert!(is_loopback(ip.parse().unwrap()), "{ip}");
    }
    for ip in [
        "192.168.1.5",
        "10.0.0.1",
        "172.16.0.1",
        "172.31.255.255",
        "fd00::1",
        "fc00::1",
    ] {
        let ip = ip.parse().unwrap();
        assert!(is_local_network(ip) && !is_loopback(ip), "{ip}");
    }
    assert!(!is_local_network("172.32.0.1".parse().unwrap()));
    // Erlaubt und beantwortet; `https` braucht keine Netzprüfung.
    let e = endpoint(
        "a",
        &base(&mock, "compat.mock.test"),
        vec![model("full", StructuredMode::Schema)],
    );
    adapter(&e, &keys(), names.clone())
        .send(&request(&e, "full"), None)
        .await
        .unwrap();
    assert_eq!(compat(&mock).len(), 1);
    use os_ai::custom::net::{NetGuard, Reach};
    let url = |t: &str| endpoint("a", t, vec![]).url().unwrap();
    for (text, local_only, reach) in [
        ("https://public.test", false, Reach::Anywhere),
        ("http://public.test", false, Reach::LocalNetwork),
        ("https://public.test", true, Reach::Loopback),
    ] {
        let guard = NetGuard::for_url(&url(text), local_only, names.clone());
        assert_eq!(guard.reach(), reach);
    }
    let guard = NetGuard::for_url(&url("https://public.test"), false, names);
    assert!(guard.check(&url("https://public.test")).await.is_ok());
}

// spec: INTEG-161
// Beim Speichern privat, beim Lauf öffentlich: nichts geht hinaus. Auch der HTTP-Client selbst verbindet nicht, wenn sich
// die Auflösung zwischen Prüfung und Verbindung ändert.
#[tokio::test]
async fn a_rebound_name_sends_nothing() {
    let mock = Mock::start().await;
    let names = Names::mock();
    let e = endpoint(
        "a",
        &base(&mock, "a.compat.mock.test"),
        vec![model("full", StructuredMode::Schema)],
    );
    let a = adapter(&e, &keys(), names.clone());
    names.set("a.compat.mock.test", &["203.0.113.10"]);
    assert!(a.send(&request(&e, "full"), None).await.is_err());
    let guard = os_ai::custom::net::NetGuard::for_url(&e.url().unwrap(), false, names.clone());
    let error = guard
        .client()
        .get(e.base_url.clone())
        .send()
        .await
        .unwrap_err();
    assert!(error.is_connect());
    assert_eq!(compat(&mock).len(), 0);
}

// spec: INTEG-161
#[tokio::test]
async fn azure_forms_send_the_key_only_in_the_chosen_header() {
    let mock = Mock::start().await;
    let host = format!(
        "http://compat.mock.test:{}/compat/openai/v1",
        mock.addr().port()
    );
    let mut e = endpoint(
        "azure",
        &host,
        vec![model("mein-modell", StructuredMode::Schema)],
    );
    e.uses_key = true;
    e.key_header = "api-key".into();
    let store = with_key(&e);
    let a = adapter(&e, &store, Names::mock());
    a.send(&request(&e, "mein-modell"), None).await.unwrap();
    e.chat_path = "/openai/deployments/{model}/chat/completions?api-version=X".into();
    let a = adapter(&e, &store, Names::mock());
    a.send(&request(&e, "mein-modell"), None).await.unwrap();
    let log = compat(&mock);
    assert_eq!(log[0].path, "/compat/openai/v1/chat/completions");
    assert_eq!(
        log[1].path,
        "/compat/openai/v1/openai/deployments/mein-modell/chat/completions?api-version=X"
    );
    for r in &log {
        assert!(r.headers.contains_key("api-key") && !r.headers.contains_key("authorization"));
        assert!(r.body.contains("\"model\":\"mein-modell\""));
        assert!(!r.body.contains(KEY));
    }
}

// spec: INTEG-161
#[tokio::test]
async fn without_a_key_no_authorization_header_and_no_keychain_access() {
    struct NoAccess;
    impl os_fetch::secrets::SecretStore for NoAccess {
        fn get(&self, id: &str) -> Option<String> {
            panic!("Schlüsselbund gelesen: {id}")
        }
    }
    impl os_fetch::secrets::SecretStoreMut for NoAccess {
        fn set(&self, _: &str, _: &str) -> Result<(), os_fetch::secrets::SecretError> {
            panic!()
        }
        fn delete(&self, _: &str) -> Result<(), os_fetch::secrets::SecretError> {
            panic!()
        }
        fn backend(&self) -> os_fetch::secrets::SecretBackend {
            os_fetch::secrets::SecretBackend::Memory
        }
    }
    let mock = Mock::start().await;
    let e = endpoint(
        "lm",
        &base(&mock, "compat.mock.test"),
        vec![model("full", StructuredMode::Schema)],
    );
    let store = AiKeyStore::with_env(Arc::new(NoAccess), Arc::new(|_| None));
    adapter(&e, &store, Names::mock())
        .send(&request(&e, "full"), None)
        .await
        .unwrap();
    assert!(!compat(&mock)[0].headers.contains_key("authorization"));
}

// spec: INTEG-161
#[test]
fn keys_are_bound_to_the_origin() {
    let memory = Arc::new(MemorySecretStore::default());
    let store = AiKeyStore::with_env(memory.clone(), Arc::new(|_| None));
    let mut e = endpoint("gw", "https://a.compat.mock.test/v1", vec![]);
    e.uses_key = true;
    e.headers = vec![CustomHeader {
        name: "X-Tenant".into(),
        value: String::new(),
        secret: true,
    }];
    assert_eq!(store.resolve_custom(&e), CustomSecrets::Missing);
    let headers = BTreeMap::from([("X-Tenant".to_string(), "tenant-secret-1".to_string())]);
    store.save_custom(&e, Some(KEY), &headers, true).unwrap();
    let stored: serde_json::Value =
        serde_json::from_str(&memory.get(&account("gw")).unwrap()).unwrap();
    assert_eq!(
        stored,
        json!({"origin": "https://a.compat.mock.test", "key": KEY, "headers": {"x-tenant": "tenant-secret-1"}})
    );
    assert!(store.resolve_custom(&e).is_ready());
    assert!(!format!("{:?}", store.resolve_custom(&e)).contains("TEST"));
    // Nur der Pfad geändert → keine neue Eingabe; gleicher Ursprung in anderer Schreibweise ebenso.
    e.base_url = "https://A.compat.mock.test:443/anderer/pfad".into();
    assert!(store.resolve_custom(&e).is_ready());
    for other in [
        "https://b.compat.mock.test/v1",
        "http://a.compat.mock.test/v1",
        "https://a.compat.mock.test:8443/v1",
    ] {
        e.base_url = other.into();
        assert_eq!(
            store.resolve_custom(&e),
            CustomSecrets::OriginChanged,
            "{other}"
        );
    }
    // Erneute Eingabe nur des Schlüssels: Der Headerwert des alten Ursprungs wird nicht übernommen.
    e.base_url = "https://b.compat.mock.test/v1".into();
    store
        .save_custom(&e, Some("sk-new-key-123456"), &BTreeMap::new(), true)
        .unwrap();
    assert_eq!(store.resolve_custom(&e), CustomSecrets::Missing);
    store.save_custom(&e, None, &headers, true).unwrap();
    assert!(store.resolve_custom(&e).is_ready());
    store.remove_custom("gw").unwrap();
    assert_eq!(memory.get(&account("gw")), None);
}

// spec: INTEG-161
#[test]
fn environment_keys_need_the_matching_origin() {
    let mut e = endpoint("my-gw", "https://a.compat.mock.test/v1", vec![]);
    e.uses_key = true;
    let key = ("OPENSPIDER_AI_KEY_CUSTOM_MY_GW", KEY);
    let origin = "OPENSPIDER_AI_ORIGIN_CUSTOM_MY_GW";
    for env in [
        vec![key],
        vec![key, (origin, "https://b.compat.mock.test")],
        vec![key, (origin, "")],
    ] {
        assert_eq!(
            keys_with_env(&env).resolve_custom(&e),
            CustomSecrets::Missing
        );
    }
    match keys_with_env(&[key, (origin, "https://a.compat.mock.test/")]).resolve_custom(&e) {
        CustomSecrets::Ready { key, source, .. } => {
            assert_eq!(key.unwrap().expose(), KEY);
            assert_eq!(source, Some(KeySource::Environment));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(origin_of("http://h.test:80/x"), "http://h.test");
}

// spec: INTEG-161
#[tokio::test]
async fn redirects_are_final_and_reach_no_second_host() {
    let mock = Mock::start().await;
    let names = Names::mock();
    let e = endpoint(
        "a",
        &base(&mock, "a.compat.mock.test"),
        vec![model("full", StructuredMode::Schema)],
    );
    mock.scenario("compat", "redirect-307", 1).await;
    let failure = adapter(&e, &keys(), names.clone())
        .send(&request(&e, "full"), None)
        .await
        .unwrap_err();
    assert!(!failure.is_transient());
    assert_eq!(
        failure.error.status().unwrap().to_string(),
        "Error: 307 Weiterleitung nicht erlaubt"
    );
    assert_eq!(compat(&mock).len(), 1);
    let asked = names.asked.lock().unwrap();
    assert!(!asked.iter().any(|h| h == "b.compat.mock.test"));
}

// spec: INTEG-161
// spec: AI-009
#[tokio::test]
async fn echoed_secrets_are_masked_in_every_text() {
    let mock = Mock::start().await;
    let secret = "tenant-secret-value-9876";
    let mut e = endpoint(
        "a",
        &base(&mock, "compat.mock.test"),
        vec![model("full", StructuredMode::Schema)],
    );
    e.uses_key = true;
    e.headers = vec![CustomHeader {
        name: "x-tenant".into(),
        value: String::new(),
        secret: true,
    }];
    let store = keys();
    let headers = BTreeMap::from([("x-tenant".to_string(), secret.to_string())]);
    store.save_custom(&e, Some(KEY), &headers, true).unwrap();
    let a = adapter(&e, &store, Names::mock());
    mock.scenario("compat", "echo-secrets", 2).await;
    let failure = a.send(&request(&e, "full"), None).await.unwrap_err();
    let connect = connect(&a).await.unwrap_err();
    for text in [format!("{failure:?}"), format!("{connect:?}")] {
        assert!(text.contains("rejected"), "{text}");
        assert!(!text.contains(KEY) && !text.contains(secret), "{text}");
    }
    assert!(!format!("{a:?}").contains(KEY));
}

// spec: AI-021
// spec: AI-001
#[tokio::test]
async fn structured_output_follows_the_declared_mode_with_the_same_result() {
    let mock = Mock::start().await;
    let e = endpoint(
        "a",
        &base(&mock, "compat.mock.test"),
        vec![
            model("full", StructuredMode::Schema),
            model("json-only", StructuredMode::Json),
            model("text-only", StructuredMode::None),
        ],
    );
    let a = adapter(&e, &keys(), Names::mock());
    for (id, format) in [
        ("full", Some("json_schema")),
        ("json-only", Some("json_object")),
        ("text-only", None),
    ] {
        let response = a.execute(request(&e, id)).await.unwrap();
        assert_eq!(response.content, Some(json!({"ok": true})), "{id}");
        assert_eq!(
            response.provider_request_id.as_deref(),
            Some("req_compat_mock")
        );
        assert!(response.usage.input_tokens.is_some() && response.usage.reasoning_tokens.is_none());
        let body: serde_json::Value =
            serde_json::from_str(&compat(&mock).last().unwrap().body).unwrap();
        assert_eq!(
            body.pointer("/response_format/type")
                .and_then(|v| v.as_str()),
            format
        );
        let system = body["messages"][0]["content"].as_str().unwrap();
        assert_eq!(
            system.contains("additionalProperties"),
            format != Some("json_schema")
        );
        assert!(body.get("reasoning").is_none() && body.get("reasoning_effort").is_none());
    }
    // Falsch gesetztes `schema`: 400 mit Hinweis, kein stiller Wechsel.
    let wrong = endpoint(
        "a",
        &e.base_url,
        vec![model("json-only", StructuredMode::Schema)],
    );
    let before = compat(&mock).len();
    let failure = adapter(&wrong, &keys(), Names::mock())
        .send(&request(&wrong, "json-only"), None)
        .await
        .unwrap_err();
    assert!(
        matches!(&failure.error, ProviderError::Http { status: 400, message } if message.contains(CHECK_CAPABILITIES_HINT))
    );
    assert_eq!(compat(&mock).len(), before + 1);
}

// spec: AI-021
#[test]
fn only_one_enclosing_code_fence_is_removed() {
    for text in [
        "```json\n{\"a\":1}\n```",
        "```\n{\"a\":1}\n```",
        "  {\"a\":1}\n",
    ] {
        assert_eq!(strip_fence(text), "{\"a\":1}");
    }
    for text in [
        "Antwort: ```json\n{}\n```",
        "```json\n{}\n``` fertig",
        "```yaml\na: 1\n```",
        "```{}```",
    ] {
        assert_eq!(strip_fence(text), text);
    }
}

// spec: INTEG-161
#[tokio::test]
async fn error_cases_map_to_the_shared_status_values() {
    let mock = Mock::start().await;
    let e = endpoint(
        "a",
        &base(&mock, "compat.mock.test"),
        vec![model("full", StructuredMode::Schema)],
    );
    for (scenario, status) in [
        ("html-200", AiStatus::InvalidOutput),
        ("output-limit", AiStatus::OutputLimitReached),
        ("insufficient-quota", AiStatus::QuotaExceeded),
    ] {
        let a = adapter(&e, &keys(), Names::mock());
        mock.scenario("compat", scenario, 1).await;
        let error = a.execute(request(&e, "full")).await.unwrap_err();
        assert_eq!(error.status(), Some(status), "{scenario}");
        assert_eq!(a.quota().is_tripped(), scenario == "insufficient-quota");
    }
    for scenario in ["refusal", "refusal-filter-only"] {
        mock.scenario("compat", scenario, 1).await;
        let a = adapter(&e, &keys(), Names::mock());
        assert!(a.execute(request(&e, "full")).await.unwrap().refusal);
    }
    // Ein anderes 429 ist vorübergehend; 401 sperrt den Endpunkt für den Lauf.
    let a = adapter(&e, &keys(), Names::mock());
    mock.scenario("compat", "429", 1).await;
    let limited = a.send(&request(&e, "full"), None).await.unwrap_err();
    assert!(limited.is_transient() && !a.quota().is_tripped());
    mock.scenario("compat", "401", 1).await;
    assert!(a.send(&request(&e, "full"), None).await.is_err());
    assert_eq!(a.rejection().unwrap().http_status, 401);
    // Ohne `usage` bleiben die Tokenfelder leer.
    mock.scenario("compat", "no-usage", 1).await;
    let reply = a.execute(request(&e, "full")).await.unwrap();
    assert_eq!(reply.usage, Default::default());
}

// spec: INTEG-161
#[tokio::test]
async fn connect_sends_exactly_one_request_and_names_the_reason() {
    let mock = Mock::start().await;
    let e = endpoint(
        "a",
        &base(&mock, "compat.mock.test"),
        vec![model("full", StructuredMode::Schema)],
    );
    let a = adapter(&e, &keys(), Names::mock());
    let list = connect(&a).await.unwrap().unwrap();
    assert!(list.contains(&"json-only".to_string()));
    assert_eq!(compat(&mock).len(), 1);
    // Ohne Pfad der Modellliste: ein kurzer Request mit dem ersten Modell, je nach Fähigkeit.
    for (m, path) in [
        (
            model("full", StructuredMode::None),
            "/compat/v1/chat/completions",
        ),
        (embedding_model("embed-only"), "/compat/v1/embeddings"),
    ] {
        let mut e = endpoint("a", &e.base_url, vec![m]);
        e.models_path = String::new();
        let before = compat(&mock).len();
        let a = adapter(&e, &keys(), Names::mock());
        assert_eq!(connect(&a).await, Ok(None));
        let log = compat(&mock);
        assert_eq!(log.len(), before + 1);
        assert_eq!(log.last().unwrap().path, path);
        mock.scenario("compat", "html-200", 1).await;
        assert_eq!(connect(&a).await, Err(ConnectError::NotCompatible));
    }
    mock.scenario("compat", "html-200", 1).await;
    assert_eq!(connect(&a).await, Err(ConnectError::NotCompatible));
    mock.scenario("compat", "models-404", 1).await;
    assert!(matches!(
        connect(&a).await,
        Err(ConnectError::ModelsNotFound { .. })
    ));
    let mut empty = endpoint("a", &e.base_url, vec![]);
    empty.models_path = String::new();
    let before = compat(&mock).len();
    let a = adapter(&empty, &keys(), Names::mock());
    assert_eq!(connect(&a).await, Err(ConnectError::NoModel));
    empty.uses_key = true;
    let a = adapter(&empty, &keys(), Names::mock());
    assert_eq!(connect(&a).await, Err(ConnectError::MissingKey));
    assert_eq!(compat(&mock).len(), before);
}

// spec: INTEG-161
#[tokio::test]
async fn capability_check_finds_the_profile_with_at_most_six_requests() {
    let mock = Mock::start().await;
    use StructuredMode::{Json, None as NoFormat, Schema};
    for (id, text, structured, vision, embeddings, limit) in [
        (
            "full",
            true,
            Schema,
            true,
            true,
            CustomLimitParam::MaxTokens,
        ),
        (
            "full-new",
            true,
            Schema,
            true,
            true,
            CustomLimitParam::MaxCompletionTokens,
        ),
        (
            "json-only",
            true,
            Json,
            false,
            false,
            CustomLimitParam::MaxTokens,
        ),
        (
            "text-only",
            true,
            NoFormat,
            false,
            false,
            CustomLimitParam::MaxTokens,
        ),
        (
            "embed-only",
            false,
            NoFormat,
            false,
            true,
            CustomLimitParam::MaxTokens,
        ),
    ] {
        let mut e = endpoint("a", &base(&mock, "compat.mock.test"), vec![]);
        e.models.push(os_model::config::CustomModel {
            name: id.into(),
            ..Default::default()
        });
        let before = compat(&mock).len();
        let a = adapter(&e, &keys(), Names::mock());
        assert_eq!(compat(&mock).len(), before, "vor dem Klick 0 Requests");
        let result = check_capabilities(&a, id).await.unwrap();
        let c = result.capabilities;
        assert_eq!(
            (c.text, c.structured, c.vision, c.embeddings),
            (Some(text), Some(structured), Some(vision), Some(embeddings)),
            "{id}"
        );
        assert_eq!(result.limit_param, limit, "{id}");
        let sent = u32::try_from(compat(&mock).len() - before).unwrap();
        assert_eq!(sent, result.requests);
        assert!(sent <= MAX_CHECK_REQUESTS, "{id}: {sent}");
    }
    // Ein Server, der das Schema übergeht, gilt nicht als fähig; ein Serverfehler ist keine Aussage.
    let e = endpoint(
        "a",
        &base(&mock, "compat.mock.test"),
        vec![model("full", Schema)],
    );
    let a = adapter(&e, &keys(), Names::mock());
    mock.scenario("compat", "500-always", 1).await;
    assert!(check_capabilities(&a, "full").await.is_err());
}

// spec: AI-008
// spec: INTEG-161
#[tokio::test]
async fn embeddings_fall_back_to_single_texts_and_check_count() {
    let mock = Mock::start().await;
    let limiter = Limiter::new(rs::limits(), Arc::new(TokioClock::new()));
    let e = endpoint(
        "emb",
        &base(&mock, "compat.mock.test"),
        vec![
            embedding_model("embed-single"),
            embedding_model("embed-only"),
        ],
    );
    let texts: Vec<String> = (0..10).map(|i| format!("Text {i}")).collect();
    let a = adapter(&e, &keys(), Names::mock());
    let provider = a.embeddings("embed-single");
    let settings = EmbeddingSettings::new("embed-single");
    let run = embed_texts(&provider, &limiter, &NoEmbeddingCache, &settings, &texts)
        .await
        .unwrap();
    assert!(run.results.iter().all(|r| r.vector.is_some()));
    assert_eq!(compat(&mock).len(), 11);
    // Zweites Bündel desselben Laufs: sofort einzeln.
    embed_texts(
        &provider,
        &limiter,
        &NoEmbeddingCache,
        &settings,
        &texts[..3],
    )
    .await
    .unwrap();
    assert_eq!(compat(&mock).len(), 14);
    // Falsche Anzahl: `Error: Invalid output` für den ganzen Request, keine Einzelversuche.
    mock.scenario("compat", "embedding-count", 1).await;
    let provider = a.embeddings("embed-only");
    let settings = EmbeddingSettings::new("embed-only");
    let run = embed_texts(&provider, &limiter, &NoEmbeddingCache, &settings, &texts)
        .await
        .unwrap();
    assert_eq!(compat(&mock).len(), 15);
    assert!(run
        .results
        .iter()
        .all(|r| r.status == AiStatus::InvalidOutput));
}

// spec: AI-011
#[test]
fn output_limit_and_fallback_follow_the_model_choice() {
    let defaults = TaskDefaults::bundled().unwrap();
    let mut e = endpoint(
        "test",
        "https://h.test",
        vec![model("m", StructuredMode::Schema)],
    );
    let settings = TaskSettings {
        model: Some(ModelRef::new(
            "custom:test",
            "m",
            os_ai::catalog::Endpoint::ChatCompletions,
        )),
        ..TaskSettings::default()
    };
    let states = |e: &CustomEndpoint| {
        let app = AiAppSettings {
            custom_endpoints: vec![e.clone()],
            ..AiAppSettings::default()
        };
        os_ai::custom::provider_states(&app, |_| true)
            .into_iter()
            .collect::<BTreeMap<_, _>>()
    };
    let plan = plan_task(TaskType::SuggestTitle, &settings, &defaults, &states(&e)).unwrap();
    let mut r = request(&e, "m");
    plan.apply_to(&mut r, None);
    assert_eq!(r.max_tokens, Some(5_120));
    e.models[0].limit_param = CustomLimitParam::MaxCompletionTokens;
    let body = adapter(&e, &keys(), Names::mock()).request_body(&r, None);
    assert_eq!(body["max_completion_tokens"], 5_120);
    assert!(body.get("max_tokens").is_none());
    // Nicht eingerichtete Kennung: `Error: Missing API key`, solange kein anderer Kandidat da ist.
    let missing = plan_task(
        TaskType::SuggestTitle,
        &settings,
        &defaults,
        &BTreeMap::new(),
    );
    assert_eq!(missing, Err(AiStatus::MissingApiKey));
    // Die ausgelieferten Standards nennen nie einen eigenen Endpunkt.
    for task in TaskType::ALL {
        let d = defaults.get(task);
        assert!(d
            .model
            .iter()
            .chain(&d.fallback)
            .all(|m| !os_ai::custom::is_custom(&m.provider)));
    }
}

// spec: AI-010
#[test]
fn the_bundled_price_table_never_applies() {
    use os_ai::cost::PriceSource;
    let mut e = endpoint(
        "p",
        "https://h.test",
        vec![model("gpt-6-luna", StructuredMode::Schema)],
    );
    let lookup = |e: &CustomEndpoint| {
        let settings = AiAppSettings {
            custom_endpoints: vec![e.clone()],
            ..AiAppSettings::default()
        };
        let table = os_ai::run::TablePrices::load().unwrap();
        os_ai::run::env::with_custom_prices(Arc::new(table), &settings).rates(
            "custom:p",
            "gpt-6-luna",
            "chat-completions",
        )
    };
    e.models[0].billing = None;
    assert_eq!(lookup(&e), None);
    e.models[0].billing = Some(CustomBilling::Price {
        input_per_million: "1".into(),
        output_per_million: "5".into(),
    });
    let rates = lookup(&e).unwrap();
    let cost = os_ai::cost::cost_of(
        &os_ai::cost::TokenCounts::plain(1_000, 200),
        os_ai::cost::FeeCounts::one_request(0),
        &rates,
        false,
    );
    assert_eq!((cost.cost.0, rates.source), (2_000, PriceSource::User));
    // Auf diesem Rechner ohne Eingabe kostenlos.
    e.models[0].billing = None;
    e.base_url = "http://127.0.0.1:1234/v1".into();
    assert_eq!(lookup(&e).unwrap().input_pico, 0);
    assert_eq!((e.effective_concurrency(), e.effective_timeout()), (1, 300));
    e.base_url = "http://192.168.1.5/v1".into();
    assert_eq!((e.effective_concurrency(), e.effective_timeout()), (2, 300));
    e.base_url = "https://h.test/v1".into();
    assert_eq!((e.effective_concurrency(), e.effective_timeout()), (2, 120));
}

// spec: INTEG-161
// Feste Anbieter: Eine Basis-URL aus den Einstellungen gilt im Release-Build nicht und wird gemeldet; Ollama behält seine.
#[test]
fn stored_base_urls_of_fixed_providers_are_ignored_in_release_builds() {
    use os_ai::run::env::{base_url_allowed, ignored_base_urls};
    for provider in ["openai", "anthropic", "openrouter", "gemini"] {
        assert!(!base_url_allowed(provider, false) && base_url_allowed(provider, true));
    }
    assert!(base_url_allowed("ollama", false));
    let mut settings = AiAppSettings::default();
    for p in ["openai", "ollama"] {
        settings.provider_endpoints.insert(
            p.into(),
            os_model::config::ProviderEndpoint {
                base_url: Some("https://fremd.example.test/v1".into()),
                ..Default::default()
            },
        );
    }
    let notes = ignored_base_urls(&settings, false);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("openai") && !notes[0].contains("fremd"));
    assert!(ignored_base_urls(&settings, true).is_empty());
}
