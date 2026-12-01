//! Gemeinsamer Ablauf der Geheimnis-Prüfungen M4-U03 (AI-009, INTEG-001, INTEG-002): Schlüssel hinterlegen, Verbinden
//! in mehreren Antwortformen des Anbieters (Echo-Server), Einstellungen, Profil, Profil-Export und Diagnosepaket; danach
//! Suche nach den Testschlüsseln in allen Command-Antworten und Fehlern (inkl. `Debug`) und in allen Dateien des
//! Test-Homes (Logs mit Stufe `trace`, ZIP-Inhalte). Eingebunden von `acceptance_u03_secrets*.rs` (je eigener Prozess,
//! weil das Datei-Log der App prozessweit nur einmal eingerichtet wird).
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::sync::Arc;

use crate::base::{self, act, app_with, call, list, Keychain};
use crate::u03::{self, Mode};
use serde_json::{json, Value};

pub const PROVIDERS: [&str; 3] = ["anthropic", "openai", "openrouter"];

pub fn key_of(p: &str) -> String {
    format!("sk-TEST-U03-SECRET-{p}-Zq7")
}

pub struct Outputs(Vec<(String, String)>);

impl Outputs {
    pub fn add<T: std::fmt::Debug>(&mut self, what: &str, r: &T) {
        self.0.push((what.to_string(), u03::texts(r)));
    }
    pub fn leaks(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (what, text) in &self.0 {
            for p in PROVIDERS {
                if let Some(at) = text.find(&key_of(p)) {
                    let mut from = at.saturating_sub(100);
                    while !text.is_char_boundary(from) {
                        from -= 1;
                    }
                    let mut to = (at + 40).min(text.len());
                    while !text.is_char_boundary(to) {
                        to += 1;
                    }
                    out.push(format!("{what}: …{}…", &text[from..to]));
                }
            }
        }
        out
    }
}

async fn connect_all(app: &os_app::App, out: &mut Outputs, label: &str) {
    for p in PROVIDERS {
        let r = act(app, json!({"action": "connect", "provider": p})).await;
        out.add(&format!("{label}: connect {p}"), &r);
        let r = call(app, "ai.accountsList", Value::Null).await;
        out.add(&format!("{label}: list nach {p}"), &r);
        let r = act(app, json!({"action": "disconnect", "provider": p})).await;
        out.add(&format!("{label}: disconnect {p}"), &r);
    }
}

/// Führt den Ablauf mit den Antwortformen `modes` aus und liefert alle Fundstellen der Testschlüssel.
pub async fn run(modes: &[(&str, Mode)]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let echo = u03::Echo::start().await;
    u03::write_settings_for(&home, &echo.url(""), Some("trace"));
    let kc = Arc::new(Keychain::default());
    let app = app_with(&home, kc.clone());
    os_app::logging::init_for_app(&app);
    tracing::info!(target: "u03", "acceptance u03 secrets start");

    let mut out = Outputs(Vec::new());
    // Hinterlegen: Anthropic und OpenAI im (Mock-)Schlüsselbund, OpenRouter nur für die Sitzung.
    for p in PROVIDERS {
        let r = base::save_key(&app, p, &format!("  {}  ", key_of(p)), p != "openrouter").await;
        out.add(&format!("saveKey {p}"), &r);
        assert!(r.is_ok(), "saveKey {p}: {r:?}");
    }
    let args: os_app::dto::ai_accounts::AccountsTestArgs = serde_json::from_value(
        json!({"action": "saveKey", "provider": "openai", "key": key_of("openai"), "remember": true}),
    )
    .unwrap();
    out.add("Debug AccountsTestArgs", &args);
    out.add(
        "Debug AiKeyStore",
        &os_app::commands::ai_accounts::key_store(&app),
    );

    for (label, mode) in modes {
        echo.set(*mode);
        connect_all(&app, &mut out, label).await;
        if let Mode::ReflectOnKey(_) = mode {
            let r = act(&app, json!({"action": "connect", "provider": "openrouter"})).await;
            out.add(&format!("{label}: connect openrouter"), &r);
            let view = list(&app).await;
            out.add(&format!("{label}: list"), &view);
            assert_eq!(
                base::account(&view, "openrouter")["state"],
                json!("connected"),
                "Fehler bei /key ändert den Verbindungsstatus nicht"
            );
        }
    }
    assert!(
        echo.seen()
            .iter()
            .any(|s| s.key.as_deref() == Some(key_of("anthropic").as_str())),
        "der Echo-Server hat den Schlüssel empfangen (sonst prüft der Test nichts)"
    );

    out.add(
        "settings.get",
        &call(&app, "settings.get", Value::Null).await,
    );
    out.add(
        "ai.settingsGet",
        &call(&app, "ai.settingsGet", Value::Null).await,
    );
    let cfg = call(&app, "config.get", Value::Null).await.unwrap();
    out.add(
        "profile.save",
        &call(
            &app,
            "profile.save",
            json!({"name": "u03-secrets", "config": cfg, "overwrite": true}),
        )
        .await,
    );
    let profile_out = home.join("Documents").join("u03-secrets.osconfig");
    std::fs::create_dir_all(profile_out.parent().unwrap()).unwrap();
    out.add(
        "profile.export",
        &call(
            &app,
            "profile.export",
            json!({"name": "u03-secrets", "path": profile_out.display().to_string()}),
        )
        .await,
    );
    out.add(
        "diag.debugInfo",
        &call(&app, "diag.debugInfo", Value::Null).await,
    );
    out.add(
        "diag.previewBundle",
        &call(&app, "diag.previewBundle", Value::Null).await,
    );
    let bundle = home.join("Documents").join("u03-diag.zip");
    let handle = call(
        &app,
        "diag.bundle",
        json!({"dest": bundle.display().to_string()}),
    )
    .await
    .expect("diag.bundle");
    let status = app
        .ops()
        .wait(handle["opId"].as_str().unwrap())
        .await
        .unwrap();
    out.add("diag.bundle", &status);
    assert!(bundle.exists(), "Diagnosepaket geschrieben: {status:?}");
    assert!(profile_out.exists(), "Profil exportiert");
    let log = std::fs::read_to_string(home.join("logs").join("openspider.log")).unwrap_or_default();
    assert!(
        log.contains("acceptance u03 secrets start"),
        "Datei-Log aktiv"
    );

    let mut leaks = out.leaks();
    for p in PROVIDERS {
        for f in u03::leaks(dir.path(), &key_of(p)) {
            leaks.push(format!("Datei {f} enthält den Schlüssel von {p}"));
        }
    }
    leaks
}
