//! Unabhängige Abnahme fix-e2e-races, zweite Runde: Gegenfall aus 05 UI-125 (Nachtrag 29.11.2026) – „ohne wartende
//! Änderung verzögert sich das Schließen nicht“ – für das Beenden der App mit einem Einstellungsfenster, das (noch)
//! nicht betriebsbereit ist (kein Listener, keine Bereit-Meldung, z. B. direkt nach dem Öffnen).
//!
//! Eigene Datei, weil sie nur Schnittstellen nutzt, die es schon vor der Nacharbeit gab (`request_quit`); so ist die
//! Gegenprobe gegen den Stand vor 59f0ee7c lauffähig. `install_settings_flush` fehlt dort und wird hier nicht
//! aufgerufen – ohne Bereit-Meldung ist der Zustand derselbe wie in der echten App direkt nach dem Öffnen.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openspider_desktop_lib::window::{request_quit, Quitting, MAIN_WINDOW, SETTINGS_WINDOW};
use os_app::{App, AppConfig};
use tauri::{Emitter, Listener};

/// Zeitbudget-Spur: Wanduhr-Budgets laufen getrennt und ohne parallele Last
/// (`cargo test -- zeitbudget:: --test-threads=1`); der Hauptlauf überspringt sie mit `--skip zeitbudget::`.
mod zeitbudget {
    use super::*;

    // spec: UI-125
    #[tokio::test]
    async fn q1_quit_with_a_not_yet_ready_settings_window_asks_main_without_delay() {
        let app = tauri::test::mock_app();
        let main =
            tauri::WebviewWindowBuilder::new(&app, MAIN_WINDOW, tauri::WebviewUrl::default())
                .build()
                .unwrap();
        let _settings =
            tauri::WebviewWindowBuilder::new(&app, SETTINGS_WINDOW, tauri::WebviewUrl::default())
                .build()
                .unwrap();
        let asked = Arc::new(Mutex::new(None::<Instant>));
        let (a, h) = (asked.clone(), app.handle().clone());
        main.listen("os:flush-ui-state", move |event| {
            *a.lock().unwrap() = Some(Instant::now());
            let reply: String = serde_json::from_str(event.payload()).unwrap();
            // „nicht gespeichert“: das Beenden bricht danach ab (die Mock-Laufzeit kennt kein `exit`).
            h.emit(&reply, false).unwrap();
        });
        let dir = std::env::temp_dir().join(format!(
            "os-desktop-acc-e2e-races-q1-{}",
            std::process::id()
        ));
        let core = App::new(AppConfig::new(&dir)).unwrap();
        let start = Instant::now();
        request_quit(core, app.handle().clone(), Quitting::default());
        while asked.lock().unwrap().is_none() && start.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let at = asked.lock().unwrap().expect("Hauptfenster wurde gefragt");
        assert!(
            at.duration_since(start) < Duration::from_millis(1_000),
            "Beenden wartet auf ein nicht betriebsbereites Einstellungsfenster: {:?}",
            at.duration_since(start)
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
