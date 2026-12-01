//! Unabhängige Abnahme M4-U03, Schwerpunkt Geheimnisse (AI-009, INTEG-001, INTEG-002): Nach erfolgreichem und nach
//! fehlgeschlagenem Verbindungstest (401, 403, kaputte Antwort) erscheint kein hinterlegter Schlüssel in Command-Antworten,
//! Fehlern, `Debug`-Ausgaben, Logzeilen (Stufe `trace`), Einstellungen, Profil, Profil-Export oder Diagnosepaket.
//! Der Fall „Anbieter spiegelt den Schlüssel zurück“ steht in `acceptance_u03_secrets_reflect.rs`.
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
async fn no_key_anywhere_after_ok_401_403_and_broken_answers() {
    let leaks = secrets::run(&[
        ("ok", Mode::Ok),
        ("401", Mode::Fail(401)),
        ("403", Mode::Fail(403)),
        ("kaputt", Mode::Broken),
    ])
    .await;
    assert!(
        leaks.is_empty(),
        "Schlüssel gefunden ({}):\n{}",
        leaks.len(),
        leaks.join("\n")
    );
}
