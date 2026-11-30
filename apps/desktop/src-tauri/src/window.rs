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
/// Meldung des Einstellungsfensters, dass sein Listener für [`FLUSH_SETTINGS_EVENT`] steht.
pub const SETTINGS_FLUSH_READY_EVENT: &str = "os:settings-flush-ready";

/// UI-125 (Nachtrag 29.11.2026): Zustand des Schließens des Einstellungsfensters.
#[derive(Default)]
pub struct SettingsFlush {
    /// Das aktuelle Einstellungsfenster hat gemeldet, dass sein Listener steht.
    ready: AtomicBool,
    /// Zählt Schließvorgänge; nur der letzte darf das (versteckte) Fenster zerstören.
    closing: AtomicU64,
}

/// Verwaltet [`SettingsFlush`] und hört auf [`SETTINGS_FLUSH_READY_EVENT`] (einmal beim Start der Hülle).
pub fn install_settings_flush<R: Runtime>(handle: &AppHandle<R>) {
    handle.manage(SettingsFlush::default());
    let state_handle = handle.clone();
    handle.listen_any(SETTINGS_FLUSH_READY_EVENT, move |_| {
        if let Some(state) = state_handle.try_state::<SettingsFlush>() {
            state.ready.store(true, Ordering::SeqCst);
        }
    });
}

fn settings_ready<R: Runtime>(handle: &AppHandle<R>) -> bool {
    handle
        .try_state::<SettingsFlush>()
        .is_some_and(|state| state.ready.load(Ordering::SeqCst))
}

/// Wie [`flush_settings`], aber nur, wenn das Einstellungsfenster bereit gemeldet hat; sonst sofort `true` (dann gibt es
/// niemanden, der antworten könnte, und wartende Änderungen gehen über `pagehide` an den Kern).
#[doc(hidden)]
pub async fn flush_settings_if_ready<R: Runtime>(handle: &AppHandle<R>) -> bool {
    if !settings_ready(handle) {
        return true;
    }
    flush_settings(handle).await
}

/// UI-125: Schließen des Einstellungsfensters. Es wird sofort unsichtbar; nach dem Absetzen offener Änderungen wird es
/// zerstört, sofern es dann noch unsichtbar ist und kein späteres Schließen läuft (Wiederöffnen hält es am Leben).
#[doc(hidden)]
pub fn close_settings<R: Runtime>(
    handle: &AppHandle<R>,
) -> Option<tauri::async_runtime::JoinHandle<()>> {
    let window = handle.get_webview_window(SETTINGS_WINDOW)?;
    let ticket = handle
        .try_state::<SettingsFlush>()
        .map(|state| state.closing.fetch_add(1, Ordering::SeqCst) + 1);
    // Ohne Verstecken (Fehler der Plattform) wird am Ende ohne Sichtbarkeitsprüfung zerstört.
    let hidden = window.hide().is_ok();
    let handle = handle.clone();
    Some(tauri::async_runtime::spawn(async move {
        flush_settings_if_ready(&handle).await;
        let latest = handle
            .try_state::<SettingsFlush>()
            .map(|state| state.closing.load(Ordering::SeqCst));
        if let Some(w) = handle.get_webview_window(SETTINGS_WINDOW) {
            if settings_close_destroys(latest == ticket, hidden, w.is_visible().unwrap_or(true)) {
                let _ = w.destroy();
            }
        }
    }))
}

/// Darf ein Schließvorgang das Einstellungsfenster am Ende zerstören? Nur der letzte Vorgang, und nur, wenn das Fenster
/// noch unsichtbar ist (wieder geöffnet → bleibt); ließ es sich nicht verstecken, wird ohne Prüfung zerstört.
fn settings_close_destroys(latest_close: bool, hidden: bool, visible: bool) -> bool {
    latest_close && (!hidden || !visible)
}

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
            // window disappears at once and is destroyed once its writes are answered (at most 3 s).
            api.prevent_close();
            close_settings(window.app_handle());
        }
        WindowEvent::Destroyed => {
            if window.label() == SETTINGS_WINDOW {
                if let Some(state) = window.app_handle().try_state::<SettingsFlush>() {
                    state.ready.store(false, Ordering::SeqCst);
                }
            }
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
        flush_settings_if_ready(&handle).await;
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
mod settings_close_tests {
    use super::settings_close_destroys;

    // spec: UI-125
    // Nachtrag 29.11.2026, Nacharbeit fix-e2e-races: Wiederöffnen während des Wartens lässt das Fenster bestehen.
    #[test]
    fn reopening_or_a_later_close_keeps_the_settings_window() {
        assert!(
            settings_close_destroys(true, true, false),
            "still hidden: destroy"
        );
        assert!(
            !settings_close_destroys(true, true, true),
            "reopened meanwhile: keep"
        );
        assert!(
            !settings_close_destroys(false, true, false),
            "a later close owns the window"
        );
        assert!(
            settings_close_destroys(true, false, true),
            "could not hide: close as before"
        );
    }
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
