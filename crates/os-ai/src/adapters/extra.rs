//! Modellparameter eines Prompts, für die [`crate::provider::Request`] kein Feld hat (04 INTEG-175).
//!
//! Sie gelten für die Requests einer Zukunft ([`with`]): Der Prompt-Lauf legt sie um den Aufruf des Adapters, und dieser ergänzt sie
//! zuletzt im Body. Ein Parameter mit dem Namen eines Standardfelds ersetzt es (INTEG-162, Nachtrag); welche Namen unzulässig sind,
//! prüft `os_model::ai::prompts`.
use std::future::Future;

use os_model::ai::prompts::PromptParameter;
use serde_json::{json, Value};

tokio::task_local! {
    static EXTRA: Vec<PromptParameter>;
}

/// Führt `sending` mit den Parametern aus.
pub(crate) async fn with<F: Future>(parameters: Vec<PromptParameter>, sending: F) -> F::Output {
    EXTRA.scope(parameters, sending).await
}

fn add(body: &mut Value, group: Option<&str>, outside: &[&str]) {
    // Außerhalb eines Prompt-Laufs gibt es keine.
    let _ = EXTRA.try_with(|parameters| {
        for p in parameters {
            match group.filter(|_| !outside.contains(&p.name.as_str())) {
                Some(group) => {
                    if !body[group].is_object() {
                        body[group] = json!({});
                    }
                    body[group][&p.name] = p.value.clone();
                }
                None => body[&p.name] = p.value.clone(),
            }
        }
    });
}

/// Auf oberster Ebene des Bodys.
pub(crate) fn top_level(body: &mut Value) {
    add(body, None, &[]);
}

/// Im Objekt `group` des Bodys; die Namen `outside` stehen auf oberster Ebene.
pub(crate) fn within(body: &mut Value, group: &str, outside: &[&str]) {
    add(body, Some(group), outside);
}
