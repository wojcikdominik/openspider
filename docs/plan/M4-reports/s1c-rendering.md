# S1c – Zielschutz beim JavaScript-Rendering über die Engine-Sitzung (OUT-275, AGENT-020)

Zweig `paket/s1c-rendering` (enthält S1a und S1b), Worktree `openspider-wt/s1c`. Grundlage: OUT-275 samt Klärungen
vom 14.12.2026, AGENT-020, Plan `docs/plan/serverbetrieb.md` („Teilpakete von S1“), Bericht S1b („Rendering mit
`block` bis S1c“).

## Entwurf

### Wie die Sitzung den Schutz bekommt

Neue Methode am Abruf-Trait: `os_fetch::Fetch::target_guard() -> Option<Arc<TargetGuard>>` (Standard `None`).

- `os_fetch::guard::ProtectedFetcher` liefert **seinen** `TargetGuard` (dasselbe `Arc`, mit dem er Clients festlegt).
- Durchreichende Hüllen reichen ihn weiter wie schon `target_protection()`: `os_engine::resume::PrimedFetch`,
  `os_mcp::target::ProtectedFetcher`, `os_cli::auth::ProfileFetcher` (beide Transporte).
- `os_engine::crawl::make_shared` baut die Rendering-Sitzung mit
  `Session::new(cfg, fetcher.render_config(), fetcher.target_protection(), fetcher.target_guard())`.

Begründung gegen einen Weg über `EngineDeps`: Der Abrufer ist die einzige Quelle, die Abruf und Browser denselben
Schutz garantiert. Ein separat übergebener Guard könnte von dem des Abrufers abweichen (andere Positivliste, anderes
Testnetz); die Hüllen reichen `target_protection` bereits durch, `target_guard` folgt demselben Muster. Die Engine kann
außerdem Widersprüche erkennen: Meldet ein Abrufer Schutz (`TargetProtection::Guarded`), teilt aber keinen Guard, gibt
es **keinen** Browser (`Network::Refused`), nie einen ungeschützten.

### Sitzung (`crates/os-engine/src/render_glue.rs`)

- `Session` kennt drei Netzwege: `Direct` (ohne Schutz, unverändert), `Guarded(Arc<TargetGuard>)`, `Refused`.
- `Guarded`: `GuardedBrowser::launch(launch_opts, guard)` startet das SOCKS5-Gateway aus `os_fetch::guard::gateway`
  mit diesem Guard und den Browser mit `guarded_launch_opts(opts, port)`. Diese Funktion ändert **nur** die Netzteile:
  `protected_network = true`, Proxy `socks5://127.0.0.1:<port>` (ohne Bypass, ohne Proxy-Zugangsdaten),
  `host_resolver_rules = ["MAP * ~NOTFOUND , EXCLUDE 127.0.0.1"]` (Namen löst das Gateway über den Guard auf, inklusive
  der Host-Auflösungen der Konfiguration). Alles andere bleibt die Einstellung der normalen Sitzung: Tab-Zahl
  (`tab_limit`), Neustart nach Seiten und Speicher, Cookie-Speicher aus, `Accept-Language`, Chromium-Pfad,
  Netzeinstellungen (`network`) inklusive Testzertifikaten.
- Gateway und Browser leben gemeinsam; `close()` und `Drop` beenden das Gateway.
- Startprobe vor dem Crawl: `Session::preflight` (aufgerufen in `start_crawl` und `resume_crawl`, außer SERP und mit
  eingespeistem Renderer). Bei JavaScript-Rendering mit Schutz startet sie Gateway und Browser einmal genau so, wie die
  Sitzung es tun wird, und schließt sie wieder. Startet er nicht (oder `Refused`), endet der Start mit
  `EngineError::Invalid("JavaScript-Rendering mit Zielschutz: Browser nicht startbar (…); der Crawl startet nicht ohne
  Schutz")` – vor dem Anlegen der Crawl-Datei, ohne Request. Im CLI ist das Exit-Code 2 (wie in S1b), bei MCP ein
  Werkzeugfehler. Die Probe kostet einen zusätzlichen Browserstart je geschütztem Rendering-Crawl.
- Ressourcen, die der Browser wegen des Schutzes nicht laden darf, bekommen den Grund `private_target`
  (`render_glue::PRIVATE_TARGET`, bisher `excluded`).

### Was vom alten Weg übrig ist

- `crates/os-cli/src/exec.rs`: `guarded_renderer` und die beiden `deps.renderer = …` sind entfernt; das CLI hängt
  keinen Renderer mehr ein. `ProfileFetcher::guard()` (nur von dort benutzt) ist entfernt, an seine Stelle tritt
  `Fetch::target_guard`.
- `crates/os-mcp/src/crawl_service.rs` und `crates/os-app/src/mcp/session.rs`: kein eigener Renderer mehr; vor dem
  Crawl nur noch `render_guard::check_browser` (ist ein Chromium auffindbar, sonst sofortiger Werkzeugfehler wie
  bisher).
- `crates/os-mcp/src/render_guard.rs` ist auf zwei Funktionen geschrumpft:
  - `check_browser(cfg)` (neu, siehe oben),
  - `launch(cfg, policy)` – öffentliche Signatur unverändert, weil `crates/os-mcp/tests/k17_tools.rs` sie benutzt;
    sie baut nur noch den `TargetGuard` aus der Domainliste und ruft `os_engine::render_glue::GuardedBrowser::launch`
    (derselbe Startweg wie die Sitzung).
  - Entfernt: `GuardedRenderer`, `launch_with_guard` (nur vom CLI benutzt), `launch_through`; `gateway` ist nur noch
    für den vorhandenen Modultest da (`#[cfg(test)]`).
- `EngineDeps.renderer` (eingespeister Renderer) gibt es weiter; ihn nutzen nur noch Tests. Ein eingespeister Renderer
  umgeht den Schutz (er ist kein Browser der Sitzung); die Startprobe entfällt dann.

## „Blocked By = Private target“: Weg bis zur Spalte

1. Browser: `os-render` `intercept.rs` fragt je Anfrage `policy.blocked_reason(url)`; die Policy der Engine
   (`render_glue::Policy`) antwortet bei einer Ablehnung durch `Fetch::target_denial` (Positivliste, Domainliste,
   Literaladressen) mit `private_target`. Abgefangene Anfragen erreichen das Netz nicht. Was über das Gateway läuft,
   lehnt das Gateway zusätzlich nach Auflösung ab (0 Verbindungen).
2. `RenderedPage.blocked` → `worker.rs` (`write.blocked`) → `writer_m2.rs` → Tabelle `render_blocked(url_id, position,
   url, reason, status)`. `reason` ist freier Text: **keine Migration nötig**.
3. Ressourcenliste (UI-036): Die App liest `os_store::queries::app_support::selected_links` (Ressourcen-Linktypen) und
   `resource_extras`. „Blocked By“ kommt aus der Ziel-URL: Der Abruf der Engine lehnt dasselbe Ziel ab und speichert
   `no_response_reason = blocked_private_target` (S1a). Neu in `resource_extras`: `blocked_private_target` →
   „Private target“ (bisher „Error“).
4. `fetch()`/XHR hinterlassen keinen DOM-Link. Neu: `render_glue::add_private_target_links` legt für jede vom Schutz
   abgelehnte Browser-Anfrage ohne vorhandenen Link einen Link vom Typ `Other` (Herkunft „dynamisch geladen“) an; so
   steht auch der abgelehnte `fetch` in der Ressourcenliste und die Engine prüft das Ziel (abgelehnt, 0 Requests).
5. Befunde: „Blocked Resource“ (Response Codes) und „Pages With Blocked Resources“ (JavaScript) zählen nur
   `render_blocked.reason IN ('robots','error')` bzw. `'robots'`. `private_target` zählt nicht (CRAWL-083, TECH-102);
   Regressionstest unten.

Geänderte Dateien in os-store: nur `queries/app_support.rs` (keine Migration, `schema.rs`/`read_api.rs` unverändert).

## Kriterium → Test

| Kriterium | Test |
|---|---|
| Rendering: Skript, Bild, `fetch` vom zweiten Fixture-Server über `127.0.0.1:<port2>` und den nicht gelisteten `fremd.test` → 0 Requests, „Blocked By = Private target“; gelisteter Host lädt | `crates/os-cli/tests/zielschutz_rendering.rs::requires_chromium_rendering_refuses_private_targets_with_their_own_reason` |
| Abgelehnte Ressourcen zählen nicht als blockierte Ressourcen (CRAWL-083, TECH-102) | derselbe Test (Ansichten „JavaScript › Pages With Blocked Resources“, „Response Codes › Blocked Resource“ leer, keine `render_blocked`-Zeile außer `private_target`) |
| MCP-Crawls rendern über die Engine-Sitzung hinter der Domainliste | `crates/os-mcp/tests/zielschutz_rendering.rs::requires_chromium_mcp_crawl_renders_behind_the_domain_list` |
| Gleiches Verhalten `allow`/`block`: gleiche Zeilen in `q_urls`/`q_links`, ohne und mit Rendering, Digest, OUT-270-Zertifikat, zwei Tabs | `crates/os-engine/tests/zielschutz_rendering.rs::requires_chromium_allow_and_block_give_the_same_rows` |
| Browser unter Schutz nicht startbar → kein Crawl, keine Datei, 0 Requests | `crates/os-engine/tests/zielschutz_rendering.rs::rendering_without_a_shared_guard_never_starts_the_crawl` |
| Messung > 64 Hostnamen | `crates/os-engine/tests/zielschutz_rendering.rs::many_hostnames_allow_against_block` (`#[ignore = "Benchmark …"]`) |
| Startweg für MCP-Browser mit Domainliste (bestehend) | `crates/os-mcp/tests/k17_tools.rs::chromium_uses_the_connection_guard_for_document_requests` (unverändert) |
| CLI `block` + Rendering, 0 Requests an private Ziele (bestehend, S1b) | `crates/os-cli/tests/zielschutz_cli.rs::requires_chromium_rendering_with_block_reaches_no_private_target` (unverändert) |

Fixture: `tests/fixtures/s1c-rendering/scenario.toml` (zweiter Listener `{{PORT2}}` als zweiter Fixture-Server,
Hostnamen unter `.test`).

Nebenbefund der Testläufe: Im Gleichheitstest lief der Browser im `block`-Lauf mit Rendering zwei Seiten gleichzeitig
(höchstens 2 gleichzeitige Abrufe von `xhr.test`), im `allow`-Lauf nur einen. Die Tab-Zahl der Sitzung begrenzt auch
der freie Speicher (`tab_limit`, 300 MB je Tab); auf dem ausgelasteten Build-Rechner schwankt das. Der Test setzt
`rendering.tabs = 2` und `threads = 2` und gibt die beobachtete Gleichzeitigkeit aus, prüft sie aber nicht (sonst
wäre er vom Speicher der Maschine abhängig).

## Messung (`many_hostnames_allow_against_block`, einmal, Build-Rechner, Dev-Profil)

100 Hostnamen `h0…h99.viele.test` auf einem Loopback-Server, 1500 Seiten, Breitensuche wechselt reihum die Hostnamen,
5 Threads, ohne Rendering. `block` mit Testschnittstelle (Loopback als öffentlich).

| Lauf | Laufzeit | Seiten 200 | Requests | neue Verbindungen am Server | Client-Neuaufbauten | Verbindungsversuche |
|---|---|---|---|---|---|---|
| allow | 0,79 s | 1500 | 1601 | 101 | – | – |
| block | 0,84 s | 1500 | 1601 | 1111 | 1109 | 1111 |

Die Laufzeit unterscheidet sich kaum (+6 %), aber `block` baut bei mehr als 64 abwechselnden Hostnamen fast für jede
Anfrage einen neuen festgelegten Client (LRU mit 64 Plätzen läuft leer) und öffnet entsprechend 11-mal so viele
Verbindungen. Auf Loopback ohne TLS ist das billig; mit HTTPS kostet jeder Neuaufbau einen TLS-Handshake und die
Wiederverwendung der Verbindung geht verloren. Vorschlag (nicht gebaut): Clients nach geprüfter Adresse statt nach
Hostname schlüsseln (Hostnamen derselben Adresse teilen sich einen Client, Hostname-Prüfung bleibt im Guard), oder die
Kapazität an `speed.threads`/Hostzahl koppeln; alternativ ein Client mit eigenem DNS-Resolver, der nur geprüfte
Adressen zurückgibt (dann entfallen die Neuaufbauten ganz). Das Gateway (Browser) hat eine feste Grenze von 64
gleichzeitigen Verbindungen; weitere werden verworfen.

## Befehle und Exit-Codes (Build-Rechner, `CARGO_TARGET_DIR=$B/target-s1c`, je Schritt allein unter `heavy.lock`)

| Befehl | Exit |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| `cargo build -p os-cli --bin openspider` | 0 |
| `cargo test -p os-fetch -- --skip zeitbudget::` | 0 |
| `cargo test -p os-render -- --skip zeitbudget::` | 0 |
| `cargo test -p os-engine -- --skip zeitbudget::` | 0 |
| `cargo test -p os-mcp -- --skip zeitbudget::` | 0 |
| `cargo test -p os-cli -- --skip zeitbudget::` | 0 |
| `cargo test -p os-store -- --skip zeitbudget::` | 0 |
| `cargo test -p os-app --test crawl_future_size --test cmd_mcp_service --test mcp_clients --test render_provision` | 0 |
| `cargo test -p os-engine --test zielschutz_rendering many_hostnames_allow_against_block -- --ignored --nocapture` | 0 |

Unverändert grün mitgelaufen: `os-mcp` `acceptance_f1_private_addresses`, `f1_private_address_forms`, `k17_tools`;
`os-fetch` `guard_protection`; `os-cli` `zielschutz_cli`; `os-app` `crawl_future_size`.

Vorher (Entwicklungsstand) zwei Fehlschläge, behoben: `Session::guarded` ungenutzt (Clippy, entfernt); die Fixture
brauchte für `fetch` auf einen anderen Ursprung `Access-Control-Allow-Origin`, sonst wertet Chromium die Antwort als
Fehler (`render_blocked.reason = error`).

## Geänderte Dateien

- `crates/os-fetch/src/http.rs`, `crates/os-fetch/src/guard/fetcher.rs`
- `crates/os-engine/src/render_glue.rs`, `crawl.rs`, `lifecycle.rs`, `resume.rs`, `worker.rs`
- `crates/os-model/src/write_m2.rs` (nur Doku des Grundes)
- `crates/os-mcp/src/render_guard.rs`, `crawl_service.rs`, `target.rs`
- `crates/os-app/src/mcp/session.rs`
- `crates/os-cli/src/exec.rs`, `crates/os-cli/src/auth.rs`
- `crates/os-store/src/queries/app_support.rs`
- neu: `tests/fixtures/s1c-rendering/scenario.toml`, `crates/os-engine/tests/zielschutz_rendering.rs`,
  `crates/os-mcp/tests/zielschutz_rendering.rs`, `crates/os-cli/tests/zielschutz_rendering.rs`

`Cargo.toml`/`Cargo.lock`, Migrationen, `schema.rs`, `read_api.rs`, Spec, `CHANGELOG.md`, `docs/release/`: unverändert.

## Angepasste bestehende Tests

Keine. `k17_tools` nutzt `render_guard::launch` mit unveränderter Signatur. Der Kommentar in
`zielschutz_cli.rs::requires_chromium_rendering_with_block_reaches_no_private_target` („sonst Exit-Code 2 vor dem
Crawl“) stimmt weiterhin: Die Startprobe der Engine bricht mit Exit-Code 2 ab.

## Abweichungen

- `ProfileFetcher::guard()` (CLI, nur intern benutzt) entfernt; ersetzt durch `Fetch::target_guard`.
- Startprobe: ein zusätzlicher Browserstart je Rendering-Crawl mit Schutz (vor dem Crawl, danach geschlossen).
  Bricht der Browser erst während des Crawls ab, verhalten sich Seiten wie ohne Schutz (Renderfehler je Seite,
  Neustart durch die Sitzung) – nie ohne Gateway.
- Weiterleitungen im Browser auf private Ziele, die erst das Gateway ablehnt (nicht die Vorprüfung), erscheinen als
  Fehler (`error`), nicht als `private_target`; der Browser liefert dafür nur einen Netzfehler.
- Commits nach Bereich: zwischen `mcp:` und `cli:` ist der Stand nicht baubar (das CLI benutzte die entfernte
  `launch_with_guard`); ab dem `cli:`-Commit wieder.

## Unklarheiten in der Spec

- OUT-275 sagt nicht, ob ein abgelehnter `fetch`/XHR ohne DOM-Link in der Ressourcenliste erscheinen soll. Umgesetzt:
  ja, als Link `Other` mit Herkunft „dynamisch geladen“ (sonst gäbe es für ihn keine Zeile mit „Private target“).
- Rendering mit Testzertifikaten aus den Netzeinstellungen (OUT-270) ist unabhängig vom Zielschutz nicht möglich
  (`os_render::trust::validate`, M2-N01). Der Gleichheitstest prüft die OUT-270-Seite deshalb im Lauf ohne Rendering
  mit `network.trusted_certificates`, im Lauf mit Rendering über die Root-Zertifikate des Abrufs.
- Ob die Gleichzeitigkeit der Tabs unter Schutz garantiert sein muss, sagt die Spec nicht; die Sitzung nutzt dieselbe
  Tab-Grenze wie ohne Schutz.

## Hinweise für S1d

- `Fetch::target_guard` ist der einzige Weg, auf dem der Browser den Schutz bekommt; jede neue Abruf-Hülle (auch für
  Fortsetzen/Manifest) muss `target_protection` **und** `target_guard` durchreichen, sonst startet kein Browser
  (`Refused`, Startprobe bricht ab).
- `resume_crawl` macht die Startprobe nach `prepare` (Konfiguration und Warteschlange der Datei sind dann schon
  geschrieben); der Crawl bleibt fortsetzbar.
- Client-Neuaufbauten bei vielen Hostnamen (Messung oben) betreffen Docker-/Server-Crawls mit vielen Subdomains.
