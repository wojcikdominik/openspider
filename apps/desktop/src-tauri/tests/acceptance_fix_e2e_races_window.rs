//! Unabhängige Abnahme fix-e2e-races (Hülle), nur aus der Spec geschrieben: 05 UI-125, Nachtrag 29.11.2026, und
//! 06 OUT-222. Das Schließen des Einstellungsfensters und das Beenden der App warten höchstens 3 s auf die Bestätigung
//! des Einstellungsfensters und gehen danach in jedem Fall weiter; ohne Einstellungsfenster wartet nichts.
//!
//! Prüfebene: `tauri::test::mock_app` (Mock-Laufzeit, kein natives Fenster). Das native `CloseRequested` des
//! Einstellungsfensters lässt sich in der Mock-Laufzeit ohne laufende Ereignisschleife nicht auslösen
//! (`CloseRequestApi` ist nicht konstruierbar); geprüft werden daher die öffentlichen Bausteine `flush_settings` und
//! `request_quit`. Das Fenster „antwortet“, indem ein Listener am Fenster auf die Anfrage hin die mitgeschickte
//! Antwort-Ereignisbezeichnung sendet – so wie es das Frontend tut.
//!
//! Zweite Runde (Nacharbeit 59f0ee7c): Ein echtes Einstellungsfenster meldet nach dem Registrieren seines Listeners
//! „bereit“ (`os:settings-flush-ready`, `apps/desktop/src/app/settingsFlush.ts`), und die Hülle installiert beim Start
//! `install_settings_flush` (`lib.rs`). Der Aufbau `ready_settings_window` bildet beides nach. Die Mock-Laufzeit meldet
//! jedes Fenster als sichtbar (`is_visible` → `true`) und kennt kein `Destroyed`; ob das Fenster am Ende zerstört
//! oder gehalten wird, ist hier nicht prüfbar, nur das zeitliche Verhalten von `close_settings` und `request_quit`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openspider_desktop_lib::window::{
    close_settings, flush_settings, install_settings_flush, request_quit, Quitting,
    FLUSH_SETTINGS_EVENT, MAIN_WINDOW, SETTINGS_FLUSH_READY_EVENT, SETTINGS_WINDOW,
};
use os_app::{App, AppConfig};
use tauri::{Emitter, Listener};

/// Höchstdauer laut Spec (3 s) plus Toleranz für langsame CI-Runner.
const UPPER: Duration = Duration::from_millis(4_500);

fn window(
    app: &tauri::App<tauri::test::MockRuntime>,
    label: &str,
) -> tauri::WebviewWindow<tauri::test::MockRuntime> {
    tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::default())
        .build()
        .unwrap()
}

/// Wie das echte Fenster: Listener steht (vom Aufrufer registriert), danach globale Meldung „bereit“.
async fn report_ready(app: &tauri::App<tauri::test::MockRuntime>) {
    app.handle().emit(SETTINGS_FLUSH_READY_EVENT, true).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
}

fn reply_name(payload: &str) -> String {
    serde_json::from_str(payload).unwrap()
}

fn core_app(tag: &str) -> (App, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "os-desktop-acc-e2e-races-{tag}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    (App::new(AppConfig::new(&dir)).unwrap(), dir)
}

/// Zeitbudget-Spur: Wanduhr-Budgets laufen getrennt und ohne parallele Last
/// (`cargo test -- zeitbudget:: --test-threads=1`); der Hauptlauf überspringt sie mit `--skip zeitbudget::`.
mod zeitbudget {
    use super::*;

    // spec: UI-125
    // spec: OUT-222
    #[tokio::test]
    async fn w1_without_settings_window_nothing_waits() {
        let app = tauri::test::mock_app();
        let _main = window(&app, MAIN_WINDOW);
        let start = Instant::now();
        assert!(flush_settings(app.handle()).await);
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "ohne Einstellungsfenster darf nichts warten: {:?}",
            start.elapsed()
        );
    }

    // spec: UI-125
    // spec: OUT-222
    #[tokio::test]
    async fn w2_waits_for_the_answer_of_the_settings_window_not_of_main() {
        let app = tauri::test::mock_app();
        let main = window(&app, MAIN_WINDOW);
        let settings = window(&app, SETTINGS_WINDOW);
        // Das Hauptfenster würde sofort „true“ antworten – seine Antwort darf nicht zählen, es wird gar nicht gefragt.
        let main_asked = Arc::new(Mutex::new(0u32));
        let main_handle = app.handle().clone();
        let counter = main_asked.clone();
        main.listen(FLUSH_SETTINGS_EVENT, move |event| {
            *counter.lock().unwrap() += 1;
            main_handle
                .emit(&reply_name(event.payload()), true)
                .unwrap();
        });
        // Das Einstellungsfenster antwortet nach 300 ms mit „false“ (eigene Schreibvorgänge vom Kern beantwortet, aber
        // nicht alle erfolgreich) – nur an diesem Wert ist erkennbar, wessen Antwort zählte.
        let settings_handle = app.handle().clone();
        settings.listen(FLUSH_SETTINGS_EVENT, move |event| {
            let reply = reply_name(event.payload());
            let h = settings_handle.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                h.emit(&reply, false).unwrap();
            });
        });
        let start = Instant::now();
        let saved = flush_settings(app.handle()).await;
        let took = start.elapsed();
        assert!(!saved, "die Antwort des Einstellungsfensters zählt");
        assert!(
            took >= Duration::from_millis(250),
            "wartet auf die Antwort: {took:?}"
        );
        assert!(took < UPPER, "{took:?}");
        assert_eq!(
            *main_asked.lock().unwrap(),
            0,
            "das Hauptfenster wird nicht gefragt"
        );
    }

    // spec: UI-125
    #[tokio::test]
    async fn w3_silent_settings_window_ends_the_wait_after_at_most_3_s() {
        let app = tauri::test::mock_app();
        let _main = window(&app, MAIN_WINDOW);
        let _settings = window(&app, SETTINGS_WINDOW);
        let start = Instant::now();
        let saved = flush_settings(app.handle()).await;
        let took = start.elapsed();
        assert!(!saved);
        assert!(
            took >= Duration::from_millis(2_000),
            "wartet auf eine Antwort: {took:?}"
        );
        assert!(
            took < UPPER,
            "Höchstdauer 3 s (mit Toleranz) überschritten: {took:?}"
        );
    }

    // spec: UI-125
    #[tokio::test]
    async fn w4_an_answering_settings_window_is_not_held_for_3_s() {
        let app = tauri::test::mock_app();
        let settings = window(&app, SETTINGS_WINDOW);
        let h = app.handle().clone();
        settings.listen(FLUSH_SETTINGS_EVENT, move |event| {
            h.emit(&reply_name(event.payload()), true).unwrap();
        });
        let start = Instant::now();
        assert!(flush_settings(app.handle()).await);
        assert!(
            start.elapsed() < Duration::from_millis(1_000),
            "{:?}",
            start.elapsed()
        );
    }

    // spec: UI-125
    #[tokio::test]
    async fn w6_silent_settings_window_does_not_prevent_quitting() {
        let app = tauri::test::mock_app();
        install_settings_flush(app.handle());
        let _main = window(&app, MAIN_WINDOW);
        let _settings = window(&app, SETTINGS_WINDOW);
        let order = record_quit_questions(&app, false, true);
        report_ready(&app).await;
        let (core, dir) = core_app("w6");
        let quitting = Quitting::default();
        let start = Instant::now();
        // Ohne Crawl entscheidet der Kern „beenden“; die Mock-Laufzeit kennt kein `exit` (der Aufgaben-Thread endet dort
        // mit einer Panik). Maßgeblich ist, dass der Merker „wird beendet“ gesetzt wird.
        request_quit(core, app.handle().clone(), quitting.clone());
        while !quitting.is_set() && start.elapsed() < UPPER + Duration::from_secs(2) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let took = start.elapsed();
        let names: Vec<&str> = order.lock().unwrap().iter().map(|(n, _)| *n).collect();
        assert_eq!(names, vec!["settings", "main"]);
        assert!(
            quitting.is_set(),
            "ein stummes Einstellungsfenster verhindert das Beenden nicht ({took:?})"
        );
        assert!(took < UPPER + Duration::from_secs(2), "{took:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    // spec: UI-125
    #[tokio::test]
    async fn w7_quit_without_settings_window_asks_main_without_delay() {
        let app = tauri::test::mock_app();
        let main = window(&app, MAIN_WINDOW);
        let asked = Arc::new(Mutex::new(None::<Instant>));
        let (a, h) = (asked.clone(), app.handle().clone());
        main.listen("os:flush-ui-state", move |event| {
            *a.lock().unwrap() = Some(Instant::now());
            h.emit(&reply_name(event.payload()), false).unwrap();
        });
        let (core, dir) = core_app("w7");
        let start = Instant::now();
        request_quit(core, app.handle().clone(), Quitting::default());
        while asked.lock().unwrap().is_none() && start.elapsed() < UPPER {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let at = asked.lock().unwrap().expect("Hauptfenster wurde gefragt");
        assert!(
            at.duration_since(start) < Duration::from_millis(1_000),
            "{:?}",
            at.duration_since(start)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    // spec: UI-125
    #[tokio::test]
    async fn r1_close_right_after_opening_does_not_wait() {
        // Fenster offen, Listener noch nicht registriert, kein „bereit“ (Schließen direkt nach dem Öffnen).
        let app = tauri::test::mock_app();
        install_settings_flush(app.handle());
        let _main = window(&app, MAIN_WINDOW);
        let _settings = window(&app, SETTINGS_WINDOW);
        let took = timed_close(&app).await;
        assert!(took < Duration::from_millis(500), "{took:?}");
    }

    // spec: UI-125
    #[tokio::test]
    async fn r2_close_without_pending_change_does_not_wait() {
        let app = tauri::test::mock_app();
        let asked = ready_settings_window(&app, Some(Duration::ZERO)).await;
        let took = timed_close(&app).await;
        assert!(took < Duration::from_millis(1_000), "{took:?}");
        assert_eq!(*asked.lock().unwrap(), 1);
    }

    // spec: UI-125
    // spec: OUT-222
    #[tokio::test]
    async fn r3_close_with_pending_change_waits_for_the_answer() {
        let app = tauri::test::mock_app();
        let asked = ready_settings_window(&app, Some(Duration::from_millis(400))).await;
        let took = timed_close(&app).await;
        assert!(
            took >= Duration::from_millis(350),
            "wartet auf die Bestätigung: {took:?}"
        );
        assert!(took < UPPER, "{took:?}");
        assert_eq!(*asked.lock().unwrap(), 1);
    }

    // spec: UI-125
    #[tokio::test]
    async fn r4_close_of_a_silent_ready_window_ends_after_at_most_3_s() {
        let app = tauri::test::mock_app();
        let _asked = ready_settings_window(&app, None).await;
        let took = timed_close(&app).await;
        assert!(took >= Duration::from_millis(2_000), "{took:?}");
        assert!(took < UPPER, "Höchstdauer 3 s (mit Toleranz): {took:?}");
    }

    // spec: UI-125
    #[tokio::test]
    async fn r5_closing_twice_ends_both_closes_and_the_window_stays_usable() {
        let app = tauri::test::mock_app();
        let asked = ready_settings_window(&app, Some(Duration::from_millis(400))).await;
        let start = Instant::now();
        let first = close_settings(app.handle()).expect("erstes Schließen");
        let second = close_settings(app.handle()).expect("zweites Schließen");
        let limit = UPPER + Duration::from_secs(2);
        tokio::time::timeout(limit, first).await.unwrap().unwrap();
        tokio::time::timeout(limit, second).await.unwrap().unwrap();
        assert!(start.elapsed() < UPPER, "{:?}", start.elapsed());
        assert!(*asked.lock().unwrap() >= 1);
        // Die Mock-Laufzeit meldet das Fenster als sichtbar (wie nach einem Wiederöffnen): es muss danach noch da und
        // weiter schließbar sein.
        assert!(tauri::Manager::get_webview_window(&app, SETTINGS_WINDOW).is_some());
        let again = timed_close(&app).await;
        assert!(again < UPPER, "{again:?}");
    }

    // spec: UI-125
    #[tokio::test]
    async fn r6_reopening_during_a_waiting_close_leaves_a_usable_window() {
        // Wiederöffnen = `show` auf dem noch vorhandenen Fenster (apps/desktop/src/app/windows.ts). In der Mock-Laufzeit ist
        // das Fenster immer sichtbar; geprüft wird, dass es nach dem wartenden Schließen noch vorhanden ist, auf Anfragen
        // antwortet und ein späteres Schließen wieder normal (mit Bestätigung, ohne Hänger) abläuft.
        let app = tauri::test::mock_app();
        let asked = ready_settings_window(&app, Some(Duration::from_millis(400))).await;
        let task = close_settings(app.handle()).expect("Schließen");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let w = tauri::Manager::get_webview_window(&app, SETTINGS_WINDOW).expect("noch vorhanden");
        w.show().unwrap();
        tokio::time::timeout(UPPER + Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        assert!(tauri::Manager::get_webview_window(&app, SETTINGS_WINDOW).is_some());
        assert!(
            flush_settings(app.handle()).await,
            "das gehaltene Fenster antwortet"
        );
        let took = timed_close(&app).await;
        assert!(took < UPPER, "{took:?}");
        assert!(*asked.lock().unwrap() >= 3);
    }

    // spec: UI-125
    // spec: OUT-222
    #[tokio::test]
    async fn r7_closing_settings_while_quitting_does_not_block_quitting() {
        let app = tauri::test::mock_app();
        let main = window(&app, MAIN_WINDOW);
        let asked = ready_settings_window(&app, Some(Duration::from_millis(400))).await;
        let h = app.handle().clone();
        main.listen("os:flush-ui-state", move |event| {
            h.emit(&reply_name(event.payload()), true).unwrap();
        });
        let (core, dir) = core_app("r7");
        let quitting = Quitting::default();
        let start = Instant::now();
        request_quit(core, app.handle().clone(), quitting.clone());
        tokio::time::sleep(Duration::from_millis(50)).await;
        let close = close_settings(app.handle()).expect("Schließen");
        while !quitting.is_set() && start.elapsed() < UPPER + Duration::from_secs(2) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            quitting.is_set(),
            "Beenden läuft trotz Schließens weiter ({:?})",
            start.elapsed()
        );
        assert!(start.elapsed() < UPPER, "{:?}", start.elapsed());
        tokio::time::timeout(UPPER, close).await.unwrap().unwrap();
        assert!(*asked.lock().unwrap() >= 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    // spec: UI-125
    #[tokio::test]
    async fn r8_close_without_installed_shell_state_does_not_wait() {
        // Robustheit: ohne `install_settings_flush` (kein Zustand) wartet das Schließen nicht und hängt nicht.
        let app = tauri::test::mock_app();
        let _settings = window(&app, SETTINGS_WINDOW);
        let took = timed_close(&app).await;
        assert!(took < Duration::from_millis(500), "{took:?}");
    }
}

/// Zeichnet auf, wann welches Fenster beim Beenden gefragt wird. Das Hauptfenster antwortet mit `main_ok`.
fn record_quit_questions(
    app: &tauri::App<tauri::test::MockRuntime>,
    settings_answers: bool,
    main_ok: bool,
) -> Arc<Mutex<Vec<(&'static str, Instant)>>> {
    let order = Arc::new(Mutex::new(Vec::new()));
    let main = tauri::Manager::get_webview_window(app, MAIN_WINDOW).unwrap();
    let settings = tauri::Manager::get_webview_window(app, SETTINGS_WINDOW).unwrap();
    let (o, h) = (order.clone(), app.handle().clone());
    settings.listen(FLUSH_SETTINGS_EVENT, move |event| {
        o.lock().unwrap().push(("settings", Instant::now()));
        if settings_answers {
            h.emit(&reply_name(event.payload()), true).unwrap();
        }
    });
    let (o, h) = (order.clone(), app.handle().clone());
    main.listen("os:flush-ui-state", move |event| {
        o.lock().unwrap().push(("main", Instant::now()));
        h.emit(&reply_name(event.payload()), main_ok).unwrap();
    });
    order
}

async fn wait_for(order: &Arc<Mutex<Vec<(&'static str, Instant)>>>, n: usize, limit: Duration) {
    let start = Instant::now();
    while order.lock().unwrap().len() < n && start.elapsed() < limit {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

// spec: UI-125
// spec: OUT-222
#[tokio::test]
async fn w5_quit_asks_the_settings_window_before_main() {
    let app = tauri::test::mock_app();
    install_settings_flush(app.handle());
    let _main = window(&app, MAIN_WINDOW);
    let _settings = window(&app, SETTINGS_WINDOW);
    // Hauptfenster meldet „nicht gespeichert“ → das Beenden bricht danach ab (kein `exit` in der Mock-Laufzeit).
    let order = record_quit_questions(&app, true, false);
    report_ready(&app).await;
    let (core, dir) = core_app("w5");
    let quitting = Quitting::default();
    request_quit(core, app.handle().clone(), quitting.clone());
    wait_for(&order, 2, UPPER).await;
    let names: Vec<&str> = order.lock().unwrap().iter().map(|(n, _)| *n).collect();
    assert_eq!(names, vec!["settings", "main"]);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!quitting.is_set());
    let _ = std::fs::remove_dir_all(dir);
}

// ---- Zweite Runde -------------------------------------------------------------------------------------------------

/// Einstellungsfenster wie das echte: Listener, der nach `delay` antwortet (`None` = stumm), dann „bereit“.
/// Liefert die Zahl der Anfragen an das Fenster.
async fn ready_settings_window(
    app: &tauri::App<tauri::test::MockRuntime>,
    delay: Option<Duration>,
) -> Arc<Mutex<u32>> {
    install_settings_flush(app.handle());
    let settings = window(app, SETTINGS_WINDOW);
    let asked = Arc::new(Mutex::new(0u32));
    let (a, h) = (asked.clone(), app.handle().clone());
    settings.listen(FLUSH_SETTINGS_EVENT, move |event| {
        *a.lock().unwrap() += 1;
        if let Some(d) = delay {
            let reply = reply_name(event.payload());
            let h = h.clone();
            std::thread::spawn(move || {
                std::thread::sleep(d);
                h.emit(&reply, true).unwrap();
            });
        }
    });
    report_ready(app).await;
    asked
}

async fn timed_close(app: &tauri::App<tauri::test::MockRuntime>) -> Duration {
    let start = Instant::now();
    let task = close_settings(app.handle()).expect("Einstellungsfenster vorhanden");
    tokio::time::timeout(UPPER + Duration::from_secs(2), task)
        .await
        .expect("Schließen endet")
        .unwrap();
    start.elapsed()
}
