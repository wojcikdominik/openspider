# S1d – Zielschutz über mehrere Läufe: Fortsetzen, Manifest, Docker-Vorgabe (06 OUT-275, OUT-274) – Bauerbericht

Stand 14.12.2026, Zweig `paket/s1d-fortsetzen` (enthält S1a, S1b, S1c und S2), Worktree `openspider-wt/s1d`.
Grundlage: OUT-275 mit den Klärungen 7 und 8 (Orchestrator 14.12.2026), OUT-274 (Nachtrag), OUT-233/OUT-234,
Berichte S1a–S1c und S2. Schema 8 (`0008_private_targets.sql`), `READ_API_VERSION` bleibt 1.

**Alle Exit-Codes unten stammen aus dem eigenen Zielverzeichnis `$B/target-s1d`** auf dem Build-Rechner.

## Was gebaut ist

1. **Zustand im Crawl** (`os-store`, `os-engine`): Jeder Lauf hält in `crawl_meta` fest, ob er unter Zielschutz stand.
   Beim Anlegen schreibt `CrawlFile::create_with_protection` die Werte des ersten Laufs in derselben Transaktion wie
   Kennung und Konfiguration (`CrawlFile::create` ohne Angabe = `allow`/`0`). Fortsetzen (`resume_crawl`) und Neu
   crawlen (`recrawl_urls`) führen die Werte zu Beginn des Laufs fort (`RunProtection::merged`). Die Engine bestimmt den
   Schutz eines Laufs allein aus `Fetch::target_protection()` des übergebenen Abrufers (`lifecycle::run_protection`):
   `block` nur bei `Guarded { private_targets: Block }`; ein geschützter Abrufer im Modus `allow` (MCP mit
   `allow_private_targets = true`) zählt wie ein ungeschützter als `allow` (Klärung 8).
2. **Manifest und Migration**: `0008_private_targets.sql` legt `q_manifest` neu an (alle bisherigen Zeilen Wort für
   Wort wie in 0007) und ergänzt `private_targets` und `private_targets_exceptions`. `SCHEMA_VERSION = 8`,
   `MANIFEST_KEYS` ergänzt, `q_columns` unberührt (die Sicht `q_manifest` hat dieselben Spalten).
3. **Fortsetzen je Oberfläche (Klärung 7)**:
   - CLI: `targets::check_resume` in `plan.rs` vor `check_before_crawl` – ein Crawl mit `private_targets = block`
     setzt nur mit `block` fort, sonst Exit-Code 2 vor jedem Request, Hinweis nennt `--private-targets block` und
     `OPENSPIDER_PRIVATE_TARGETS=block`. Positivliste aus dem aktuellen Aufruf, Proxy-Regel unverändert über
     `check_before_crawl`. Rückfall der Engine in `exec.rs` ebenfalls auf Exit-Code 2 abgebildet.
   - MCP STDIO (`crawl_service::resume`) und MCP der App (`mcp/session.rs::resume_crawl`): für einen `block`-Crawl
     wird die Regel mit `DomainPolicy::protecting_private_targets()` gebaut (`allow_private = false`), unabhängig von
     `allow_private_targets`.
   - Desktop-App: `control::ensure_unprotected` vor „Fortsetzen“ (`crawl.resume`), „URLs hinzufügen“
     (`crawl.addUrls`, vor dem Start des Vorgangs) und „Neu crawlen“ (`crawl.recrawl`; „Entfernen“ ruft nichts ab und
     bleibt möglich). Fehler `CmdError { code: Permission, message_key: "err-crawl-private-targets" }`.
   - Engine-Rückfall: `lifecycle::ensure_protection` in `prepare` (Fortsetzen) und `prepare_recrawl` (Neu crawlen)
     direkt nach `ensure_not_running`, vor jeder Änderung; `add_urls_to_file` (ohne Abrufer) weist einen `block`-Crawl
     immer ab. Fehler `EngineError::PrivateTargetsRequired`.
4. **Docker**: `ENV OPENSPIDER_PRIVATE_TARGETS=block` im Laufzeit-Image (einziger `ENV`-Block, mit Begründung im
   Kommentar). Smoke-Crawls gegen os-testsite auf Loopback setzen `-e OPENSPIDER_PRIVATE_TARGETS=allow` (Konstante
   `ALLOW_PRIVATE_TARGETS`); neuer Smoke-Fall „Zielschutz: Vorgabe block, Abschalten nur mit
   OPENSPIDER_PRIVATE_TARGETS=allow“ (ohne Angabe und mit `--private-targets allow`: 0 Requests laut
   `/__testsite/requests`, Start-URL `0`/„Blocked (private target)“, Hinweis nennt die Variable; mit `-e …=allow`
   Statuscode 200 und Requests). Die Metadatenprüfung des Smoke-Tests erwartet die Variable im Image.

## Kriterium → Test

Abkürzungen: **St** = `crates/os-store/tests/zielschutz_manifest.rs`, **E** = `crates/os-engine/tests/zielschutz_fortsetzen.rs`,
**C** = `crates/os-cli/tests/zielschutz_fortsetzen_cli.rs`, **M** = `crates/os-mcp/tests/zielschutz_fortsetzen_mcp.rs`,
**A** = `crates/os-app/tests/zielschutz_app.rs`, **D** = `packaging/docker/docker.test.mjs`. Alle tragen `// spec: OUT-275`,
MCP-Fälle zusätzlich `AGENT-020`, Docker-Fälle `OUT-274`.

| Kriterium | Test |
|---|---|
| Ohne Schalter: Manifest `allow`/`0`, Goldens additiv | St `a_new_file_without_protection_…`; `read_api_manifest.rs` (`allow`/`0` in neuer Datei); Goldens `out-basic-site.m2.q.txt`, `paused-crawl.q.txt` |
| `block` → `block`; Positivliste → `exceptions = 1`; Hostnamen nicht im Manifest | St `the_first_run_is_stored_…`; E `the_first_run_stores_its_protection_in_the_manifest` (auch Meta und Konfiguration ohne `intern.test`) |
| MCP mit `allow_private_targets = true` zählt als `allow` | E (Lauf `GuardedAllow` → `allow`/`0`); M `mcp_resumes_an_allow_crawl_…` |
| Nach Fortsetzen, jede Kombination (allow/block/block+Liste); „allow, dann block → allow“ | St `every_combination_of_two_runs_…`, `once_a_run_was_allow_…`; E `resuming_continues_the_protection_in_every_allowed_combination`, `after_a_run_with_allow_…`; C `an_allow_crawl_resumes_…` |
| Neu crawlen ist ein Lauf | E `recrawling_is_a_run_and_continues_the_protection` |
| Ältere Datei (Klärung 8): fehlender Wert = `allow` | St `a_file_migrated_from_schema_v7_…`, `the_merge_treats_missing_…`; E `a_file_without_the_keys_counts_as_allow_…`; `read_api_manifest.rs` (migrierte v1/v2 → `NULL`) |
| CLI: block-Crawl nur mit `block`, sonst Exit 2, 0 Requests, Datei unverändert | C `a_block_crawl_does_not_resume_without_block_exit_2_and_no_request` (ohne Schalter, `--private-targets allow`, Variable `allow`) |
| CLI: Positivliste aus dem aktuellen Aufruf | C `resuming_with_block_takes_the_allow_list_from_the_current_call` |
| CLI: Proxy-Regel wie beim Start | C `resuming_with_block_keeps_the_proxy_rule` |
| MCP STDIO: geschützt trotz `allow_private_targets = true` | M `mcp_resumes_a_block_crawl_protected_despite_allow_private_targets` (0 Requests, eingereihte URLs „Blocked (private target)“, Manifest bleibt `block`) |
| MCP in der App: geschützt | A `the_app_mcp_server_resumes_a_block_crawl_protected` |
| App „Fortsetzen“ / „URLs hinzufügen“ / „Neu crawlen“ abgelehnt, je ein Test; Gegenprobe | A `resume_of_…`, `adding_urls_to_…`, `recrawl_of_…`, `a_crawl_without_protection_is_not_affected` |
| Hinweis in beiden Sprachdateien | A `the_notice_exists_in_both_language_files` |
| Engine-Rückfall (Fortsetzen, Neu crawlen, URLs hinzufügen; 0 Requests, Datei unverändert) | E `the_engine_rejects_every_unprotected_continuation_of_a_block_crawl`; Gegenprobe E `adding_urls_without_a_fetcher_keeps_working_…` |
| Migration 7→8, Archiv | `compat_archive.rs` (os-store, os-app) mit `schema-v8`; `archive.test.mjs` |
| Docker: Vorgabe `block` im Image, nur über ENV | D `Zielschutz: Das Image setzt OPENSPIDER_PRIVATE_TARGETS=block …` |
| Docker: Smoke-Crawls auf Loopback mit `allow`, ein Fall für die Vorgabe (ohne Angabe, nur Schalter, mit Variable, Hinweis) | D `Smoke: Crawls gegen os-testsite …`, `Smoke-Hilfen: Request-Zähler …`; der Smoke-Fall selbst läuft mit Docker in der CI (nicht lokal) |

## Wie der Zustand im Crawl steht

- `crawl_meta.private_targets` ∈ {`block`, `allow`}, `crawl_meta.private_targets_exceptions` ∈ {`1`, `0`}; Manifest
  liest beide unverändert (`NULL`, wenn der Schlüssel fehlt).
- Anlegen: `CrawlFile::create_with_protection` (Engine-Start in allen drei Modi Spider/Liste/SERP) – dieselbe Transaktion
  wie Kennung und Konfiguration, also kein Absturzfenster ohne Wert. `CrawlFile::create` (Tests, Fixtures, Werkzeuge
  ohne Abrufer) schreibt `allow`/`0`.
- Fortsetzen: Werte stehen im ersten Schreibbatch des Laufs (`first.meta`, zusammen mit `state = Running`).
- Neu crawlen: `set_meta` in `prepare_recrawl`, nur wenn tatsächlich URLs neu gecrawlt werden.
- Regel (`RunProtection::merged`): `block` ⇔ vorher `block` und dieser Lauf `block`; Ausnahme ⇔ vorher `1` oder dieser
  Lauf `block` mit Positivliste. Eine Positivliste ohne `block` zählt nicht (sie ist ohne Wirkung, Klärung 14).
- Migration setzt nichts; ein Lauf auf einer migrierten Datei schreibt `allow` (Klärung 8).
- Erkennung „mit `block` begonnen“: `CrawlFile::started_protected()` ⇔ `private_targets = block`.

## Für Schema 8 angepasste Tests und Fixtures

| Datei | Änderung | Grund |
|---|---|---|
| `crates/os-store/tests/compat_archive.rs` | `SCHEMA_VERSION == 8`, Schleife `1..=8`, Fremd-WAL-Test auf `schema-v8` | neuer Archivstand je Schema |
| `crates/os-app/tests/compat_archive.rs` | `1..=8` | dito |
| `crates/os-store/tests/acceptance_f01_ai_schema.rs`, `acceptance_k10_requests.rs`, `src/ai/tests.rs` | Schemaversion 7 → 8 (nur Zahl und Kommentar) | Migration läuft bis zum aktuellen Schema |
| `crates/os-store/tests/read_api_manifest.rs` | migrierte v1/v2: zwei neue Schlüssel `NULL`; neue Datei `allow`/`0` (nur ergänzt) | OUT-275 Manifest |
| `crates/os-store/tests/read_api_views.rs` | Vergleich „neue Datei = migrierte v2“: wie bei `html_stored` zusätzlich `private_targets` `allow`→`NULL` und `private_targets_exceptions` `0`→`NULL` | neue Datei kennt den Schutz, migrierte nicht |
| `tests/golden/out-m2-read-api/*.q.txt` (3 Dateien) | `schema_version` 7→8, je zwei Zeilen ergänzt (`allow`/`0` bzw. `NULL`/`NULL` für die migrierte v2) | Goldens additiv |
| `tests/fixtures/migrations/schema-v8/` (neu), `generate.py`, `README.md`, `node/archive.test.mjs` | Archivstand v8 mit `generate.py --only-schema 8` (lokal, braucht git), CSV als Kopie von v7; Seeds 5–8 | wie S2 für v7 |
| `tests/fixtures/ai/f02b-acceptance/crawls/{current,previous}.ospider`, `tests/fixtures/ai/{log,suggest,v01-acceptance}/e2e/*.ospider` | 7 → 8 migriert durch Öffnen mit dem im Worktree gebauten `openspider --load-crawl` auf dem Build-Rechner; `iterdump`-Vergleich: nur `schema_version`, `q_manifest`, `user_version` geändert; Notiz in `f02b-acceptance/README.md` | MCP und Nur-Lesen öffnen ältere Schemata nicht (`MigrationRequired`) |
| `packaging/docker/docker.test.mjs` | Spec-Test erwartet die Inhaltsübersicht „OUT-260 – OUT-276“ statt „– OUT-274“ | war **vor** S1d rot (Spec-Commit `18da9f3e` hat die Zeile erweitert); festgezogen auf den aktuellen Stand, nicht gelockert |

`scripts/ci/read_api_smoke.py` prüft nur die Grundschlüssel des Manifests – keine Änderung nötig. `q_columns` unberührt.

## Wie die App die Ablehnung zeigt

Keine neue Oberfläche. `crawl.resume` und `crawl.recrawl` antworten mit
`CmdError { code: Permission, message_key: "err-crawl-private-targets" }`; `crawl.addUrls` startet wie bisher einen
Vorgang, der mit demselben Fehler endet (derselbe Weg wie `err-crawl-readonly`, sonst bräche die bestehende Prüfung
„kein Crawl / schreibgeschützt“ in `cmd_crawl_add_m2`). Das Frontend zeigt `messageKey` über den vorhandenen
Fehlerweg (Notice bzw. Banner mit `t(messageKey)`). Der Text steht in `apps/desktop/src/i18n/errors/i18n/{de,en}.ftl`
(Katalog der Laufzeitfehler, in dem auch `err-selection-other-crawl` steht) und nennt den Weg: CLI mit
`--private-targets block` oder neuer Crawl.

## Befehle und Exit-Codes (Build-Rechner, `CARGO_TARGET_DIR=$B/target-s1d`)

| Schritt | Exit |
|---|---|
| `cargo fmt --all --check` (Endstand) | 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` (erster Lauf 101: zwei `needless_borrows_for_generic_args` im neuen App-Test, behoben; Endstand) | 0 |
| `cargo build -p os-cli --bin openspider` | 0 |
| `cargo test -p os-store -- --skip zeitbudget::` | 0 |
| `cargo test -p os-engine -- --skip zeitbudget::` | 0 |
| `cargo test -p os-cli -- --skip zeitbudget::` (u. a. `zielschutz_cli` 17/17, `read_api_export`, `read_views_out276`, `acceptance_f02b_cli`) | 0 |
| `cargo test -p os-mcp -- --skip zeitbudget::` | 0 |
| `cargo test -p os-fetch -- --skip zeitbudget::` | 0 |
| `cargo test -p os-app --no-fail-fast --test zielschutz_app --test compat_archive --test crawl_cmd_open --test crawl_future_size --test cmd_mcp_service --test acceptance_f02b_app --test ai_log --test ai_suggest_v01 --test acceptance_v01_e2e_fixture --test active_owner_app --test cmd_crawl_add_m2 --test acceptance_fix_sel_mutations --test session_feed --test b4_startfix --test beta_stop -- --skip zeitbudget::` (erster Lauf rot: `cmd_crawl_add_m2::command_reports_no_crawl_and_honors_readonly_session`, weil die Prüfung zunächst vor dem Vorgang lag; Prüfung in den Vorgang verlegt, Test unverändert) | 0 |
| `cargo test -p os-analyze --test compare_classify` | 0 |
| `cargo test -p os-loadtest --test gen_ui_large_fixture` | 0 |
| `node --test packaging/docker/docker.test.mjs` | 0 |
| `node --test tests/fixtures/migrations/node/archive.test.mjs` | 1 auf dem Build-Rechner (Kopie ohne `.git`, `git rev-parse` scheitert in zwei Release-Tests); lokal 0 (4/4) |
| `openspider --load-crawl` auf Kopien der fünf KI-Fixtures (Migration) | 0 je Datei |

Kein Frontend-Code unter `apps/desktop/src` geändert außer den beiden `.ftl`-Dateien; `npm` nicht gelaufen (siehe
offene Punkte). Am Ende ist `$B/target-s1d` gelöscht. Auf dem Build-Rechner liegen noch die Logs `$B/wt/s1d-*.log` und
der Arbeitsordner der Fixture-Migration `$B/wt/s1d-fix` (nicht gelöscht, da nur `target-s1d` gelöscht werden durfte).

## Geänderte Dateien

- Store: `crates/os-store/migrations/0008_private_targets.sql` (neu), `src/{schema,meta,open,read_api}.rs`, `src/ai/tests.rs`,
  Tests `zielschutz_manifest.rs` (neu), `compat_archive.rs`, `acceptance_f01_ai_schema.rs`, `acceptance_k10_requests.rs`,
  `read_api_manifest.rs`, `read_api_views.rs`.
- Engine: `src/{error,lifecycle,crawl,rescan}.rs`, Test `zielschutz_fortsetzen.rs` (neu).
- CLI: `src/{plan,targets,exec}.rs`, Test `zielschutz_fortsetzen_cli.rs` (neu).
- MCP: `src/{permissions,crawl_service}.rs`, Test `zielschutz_fortsetzen_mcp.rs` (neu).
- App: `src/session/control.rs`, `src/commands/{crawl,crawl_add}.rs`, `src/mcp/session.rs`, Tests `zielschutz_app.rs`
  (neu), `compat_archive.rs`; `apps/desktop/src/i18n/errors/i18n/{de,en}.ftl`.
- Docker: `packaging/docker/{Dockerfile,smoke.mjs,docker.test.mjs}`.
- Fixtures/Goldens/Doku: siehe Tabelle oben; `docs/handbook/src/architecture/crawl-file.md`.

## Abweichungen

1. **Sprachdateien**: Der Auftrag nannte „beide Sprachdateien“; der Hinweis steht im Fehlerkatalog
   `apps/desktop/src/i18n/errors/i18n/{de,en}.ftl`, nicht in `apps/desktop/src/app/i18n/*.ftl` (Menü/Rahmen) – dort
   liegen alle Laufzeitfehler der Befehle.
2. **„URLs hinzufügen“** meldet die Ablehnung als Ergebnis des Vorgangs (wie `err-crawl-readonly`), nicht als Fehler
   des Befehlsaufrufs.
3. **README.md** (Abschnitt Docker) nicht geändert: Er beschreibt das Image des veröffentlichten Stands; die Vorgabe
   gehört mit dem nächsten Release in Handbuch/Release-Notizen (`docs/release/` ist außerhalb des Pakets). Die Doku im
   Image steht im Kommentar des `Dockerfile`.
4. **App: laufender geschützter Crawl** (vom MCP der App gestartet/fortgesetzt): „URLs hinzufügen“ lehnt die App auch
   dann ab, wenn die Engine dieses Crawls gerade geschützt läuft (die URLs würden geschützt abgerufen). Konservativ
   gewählt, weil die App den Schutz der laufenden Engine nicht prüft.
5. Der Smoke-Fall gegen das echte Image läuft nur in der Docker-CI; hier geprüft sind Vertrag und Hilfsfunktionen.

## Unklarheiten in der Spec

1. **Folge für MCP-Crawls der App**: Nach Klärung 7/8 ist jeder MCP-Crawl mit Schutz (Standard
   `allow_private_targets = false`) ein `block`-Crawl. Die App lehnt damit „Fortsetzen“, „URLs hinzufügen“ und „Neu
   crawlen“ in der Oberfläche auch für Crawls ab, die ein Agent über den MCP-Server **der App** gestartet hat; nur MCP
   setzt sie fort. Das folgt wörtlich aus der Spec, ist aber für Nutzer der App vermutlich überraschend – bitte
   bestätigen oder eine Ausnahme festlegen (z. B. App-Fortsetzen über den geschützten Abruf der MCP-Sitzung).
2. **„Entfernen“** von URLs ruft nichts ab und bleibt für `block`-Crawls in der App möglich; die Spec nennt nur die
   drei abrufenden Wege. Bitte bestätigen.
3. **Positivliste ohne `block`**: Zählt nach dieser Umsetzung nicht als Ausnahme (`private_targets_exceptions = 0`), weil
   sie nach Klärung 14 ohne Wirkung bleibt. Die Formulierung „sobald eine Positivliste galt“ ließe auch die andere
   Lesart zu.
4. **Docker und Archivtest**: keine Spec-Frage, aber `archive.test.mjs` braucht ein git-Repository; auf dem
   Build-Rechner (Kopie ohne `.git`) ist er nicht ausführbar.

## Offene Punkte

- `npm run -w apps/desktop typecheck/test` nicht gelaufen: unter `apps/desktop/src` sind nur die zwei `.ftl`-Dateien
  ergänzt (eine Zeile je Datei, kein TS-Code). Falls ein Vitest-Wächter die Kataloge prüft, bitte im Gate mitlaufen lassen.
- Docker-Smoke (`smoke.mjs`) gegen ein gebautes Image steht aus (CI).
