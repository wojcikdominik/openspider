//! Unabhängige Abnahme M4-U03, Schwerpunkt Geheimnisse: Der Anbieter spiegelt den gesendeten Schlüssel in seiner
//! Fehlermeldung (401, 403), im Körper einer kaputten 200-Antwort oder in der Fehlermeldung des Kontostands (`/key`) zurück.
//! Auch dann erscheint der Schlüssel in keiner Command-Antwort (Status `Fehler: <Code> <Meldung>`), keinem Fehler, keiner
//! Logzeile und keiner Datei (AI-009: „Kein Schlüssel erscheint in … Logs“; INTEG-002: „nie im Klartext in … Logs“).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "ai_accounts_support.rs"]
mod base;
#[path = "acceptance_u03_support/secrets.rs"]
mod secrets;
#[path = "acceptance_u03_support/mod.rs"]
mod u03;

use u03::Mode;

// spec: AI-009 [M4]
// spec: INTEG-002 [M4]
// spec: INTEG-001 [M4]
#[tokio::test]
async fn no_key_anywhere_when_the_provider_reflects_it() {
    let leaks = secrets::run(&[
        ("401-spiegel", Mode::Reflect(401)),
        ("403-spiegel", Mode::Reflect(403)),
        ("kaputt-mit-schluessel", Mode::Garbage),
        ("key-401-spiegel", Mode::ReflectOnKey(401)),
    ])
    .await;
    assert!(
        leaks.is_empty(),
        "Schlüssel gefunden ({}):\n{}",
        leaks.len(),
        leaks.join("\n")
    );
}
