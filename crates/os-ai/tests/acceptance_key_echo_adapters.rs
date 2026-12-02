//! Unabhängige Abnahme `fix/ai-key-echo` (os-ai, Adapter): Ein Gegenüber auf Loopback spiegelt den Schlüssel in jeder
//! Form an jeder Stelle einer Antwort zurück; geprüft wird alles, was die Adapter verlassen kann – Ergebnis und Fehler
//! (`Debug` und `Display`), Request-ID, Refusal-Grund, Stoppgrund, Fehlercode, die Protokolldaten der Laufwege
//! (`RequestMeta` aus `run_structured`/`decide`) und die Sperrzustände der Adapter (`Debug`).
//!
//! Soll (nur aus der Spec): 08 AI-020, Nachtrag 01.12.2026 K4-102 – jeder Text, der von einem Anbieter stammt
//! (Fehlermeldung, Fehlercode, Request-ID, Refusal-Text, Transport- und Weiterleitungstext), ist beim Eintritt in
//! OpenSpider um den gesendeten Schlüssel bereinigt: ganz, mit Leerraum, nach `Bearer `, URL-kodiert, jedes Teilstück
//! ab 8 Zeichen → Maske nach INTEG-002; alle Anbieter, alle Fehlerwege. AI-009: kein Schlüssel in Logs, Protokoll usw.
//!
//! Formen außerhalb der Spec (Base64, Schreibweise, Teilstücke unter 8 Zeichen) und Stellen, deren Zugehörigkeit die
//! Spec offen lässt (regulärer Antworttext, Modellliste), prüfen die `#[ignore]`-Tests `beobachtung_*` (Bericht:
//! Beobachtungen, Unklarheit U-1).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "acceptance_key_echo_support/mod.rs"]
mod echo;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use echo::{
    models_ok, outside_forms, outside_leaks, redirect_loop, reply_for, spec_forms, spec_leak, Echo,
    Endpoint, Flavor, Form, Place, Reply, KEY_ANTHROPIC, KEY_OPENAI, KEY_OPENROUTER, OLLAMA_PASS,
    OLLAMA_USER, STATUSES,
};
use os_ai::adapters::anthropic::{AnthropicAdapter, AnthropicConfig, ApiKey as SharedKey};
use os_ai::adapters::ollama::{OllamaAdapter, OllamaConfig};
use os_ai::adapters::openai_decisions::{DecideOptions, DecisionInput, OpenAiDecisions, Question};
use os_ai::adapters::openai_responses::{
    ApiKey as OpenAiKey, OpenAiAccount, OpenAiConfig, OpenAiHttp, OpenAiResponses,
};
use os_ai::adapters::openrouter::{OpenRouterAdapter, OpenRouterConfig};
use os_ai::embeddings::openai::{OpenAiEmbeddings, OpenRouterEmbeddings};
use os_ai::embeddings::EmbeddingProvider;
use os_ai::limits::{BackoffPolicy, FixedJitter, Limiter, LimitsConfig, TokioClock};
use os_ai::provider::{AiProvider, Capabilities, CapabilitySource, Input, Model, Request};
use os_ai::schema::{RepairAttempts, ResponseSchema};
use serde_json::{json, Value};

/// Ziel eines Aufrufs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Anthropic,
    OpenRouter,
    Responses,
    Decisions,
    EmbeddingsOpenAi,
    EmbeddingsOpenRouter,
}

impl Target {
    fn key(self) -> &'static str {
        match self {
            Target::Anthropic => KEY_ANTHROPIC,
            Target::OpenRouter | Target::EmbeddingsOpenRouter => KEY_OPENROUTER,
            _ => KEY_OPENAI,
        }
    }
    fn flavor(self) -> Flavor {
        match self {
            Target::Anthropic => Flavor::Anthropic,
            Target::OpenRouter | Target::EmbeddingsOpenRouter => Flavor::OpenRouter,
            _ => Flavor::OpenAi,
        }
    }
    fn endpoint(self) -> Endpoint {
        match self {
            Target::Anthropic => Endpoint::Messages,
            Target::OpenRouter => Endpoint::ChatCompletions,
            Target::Responses => Endpoint::Responses,
            Target::Decisions => Endpoint::Decisions,
            Target::EmbeddingsOpenAi | Target::EmbeddingsOpenRouter => Endpoint::Embeddings,
        }
    }
    /// Erfolgsstellen (200), die die Spec nennt (Request-ID, Refusal-Text, Stopp-/Abbruchgrund als Code).
    fn success_places(self) -> Vec<Place> {
        match self {
            Target::Anthropic | Target::OpenRouter | Target::Responses => {
                vec![Place::BodyId, Place::Refusal, Place::StopReason]
            }
            Target::Decisions => vec![Place::BodyId, Place::Refusal],
            Target::EmbeddingsOpenAi | Target::EmbeddingsOpenRouter => vec![Place::BodyId],
        }
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

/// Limiter ohne Wiederholung und ohne Schutzschalter (ein Versuch je Aufruf, keine Wartezeit).
fn limiter() -> Limiter {
    let mut config = LimitsConfig {
        max_retries: 0,
        circuit_breaker: false,
        ..LimitsConfig::default()
    };
    config.backoff = BackoffPolicy {
        base: Duration::from_millis(1),
        factor: 2.0,
        cap: Duration::from_millis(4),
        jitter: 0.0,
    };
    Limiter::with_jitter(
        config,
        Arc::new(TokioClock::new()),
        Arc::new(FixedJitter(0.5)),
    )
}

fn caps(decisions: bool) -> Capabilities {
    Capabilities {
        text: !decisions,
        structured_output: !decisions,
        decisions,
        ..Capabilities::default()
    }
}

fn model(provider: &str, id: &str, endpoint: &str) -> Model {
    Model {
        provider: provider.into(),
        id: id.into(),
        endpoint: endpoint.into(),
        capabilities: caps(endpoint == "decisions"),
        capability_source: CapabilitySource::ModelCatalog,
        reasoning_levels: Vec::new(),
    }
}

fn schema() -> Value {
    json!({"type": "object", "properties": {"ok": {"type": "boolean"}}, "required": ["ok"],
        "additionalProperties": false})
}

fn question() -> Value {
    json!({"name": "q1", "type": "choice", "instructions": "Welche Art?",
        "choices": [{"value": "a", "description": "A"}, {"value": "b", "description": "B"}]})
}

fn request(model: Model) -> Request {
    let decisions = model.endpoint == "decisions";
    Request {
        model,
        required: caps(decisions),
        input: vec![Input::Text {
            text: "Seite über Wanderschuhe".into(),
        }],
        instructions: if decisions {
            String::new()
        } else {
            "Antworte als JSON.".into()
        },
        questions: if decisions {
            vec![question()]
        } else {
            Vec::new()
        },
        response_schema: (!decisions).then(schema),
        max_tokens: Some(64),
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    }
}

fn openai_http(echo: &Echo) -> OpenAiHttp {
    OpenAiHttp::new(
        client(),
        OpenAiConfig::new(OpenAiKey::new(KEY_OPENAI)).with_base_url(echo.url("/openai/v1")),
        OpenAiAccount::new(),
    )
}

fn anthropic(echo: &Echo) -> AnthropicAdapter {
    AnthropicAdapter::new(
        client(),
        AnthropicConfig::new(SharedKey::new(KEY_ANTHROPIC)).with_base_url(echo.url("/anthropic")),
    )
}

fn openrouter_config(echo: &Echo) -> OpenRouterConfig {
    OpenRouterConfig::new(SharedKey::new(KEY_OPENROUTER))
        .with_base_url(echo.url("/openrouter/api/v1"))
}

/// Ein Aufruf über alle Wege des Ziels (Einzelversuch und Laufweg); Rückgabe: alles, was den Adapter verlässt, als Text.
async fn call(target: Target, echo: &Echo) -> String {
    let mut out = Vec::<String>::new();
    match target {
        Target::Anthropic => {
            let a = anthropic(echo);
            let req = request(model("anthropic", "mock-claude", "messages"));
            let sent = a.send(&req, None).await;
            if let Err(e) = &sent {
                out.push(e.error.to_string());
            }
            out.push(format!("{sent:?}"));
            out.push(format!("{:?}", a.execute_detailed(req).await));
            out.push(format!(
                "{a:?} {:?} {:?}",
                a.quota().stop(),
                a.quota().rejection()
            ));
        }
        Target::OpenRouter => {
            let a = OpenRouterAdapter::new(client(), openrouter_config(echo));
            let req = request(model("openrouter", "echo/text", "chat-completions"));
            let sent = a.send(&req, None).await;
            if let Err(e) = &sent {
                out.push(e.error.to_string());
            }
            out.push(format!("{sent:?}"));
            out.push(format!("{:?}", a.execute_detailed(req).await));
            out.push(format!(
                "{a:?} {:?} {:?}",
                a.quota().stop(),
                a.quota().rejection()
            ));
        }
        Target::Responses => {
            let http = openai_http(echo);
            let r = OpenAiResponses::new(http.clone());
            let req = request(model("openai", "gpt-6-luna", "responses"));
            let detailed = r.execute_detailed(req.clone()).await;
            if let Err(e) = &detailed.result {
                out.push(e.to_string());
            }
            out.push(format!("{detailed:?}"));
            let l = limiter();
            let s = ResponseSchema::new(schema()).unwrap();
            let run = r
                .run_structured(&l, &req, &s, RepairAttempts::new(0).unwrap(), 10)
                .await;
            out.push(format!("{run:?}"));
            out.push(format!(
                "{r:?} {:?} {:?}",
                http.account().quota_stop(),
                http.account().rejection()
            ));
        }
        Target::Decisions => {
            let http = openai_http(echo);
            let d = OpenAiDecisions::new(http.clone());
            let req = request(model("openai", "gpt-6-luna", "decisions"));
            let detailed = d.execute_detailed(req).await;
            if let Err(e) = &detailed.result {
                out.push(e.to_string());
            }
            out.push(format!("{detailed:?}"));
            let q: Question = serde_json::from_value(question()).unwrap();
            let l = limiter();
            let run = d
                .decide(
                    &l,
                    &DecisionInput::text("Seite über Wanderschuhe"),
                    &[q],
                    &DecideOptions::default(),
                )
                .await;
            out.push(format!("{run:?}"));
            out.push(format!(
                "{d:?} {:?} {:?}",
                http.account().quota_stop(),
                http.account().rejection()
            ));
        }
        Target::EmbeddingsOpenAi => {
            let e = OpenAiEmbeddings::new(openai_http(echo));
            let r = e
                .embed(
                    "text-embedding-3-small",
                    &["Wanderschuhe".to_string()],
                    None,
                )
                .await;
            if let Err(f) = &r {
                out.push(f.error.to_string());
            }
            out.push(format!("{r:?} {e:?}"));
        }
        Target::EmbeddingsOpenRouter => {
            let e = OpenRouterEmbeddings::new(client(), openrouter_config(echo));
            let r = e
                .embed(
                    "openai/text-embedding-3-small",
                    &["Wanderschuhe".to_string()],
                    None,
                )
                .await;
            if let Err(f) = &r {
                out.push(f.error.to_string());
            }
            out.push(format!("{r:?} {e:?} {:?}", e.quota().stop()));
        }
    }
    out.join("\n")
}

/// Ein Fall der Matrix.
#[derive(Debug, Clone)]
struct Case {
    status: u16,
    place: Place,
    form: Form,
}

/// Name der zusammengefassten Form für Kopfzeilen (nur kopfzeilentaugliche Formen).
const HEADER_FORM: &str = "alle-kopfzeile";

/// Die Formen `forms` als zwei zusammengefasste Formen (Verschlankung 02.12.2026): eine mit allen Formen für JSON-Körper,
/// Text und Weiterleitungsziele, eine mit den kopfzeilentauglichen für Header. Jede Antwort prüft damit alle Formen an
/// derselben Codestelle.
fn grouped(name: &str, forms: &[Form]) -> Vec<Form> {
    vec![
        echo::combined(name, forms),
        echo::combined_header(HEADER_FORM, forms),
    ]
}

/// Fälle eines Ziels: jeder Status × jede Fehlerstelle, 200 mit kaputtem Inhalt, Weiterleitung, Kontingent und die
/// Erfolgsstellen. Header-Stellen und das Weiterleitungsziel mit der Kopfzeilen-Form, alle anderen mit der vollen Form.
fn cases(target: Target, forms: &[Form]) -> Vec<Case> {
    let mut out = Vec::new();
    for form in forms {
        let header_form = form.name == HEADER_FORM;
        let header_place = |p: Place| {
            matches!(
                p,
                Place::RequestIdHeader | Place::OtherHeaders | Place::RetryAfter | Place::Redirect
            )
        };
        let usable = |p: Place| header_place(p) == header_form;
        for status in STATUSES {
            for place in Place::ERRORS {
                let huge_case = matches!(status, 401 | 500);
                if !usable(place) || (place == Place::Huge && !huge_case) {
                    continue;
                }
                out.push(Case {
                    status,
                    place,
                    form: form.clone(),
                });
            }
        }
        for place in Place::BROKEN_200
            .into_iter()
            .chain([Place::Redirect, Place::Quota])
            .chain(target.success_places())
        {
            if usable(place) {
                out.push(Case {
                    status: 200,
                    place,
                    form: form.clone(),
                });
            }
        }
    }
    out
}

/// Ergebnis eines Ziels: Fälle, Treffer nach K4-102, Treffer außerhalb der Spec (Art → Fälle).
struct Outcome {
    cases: usize,
    leaks: Vec<String>,
    outside: BTreeMap<String, Vec<String>>,
}

async fn run_matrix(target: Target, forms: Vec<Form>, places_only: Option<&[Place]>) -> Outcome {
    let echo = Echo::start().await;
    let key = target.key();
    let mut outcome = Outcome {
        cases: 0,
        leaks: Vec::new(),
        outside: BTreeMap::new(),
    };
    let mut keys_seen = false;
    let all: Vec<Case> = match places_only {
        // Regulärer Antworttext: eine Erfolgsantwort je Form.
        Some(p) if p.contains(&Place::Answer) => forms
            .iter()
            .map(|f| Case {
                status: 200,
                place: Place::Answer,
                form: f.clone(),
            })
            .collect(),
        _ => cases(target, &forms),
    };
    for case in all {
        if places_only.is_some_and(|p| !p.contains(&case.place)) {
            continue;
        }
        let (flavor, endpoint) = (target.flavor(), target.endpoint());
        let c = case.clone();
        echo.clear();
        echo.set(move |seen, _| {
            if let Some(r) = redirect_loop(seen) {
                return r;
            }
            if seen.method == "GET" {
                return models_ok(flavor);
            }
            reply_for(flavor, endpoint, c.status, c.place, &c.form)
        });
        let text = call(target, &echo).await;
        keys_seen |= echo.seen().iter().any(|s| s.key().as_deref() == Some(key));
        outcome.cases += 1;
        let label = format!(
            "{target:?} {} {:?} {}",
            case.status, case.place, case.form.name
        );
        if let Some(w) = spec_leak(&text, key) {
            outcome.leaks.push(format!("{label}: Teilstück {w:?}"));
        }
        for kind in outside_leaks(&text, key) {
            outcome.outside.entry(kind).or_default().push(label.clone());
        }
    }
    assert!(
        keys_seen,
        "{target:?}: der Gegenüber hat den Schlüssel nie empfangen"
    );
    outcome
}

/// Kurzfassung der Treffer (gruppiert nach Stelle und Form), damit die Meldung lesbar bleibt.
fn summary(leaks: &[String]) -> String {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in leaks {
        let mut parts = l.splitn(4, ' ');
        let (target, status, place, rest) = (
            parts.next().unwrap_or(""),
            parts.next().unwrap_or(""),
            parts.next().unwrap_or(""),
            parts.next().unwrap_or(""),
        );
        let form = rest.split(':').next().unwrap_or("");
        groups
            .entry(format!("{target} {place}"))
            .or_default()
            .push(format!("{status}/{form}"));
    }
    groups
        .iter()
        .map(|(k, v)| {
            let mut statuses: Vec<&str> = v
                .iter()
                .map(|s| s.split('/').next().unwrap_or(""))
                .collect();
            statuses.sort();
            statuses.dedup();
            let mut forms: Vec<&str> = v
                .iter()
                .map(|s| s.split('/').nth(1).unwrap_or(""))
                .collect();
            forms.sort();
            forms.dedup();
            format!(
                "{k}: {} Fälle, Status {statuses:?}, Formen {forms:?}",
                v.len()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn assert_spec(target: Target) {
    let outcome = run_matrix(
        target,
        grouped("alle-K4-102", &spec_forms(target.key())),
        None,
    )
    .await;
    eprintln!(
        "KEY-ECHO-MATRIX {target:?}: {} Fälle (Formen nach K4-102), {} mit Schlüssel",
        outcome.cases,
        outcome.leaks.len()
    );
    if !outcome.leaks.is_empty() {
        eprintln!("KEY-ECHO-LEAKS {target:?}:\n{}", summary(&outcome.leaks));
    }
    assert!(
        outcome.leaks.is_empty(),
        "{target:?}: Schlüssel verlässt den Adapter ({} von {} Fällen):\n{}",
        outcome.leaks.len(),
        outcome.cases,
        summary(&outcome.leaks)
    );
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102: Anthropic (Messages) – jede Form nach K4-102 an jeder Stelle, alle Status der Matrix, 200 kaputt, Weiterleitung,
// Kontingent (402), Request-ID im Körper, Refusal-Grund (`stop_details`), Stoppgrund.
#[tokio::test]
async fn k4_102_anthropic_adapter_gibt_den_schluessel_nie_weiter() {
    assert_spec(Target::Anthropic).await;
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102: OpenRouter (Chat Completions) – wie oben; Refusal `message.refusal`, `finish_reason`, Antwort-`id`.
#[tokio::test]
async fn k4_102_openrouter_adapter_gibt_den_schluessel_nie_weiter() {
    assert_spec(Target::OpenRouter).await;
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102: OpenAI Responses – Einzelversuch (`execute_detailed`) und Laufweg (`run_structured`, `RequestMeta`);
// Refusal-Teil `refusal`, Abbruchgrund `incomplete_details.reason`, Antwort-`id` ohne `x-request-id`.
#[tokio::test]
async fn k4_102_openai_responses_gibt_den_schluessel_nie_weiter() {
    assert_spec(Target::Responses).await;
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102: OpenAI Decisions – Einzelversuch und Laufweg (`decide`, `RequestMeta`); Antworttyp `refusal` mit Text,
// Antwort-`id` ohne `x-request-id`.
#[tokio::test]
async fn k4_102_openai_decisions_gibt_den_schluessel_nie_weiter() {
    assert_spec(Target::Decisions).await;
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102: OpenAI Embeddings.
#[tokio::test]
async fn k4_102_openai_embeddings_geben_den_schluessel_nie_weiter() {
    assert_spec(Target::EmbeddingsOpenAi).await;
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102: OpenRouter Embeddings.
#[tokio::test]
async fn k4_102_openrouter_embeddings_geben_den_schluessel_nie_weiter() {
    assert_spec(Target::EmbeddingsOpenRouter).await;
}

/// Modelllisten und Kontostand: GET-Anfragen erhalten die gestörte Antwort.
async fn listing_text(which: &str, echo: &Echo) -> String {
    match which {
        "anthropic" => format!("{:?}", anthropic(echo).list_models().await),
        "openrouter" => {
            let a = OpenRouterAdapter::new(client(), openrouter_config(echo));
            format!("{:?} {:?}", a.list_models().await, a.key_balance().await)
        }
        "openai-responses" => {
            let r = OpenAiResponses::new(openai_http(echo));
            let models = r.list_models().await;
            let err = models
                .as_ref()
                .err()
                .map(|e| e.error.to_string())
                .unwrap_or_default();
            format!("{models:?} {err}")
        }
        _ => {
            let d = OpenAiDecisions::new(openai_http(echo));
            format!("{:?}", d.list_models().await)
        }
    }
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102 für die Modelllisten („Verbinden“, INTEG-001) und den OpenRouter-Kontostand (`/key`): Fehlerantworten mit dem
// Schlüssel an jeder Fehlerstelle, jeder Status der Matrix, Weiterleitung.
#[tokio::test]
async fn k4_102_modelllisten_und_kontostand_geben_den_schluessel_nie_weiter() {
    let echo = Echo::start().await;
    let mut leaks = Vec::new();
    let mut n = 0;
    for (which, flavor, key) in [
        ("anthropic", Flavor::Anthropic, KEY_ANTHROPIC),
        ("openrouter", Flavor::OpenRouter, KEY_OPENROUTER),
        ("openai-responses", Flavor::OpenAi, KEY_OPENAI),
        ("openai-decisions", Flavor::OpenAi, KEY_OPENAI),
    ] {
        for form in grouped("alle-K4-102", &spec_forms(key)) {
            let mut places: Vec<(u16, Place)> = Vec::new();
            for status in STATUSES {
                for place in [
                    Place::Message,
                    Place::ErrorType,
                    Place::ErrorCode,
                    Place::BodyRequestId,
                    Place::RequestIdHeader,
                    Place::PlainBody,
                    Place::Html,
                    Place::TruncatedJson,
                ] {
                    places.push((status, place));
                }
            }
            places.push((200, Place::Redirect));
            places.push((200, Place::PlainBody));
            for (status, place) in places {
                if form.name == HEADER_FORM
                    && !matches!(place, Place::RequestIdHeader | Place::Redirect)
                {
                    continue;
                }
                if matches!(place, Place::RequestIdHeader) && !form.header_safe() {
                    continue;
                }
                if place == Place::Redirect && form.raw().contains('\n') {
                    continue;
                }
                let f = form.clone();
                echo.set(move |seen, _| {
                    redirect_loop(seen)
                        .unwrap_or_else(|| reply_for(flavor, Endpoint::Models, status, place, &f))
                });
                let text = listing_text(which, &echo).await;
                n += 1;
                if let Some(w) = spec_leak(&text, key) {
                    leaks.push(format!(
                        "{which} {status} {place:?} {}: Teilstück {w:?}",
                        form.name
                    ));
                }
            }
        }
    }
    eprintln!(
        "KEY-ECHO-MATRIX Modelllisten: {n} Fälle, {} mit Schlüssel",
        leaks.len()
    );
    assert!(
        leaks.is_empty(),
        "Schlüssel in Modellliste/Kontostand:\n{}",
        summary(&leaks)
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Ollama: Zugangsdaten in der Server-URL

fn ollama_url(addr: &str) -> String {
    format!("http://{OLLAMA_USER}:{OLLAMA_PASS}@{addr}/ollama")
}

fn creds_in(text: &str) -> Vec<&'static str> {
    [OLLAMA_USER, OLLAMA_PASS]
        .into_iter()
        .filter(|c| text.contains(c))
        .collect()
}

async fn ollama_texts(adapter: &OllamaAdapter) -> String {
    let mut out = Vec::new();
    out.push(adapter.unreachable_message());
    match adapter.connect().await {
        Ok(m) => out.push(format!("{m:?}")),
        Err(e) => out.push(format!("{e} {e:?}")),
    }
    out.push(format!("{:?}", adapter.list_models().await));
    let req = request(model("ollama", "llama", "chat"));
    out.push(format!("{:?}", adapter.execute_detailed(req.clone()).await));
    out.push(format!("{:?}", adapter.send(&req, None).await));
    let exec = adapter.run(&limiter(), &req, None, 10).await;
    if let Err(e) = &exec.result {
        out.push(adapter.status_text(e));
        out.push(adapter.finalize(e.clone()).message);
    }
    out.push(format!("{:?}", exec.result));
    out.push(format!(
        "{:?}",
        adapter
            .embed("nomic-embed-text", &["Wanderschuhe".to_string()], None)
            .await
    ));
    out.join("\n")
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// Auftrag Punkt 4 (KEY-N1 d): Server-URL `http://user:pass@host` – weder bei nicht erreichbarem Server noch bei
// Fehlerantworten (500, HTML-Seite, Weiterleitungsschleife, abgebrochener Körper) erscheinen Benutzer oder Kennwort in
// Meldung, Fehler, Ergebnis oder Statustext.
#[tokio::test]
async fn ollama_zugangsdaten_der_server_url_erscheinen_in_keiner_meldung() {
    // Nicht erreichbar: freier Port ohne Server.
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().to_string()
    };
    let adapter = OllamaAdapter::new(
        client(),
        OllamaConfig::new().with_base_url(ollama_url(&closed)),
    );
    let mut found = Vec::new();
    let text = ollama_texts(&adapter).await;
    if !creds_in(&text).is_empty() {
        found.push(format!("nicht erreichbar: {:?}", creds_in(&text)));
    }
    // Erreichbar, aber gestört.
    let echo = Echo::start().await;
    let addr = echo.addr.to_string();
    let plain = echo::Form {
        name: "ohne".into(),
        class: echo::Class::Spec,
        text: "upstream failed".into(),
        json_escape: false,
        literal: None,
    };
    for (status, place) in [
        (500, Place::Message),
        (502, Place::Html),
        (200, Place::Redirect),
        (500, Place::AbortedBody),
        (200, Place::TruncatedJson),
        (404, Place::PlainBody),
    ] {
        let f = plain.clone();
        echo.set(move |seen, _| {
            redirect_loop(seen).unwrap_or_else(|| {
                reply_for(Flavor::Ollama, Endpoint::OllamaChat, status, place, &f)
            })
        });
        let adapter = OllamaAdapter::new(
            client(),
            OllamaConfig::new().with_base_url(ollama_url(&addr)),
        );
        let text = ollama_texts(&adapter).await;
        if !creds_in(&text).is_empty() {
            found.push(format!("{status} {place:?}: {:?}", creds_in(&text)));
        }
    }
    let basic: Vec<String> = echo.seen().iter().filter_map(|s| s.basic()).collect();
    eprintln!(
        "KEY-ECHO-OLLAMA: Basic-Zugangsdaten gesendet: {} von {} Anfragen",
        basic.len(),
        echo.seen().len()
    );
    assert!(
        found.is_empty(),
        "Zugangsdaten der Ollama-URL in Meldungen: {found:#?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Beobachtungen außerhalb der Spec (nicht im Hauptlauf; ausdrücklich mit `--ignored` ausgeführt)

async fn observe(target: Target) {
    let mut forms = outside_forms(target.key());
    forms.extend(
        spec_forms(target.key())
            .into_iter()
            .filter(|f| f.name == "ganz"),
    );
    // Formen außerhalb der Spec an allen Stellen.
    let outside = run_matrix(
        target,
        grouped("alle-außerhalb", &outside_forms(target.key())),
        None,
    )
    .await;
    // Regulärer Antworttext des Modells (Antwort, Begründung, `choice`) mit allen Formen.
    let answers = run_matrix(
        target,
        vec![echo::combined("antwort", &forms)],
        Some(&[Place::Answer]),
    )
    .await;
    let mut report = Vec::new();
    for (kind, labels) in &outside.outside {
        report.push(format!(
            "außerhalb/{kind}: {} Fälle\n{}",
            labels.len(),
            summary(labels)
        ));
    }
    if !outside.leaks.is_empty() {
        report.push(format!(
            "außerhalb, aber als ≥8-Teilstück erkannt: {}\n{}",
            outside.leaks.len(),
            summary(&outside.leaks)
        ));
    }
    if !answers.leaks.is_empty() {
        report.push(format!(
            "Antworttext: {} Fälle\n{}",
            answers.leaks.len(),
            summary(&answers.leaks)
        ));
    }
    eprintln!(
        "KEY-ECHO-BEOBACHTUNG {target:?}: {} + {} Fälle\n{}",
        outside.cases,
        answers.cases,
        report.join("\n")
    );
    assert!(
        report.is_empty(),
        "{target:?}: Beobachtungen:\n{}",
        report.join("\n")
    );
}

// Beobachtung (außerhalb der Spec): Base64, Schreibweise, Teilstücke unter 8 Zeichen, zerlegte Stücke; Antworttext.
#[tokio::test]
#[ignore = "Klärung K4-102: Beobachtung außerhalb der Spec (diese Formen nennt K4-102 nicht); Lauf mit --ignored"]
async fn beobachtung_anthropic() {
    observe(Target::Anthropic).await;
}

#[tokio::test]
#[ignore = "Klärung K4-102: Beobachtung außerhalb der Spec (diese Formen nennt K4-102 nicht); Lauf mit --ignored"]
async fn beobachtung_openrouter() {
    observe(Target::OpenRouter).await;
}

#[tokio::test]
#[ignore = "Klärung K4-102: Beobachtung außerhalb der Spec (diese Formen nennt K4-102 nicht); Lauf mit --ignored"]
async fn beobachtung_openai_responses() {
    observe(Target::Responses).await;
}

#[tokio::test]
#[ignore = "Klärung K4-102: Beobachtung außerhalb der Spec (diese Formen nennt K4-102 nicht); Lauf mit --ignored"]
async fn beobachtung_openai_decisions() {
    observe(Target::Decisions).await;
}

// spec: AI-020 [M4]
// spec: AI-009 [M4]
// K4-102 / KEY-N3 (Festlegung des Orchestrators, Unklarheit U-1 geklärt): Eine Modellliste, deren Einträge den Schlüssel in
// Modell-ID und Anzeigenamen tragen (alle Formen nach K4-102 in einem Eintrag), gibt den Schlüssel nicht weiter – die
// Einträge werden verworfen.
#[tokio::test]
async fn k4_102_modell_id_mit_schluessel_wird_verworfen() {
    let echo = Echo::start().await;
    let mut hits = Vec::new();
    for (which, key) in [
        ("anthropic", KEY_ANTHROPIC),
        ("openrouter", KEY_OPENROUTER),
        ("openai-responses", KEY_OPENAI),
        ("openai-decisions", KEY_OPENAI),
    ] {
        let f = echo::combined("alle-K4-102", &spec_forms(key));
        echo.set(move |_, _| {
            let body = echo::success_body(Endpoint::Models, &f, Place::ModelId);
            Reply::json(200, &body)
        });
        let text = listing_text(which, &echo).await;
        if spec_leak(&text, key).is_some() {
            hits.push(which);
        }
    }
    assert!(
        hits.is_empty(),
        "Modell-ID mit Schlüssel übernommen: {hits:?}"
    );
}

// spec: AI-009 [M4]
// KEY-N5 (Festlegung des Orchestrators 02.12.2026: Ollama-Zugangsdaten sind Soll): `Debug` des Adapters und
// Fehlermeldungen eines Proxys, der die empfangenen Basic-Zugangsdaten zurückgibt, enthalten weder Benutzer noch
// Kennwort. `endpoint_url()` selbst ist kein Ausgabeweg (der Cache-Schlüssel wird bereinigt) und wird nur gemeldet.
#[tokio::test]
async fn ollama_zugangsdaten_nicht_in_debug_und_proxy_echo() {
    let echo = Echo::start().await;
    let addr = echo.addr.to_string();
    echo.set(|seen, _| {
        let creds = seen.basic().unwrap_or_default();
        Reply::json(
            500,
            &json!({"error": format!("proxy: credentials {creds} rejected")}).to_string(),
        )
    });
    let adapter = OllamaAdapter::new(
        client(),
        OllamaConfig::new().with_base_url(ollama_url(&addr)),
    );
    let mut hits = Vec::new();
    if !creds_in(&format!("{adapter:?}")).is_empty() {
        hits.push("Debug des Adapters");
    }
    eprintln!(
        "KEY-ECHO-BEOBACHTUNG Ollama: endpoint_url mit Zugangsdaten: {}",
        !creds_in(&adapter.endpoint_url()).is_empty()
    );
    let text = ollama_texts(&adapter).await;
    if !creds_in(&text).is_empty() {
        hits.push("Fehlermeldung mit zurückgegebenen Basic-Zugangsdaten");
    }
    assert!(hits.is_empty(), "Ollama-Zugangsdaten: {hits:?}");
}
