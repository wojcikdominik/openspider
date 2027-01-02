//! Eigene KI-Endpunkte in der Service-Schicht (04 INTEG-161): Anlegen, Ändern, Löschen, „Fähigkeiten prüfen“ und die
//! Sichten für Konten, Fähigkeitsmatrix und Preise. Alle Aktionen laufen über `ai.accountsTest`
//! (`saveEndpoint`, `removeEndpoint`, `checkCapabilities`; `connect`/`disconnect` wie bei den festen Anbietern).
//!
//! Die Definition steht in den App-Einstellungen (`aiApp.customEndpoints`), Schlüssel und Werte geheimer Header im
//! Schlüsselbund. Kein Wert davon erscheint in Antworten, Fehlern oder Protokollen.
use os_ai::adapters::custom::CustomAdapter;
use os_ai::custom::{probe, CustomSetup, EndpointExt};
use os_ai::keys::custom::{env_key_var, CustomSecrets};
use os_ai::keys::{AiKeyStore, KeySource, SaveOutcome};
use os_ai::limits::AttemptFailure;
use os_model::config::{CustomBilling, CustomEndpoint};
use serde_json::{json, Value};

use super::ai_accounts::{accounts_changed, disconnect, key_store, per_million, per_unit};
use crate::dto::ai_accounts::{
    AccountError, AccountsTestArgs, CapabilitiesView, CustomEndpointView, CustomModelView, KeyView,
    ModelView, PriceView,
};
use crate::dto::{CmdError, ErrorCode};
use crate::runtime::error::internal;
use crate::settings_store::{camel_to_snake_keys, snake_to_camel_keys};
use crate::{App, CallCtx};

/// Adapter außerhalb eines Laufs (Verbinden, Fähigkeiten prüfen).
pub(super) fn adapter(store: &AiKeyStore, e: &CustomEndpoint) -> CustomAdapter {
    CustomSetup {
        endpoints: vec![(e.clone(), store.resolve_custom(e))],
        ..CustomSetup::default()
    }
    .adapters()
    .pop()
    .expect("geprüfte Definition")
}

pub(super) fn connect_error(
    e: probe::ConnectError,
    failure: impl Fn(&AttemptFailure) -> AccountError,
) -> AccountError {
    use probe::ConnectError as E;
    match e {
        E::MissingKey => AccountError::MissingKey,
        E::OriginChanged => AccountError::OriginChanged,
        E::NoModel => AccountError::NoModel,
        E::NotCompatible => AccountError::NotCompatible,
        E::ModelsNotFound { message } => AccountError::ModelsNotFound { message },
        E::Failed(f) => failure(&f),
    }
}

/// Schlüsselzustand ohne Wert: `not-required`, `present`, `missing`, `origin-changed` oder `keychain-unavailable`.
pub(super) fn key_view(store: &AiKeyStore, e: &CustomEndpoint) -> KeyView {
    let mut view = KeyView {
        status: "not-required".into(),
        source: None,
        masked: None,
        env_var: Some(env_key_var(&e.id)),
        message: None,
    };
    match store.resolve_custom(e) {
        CustomSecrets::Ready { key, source, .. } => {
            if let Some(source) = source {
                view.status = "present".into();
                view.source = Some(
                    match source {
                        KeySource::Environment => "environment",
                        KeySource::Session => "session",
                        KeySource::Keychain => "keychain",
                    }
                    .into(),
                );
                view.masked = key.map(|k| k.masked());
            }
        }
        CustomSecrets::Missing => view.status = "missing".into(),
        CustomSecrets::OriginChanged => view.status = "origin-changed".into(),
        CustomSecrets::KeychainUnavailable(message) => {
            view.status = "keychain-unavailable".into();
            view.message = Some(message);
        }
    }
    view
}

fn billing(e: &CustomEndpoint, model: &str) -> &'static str {
    match e.model(model).and_then(|m| m.billing.as_ref()) {
        Some(CustomBilling::Price { .. }) => "price",
        Some(CustomBilling::Free) => "free",
        Some(CustomBilling::Unpriced) => "unpriced",
        None if e.is_loopback() => "free",
        None => "unknown",
    }
}

pub(super) fn endpoint_view(
    e: &CustomEndpoint,
    discovered: Option<Vec<String>>,
) -> CustomEndpointView {
    CustomEndpointView {
        definition: snake_to_camel_keys(&serde_json::to_value(e).unwrap_or(Value::Null)),
        origin: e.origin(),
        host: os_ai::policy::dataflow::host_of(&e.base_url),
        loopback: e.is_loopback(),
        unencrypted: e.is_unencrypted_remote(),
        concurrent_requests: e.effective_concurrency(),
        timeout_seconds: e.effective_timeout(),
        discovered,
        models: e
            .models
            .iter()
            .map(|m| {
                let caps = m.effective();
                CustomModelView {
                    name: m.name.clone(),
                    text: caps.text,
                    structured: caps.structured.as_str().into(),
                    vision: caps.vision,
                    embeddings: caps.embeddings,
                    billing: billing(e, &m.name).into(),
                }
            })
            .collect(),
    }
}

/// Zeilen der Fähigkeitsmatrix und der Preistabelle.
pub(super) fn model_views(e: &CustomEndpoint) -> Vec<ModelView> {
    e.available()
        .into_iter()
        .map(|a| {
            let m = a.model;
            let c = m.capabilities;
            let mode = e.model(&m.id).map(|x| x.effective().structured);
            let price = e
                .rates(&m.id)
                .filter(|_| billing(e, &m.id) != "unpriced")
                .map(|r| PriceView {
                    input_per_million: per_million(r.input_pico),
                    output_per_million: per_million(r.output_pico),
                    cache_read_per_million: per_million(r.cache_read_pico),
                    cache_write_per_million: per_million(r.cache_write_pico),
                    per_request: per_unit(r.per_request_pico),
                    per_image: per_unit(r.per_image_pico),
                    source: r.source.as_str().into(),
                    ..PriceView::default()
                });
            ModelView {
                context: e.model(&m.id).and_then(|x| x.context_length),
                provider: m.provider,
                model: m.id,
                endpoint: m.endpoint,
                name: None,
                live: true,
                capabilities: CapabilitiesView {
                    text: c.text,
                    structured_output: c.structured_output,
                    vision: c.vision,
                    embeddings: c.embeddings,
                    local: c.local,
                    ..CapabilitiesView::default()
                },
                capabilities_known: true,
                capability_source: "custom".into(),
                price,
                overridden: false,
                structured_mode: c
                    .text
                    .then(|| mode.unwrap_or_default().as_str().to_string()),
                cloud: false,
            }
        })
        .collect()
}

/// Schreibt die Liste der Endpunkte über `settings.set` (Prüfung, Datei, Ereignisse).
async fn store_list(app: &App, ctx: &CallCtx, list: &[CustomEndpoint]) -> Result<(), CmdError> {
    let value = serde_json::to_value(list).map_err(|e| internal("ai endpoints", e.to_string()))?;
    app.dispatch(
        ctx.clone(),
        "settings.set",
        json!({ "patch": { "aiApp": { "customEndpoints": snake_to_camel_keys(&value) } } }),
    )
    .await?;
    Ok(())
}

fn keychain_error(message: String) -> CmdError {
    CmdError::new(ErrorCode::Io, "err-ai-keychain").with_detail(message)
}

/// `saveEndpoint`: prüft, legt Schlüssel und geheime Header für **diese** Adresse ab und speichert die Definition. Nach
/// einer Änderung von Schema, Host oder Port verfallen gespeicherte Werte; ohne neue Eingabe bleibt der Endpunkt
/// gesperrt (`origin-changed`).
pub(super) async fn save(
    app: &App,
    ctx: &CallCtx,
    args: &AccountsTestArgs,
) -> Result<(), CmdError> {
    let raw = args.endpoint_definition.clone().unwrap_or(Value::Null);
    let mut e: CustomEndpoint = serde_json::from_value(camel_to_snake_keys(&raw))
        .map_err(|_| CmdError::invalid_input("err-ai-endpoint-invalid", "endpointDefinition"))?;
    e.name = e.name.trim().to_string();
    e.base_url = e.base_url.trim().to_string();
    // Ein geheimer Wert im Formularfeld gehört nur in den Schlüsselbund.
    let mut secrets = args.secret_headers.clone();
    for h in e.headers.iter_mut().filter(|h| h.secret) {
        let value = std::mem::take(&mut h.value);
        if !value.is_empty() {
            secrets.entry(h.name.clone()).or_insert(value);
        }
    }
    let mut list = app.settings_snapshot().ai_app.custom_endpoints;
    let position = list.iter().position(|o| o.id == e.id);
    if !args.create && position.is_none() {
        return Err(CmdError::invalid_input(
            "err-ai-account-provider",
            "provider",
        ));
    }
    let others: Vec<&CustomEndpoint> = list
        .iter()
        .enumerate()
        .filter(|(i, _)| args.create || Some(*i) != position)
        .map(|(_, o)| o)
        .collect();
    let errors = os_ai::custom::validate_among(&e, &others);
    if !errors.is_empty() {
        return Err(super::settings::endpoint_errors(&errors));
    }
    let previous = position.map(|i| list[i].clone());
    match position {
        Some(i) => list[i] = e.clone(),
        None => list.push(e.clone()),
    }
    let provider = e.provider_id();
    let store = key_store(app);
    let key = args.key.as_deref().filter(|k| !k.trim().is_empty());
    let entered = key.is_some() || !secrets.is_empty();
    let same_origin = previous.as_ref().is_some_and(|p| p.origin() == e.origin());
    let needs = e.uses_key || e.headers.iter().any(|h| h.secret);
    store_list(app, ctx, &list).await?;
    disconnect(app, &provider);
    if !needs {
        return store
            .remove_custom(&e.id)
            .map_err(|e| keychain_error(e.to_string()));
    }
    // Ohne Eingabe nach einem Adresswechsel bleibt der alte Eintrag stehen und sperrt den Endpunkt.
    if !entered && !same_origin {
        return Ok(());
    }
    if !entered
        && previous
            .as_ref()
            .is_some_and(|p| secret_names(p) == secret_names(&e))
    {
        return Ok(());
    }
    let outcome = store
        .save_custom(&e, key, &secrets, args.remember.unwrap_or(true))
        .map_err(|e| keychain_error(e.to_string()))?;
    if let SaveOutcome::SessionFallback { message } = outcome {
        return Err(CmdError::new(ErrorCode::Io, "err-ai-keychain-session").with_detail(message));
    }
    Ok(())
}

fn secret_names(e: &CustomEndpoint) -> (bool, Vec<String>) {
    let mut names: Vec<String> = e
        .headers
        .iter()
        .filter(|h| h.secret)
        .map(|h| h.name.trim().to_ascii_lowercase())
        .collect();
    names.sort();
    (e.uses_key, names)
}

/// `removeEndpoint`: Definition, Schlüsselbund-Eintrag und Einwilligungen; Ergebnisse in Crawl-Dateien bleiben.
pub(super) async fn remove(
    app: &App,
    ctx: &CallCtx,
    provider: Option<&str>,
) -> Result<(), CmdError> {
    let mut list = app.settings_snapshot().ai_app.custom_endpoints;
    let index = list
        .iter()
        .position(|e| Some(e.provider_id().as_str()) == provider)
        .ok_or_else(|| CmdError::invalid_input("err-ai-account-provider", "provider"))?;
    let e = list.remove(index);
    // Zuerst Schlüssel und Einwilligung: Scheitert das Speichern, bleibt kein nutzbarer Endpunkt übrig.
    key_store(app)
        .remove_custom(&e.id)
        .map_err(|e| keychain_error(e.to_string()))?;
    super::ai_consent::consent_gate(app)?
        .revoke_provider(&e.provider_id())
        .map_err(|m| CmdError::new(ErrorCode::Io, "err-ai-consent-store").with_detail(m))?;
    disconnect(app, &e.provider_id());
    accounts_changed(app, &e.provider_id());
    store_list(app, ctx, &list).await
}

pub(super) fn require_model(app: &App, provider: &str, model: &str) -> Result<(), CmdError> {
    os_ai::custom::find(&app.settings_snapshot().ai_app, provider)
        .and_then(|e| e.model(model))
        .map(|_| ())
        .ok_or_else(|| CmdError::invalid_input("err-ai-price-model", "model"))
}

/// `checkCapabilities`: höchstens sechs Requests mit eingebauten Eingaben; das Ergebnis steht mit Datum am Modell.
pub(super) async fn check(
    app: &App,
    ctx: CallCtx,
    provider: &str,
    model: &str,
) -> Result<(), CmdError> {
    let unknown = || CmdError::invalid_input("err-ai-price-model", "model");
    let settings = app.settings_snapshot().ai_app;
    let e = os_ai::custom::find(&settings, provider).ok_or_else(unknown)?;
    let adapter = adapter(&key_store(app), e);
    let limit = std::time::Duration::from_secs(u64::from(e.effective_timeout()));
    let result = tokio::time::timeout(limit, probe::check_capabilities(&adapter, model))
        .await
        .map_err(|_| {
            CmdError::new(ErrorCode::Io, "err-ai-endpoint-check")
                .with_detail(format!("Timeout nach {} s", limit.as_secs()))
        })?
        .map_err(|f| {
            CmdError::new(ErrorCode::Io, "err-ai-endpoint-check").with_detail(f.error.to_string())
        })?;
    // Die Definition kann sich während der Prüfung geändert haben: Das Ergebnis gilt nur für dieselbe Adresse.
    let mut list = app.settings_snapshot().ai_app.custom_endpoints;
    let current = list
        .iter_mut()
        .find(|c| c.id == e.id && c.origin() == e.origin())
        .and_then(|c| c.models.iter_mut().find(|m| m.name == model))
        .ok_or_else(unknown)?;
    current.checked = result.capabilities;
    current.checked_at = Some(app.config().clock.now().to_db());
    current.limit_param = result.limit_param;
    store_list(app, &ctx, &list).await
}
