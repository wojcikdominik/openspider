//! Kontrolliertes Schließen wartet auf die Speicherbestätigung der Oberfläche (UI-008, UI-030).
//!
//! Der Test nutzt `tauri::test` (Mock-Laufzeit). Er liegt als Integrationstest hier und nicht als Unit-Test in
//! `src/window.rs`: Unter Windows/MSVC importiert der dabei mitgelinkte Tauri-Code `comctl32.dll`-Funktionen, die es nur
//! in Common-Controls v6 gibt. Das Manifest dafür bettet `tauri-build` nur in die App-Binaries ein; `build.rs` bettet es
//! per `cargo:rustc-link-arg-tests` zusätzlich in die Integrationstests ein. Für Unit-Tests der Bibliothek gibt es
//! keine entsprechende Cargo-Anweisung.

use openspider_desktop_lib::window::{flush_frontend, MAIN_WINDOW};
use tauri::{Emitter, Listener};

// spec: UI-008
// spec: UI-030
#[tokio::test]
async fn native_close_waits_for_the_frontend_save_acknowledgement() {
    let app = tauri::test::mock_app();
    let window = tauri::WebviewWindowBuilder::new(&app, MAIN_WINDOW, tauri::WebviewUrl::default())
        .build()
        .unwrap();
    for success in [true, false] {
        let reply_handle = app.handle().clone();
        let listener = window.once("os:flush-ui-state", move |event| {
            let reply: String = serde_json::from_str(event.payload()).unwrap();
            reply_handle.emit(&reply, success).unwrap();
        });
        assert_eq!(flush_frontend(app.handle()).await, success);
        window.unlisten(listener);
    }
    // A missing frontend must not make the native host discard unsaved edits.
    assert!(!flush_frontend(app.handle()).await);
}

// spec: UI-125
// spec: OUT-222
// fix-e2e-races: closing the settings window or quitting first asks the settings window to send its pending setting
// writes; it answers on its own event (a global JS listener of main would otherwise answer for it).
#[tokio::test]
async fn settings_flush_waits_for_the_settings_window_and_is_free_without_one() {
    use openspider_desktop_lib::window::{flush_settings, FLUSH_SETTINGS_EVENT, SETTINGS_WINDOW};
    let app = tauri::test::mock_app();
    assert!(
        flush_settings(app.handle()).await,
        "no settings window: nothing to wait for"
    );
    let window =
        tauri::WebviewWindowBuilder::new(&app, SETTINGS_WINDOW, tauri::WebviewUrl::default())
            .build()
            .unwrap();
    let main_asked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = main_asked.clone();
    let main_listener = app.listen_any("os:flush-ui-state", move |_| {
        flag.store(true, std::sync::atomic::Ordering::SeqCst)
    });
    let reply_handle = app.handle().clone();
    let listener = window.once(FLUSH_SETTINGS_EVENT, move |event| {
        let reply: String = serde_json::from_str(event.payload()).unwrap();
        reply_handle.emit(&reply, true).unwrap();
    });
    assert!(flush_settings(app.handle()).await);
    window.unlisten(listener);
    app.unlisten(main_listener);
    assert!(
        !main_asked.load(std::sync::atomic::Ordering::SeqCst),
        "the main window's flush event is not used"
    );
    // A silent window ends after the timeout with `false`; the caller closes anyway.
    assert!(!flush_settings(app.handle()).await);
}

/// Zeitbudget-Spur: Wanduhr-Budgets laufen getrennt und ohne parallele Last
/// (`cargo test -- zeitbudget:: --test-threads=1`); der Hauptlauf überspringt sie mit `--skip zeitbudget::`.
mod zeitbudget {
    use super::*;

    // spec: UI-125
    // Nachtrag 29.11.2026, Nacharbeit fix-e2e-races: ohne Bereit-Meldung des Einstellungsfensters (Listener nicht
    // registriert oder gescheitert) schließen Fenster und Beenden ohne Wartezeit; nach der Meldung wird gewartet.
    #[tokio::test]
    async fn settings_close_waits_only_after_the_ready_signal() {
        use openspider_desktop_lib::window::{
            close_settings, flush_settings_if_ready, install_settings_flush, FLUSH_SETTINGS_EVENT,
            SETTINGS_FLUSH_READY_EVENT, SETTINGS_WINDOW,
        };
        use std::time::{Duration, Instant};
        let app = tauri::test::mock_app();
        install_settings_flush(app.handle());
        let window =
            tauri::WebviewWindowBuilder::new(&app, SETTINGS_WINDOW, tauri::WebviewUrl::default())
                .build()
                .unwrap();
        // Silent window, no ready signal: nothing to wait for.
        let started = Instant::now();
        assert!(flush_settings_if_ready(app.handle()).await);
        close_settings(app.handle()).unwrap().await.unwrap();
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "closing without ready signal took {:?}",
            started.elapsed()
        );
        // After the ready signal the close waits for the window's answer.
        app.emit(SETTINGS_FLUSH_READY_EVENT, true).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let reply_handle = app.handle().clone();
        let listener = window.once(FLUSH_SETTINGS_EVENT, move |event| {
            let reply: String = serde_json::from_str(event.payload()).unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                reply_handle.emit(&reply, true).unwrap();
            });
        });
        let started = Instant::now();
        close_settings(app.handle()).unwrap().await.unwrap();
        let waited = started.elapsed();
        window.unlisten(listener);
        assert!(
            waited >= Duration::from_millis(250) && waited < Duration::from_secs(2),
            "closing after the ready signal waited {waited:?}"
        );
    }
}
