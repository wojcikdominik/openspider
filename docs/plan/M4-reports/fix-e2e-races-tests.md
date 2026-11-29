# Abnahme fix-e2e-races (Produktteil) – unabhängiger Testagent

Stand: 29.11.2026, Zweig `fix/e2e-races-tests` auf der Lieferung (`f86cb796`). Grundlage nur die Spec:
05 UI-125 „Nachtrag 29.11.2026 – bestätigte Einstellung geht nicht verloren“ (vier Kriterien) und 06 OUT-222.
Den Bericht des Bauers, seinen Vitest (`fix-e2e-races-prefs.test.ts`) und den neuen Rust-Test in `window_flush.rs`
habe ich nicht gelesen.

## Dateien

- `apps/desktop/src/state/acceptance-fix-e2e-races-prefs.test.tsx` – 17 Vitest-Tests. Das Fenster startet über
  `bootWindow({ kind: "settings" })` wie `settings-entry.tsx`. Dahinter steht ein gesteuerter Test-Kern: er wendet
  `settings.set` beim Empfang als JSON-Merge-Patch (RFC 7396, eigene Umsetzung im Test) an und antwortet erst, wenn
  der Test es sagt. `pagehide` steht für das Verlassen der Seite. Danach zählt nur, was der Kern bis zum nächsten
  Takt erhalten hat, ohne dass die hängende Antwort eintrifft. Die Hülle wird über einen Mock von
  `@tauri-apps/api/event` (`listen`/`emit`) nachgestellt.
- `apps/desktop/src-tauri/tests/acceptance_fix_e2e_races_window.rs` – 7 Rust-Tests mit `tauri::test::mock_app`, die
  `flush_settings` und `request_quit` aufrufen. Mit Zeitgrenzen und Toleranz (Obergrenze 4,5 s).

## Ergebnisse

Läufe auf dem Mac mini (Baum `wt/fix-ai-preview-stale`, per rsync abgeglichen; Rust unter `heavy.lock`, `--locked`):
Vitest-Datei 17/17 grün, Typecheck grün, `cargo test --locked -p openspider-desktop --test
acceptance_fix_e2e_races_window` 7/7 grün, `cargo fmt --all --check` grün, `cargo clippy --locked -p
openspider-desktop --all-targets -- -D warnings` grün.

Gegenprobe: Im Mini-Baum lagen vorübergehend `prefs.ts`, `runtime.ts`, `persistence.ts` und `window.rs` aus
`2da3079c` über dem Lieferstand. Danach wurde der Lieferstand per rsync wiederhergestellt und erneut geprüft
(17/17 grün).

| Test | Spec | neu | alter Stand (`2da3079c`) |
|---|---|---|---|
| A1 zwei Änderungen, erste hängt, `pagehide` → Kern hat beide | UI-125 K1, OUT-222 | grün | **rot** (Kern hat nur die erste) |
| A2 drei Änderungen hinter hängender → Kern hat alle drei | UI-125 K1, OUT-222 | grün | **rot** |
| A3 derselbe Schlüssel zweimal in der Warteschlange → letzter Wert | UI-125 K1 | grün | **rot** (100 statt 125) |
| A4 hängende und wartende Änderung am selben Schlüssel → letzter Wert | UI-125 K1 | grün | **rot** (110 statt 125) |
| A5 `null` (Entfernen) bleibt erhalten neben Geschwisterschlüssel | UI-125 K1, OUT-222 | grün | **rot** |
| A6 gesetzt, dann `null` → im Kern entfernt | UI-125 K1, OUT-222 | grün | **rot** |
| A7 verschachtelte Schlüssel desselben Abschnitts überschreiben sich nicht | UI-125 K1 | grün | **rot** |
| B1 hängende Antwort kommt nach dem Verlassen → nichts doppelt gesendet | UI-125 | grün | rot, nur wegen der Vorbedingung (= A2); der Teil „nicht doppelt“ allein ist gegen alt nicht aussagekräftig |
| B2 ohne wartende Änderung sendet das Verlassen nichts | UI-125 | grün | grün – Regressionswächter, beweist gegen alt nichts |
| B3 nur die bereits gesendete Änderung hängt → wird nicht erneut gesendet | UI-125 | grün | grün – Regressionswächter |
| C1 „fertig“ an die Hülle erst nach Antwort auf alle eigenen Schreibvorgänge | UI-125 K2, OUT-222 | grün | **rot** (kein Listener für `os:flush-settings`) |
| C2 abgelehnter Schreibvorgang blockiert das Schließen nicht | UI-125 K2 | grün | **rot** (kein Listener) |
| C3 alle abgelehnt → Signal kommt trotzdem | UI-125 K2 | grün | **rot** (kein Listener) |
| C4 ohne wartende Änderung → Signal sofort, Kern nicht gefragt | UI-125 K3 | grün | **rot** (kein Listener) |
| C5 Beenden: wartende Zoom-Änderung des Hauptfensters vor „fertig“ beantwortet (`os:flush-ui-state`) | UI-125 K4 | grün | **rot** („fertig“ kam vor der Antwort des Kerns) |
| D1 erste (hängende) Änderung abgelehnt, `pagehide` dazwischen → Schalter zeigt bestätigten Wert, zweite gilt (gerendertes `SettingsFrame`) | UI-125, OUT-222 | grün | grün – bestehendes Verhalten, Regressionswächter |
| D2 die beim Verlassen abgesetzte Änderung abgelehnt → Auswahl zeigt bestätigten Wert | UI-125, OUT-222 | grün | grün – Regressionswächter |
| W1 ohne Einstellungsfenster wartet nichts (< 0,5 s, Ergebnis `true`) | UI-125 K3, OUT-222 | grün | kompiliert nicht (`flush_settings`, `SETTINGS_WINDOW`, `FLUSH_SETTINGS_EVENT` gibt es dort nicht) |
| W2 wartet auf die Antwort des Einstellungsfensters (300 ms, `false`), Hauptfenster wird nicht gefragt | UI-125 K2, OUT-222 | grün | kompiliert nicht |
| W3 stummes Einstellungsfenster → Ende des Wartens nach ≥ 2 s und < 4,5 s | UI-125 K2 | grün | kompiliert nicht |
| W4 antwortendes Fenster wird nicht 3 s festgehalten (< 1 s) | UI-125 K3 | grün | kompiliert nicht |
| W5 Beenden fragt erst das Einstellungs-, dann das Hauptfenster | UI-125 K4, OUT-222 | grün | kompiliert nicht |
| W6 stummes Einstellungsfenster verhindert das Beenden nicht (Merker „wird beendet“ gesetzt) | UI-125 | grün | kompiliert nicht |
| W7 Beenden ohne Einstellungsfenster fragt das Hauptfenster ohne Verzögerung | UI-125 K3 | grün | kompiliert nicht |

Die Rust-Tests habe ich gegen den alten Stand nicht gebaut: Sie verwenden Exporte, die es in `window.rs` von
`2da3079c` nicht gibt. Dort steht `SETTINGS_WINDOW` nur als `os_app::commands::ai_consent::SETTINGS_WINDOW` in
`is_main_window`.

## Befunde

Keiner der Tests ist rot. Aus dem Lesen des Codes ergeben sich zwei kleinere Punkte:

1. **3 s Wartezeit ohne wartende Änderung im Randfall.** Ist der Listener noch nicht registriert oder ist die
   Registrierung gescheitert, wartet jedes Schließen des Einstellungsfensters 3 s. Gründe für eine gescheiterte
   Registrierung: Der Import-Fehler wird in `apps/desktop/src/app/runtime.ts:136-144` mit `.catch(() => undefined)`
   still verschluckt, die Seite lädt gerade neu, oder das JS ist abgestürzt. Das widerspricht in diesem Randfall
   K3 („ohne wartende Änderung verzögert sich das Schließen nicht“). Es gibt keine Meldung im Log. Siehe (a).
2. **Wiederöffnen während des Wartens.** Öffnet der Nutzer die Einstellungen in den bis zu 3 s nach dem Schließen
   neu (Cmd+,), findet `openSettingsWindow` das noch bestehende Fenster (`apps/desktop/src/app/windows.ts:14-16`)
   und holt es nach vorn. Kurz danach zerstört die wartende Aufgabe es (`src-tauri/src/window.rs:77-79`): Das
   Fenster verschwindet. Kein Dauerzustand, ein weiterer Aufruf öffnet ein neues Fenster. Siehe (b).

## (a) Wird der Listener sicher registriert, bevor der Nutzer schließen kann?

Teilweise. Die Registrierung startet in `bootWindow` noch vor dem Laden der Einstellungen
(`apps/desktop/src/app/runtime.ts:136-144`, `ready` erst ab Zeile 145). Die Oberfläche wird erst nach `ready`
gerendert (`apps/desktop/src/app/settings-entry.tsx:8-9`). Eine Änderung kann also erst entstehen, nachdem
`settings.get` beantwortet ist, und `listen` wurde vorher abgeschickt.

Eine harte Reihenfolge-Garantie zwischen dem asynchronen Import plus `listen`-IPC und der `settings.get`-Rundreise
gibt es aber nicht. In der Praxis ist sie sehr wahrscheinlich eingehalten.

Berechtigungen: Das Fenster `settings` steht in `apps/desktop/src-tauri/capabilities/default.json:7`. Die
Berechtigung `core:default` (Zeile 11) schließt die Ereignis-Standardrechte (`listen`/`emit`) ein.

Schließt der Nutzer, bevor der Listener steht, schickt die Hülle trotzdem `emit_to` (`window.rs:168`). Es antwortet
niemand, also wartet die Hülle die vollen 3 s (`window.rs:170`) und zerstört das Fenster danach. Nicht jedes
Schließen wartet dann 3 s, nur dieses frühe – oder jedes, wenn die Registrierung gescheitert ist (Befund 1).

## (b) Kann `prevent_close` + `destroy` das Fenster unbedienbar machen?

Nach dem Code nein, einen Dauerzustand habe ich nicht gefunden:

- **Zweimaliges Schließen:** Jedes `CloseRequested` hält an (`window.rs:74`) und startet eine eigene Aufgabe. Die
  erste zerstört das Fenster. Die zweite findet danach kein Fenster mehr (`get_webview_window` → `None`,
  `window.rs:78`) und tut nichts, wartet aber vorher eventuell bis 3 s. `destroy` löst kein `CloseRequested` aus,
  es gibt also keine Schleife.
- **Schließen während des Beendens:** Beide Wege rufen `flush_settings` parallel auf (`window.rs:77` und `:107`).
  Wird das Fenster zerstört, während `request_quit` noch wartet, läuft dessen Wartezeit ab (≤ 3 s), danach geht das
  Beenden weiter (W6 belegt, dass ein stummes Fenster das Beenden nicht verhindert). `handle.exit(0)` kommt mit
  `code = Some(0)` und wird in `lib.rs:153-158` nicht angehalten.
- **Versteckt statt zerstört:** Kein Code versteckt das Einstellungsfenster. Schlägt `destroy` fehl (Fehler wird mit
  `let _` ignoriert, `window.rs:79`), bleibt das Fenster offen und bedienbar. Das nächste Schließen versucht es
  erneut.
- **Einzige Auffälligkeit:** Befund 2 (Wiederöffnen im Wartefenster lässt das Fenster verschwinden).

## Unklarheiten in der Spec

- K1 sagt „der Kern erhält beide Änderungen“, lässt aber offen, ob der Kern Änderungen gebündelt oder einzeln
  erhalten darf. Ich habe nur den resultierenden Stand geprüft (alle Patches in Bedienreihenfolge), nicht die Zahl
  der Aufrufe. „Kein doppeltes Senden“ heißt im Test: Nach dem Verlassen kommen keine weiteren Aufrufe hinzu.
- A4 (hängende und wartende Änderung am selben Schlüssel, Verlassen erst danach) setzt voraus, dass der Kern in der
  Empfangsreihenfolge anwendet. Die „bekannte Grenze“ der Spec betrifft nur ein Neuladen *zwischen* den beiden
  Bedienungen. Diesen Fall prüft der Test nicht.
- K2 sagt „nach dem Schließen meldet der Kern den neuen Wert“, auch nach einer Ablehnung des Kerns. Im Code antwortet
  das Fenster in diesem Fall ebenfalls mit „fertig“, das Fenster schließt. Ich habe das als richtig gewertet
  („schließen danach in jedem Fall“).

## Nicht geprüft (hier nicht testbar)

- Das echte native Schließen des Einstellungsfensters (`CloseRequested` → `prevent_close` → `destroy`): In der
  Mock-Laufzeit gibt es das Ereignis ohne laufende Ereignisschleife nicht, und `CloseRequestApi` ist nicht
  konstruierbar. Geprüft sind nur die Bausteine `flush_settings` und `request_quit`.
- Das Beenden in der gebauten Tauri-App (Cmd+Q, Menü, `ExitRequested`), samt Neustart und Prüfung des Werts in
  `settings.toml`. In W6 endet die Aufgabe nach dem Setzen des Merkers in `handle.exit`, das die Mock-Laufzeit nicht
  umsetzt.
- Ob ein in `pagehide` abgesetzter `invoke` in WKWebView/WebView2 beim echten Neuladen oder Schließen den Kern
  tatsächlich erreicht (Zustellung während des Entladens). Im Test ist der Aufruf synchron beim Transport angekommen.
  Belegen kann das nur ein E2E-Lauf gegen die echte App.
- Die Weitergabe der Einstellungen zwischen Fenstern per `BroadcastChannel` während des Verlassens.
