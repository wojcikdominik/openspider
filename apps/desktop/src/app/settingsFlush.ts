// UI-125 (Nachtrag 29.11.2026): Antwort des Einstellungsfensters an die Hülle beim nativen Schließen bzw. Beenden
// (src-tauri/src/window.rs, `close_settings` / `flush_settings_if_ready`).
import { diag } from "../ipc/diag";
import { flushPrefs } from "../state/prefs";

/** Die Hülle bittet um das Absetzen offener Einstellungsänderungen; Nutzlast ist der Name des Antwortereignisses. */
export const FLUSH_SETTINGS_EVENT = "os:flush-settings";
/** Meldet der Hülle, dass der Listener steht; ohne diese Meldung schließt sie ohne Wartezeit. */
export const SETTINGS_FLUSH_READY_EVENT = "os:settings-flush-ready";

/**
 * Registriert den Listener und meldet danach „bereit“. Scheitert eines davon, wird der Fehler im Diagnose-Log
 * protokolliert (wie `installGlobalErrorLogging`) und `null` geliefert; wartende Änderungen gehen dann über `pagehide`.
 */
export async function bindSettingsFlush(): Promise<(() => void) | null> {
  let off: (() => void) | undefined;
  try {
    const { listen, emit } = await import("@tauri-apps/api/event");
    off = await listen<string>(FLUSH_SETTINGS_EVENT, (event) => {
      void flushPrefs().then(() => emit(event.payload, true)).catch(() => undefined);
    });
    await emit(SETTINGS_FLUSH_READY_EVENT, true);
    return off;
  } catch (e) {
    off?.();
    const reason = e instanceof Error ? e.message : String(e);
    void diag.logFrontend({ level: "error", message: `settings window: close flush not available: ${reason}`, context: null }).catch(() => undefined);
    return null;
  }
}
