# S1e – Die Desktop-App führt geschützte Crawls geschützt weiter (06 OUT-275, Klärung 7) – Bauerbericht

Stand 14.12.2026, Zweig `paket/s1e-app-geschuetzt` (enthält S1a–S1d, S2, S3; Crawl-Datei Schema 9), Worktree
`openspider-wt/s1e`. Grundlage: OUT-275 Klärung 7 in der Fassung vom 14.12.2026 (Nutzerentscheidung), Abschnitt
„Fortsetzen“, Akzeptanzkriterium „Fortsetzen“, Klärungen 3, 5, 8 und 17; Bericht S1d.

**Alle Exit-Codes unten stammen aus dem eigenen Zielverzeichnis `$B/target-s1e`** auf dem Build-Rechner.

## Was gebaut ist

1. **Ein gemeinsamer Aufbau des geschützten Abrufs in der App** (`crates/os-app/src/session/protection.rs`):
   `protected_fetcher(app, config, policy)` ist der bisherige Aufbau des MCP-Servers der App, unverändert verschoben
   (Abrufkonfiguration aus dem Crawl, `with_network` aus den Netzwerkeinstellungen der App, Proxy-Kennwort aus dem
   Schlüsselbund, `os_mcp::target::ProtectedFetcher` mit Regel aus `DomainPolicy`). Der MCP-Server der App
   (`mcp/session.rs`) ruft ihn jetzt über diese Funktion auf; es gibt keinen zweiten Aufbau.
   Die Oberfläche nutzt `ui_fetcher(app, config)` = `check_browser` (wie MCP vor einem Lauf mit Rendering) +
   `protected_fetcher` mit `ui_policy()` = `DomainPolicy::default().protecting_private_targets()` – keine Domainliste,
   private Ziele gesperrt, keine Positivliste. Das ist genau die Regel, mit der der MCP-Server der App einen
   `block`-Crawl fortsetzt (`policy.protecting_private_targets()`), nur ohne Domainliste.
   - **Proxy (Klärung 5):** wie bei MCP – der Schutz verbindet direkt mit den geprüften Adressen; ein eingestellter
     Proxy wird nicht benutzt und nicht abgelehnt (die Ablehnung vor dem Crawl gilt nur für das CLI).
   - **Rendering (Klärung 5, 15):** wie bei MCP – `deps.renderer = None`, die Rendering-Sitzung der Engine startet
     Chromium hinter dem Gateway des Schutzes des Abrufers (`Fetch::target_guard`); vorher prüft `check_browser`, ob ein
     Chromium verfügbar ist.
2. **Entscheidung je Crawl** (`protection::continuation`): liest `private_targets` und `private_targets_exceptions` aus der
   Crawl-Datei.
   - `block` und Ausnahme ≠ `1` → `Continuation::Protected`: der Weg läuft mit `ui_fetcher`.
   - `block` und Ausnahme `1` → Fehler `CmdError { code: Permission, message_key: "err-crawl-private-targets" }`, bevor
     etwas geändert oder abgerufen wird.
   - sonst (`allow`, Schlüssel fehlt) → `Continuation::Unprotected`: unverändert der bisherige Abruf.
   `control::ensure_unprotected` (S1d) ist entfernt; `private_targets_error()` und `engine_error` bleiben (Rückfall
   der Engine → derselbe Hinweis).
3. **Die drei Wege:**
   - „Fortsetzen“ (`control::resume`): geschützt mit `ui_fetcher`, sonst wie bisher (gespeicherte Netzwerkeinstellung
     des Starts bzw. `control::fetcher`). Gemeinsamer Start über `spawn_resume<F: Fetch>`.
   - „Neu crawlen“ (`commands/crawl.rs`, `mutate`): Entscheidung vor dem Vorgang; im Vorgang `recrawl_urls` mit
     `ui_fetcher` bzw. wie bisher `control::fetcher`. „Entfernen“ prüft nichts und bleibt für jeden Crawl erlaubt.
   - „URLs hinzufügen“ (`commands/crawl_add.rs`): Entscheidung im Vorgang vor jedem Einreihen (wie S1d, derselbe Weg
     wie `err-crawl-readonly`). Läuft die Engine dieses Crawls, gehen die URLs wie bisher an sie (ein laufender
     `block`-Crawl läuft nach dem Rückfall der Engine immer geschützt). Sonst reiht die App mit
     `os_engine::lifecycle::add_urls_to_file_for(…, protection)` ein: bei einem abgeschlossenen Crawl entsteht der
     geschützte Abrufer **vor** dem Einreihen und meldet seinen Schutz; bei einem pausierten Crawl meldet die App
     `UI_PROTECTION` (`block`, keine Ausnahme), „Fortsetzen“ läuft danach geschützt. Danach `resume_crawl` mit dem
     geschützten Abrufer bzw. wie bisher mit `HttpFetcher`.
4. **Engine** (`lifecycle.rs`): neu `add_urls_to_file_for(file, urls, cfg, protection: TargetProtection)`;
   `add_urls_to_file` ruft sie mit `TargetProtection::Unprotected` auf (Verhalten unverändert: ein `block`-Crawl wird
   ohne Abrufer immer abgewiesen). Ein `block`-Crawl nimmt URLs nur an, wenn `protection` Schutz mit `block` meldet;
   sonst `EngineError::PrivateTargetsRequired`. Der Rückfall in `prepare`/`prepare_recrawl` (`ensure_protection` gegen
   den tatsächlichen Abrufer) ist unverändert: Ein `block`-Crawl läuft nie mit einem Abrufer weiter, der keinen Schutz
   meldet.
5. **Testschnittstelle in der App** (`protection::attach_test_network(app, TestNetwork)`, `#[doc(hidden)]`): hängt das
   Testnetz aus S1a an jeden geschützten Abruf dieser `App` (Oberfläche und MCP-Server der App). Dafür ein
   Konstruktor `os_mcp::target::ProtectedFetcher::with_test_network(cfg, policy, allow_private, test)`, der
   `os_fetch::guard::ProtectedFetcher::with_test_network` mit derselben Regel (`guard_rule`) baut.
   **Beleg „nur aus Rust erreichbar“:** Die Funktion ist eine Rust-Funktion ohne Aufrufer im Produktcode (`grep -rn
   attach_test_network crates apps` findet nur die Definition und `crates/os-app/tests/zielschutz_app.rs`); sie ist kein
   registrierter Befehl (`Registry`), liest keine Umgebungsvariable und keinen Konfigurationsschlüssel; der Slot
   (`TestNetworkSlot`) ist privat und hat nur diesen Schreiber. Ohne Aufruf ist er leer, und `protected_fetcher` baut
   den Abrufer wie zuvor mit `ProtectedFetcher::new`.
6. **Hinweistext** `err-crawl-private-targets` in `apps/desktop/src/i18n/errors/i18n/{de,en}.ftl` neu formuliert: Er
   trifft jetzt nur noch den Fall „Zielschutz mit Liste erlaubter interner Hosts“ – die App kennt die Liste nicht,
   weiterführen mit der Kommandozeile (`--private-targets block` und dieselben erlaubten Hosts). Gleicher Schlüssel in
   beiden Sprachen, keine Platzhalter, keine Verweise; die Texte unterscheiden sich (Prüfung „identisches Deutsch“).

CLI und MCP (STDIO) sind unverändert. Der MCP-Server der App verhält sich unverändert (derselbe Aufbau, nur verschoben).

## Fall → Test

Abkürzungen: **A** = `crates/os-app/tests/zielschutz_app.rs`, **E** = `crates/os-engine/tests/zielschutz_fortsetzen.rs`,
**M** = Einheitentest in `crates/os-mcp/src/target.rs`. Alle tragen `// spec: OUT-275` (MCP-Fälle zusätzlich `AGENT-020`).

Fixture in A: ein Fixture-Server (os-testsite, Szenario im Test) auf Loopback, IPv4 und IPv6 am selben Port.
`site.test` → `127.0.0.1` (Host-Auflösung CRAWL-123), `intern.site.test` → `::1`. Das Testnetz der App stuft nur
`127.0.0.1` als öffentlich ein; `::1` bleibt privat. Gezählt wird am Fixture-Server je Host (`requests()` /
`count(host, path)`); dass der Zähler private Abrufe sieht, belegt die Gegenprobe ohne Schutz.

| Fall | Test |
|---|---|
| Fortsetzen, `block` ohne Liste: läuft weiter, öffentliche Seiten abgerufen, privates Ziel 0 Requests und „Blocked (private target)“, Manifest `block`/`0`, Lauf ging durch den Schutz der App | A `resume_of_a_block_crawl_runs_protected` |
| URLs hinzufügen, `block` ohne Liste: öffentliche neue URL abgerufen, private neue URL und privater Link 0 Requests und „Blocked“, Manifest `block`/`0` | A `adding_urls_to_a_block_crawl_runs_protected` |
| Neu crawlen, `block` ohne Liste: Startseite neu abgerufen, privates Ziel bleibt 0 Requests und „Blocked“, Manifest `block`/`0`; Entfernen danach möglich, ruft nichts ab | A `recrawl_of_a_block_crawl_runs_protected` |
| `block` mit Liste: Fortsetzen, URLs hinzufügen, Neu crawlen → `err-crawl-private-targets` (`Permission`), 0 Requests, 0 Verbindungsversuche, Datei unverändert, Manifest `block`/`1`; Entfernen möglich | A `a_block_crawl_with_an_allow_list_is_rejected_with_a_notice` |
| `allow`: Fortsetzen, Neu crawlen, URLs hinzufügen wie bisher ohne Schutz (privates Ziel wird abgerufen, Status 200), kein Lauf durch den Schutz, Manifest `allow`/`0` | A `a_crawl_without_protection_is_not_affected` |
| MCP-Server der App setzt `block`-Crawl geschützt fort (auch `allow_private_targets = true`), ohne Testnetz: 0 Requests, „Blocked“, Manifest `block` | A `the_app_mcp_server_resumes_a_block_crawl_protected` |
| Hinweistext in beiden Sprachdateien, nennt Liste erlaubter Hosts, `--private-targets block`, `--allow-private-host` | A `the_notice_exists_in_both_language_files` |
| Engine: URLs einreihen in `block`-Crawl nur mit gemeldetem Schutz `block`; ungeschützt/`allow` → `PrivateTargetsRequired`, nichts eingereiht; danach geschützt fortgesetzt, URL abgerufen, `block`/`0` | E `adding_urls_to_a_block_crawl_needs_a_protected_caller` |
| Engine-Rückfall unverändert (Fortsetzen, Neu crawlen, Einreihen ohne Abrufer) | E `the_engine_rejects_every_unprotected_continuation_of_a_block_crawl` (unverändert) |
| Testkonstruktor des MCP-Abrufers nutzt den gemeinsamen Schutz | M `the_test_network_constructor_uses_the_shared_guard` |

## Geänderte Erwartungen in Tests aus S1d (Spec-Änderung Klärung 7, keine Lockerung)

Alle in `crates/os-app/tests/zielschutz_app.rs` (Datei des S1d-Bauers):

| Test S1d | Bisher | Jetzt |
|---|---|---|
| `resume_of_a_block_crawl_is_rejected_with_a_notice` | `crawl.resume` → `err-crawl-private-targets`, 0 Requests | ersetzt durch `resume_of_a_block_crawl_runs_protected` (läuft geschützt, private Ziele 0 Requests/„Blocked“, `block`/`0`) |
| `adding_urls_to_a_block_crawl_is_rejected_with_a_notice` | Vorgang endet mit dem Hinweis | ersetzt durch `adding_urls_to_a_block_crawl_runs_protected` |
| `recrawl_of_a_block_crawl_is_rejected_with_a_notice` | `crawl.recrawl` → Hinweis; Entfernen möglich | ersetzt durch `recrawl_of_a_block_crawl_runs_protected` (Entfernen weiter geprüft) |
| — | — | neu `a_block_crawl_with_an_allow_list_is_rejected_with_a_notice`: die bisherige Ablehnung, jetzt für `exceptions = 1` |
| `a_crawl_without_protection_is_not_affected` | Neu crawlen/URLs hinzufügen ohne Hinweis | strenger: zusätzlich Fortsetzen, privates Ziel wird ohne Schutz abgerufen (Zähler-Gegenprobe), kein Lauf durch den Schutz |
| `the_app_mcp_server_resumes_a_block_crawl_protected` | Erwartung unverändert | nur auf die neue Fixture umgestellt (zwei Hosts) |
| `the_notice_exists_in_both_language_files` | Text enthält `--private-targets block` | zusätzlich „Liste erlaubter interner Hosts“ bzw. „list of allowed internal hosts“ und `--allow-private-host` |

Die Fixture der Datei ist von `synthetic:n=20` mit `*.test`-Auflösung auf ein Szenario mit öffentlichem und privatem
Host umgestellt, damit „private Ziele 0 Requests, öffentliche abgerufen“ in einem Lauf prüfbar ist.

## Rote Tests in `acceptance_s1d_app` (erwartet)

**Keine.** Entgegen der Erwartung ist `cargo test -p os-app --test acceptance_s1d_app` grün (4/4):
`for_an_allow_crawl_resume_add_urls_and_recrawl_work_as_before`, `the_app_refuses_resume_of_a_block_crawl_with_a_notice`,
`the_app_refuses_recrawl_on_a_block_crawl_with_a_notice`, `the_app_refuses_add_urls_on_a_block_crawl_with_a_notice`.
Die Datei ist auftragsgemäß nicht gelesen. Die eigenen Tests belegen, dass ein `block`-Crawl **ohne** Positivliste jetzt
geschützt weiterläuft; dass die drei „refuses“-Tests grün bleiben, spricht dafür, dass ihre Fixture den Crawl mit
`private_targets_exceptions = 1` anlegt (dann ist die Ablehnung weiter richtig) oder die Ablehnung anders herbeiführt.
**Bitte vom Testagenten prüfen lassen**, ob die Datei den Fall „`block` ohne Liste“ noch abdeckt.

## Befehle und Exit-Codes (Build-Rechner, `CARGO_TARGET_DIR=$B/target-s1e`)

| Schritt | Exit |
|---|---|
| `cargo fmt --all --check` (Endstand) | 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` (vor dem Einheitentest in os-mcp und Endstand) | 0 / 0 |
| `cargo test -p os-app --test zielschutz_app -- --skip zeitbudget::` (7/7) | 0 |
| `cargo test -p os-mcp -- --skip zeitbudget::` (erster Lauf) | 101 – nur `m2_process::exports_match_core_cli_writers…`: „build os-cli before focused MCP process tests“ (Binary fehlte im neuen Zielverzeichnis; Cargo brach danach ab) |
| `cargo build -p os-cli --bin openspider` | 0 |
| `cargo test -p os-mcp --no-fail-fast -- --skip zeitbudget::` (mit Binary) | 0 |
| `cargo test -p os-engine -- --skip zeitbudget::` (`zielschutz_fortsetzen` 8/8) | 0 |
| `cargo test -p os-app --no-fail-fast --test zielschutz_app --test cmd_crawl_add_m2 --test cmd_mcp_service --test crawl_cmd_open --test crawl_future_size --test active_owner_app --test acceptance_fix_sel_mutations --test acceptance_d06_crawl --test session_feed --test b4_startfix --test beta_stop --test acceptance_k4_19_no_request -- --skip zeitbudget::` | 0 |
| `cargo test -p os-app --no-fail-fast --test acceptance_s1d_app -- --skip zeitbudget::` (4/4) | 0 |
| `npm ci` | 0 |
| `npm run -w apps/desktop typecheck` | 0 |
| `npm run -w apps/desktop test -- --maxWorkers=1` | 1 – Aufruffehler von mir (Skript setzt schon `--maxWorkers=2`, Vitest lehnt doppelte Angabe ab); kein Test gelaufen |
| in `apps/desktop`: `node ../../scripts/lint-css.mjs && npx vitest run --maxWorkers=1` (gleiches Skript, ein Worker; 226 Dateien, 1786 Tests, 2 übersprungen) | 0 |

Am Ende gelöscht: `$B/target-s1e` und `node_modules` des Baums `$B/wt/s1e`. Die Logs `$B/wt/s1e-*.log` bleiben liegen.

## Geänderte Dateien

- App: `crates/os-app/src/session/protection.rs` (neu), `src/session/{mod,control}.rs`, `src/commands/{crawl,crawl_add}.rs`,
  `src/mcp/session.rs`; Test `tests/zielschutz_app.rs`.
- Engine: `crates/os-engine/src/lifecycle.rs`; Test `tests/zielschutz_fortsetzen.rs` (ein Test ergänzt).
- MCP: `crates/os-mcp/src/target.rs` (Testkonstruktor + Einheitentest).
- Oberfläche: `apps/desktop/src/i18n/errors/i18n/{de,en}.ftl` (nur der Text von `err-crawl-private-targets`).
- Bericht: `docs/plan/M4-reports/s1e-app-geschuetzt.md`.

Keine Änderung an `Cargo.toml`, `Cargo.lock`, `package.json`, Spec, `CHANGELOG.md`, `docs/release/`, Schaltern,
Manifest-Schlüsseln oder Migrationen.

## Abweichungen

1. **Fixture von `zielschutz_app.rs`** auf ein eigenes Szenario mit zwei Hosts (IPv4 öffentlich, IPv6 privat) umgestellt;
   sie braucht den IPv6-Loopback-Listener der Testsite (`addr6`, auf macOS/Linux vorhanden).
2. **Testschnittstelle gilt für die ganze `App`** (Oberfläche und MCP-Server der App), weil beide denselben Aufbau
   nutzen; der MCP-Test der App läuft bewusst ohne sie.
3. **„Neu crawlen“ geschützt** baut den Abrufer je Stapel von 100 URLs neu (wie der bisherige Weg mit `control::fetcher`).
4. Vitest mit einem Worker über `npx vitest run --maxWorkers=1` im Paketordner statt über `npm run … test` (siehe oben).

## Unklarheiten in der Spec

1. **`allow` mit `private_targets_exceptions = 1`** (z. B. erster Lauf `block` mit Liste, Fortsetzen ohne Schutz):
   Klärung 7 spricht von einem „mit `block` begonnenen Crawl“, der eine Positivliste hatte. Umgesetzt: Nur `block` **und**
   `1` wird abgelehnt; ein `allow`-Crawl verhält sich nach dem Auftrag wie bisher (ungeschützt), auch mit `1`. Bitte
   bestätigen.
2. **„URLs hinzufügen“ bei laufender Engine:** Die URLs gehen ohne neue Prüfung an die laufende Engine dieses Crawls
   (ein laufender `block`-Crawl ist nach dem Rückfall der Engine immer geschützt; einen Crawl mit Positivliste kann in
   der App keine eigene Engine führen, weil die App ohne Liste nicht startet). Für einen Crawl mit Positivliste wird
   trotzdem vorher abgelehnt (Klärung 7 „lehnt die App die drei Wege … ab“).
3. **„URLs hinzufügen“ bei pausiertem Crawl:** Es wird nur eingereiht, nicht abgerufen; die App meldet der Engine den
   Schutz ihres späteren Abrufs (`UI_PROTECTION`), ohne den Abrufer schon zu bauen. Abgerufen wird erst mit „Fortsetzen“,
   das die Engine erneut gegen den tatsächlichen Abrufer prüft.
