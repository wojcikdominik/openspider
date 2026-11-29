# fix-e2e-races – zwei Testrennen (b4-enter IME, f02-ai-switch) und Produktfrage „verlorene Einstellung“

Zweig `fix/table-test-aria` (Worktree `openspider-wt/fix-table-test`), Basis `main` `2da3079c` + `5fa00086`.

## A – `e2e/acceptance/b4-enter.spec.ts:534` (UI-113, IME-Komposition über CDP)

**Ursache (vermutet, nicht belegt; nach dem zweiten roten Windows-Lauf mit `:413`/`:482` unsicher, siehe D):** Die Wache `await expect(field).toHaveValue(text)` nach `Input.insertText` wartet auf
nichts, weil das Feld den Text schon seit `Input.imeSetComposition` hat. Kommt `compositionend` erst nach dem
Enter-`keydown`, trägt das Enter `isComposing`/229, und `enterStartsCrawl` (`apps/desktop/src/features/header/model.ts:43`)
verwirft es zu Recht. Die roten Läufe (Windows-Chromium, zweimal hintereinander, Zeile 563 `startUrl = null` nach 5 s)
enthalten kein Tastenprotokoll des letzten Enter; ob Rennen oder Produktfehler, ist daraus nicht entscheidbar.

**Änderung:** Der Test schreibt `compositionstart`/`compositionend` mit und wartet vor dem Enter per `expect.poll`, bis
als letztes `compositionend` beobachtet ist. Danach wartet er auf den Protokolleintrag des Enter und hängt ihn an die
Fehlermeldung der Startprüfung. Die Aussage bleibt: während der Komposition kein Start, nach dem Festschreiben startet Enter.

```diff
+        for (const type of ["compositionstart", "compositionend"]) document.addEventListener(type, () => c.__compositions.push(type), true);
 …
       await cdp.send("Input.insertText", { text });
       await expect(field).toHaveValue(text);
+      await expect.poll(async () => page.evaluate(() => (…).__compositions.slice(-1)[0]),
+        "the commit ends the composition").toBe("compositionend");
+      const before = (await page.evaluate(() => (…).__keys)).length;
       await page.keyboard.press("Enter");
-      await expect.poll(async () => pathOf((await snapshot(page)).startUrl)).toBe("/fast/s1");
+      await expect.poll(async () => page.evaluate((n) => (…).__keys.slice(n).some((k) => k.key === "Enter"), before)).toBe(true);
+      const enter = await page.evaluate((n) => (…).__keys.slice(n), before);
+      await expect.poll(async () => pathOf((await snapshot(page)).startUrl), `keydown log of the committing Enter: ${JSON.stringify(enter)}`).toBe("/fast/s1");
```

Ein künftiger roter Lauf zeigt jetzt entweder „the commit ends the composition“ (Chromium meldet kein Ende → Rennen
bzw. Umgebung) oder das Protokoll des Enter: `composing: true`/229 → Rennen in der Testumgebung; sauberes Enter
(`composing: false`, 13) ohne Start → Produktfehler.

## B – `e2e/acceptance/f02-ai-switch.spec.ts:178` (UI-004/UI-013, Schalter aus nach Reload)

**Ursache (belegt am Code, Lauf nicht reproduziert):** `setSwitch` prüft nur den optimistisch umgestellten Schalter.
`usePrefs.patch` (`apps/desktop/src/state/prefs.ts`) veröffentlicht den Wert vor `settings.set`; der Kern wendet den
Patch in einem eigenen Task an (`crates/os-app/src/commands/settings.rs:75`, `spawn_blocking`; Bridge:
`crates/os-app/src/runtime/bridge_proto.rs:200`, `spawn`). Das `settings.get` des neu geladenen Fensters kommt über eine
neue Verbindung und kann vor dem Abschluss dieses Tasks gelesen werden; das `settingsChanged` des Kerns erreicht das neue
Fenster dann nicht mehr (Abo erst nach dem Laden). Ergebnis: Einstellungs- und Hauptfenster zeigen weiter KI.

**Änderung:** `setSwitch` wartet nach dem Umschalten, bis der Kern selbst (`settings.get` im Einstellungsfenster) den neuen
Zustand meldet.

```diff
   if (on) await expect(sw).toBeChecked();
   else await expect(sw).not.toBeChecked();
+  await expect.poll(() => settings.evaluate(async () => {
+    const { settings: api } = await import(/* @vite-ignore */ "/src/ipc/settings.ts");
+    return (await api.get()).aiApp?.previewEnabled === true;
+  }), `core reports the switch ${on ? "on" : "off"}`).toBe(on);
```

## C – Kann eine Einstellung verloren gehen?

**Antwort: Ja – eine Änderung, die hinter einem noch laufenden Schreibvorgang desselben Fensters wartet (`patchTail`),
wurde nie gesendet, wenn das Fenster in dieser Zeit neu geladen oder geschlossen wurde; ein einzelner, schon gesendeter
Aufruf dagegen geht nicht verloren, weil der Kern ihn unabhängig vom Fenster zu Ende führt.**

**Befund am Code**
- `prefs.ts` `patch`: `patchTail.then(() => settingsApi.set(…))`. Bei freiem Schwanz läuft `set` im nächsten Mikrotask,
  also praktisch sofort; läuft schon ein Schreibvorgang, wartet der neue Patch auf dessen Antwort (Rundreise inkl.
  Plattenzugriff). Verschwindet die Seite in dieser Zeit, ist der Patch weg, obwohl der Schalter ihn schon zeigte.
- Kern: ein empfangenes `settings.set` läuft zu Ende, auch wenn das Fenster weg ist (Bridge: `spawn_call` startet einen
  eigenen Task, `close()` bricht nur über `CancelToken` ab, das `settings.set` nicht prüft; Tauri: Command-Handler).
- Tauri-Hülle (`apps/desktop/src-tauri/src/window.rs`): nur `CloseRequested` des Hauptfensters wird angehalten (F-11,
  `flush_frontend` → `os:flush-ui-state`, nur Detailzustand). Das Einstellungsfenster schloss sofort; beim Beenden wurden
  offene Einstellungsänderungen weder im Einstellungs- noch im Hauptfenster (Zoom) abgewartet. `pagehide` wird beim
  Zerstören einer WebView nicht verlässlich ausgelöst.

**Beleg (Vitest, deterministisch):** `apps/desktop/src/state/fix-e2e-races-prefs.test.ts` – Kern-Attrappe mit verzögertem
erstem `settings.set`:
1. Verlustweg: zweiter Patch ist sichtbar (Schalter „an“), der Kern hat nur den ersten gesehen.
2. `pagehide` sendet die wartenden Patches sofort als einen Patch (in Reihenfolge zusammengesetzt, `null` bleibt erhalten),
   der Kern bekommt den Wert, obwohl der erste Schreibvorgang noch läuft; bleibt die Seite erhalten (bfcache), wird nichts
   doppelt gesendet.
3. `pagehide` im selben Task wie das Umschalten gibt den Aufruf noch an den Kern.
4. `flushPrefs` endet erst, wenn alle eigenen Schreibvorgänge beantwortet sind, in Reihenfolge.

Rust: `apps/desktop/src-tauri/tests/window_flush.rs` `settings_flush_waits_for_the_settings_window_and_is_free_without_one`
(ohne Einstellungsfenster sofort `true`; mit Antwort `true`; das Ereignis des Hauptfensters wird nicht benutzt; ohne
Antwort nach 3 s `false`).

**Änderung (kleinste im Stil von `layout.ts`/`persistence.ts`)**
- `state/prefs.ts`: wartende eigene Patches (`unsent`), laufende Schreibvorgänge (`writes`); `sendUnsentPrefs()` für
  `pagehide`, `flushPrefs()` für das kontrollierte Schließen, `bindPrefsUnload()`.
- `app/runtime.ts`: `bindPrefsUnload()` in jedem Fenster; im Einstellungsfenster (Tauri) Listener `os:flush-settings` →
  `flushPrefs()` → Antwort.
- `features/detail/frame/persistence.ts`: `os:flush-ui-state` des Hauptfensters wartet zusätzlich auf `flushPrefs()`.
- `src-tauri/src/window.rs`: `CloseRequested` des Einstellungsfensters → `prevent_close`, `flush_settings` (höchstens 3 s),
  dann `destroy`; `request_quit` ruft vorher `flush_settings` (blockiert das Beenden nicht). Eigener Ereignisname, weil ein
  globaler JS-Listener (`listen`, Ziel `Any`) laut Tauri 2.12 (`event/listener.rs`, `match_any_or_filter`) jedes Ereignis
  empfängt – sonst könnte das Hauptfenster für das Einstellungsfenster antworten und umgekehrt.

```diff
-      const saving = patchTail.then(() => settingsApi.set({ patch: patch as never }));
+      const saving = patchTail.then(() => {
+        const early = sentEarly.get(id);
+        sentEarly.delete(id);
+        if (early) return early;
+        unsent.delete(id);
+        return settingsApi.set({ patch: patch as never });
+      });
```

**Spec-ID:** Die Spec sagt dazu nichts ausdrücklich. Nächstliegend: UI-125 (Persistenz des UI-Zustands, „nach Neustart ist
der Zustand identisch“; Theme/Sprache genannt) und OUT-222 (App-Einstellungen in `settings.toml`). Tests tragen
`// spec: UI-125` und `// spec: OUT-222`. **Vorschlag für einen Nachtrag zu UI-125:** „Eine in den Einstellungen
bestätigte Änderung (das Steuerelement zeigt den neuen Wert) geht nicht verloren, wenn das Einstellungsfenster oder die
App unmittelbar danach geschlossen oder das Fenster neu geladen wird: Das Schließen wartet höchstens 3 s auf die
Bestätigung des Kerns; ein Neuladen gibt wartende Änderungen vorher an den Kern.“

**Restgrenze (nicht behoben):** Beim Verlassen per `pagehide` (Reload/Navigation) geht der zusammengesetzte Patch nach dem
noch laufenden ersten Schreibvorgang über dieselbe Verbindung; der Kern führt beide in eigenen Tasks aus und garantiert
die Reihenfolge nicht. Nur wenn beide denselben Schlüssel ändern (z. B. an und sofort wieder aus) und sich überholen, kann
der ältere Wert gewinnen. Das kontrollierte Schließen (Tauri) wartet dagegen in Reihenfolge. Außerdem halten andere
Fenster eine per Broadcast angekündigte Änderung als „ausstehend“, wenn das sendende Fenster vor der Antwort verschwindet
(kein Abschluss-Broadcast) – deren `settingsChanged`-Lesungen werden dann bis zum nächsten eigenen Patch übergangen
(`prefs.ts` `load`, `pendingPatches.size > 0`). Beides als offene Punkte gemeldet.

## D – Diagnose für die startUrl-Abfrage in `b4-enter` (Zusatzauftrag)

Anlass: zweiter roter Windows-Lauf, `:413` und `:482` in `crawlFastByEnter` (`expect.poll(… startUrl …)` nach 5 s), teils
mit altem Wert, teils ohne Expected/Received (Bridge-Abfrage kam nicht zurück). Vermutung des Orchestrators: Kern hing
beim Anlegen/Ersetzen des Crawls. Nur Diagnose, keine Erwartung und keine Zeit geändert.

- `e2e/fixtures/app.ts`: `AppFixture.bridgeLog()` gibt die von `e2e/support/bridge.ts` schon gepufferte stderr-Ausgabe
  (letzte 100 000 Zeichen) der Bridge dieses Tests zurück (b4-enter nutzt `freshState`, also eine Bridge je Test).
- `b4-enter.spec.ts`: `expectStartPath(page, path, message?)` ersetzt die Abfrage in `crawlFastByEnter` und in `:534`
  (jetzt Zeile 574). Der grüne Pfad ist dieselbe `expect.poll`-Abfrage; nur im `catch` läuft `diagnose()`:
  direkter `crawls.list` über `getClient().invoke` mit Dauer (Abbruch der Messung nach 3 s → `noAnswerWithinMs`),
  Sitzungsstand der Oberfläche (`crawlId`, `phase`, `startUrl`), `replaceDialogOpen`; Kurzfassung plus letzte 1500 Zeichen
  stderr an der Fehlermeldung, vollständig als Anhang `startUrl <pfad> diagnosis`.

Lesart: `crawlsList.answer.noAnswerWithinMs` oder `evaluateFailed` → Kern antwortet nicht; schnelle Antwort mit altem
`startUrl` und `replaceDialogOpen: false` → Start wurde nicht ausgelöst; `replaceDialogOpen: true` → Rückfrage hängt offen.

Beispiel (provoziert auf dem Mini mit vorübergehend falscher Erwartung `/fast/${name}x`, nicht committet, Chromium, Test
„after arrow keys and Escape …“):

```
Expected: "/fast/s1x"
Received: "/fast/s1"
Diagnosis (also attached with bridge stderr): {"replaceDialogOpen":false,"session":{"crawlId":"01a22902-…","phase":"completed",
"startUrl":"http://127.0.0.1:58983/fast/s1"},"crawlsList":{"ms":3,"answer":{"saved":1,"newest":"[{\"canResume\":false,…"}}}
--- bridge stderr, last 1500 of 0 chars ---
```

Hinweis: Die Bridge schreibt im Normalbetrieb nichts auf stderr (0 Zeichen); im Hängefall steht dort nur, was der Kern
von sich aus meldet (Panics, Fehler). Mehr Kernprotokoll bräuchte eine Log-Einstellung für die Bridge in der CI – nicht
geändert (Verhalten), als offener Punkt gemeldet.

## Läufe (Mac mini)

Alle Läufe unter `heavy.lock`, Playwright mit einem Worker, Bridge-Transport, eigener Port 1477; Platte vorher 112–119 GB frei.

| Prüfung | Ergebnis |
|---|---|
| `npm run -w apps/desktop typecheck` | grün (nach A–D) |
| Vitest einzeln: `fix-e2e-races-prefs.test.ts` (4), `n03-prefs`, `persistence`, `app/state`, `fix-ai-preview-stale-sync` | 5 Dateien, 19 Tests grün |
| Vitest voll (`npm run -w apps/desktop test`) | 186 Dateien, 1458 grün, 2 übersprungen (vorbestehend) |
| `cargo fmt --all --check` | erst rot (eigene Zeilen), von Hand nachformatiert, dann grün |
| `cargo clippy -p openspider-desktop --all-targets --locked -- -D warnings` | grün |
| `cargo test -p openspider-desktop --test window_flush` | 2/2 grün |
| Playwright `b4-enter` + `f02-ai-switch`, Projekte chromium und webkit (mit A–C) | 37 grün, 1 übersprungen (IME-Test unter WebKit, gewollt) |
| Playwright `f02-ai-switch --repeat-each=10`, chromium + webkit | 100/100 grün (9,2 min) |
| Playwright IME-Test `--repeat-each=10`, chromium | 10/10 grün |
| Playwright `b4-enter`, chromium + webkit (mit D) | 27 grün, 1 übersprungen (zweimal) |
| Provozierter Fehlerfall D (nicht committet, danach zurückgesetzt) | Diagnose wie oben |

Der Mini kennt die Projekte `chromium` und `webkit` (`--list`).

**Nicht gelaufen:** `cargo test --workspace` (nur das Desktop-Paket ist geändert; der Workspace-Lauf liegt beim Merge-Gate).

## Ungeprüft / offen
- Windows-Chromium (A, B, D) – zeigt die CI. Ob `:534` ein IME-Rennen oder (wie `:413`/`:482`) ein hängender Kern war,
  entscheidet erst ein roter Lauf mit den neuen Meldungen.
- Restgrenze C (Reihenfolge beim `pagehide`-Absetzen, ausstehende Broadcast-Überlagerung in anderen Fenstern), siehe oben.
- Spec-Nachtrag UI-125 (Vorschlag oben).
- Bridge-stderr ist im Normalbetrieb leer; mehr Kernprotokoll bräuchte eine Log-Einstellung in der CI.
- Natives Schließen des Einstellungsfensters und Beenden in der echten Tauri-App (macOS/Windows) – nur Mock-Laufzeit
  (`tauri::test`) und Vitest geprüft.

## Nacharbeit 29.11. (Befunde der Abnahme zu C, Nachtrag 05 UI-125 `f86cb796`)

Befunde (aus `fix-e2e-races-tests.md`): (1) Schließen wartete die vollen 3 s, wenn der Listener des
Einstellungsfensters noch nicht stand oder seine Registrierung gescheitert war (Fehler in `runtime.ts` verschluckt);
(2) Wiederöffnen während der Wartezeit holte das noch bestehende Fenster nach vorn, die wartende Aufgabe zerstörte es
kurz danach. Beides gegen K3 („ohne wartende Änderung verzögert sich das Schließen nicht“).

**Änderung** (Vorschlag des Orchestrators umgesetzt):
- `src-tauri/src/window.rs`:
  - neuer Zustand `SettingsFlush` (managed: `ready`, Zähler `closing`), `install_settings_flush` (in `lib.rs` `setup`)
    hört auf `SETTINGS_FLUSH_READY_EVENT` = `os:settings-flush-ready`; `Destroyed` des Einstellungsfensters setzt
    `ready` zurück.
  - `flush_settings_if_ready`: ohne Bereit-Meldung sofort `true` (wartende Änderungen gehen über `pagehide`).
  - `close_settings` (von `CloseRequested` aufgerufen): Fenster sofort `hide()`, dann `flush_settings_if_ready`,
    danach `destroy` nur, wenn es der letzte Schließvorgang ist und das Fenster noch unsichtbar ist
    (`settings_close_destroys`); ließ es sich nicht verstecken, wird wie bisher zerstört.
  - `request_quit` ruft `flush_settings_if_ready` statt `flush_settings` – gleiche Regeln, blockiert nie länger als
    bisher (höchstens 3 s, ohne Bereit-Meldung gar nicht). Ein verstecktes Einstellungsfenster bleibt für
    `is_main_window` ein Nicht-Hauptfenster; das Beenden fragt es wie ein sichtbares (sein Listener steht noch).
- `src/app/settingsFlush.ts` (neu, aus `runtime.ts` herausgezogen): `bindSettingsFlush()` registriert den Listener
  für `os:flush-settings`, meldet erst danach `os:settings-flush-ready`; scheitert eines, wird der Listener wieder
  entfernt und der Fehler über `diag.logFrontend` (wie `installGlobalErrorLogging`) protokolliert.

**Tests** (`// spec: UI-125`, rot gegen den vorigen Stand – dort fehlen die Bausteine bzw. das Verhalten):
- Rust `tests/window_flush.rs` `settings_close_waits_only_after_the_ready_signal`: stummes Fenster ohne Bereit-Meldung →
  `flush_settings_if_ready` und `close_settings` kehren in < 500 ms zurück; nach der Meldung wartet das Schließen auf
  die Antwort (300 ms).
- Rust Unit `window::settings_close_tests`: wieder geöffnet → bleibt; späterer Schließvorgang besitzt das Fenster;
  noch versteckt → zerstören; Verstecken gescheitert → zerstören. (Die Mock-Laufzeit meldet `is_visible` immer
  `true` und entfernt zerstörte Fenster nicht aus `get_webview_window`; deshalb ist die Entscheidung als reine Funktion
  geprüft, nicht über ein Mock-Fenster.)
- Vitest `src/app/settingsFlush.test.ts` (3): Bereit-Meldung erst nach erfolgreicher Registrierung; gescheiterte
  Registrierung → keine Meldung, Diagnose-Log; gescheiterte Meldung → Listener entfernt, Diagnose-Log.

**Öffentliche Funktionen (für die Abnahmetests):** `flush_settings`, `SETTINGS_WINDOW`, `FLUSH_SETTINGS_EVENT`,
`flushPrefs`, `sendUnsentPrefs`, `bindPrefsUnload` unverändert. Neu: `install_settings_flush`, `flush_settings_if_ready`,
`close_settings`, `SETTINGS_FLUSH_READY_EVENT` (Rust), `bindSettingsFlush`, `FLUSH_SETTINGS_EVENT`/
`SETTINGS_FLUSH_READY_EVENT` (TS, `src/app/settingsFlush.ts`). **Verhaltensänderung:** `request_quit` fragt das
Einstellungsfenster nur noch nach dessen Bereit-Meldung. Probelauf der Abnahmetests gegen diesen Stand (nur im
Mini-Baum, danach entfernt): Vitest `acceptance-fix-e2e-races-prefs.test.tsx` 17/17 grün; Rust
`acceptance_fix_e2e_races_window` 5/7 – **W5 und W6 rot**, beide an `names == ["settings", "main"]`: Ihr Aufbau ruft
`request_quit` ohne `install_settings_flush` und ohne Bereit-Meldung, das Einstellungsfenster wird deshalb (gewollt)
nicht gefragt. Anpassung dort: `install_settings_flush(app.handle())` und `app.emit(SETTINGS_FLUSH_READY_EVENT, true)`
vor `request_quit`. W1–W4, W7 grün (sie rufen `flush_settings` direkt).

**Läufe (Mini, Sperre):** Typecheck grün; Vitest einzeln 5 Dateien/21 Tests grün; Vitest voll 187 Dateien, 1461 grün,
2 übersprungen; `cargo fmt --all --check` erst rot (eigene Zeilen), nachformatiert, grün; clippy Desktop-Paket grün;
`cargo test -p openspider-desktop` alle grün (Lib 9, capabilities 6, no_core_access 2, open_files 6 + 1 ignoriert,
window_flush 3); Playwright `b4-enter` + `f02-ai-switch`, chromium + webkit: 37 grün, 1 übersprungen (IME unter WebKit).

**Restgrenze / ungeprüft:** Lädt das Einstellungsfenster neu (nur Entwicklung), bleibt `ready` gesetzt, bis die neue
Seite sich meldet; ein Schließen genau in diesem Moment wartet bis zu 3 s (wartende Änderungen gingen per `pagehide`).
Echtes Verstecken/Wiederöffnen in WKWebView/WebView2 nicht geprüft (nur Mock-Laufzeit und reine Funktion).
