//! Fensterereignisse: Sichtbarkeit (UI-143) und Schließen/Beenden (F-11).
//!
//! * Sichtbarkeit: `Focused`, `Resized` und `Moved` lösen eine Neuberechnung aus; sichtbar ist ein Fenster, wenn es
//!   angezeigt und nicht minimiert ist. Das Ergebnis geht an `App::set_visibility` (Quelle 2 von 2); die zweite Quelle
//!   ist `visibilitychange` im Frontend. Der Verdeckt-Zustand von macOS (`NSWindowOcclusionState`) ist über Tauri nicht
//!   erreichbar; die Quelle des Frontends deckt ihn ab, soweit die WebView ihn meldet.
//! * Schließen: `CloseRequested` des Hauptfensters und `RunEvent::ExitRequested` (Strg/Cmd+Q) werden angehalten und
//!   als `App::request_quit` weitergegeben; erst bei `QuitDecision::Quit` beendet die Hülle den Prozess. Die Rückfrage
//!   bei laufendem Crawl stellt das Frontend.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use os_app::quit::QuitDecision;
use os_app::{App, WindowId};
use tauri::{AppHandle, Emitter, Listener, Manager, Runtime, Window, WindowEvent};

/// Label des Hauptfensters.
pub const MAIN_WINDOW: &str = "main";
/// Label des Einstellungsfensters.
pub const SETTINGS_WINDOW: &str = os_app::commands::ai_consent::SETTINGS_WINDOW;
/// Fragt das Einstellungsfenster nach dem Absetzen offener Einstellungsänderungen (eigener Name: ein globaler
/// JS-Listener empfängt jedes Ereignis, auch eines an ein anderes Fenster).
pub const FLUSH_SETTINGS_EVENT: &str = "os:flush-settings";

/// Merker, dass der Prozess nach `request_quit` kontrolliert beendet wird.
#[derive(Clone, Default)]
pub struct Quitting {
    exiting: Arc<AtomicBool>,
    pending: Arc<AtomicBool>,
}

impl Quitting {
    /// Läuft das kontrollierte Beenden?
    pub fn is_set(&self) -> bool {
        self.exiting.load(Ordering::SeqCst)
    }

    pub(crate) fn set(&self) {
        self.exiting.store(true, Ordering::SeqCst);
    }
}

/// Reagiert auf ein Fensterereignis.
pub fn on_window_event<R: Runtime>(
    app: &App,
    quitting: &Quitting,
    window: &Window<R>,
    event: &WindowEvent,
) {
    match event {
        WindowEvent::Focused(focused) => {
            report_visibility(app, window);
            if *focused && is_main_window(window.label()) {
                // 08 AI-018, Nachtrag 26.11.2026: zuletzt fokussiertes Hauptfenster für das Einstellungsfenster.
                os_app::commands::ai_consent::note_main_focus(
                    app,
                    WindowId(window.label().to_string()),
                );
            }
        }
        WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
            report_visibility(app, window);
        }
        WindowEvent::CloseRequested { api, .. } if window.label() == MAIN_WINDOW => {
            if !quitting.is_set() {
                api.prevent_close();
                request_quit(app.clone(), window.app_handle().clone(), quitting.clone());
            }
        }
        WindowEvent::CloseRequested { api, .. } if window.label() == SETTINGS_WINDOW => {
            // UI-125/OUT-222 (fix-e2e-races): a setting confirmed in the window may still wait for an earlier write; the
            // window closes once its writes are answered (at most 3 s, then it closes anyway).
            api.prevent_close();
            let handle = window.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                flush_settings(&handle).await;
                if let Some(w) = handle.get_webview_window(SETTINGS_WINDOW) {
                    let _ = w.destroy();
                }
            });
        }
        WindowEvent::Destroyed => {
            app.window_closed(&WindowId(window.label().to_string()));
        }
        _ => {}
    }
}

/// Hauptfenster (Crawl-Fenster): weder das Einstellungsfenster noch ein Visualisierungsfenster (`viz-…`).
fn is_main_window(label: &str) -> bool {
    label != SETTINGS_WINDOW && !label.starts_with("viz")
}

fn report_visibility<R: Runtime>(app: &App, window: &Window<R>) {
    let visible = window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
    app.set_visibility(WindowId(window.label().to_string()), visible);
}

/// Fragt den Kern, ob beendet werden darf, und beendet bei `Quit`.
pub fn request_quit<R: Runtime>(app: App, handle: AppHandle<R>, quitting: Quitting) {
    if quitting.pending.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // Settings changed just before quitting reach the core first; a silent settings window does not block quitting.
        flush_settings(&handle).await;
        if !flush_frontend(&handle).await {
            quitting.pending.store(false, Ordering::SeqCst);
            focus_main(&handle);
            return;
        }
        match app.request_quit().await {
            QuitDecision::Quit => {
                if !os_app::update::install::on_quit(&app).await {
                    quitting.pending.store(false, Ordering::SeqCst);
                    return;
                }
                quitting.set();
                handle.exit(0);
            }
            // The App menu is also available while Settings is in front. Its
            // confirmation lives in main and must be made visible there.
            QuitDecision::Confirm { .. } => focus_main(&handle),
        }
        quitting.pending.store(false, Ordering::SeqCst);
    });
}

/// Holt das Hauptfenster nach vorn (zweiter Start, geöffnete Datei).
pub fn focus_main<R: Runtime>(handle: &AppHandle<R>) {
    if let Some(w) = handle.get_webview_window(MAIN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// UI-008/UI-030: pending frontend edits must reach the shared UI-state file before native close/menu/OS exit.
///
/// Öffentlich nur für den Integrationstest `tests/window_flush.rs` (der unter Windows ein eigenes Manifest braucht,
/// siehe `build.rs`); die Hülle ruft die Funktion nur in diesem Modul auf.
#[doc(hidden)]
pub async fn flush_frontend<R: Runtime>(handle: &AppHandle<R>) -> bool {
    flush_window(handle, MAIN_WINDOW, "os:flush-ui-state").await
}

/// UI-125/OUT-222 (fix-e2e-races): the settings window sends its pending setting writes and answers once the core has
/// confirmed them. `true` without a settings window.
#[doc(hidden)]
pub async fn flush_settings<R: Runtime>(handle: &AppHandle<R>) -> bool {
    flush_window(handle, SETTINGS_WINDOW, FLUSH_SETTINGS_EVENT).await
}

async fn flush_window<R: Runtime>(handle: &AppHandle<R>, label: &str, event: &str) -> bool {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if handle.get_webview_window(label).is_none() {
        return true;
    }
    let reply = format!(
        "os:ui-state-flushed-{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let (send, receive) = tokio::sync::oneshot::channel();
    let listener = handle.once(reply.clone(), move |event| {
        let _ = send.send(event.payload() == "true");
    });
    let sent = handle.emit_to(label, event, reply).is_ok();
    let saved = if sent {
        tokio::time::timeout(std::time::Duration::from_secs(3), receive)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false)
    } else {
        false
    };
    handle.unlisten(listener);
    saved
}

#[cfg(test)]
mod focus_tests {
    use super::*;

    // spec: AI-018 [M4]
    // Nachtrag 26.11.2026: Nur Hauptfenster melden den Fokus; Einstellungs- und Visualisierungsfenster nicht. Das
    // zuletzt gemeldete Hauptfenster bestimmt die Konfiguration der Übersicht im Einstellungsfenster.
    #[test]
    fn only_main_windows_report_their_focus() {
        assert!(is_main_window(MAIN_WINDOW));
        assert!(is_main_window("main-2"));
        assert!(!is_main_window("settings"));
        assert!(!is_main_window("viz-snap-1"));
    }
}
