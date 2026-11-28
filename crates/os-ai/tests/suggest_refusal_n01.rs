//! `Refusal Reason` über `guard::execute` (M4-N01, Auflage B12; 08 AI-014): Die Protokollzeile eines verweigerten
//! Vorschlags trägt den Text des Anbieters, gekürzt auf höchstens 500 Zeichen an einer Zeichengrenze. Dazu der
//! Decisions-Adapter über `execute_detailed` (Szenario `refusal`).
#[path = "suggest_support.rs"]
mod support;

use std::collections::BTreeMap;

use os_ai::adapters::openai_decisions::OpenAiDecisions;
use os_ai::adapters::openai_responses::{ApiKey, OpenAiAccount, OpenAiConfig, OpenAiHttp};
use os_ai::provider::{
    AiProvider, DetailedFuture, Model, Outcome, ProviderFuture, Request, Response,
};
use os_ai::tasks::suggest::Element;
use os_ai::{AiStatus, PreviewSwitch};
use support::*;

/// Ein Seitensatz mit genau der Seite `/a/`.
fn page_a() -> (Vec<FixturePage>, Vec<os_ai::tasks::suggest::PageInput>) {
    let fixture = pages();
    let all = inputs(&fixture, &BTreeMap::new());
    let only = all
        .into_iter()
        .filter(|p| p.address == format!("{BASE}/a/"))
        .collect();
    (fixture, only)
}

/// Reicht an den Mock-Adapter durch und ersetzt einen gemeldeten Refusal-Text durch `text`.
struct LongRefusal<'a> {
    inner: &'a dyn AiProvider,
    text: String,
}

impl AiProvider for LongRefusal<'_> {
    fn provider_id(&self) -> &str {
        self.inner.provider_id()
    }
    fn models(&self) -> ProviderFuture<'_, Vec<Model>> {
        self.inner.models()
    }
    fn execute(&self, request: Request) -> ProviderFuture<'_, Response> {
        Box::pin(async move { self.execute_detailed(request).await.result })
    }
    fn execute_detailed(&self, request: Request) -> DetailedFuture<'_> {
        Box::pin(async move {
            let mut detailed = self.inner.execute_detailed(request).await;
            if detailed.details.refusal_reason.is_some() {
                detailed.details.refusal_reason = Some(self.text.clone());
            }
            detailed
        })
    }
}

// spec: AI-014 [M4]
// spec: AI-003 [M4]
// OpenAI Responses, Szenario `refusal`: Zeile mit `Status = Refusal` und `Refusal Reason` = Text des Anbieters.
#[tokio::test]
async fn refusal_row_carries_the_provider_text() {
    let dir = TempDir::new("n01-refusal");
    let (fixture, pages) = page_a();
    let kit = Kit::new(
        crawl_file(&dir.0, &fixture),
        Element::Title,
        &fixture,
        Kit::unlimited(),
    );
    let mock = Mock::start().await;
    mock.scenario("refusal", 1).await;
    let provider = mock.provider();
    kit.engine(&provider)
        .run(&kit.job(Element::Title, &pages))
        .await
        .unwrap();
    let log = kit.log("suggest-title");
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].record.status, "Refusal");
    assert_eq!(
        log[0].record.refusal_reason.as_deref(),
        Some("Fixture refusal")
    );
}

// spec: AI-014 [M4]
// Ein Refusal-Text über 500 Zeichen (mit Mehrbytezeichen) wird an einer Zeichengrenze auf 500 Zeichen gekürzt.
#[tokio::test]
async fn long_refusal_text_is_cut_to_500_characters() {
    let dir = TempDir::new("n01-refusal-long");
    let (fixture, pages) = page_a();
    let kit = Kit::new(
        crawl_file(&dir.0, &fixture),
        Element::Title,
        &fixture,
        Kit::unlimited(),
    );
    let mock = Mock::start().await;
    mock.scenario("refusal", 1).await;
    let inner = mock.provider();
    let text = "ä".repeat(700);
    let provider = LongRefusal {
        inner: &inner,
        text: text.clone(),
    };
    kit.engine(&provider)
        .run(&kit.job(Element::Title, &pages))
        .await
        .unwrap();
    let log = kit.log("suggest-title");
    assert_eq!(log.len(), 1);
    let reason = log[0].record.refusal_reason.clone().unwrap();
    assert_eq!(reason.chars().count(), 500);
    assert!(text.starts_with(&reason));
}

// spec: AI-014 [M4]
// spec: AI-004 [M4]
// Decisions, Szenario `refusal` mit einer Frage: alle Fragen verweigert → `Refusal`, Grund in den Angaben.
#[tokio::test]
async fn decisions_refusal_carries_the_reason() {
    let mock = Mock::start().await;
    let client = reqwest::Client::builder()
        .no_proxy()
        .resolve(HOST, mock.server.addr())
        .build()
        .unwrap();
    let adapter = OpenAiDecisions::new(OpenAiHttp::new(
        client,
        OpenAiConfig::new(ApiKey::new(KEY)).with_base_url(mock.base()),
        OpenAiAccount::new(),
    ));
    mock.scenario("refusal", 1).await;
    let mut model = model();
    model.endpoint = "decisions".into();
    model.capabilities.decisions = true;
    let request = Request {
        model,
        required: os_ai::provider::Capabilities {
            decisions: true,
            ..Default::default()
        },
        input: vec![os_ai::provider::Input::Text {
            text: "Seite".into(),
        }],
        instructions: String::new(),
        questions: vec![serde_json::json!({
            "name": "soft_404", "type": "predicate", "instructions": "Soft 404?"
        })],
        response_schema: None,
        max_tokens: None,
        temperature: None,
        effort: None,
        reasoning: Default::default(),
    };
    let (outcome, details) =
        os_ai::provider::execute_detailed(PreviewSwitch::ON, &adapter, request).await;
    assert!(
        matches!(outcome, Outcome::Status(AiStatus::Refusal)),
        "{outcome:?}"
    );
    assert_eq!(details.refusal_reason.as_deref(), Some("Fixture refusal"));
    assert!(details.usage.is_some());
}
