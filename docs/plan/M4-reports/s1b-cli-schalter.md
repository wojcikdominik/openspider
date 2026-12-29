# S1b – Zielschutz für die Kommandozeile (OUT-275, AGENT-020)

Zweig `paket/s1b-cli-schalter` (enthält S1a), Worktree `openspider-wt/s1b`. Grundlage: OUT-275
(06-output-ops.md) samt Klärungen vom 14.12.2026 (Nr. 2–6, 9), AGENT-020, Plan `docs/plan/serverbetrieb.md`
„Teilpakete von S1“. Der Schutz selbst ist der aus S1a (`os_fetch::guard`); S1b baut keine zweite Prüfung, sondern
schaltet ihn für CLI-Crawls ein.

## Was gebaut wurde

- **Schalter und Umgebung** (`crates/os-cli/src/targets.rs`, `args.rs`, `plan.rs`):
  `--private-targets block|allow`, `--allow-private-host <host[:port]>` (mehrfach), `OPENSPIDER_PRIVATE_TARGETS`,
  `OPENSPIDER_ALLOW_PRIVATE_HOSTS` (kommagetrennt).
  - Die strengere Quelle gewinnt; widersprechen sich Schalter und Variable, steht ein Hinweis auf stderr.
  - Werte exakt `block`/`allow` (`PrivateTargets::parse_exact`); jeder andere Wert, auch leer, ist Exit-Code 2 vor dem
    Crawl. `OPENSPIDER_ALLOW_PRIVATE_HOSTS` leer = keine Einträge, leeres Element = Exit-Code 2 (Klärung 4).
  - Positivliste = Vereinigung aus Schalter und Variable; ungültige Einträge nennen Quelle und Eintrag
    (`AllowEntry::parse` aus S1a). Einträge ohne `block` werden trotzdem geprüft, dazu ein Hinweis, dass sie nur mit
    `block` wirken.
  - Die Umgebung wird beim Bauen des Plans gelesen (`plan::build`, `build_for_task*`), also auch für `--run-task`.
    Für Tests ist sie einspeisbar (`targets::TargetEnv::from_pairs`, `plan::build_with_env`), ohne die
    Prozessumgebung zu ändern.
- **Geschützter Abruf** (`auth.rs`, `exec.rs`): Mit `block` baut `exec::crawl_fetcher` einen
  `ProtectedFetcher` (S1a) mit Positivliste und Host-Auflösungen; `ProfileFetcher` trägt ihn, so bleiben
  Profil-Anmeldung und Cookies erhalten. Die Engine holt jeden Abrufzweck (Seiten, robots.txt, Sitemaps,
  Listen-Sitemaps, externe Prüfung, Weiterleitungsziele, Ressourcen) über diesen Abrufer. Ohne Schalter und Variable
  bleibt der bisherige `HttpFetcher` unverändert im Einsatz.
- **Start-URL abgelehnt** (`exec.rs`): neue Klasse `StartProblem::PrivateTarget`. Exit-Code 0 auch mit
  `--fail-on-start-error`, Warnung `Start-URL … durch den Zielschutz abgelehnt (--private-targets block): <Grund>` mit
  Hostname und Grund aus der Ablehnung des Schutzes (vom Abrufer für die Start-URL mitgeschrieben). Gleiche Behandlung
  wie „Start-URL per robots.txt gesperrt“; der Crawl endet „Abgeschlossen“ (CRAWL-128).
- **Umwege über die Konfiguration** (`targets::check_before_crawl`, nur mit `block`, vor dem Crawl, auch bei
  `--resume`): Host-Auflösung mit Port (`--resolve` und Datei, Klärung 6) → Exit-Code 2; eigene Header `Host` oder
  `X-Forwarded-Host` (Groß-/Kleinschreibung egal) → Exit-Code 2. Auflösungen ohne Port prüft der Schutz je Anfrage
  (S1a). `--set security.*` ist ein unbekannter Schlüssel (Exit-Code 2), ein `[security]`-Abschnitt der
  Konfigurationsdatei wird als unbekannt gemeldet und hat keine Wirkung – es gibt keinen Konfigurationsschlüssel für
  den Schutz.
- **Proxy-Regel**: `block` mit wirksamem Proxy → Exit-Code 2 vor dem Crawl, 0 Requests; die Meldung nennt den Proxy
  nicht (Zugangsdaten). Siehe „Wirksame Proxy-Quellen“.
- **`openspider mcp` (STDIO)** (`crates/os-mcp/src/cli.rs`): `OPENSPIDER_PRIVATE_TARGETS=block` setzt beim Start
  `allow_private_targets = false`, unabhängig von `mcp.toml`; ungültiger Wert → Exit-Code 2 beim Start;
  `OPENSPIDER_ALLOW_PRIVATE_HOSTS` wird nicht ausgewertet, ist sie gesetzt, steht ein Hinweis auf stderr (Klärung 3).
  Der MCP-Server der Desktop-App startet über `HttpServer::bind` in `os-app` und liest die Variable nicht.
- **Hilfe**: beide Schalter unter „OS-Erweiterungen“ mit Variablen und Proxy-Hinweis. Golden-Dateien für die
  Gesamthilfe gibt es nicht (nur Themenhilfen in `tests/golden/out-cli/`, unverändert). Nutzerdoku der Kommandozeile
  unter `docs/` außerhalb von spec/plan gibt es nicht (das Handbuch steht auf der Website) – nichts geändert.

## Rendering mit `block` bis S1c

Mit `--private-targets block` und `rendering.mode=javascript` startet das CLI den Browser wie MCP-Crawls über das
SOCKS5-Gateway des Zielschutzes (`os_mcp::render_guard::launch_with_guard`, neu, gleicher Startweg wie `launch`):
Proxy `127.0.0.1:<gateway>`, `MAP * ~NOTFOUND , EXCLUDE 127.0.0.1`, geschütztes Netz. Gateway und Abruf teilen sich
**einen** `TargetGuard` (Positivliste, Host-Auflösungen, ggf. Testnetz). Der Renderer wird der Engine eingespeist
(`EngineDeps.renderer`). Ist der Browser nicht startbar, endet der Lauf mit Exit-Code 2 vor dem Crawl.
Test: `requires_chromium_rendering_with_block_reaches_no_private_target` (Stylesheet, Skript, Bild auf privaten
Zielen: 0 Requests).

Bekannte Lücke für S1c: Der Gateway-Start übernimmt wie bei MCP nicht alle Browser-Einstellungen der Engine-Sitzung
(Tab-Zahl, Zertifikate, Cookie-/Spracheinstellungen); „Blocked By = Private target“ in der Ressourcenliste fehlt.

## Wirksame Proxy-Quellen

Das CLI crawlt mit `ProxyMode::System` (reqwest mit `system-proxy`). Wirksam ist damit:

1. eine der Variablen `HTTP_PROXY`, `http_proxy`, `HTTPS_PROXY`, `https_proxy`, `ALL_PROXY`, `all_proxy`, nicht leer –
   auch mit `NO_PROXY=*` (die Ausnahmeliste hebt die Regel nicht auf; der Wortlaut „ein Proxy ist wirksam“ wird
   bewusst einfach gelesen, ohne URL-weise Auswertung von `NO_PROXY`);
2. der Systemproxy des Betriebssystems (macOS/Windows), ermittelt über `os_fetch::net::platform_proxy()` – derselbe
   Weg, den der Client nutzt.

Nicht wirksam ist ein in den Einstellungen manuell eingetragener Proxy, weil das CLI ihn für Crawls nicht auswertet
(Klärung 9); Test: Crawl läuft direkt, der Fixture-Proxy zählt 0 Verbindungen. Für MCP-Crawls gilt die Regel nicht
(Klärung 5).

## Kriterium → Test

Alle Tests in `crates/os-cli/tests/zielschutz_cli.rs` (Fixture `tests/fixtures/s1b-zielschutz`), sofern nicht anders
genannt; alle tragen `// spec: OUT-275`, MCP-Tests zusätzlich `AGENT-020`.

| Kriterium | Test |
|---|---|
| Ohne Schalter/Variable unverändert | `without_switch_and_variable_loopback_is_crawled_as_before`; bestehende CLI-Suite grün |
| `block` + Start-URL `http://127.0.0.1:<port>/`: 0 Requests, 1 URL „Blocked (private target)“, Abgeschlossen, Exit 0 + Warnung (auch `--fail-on-start-error`) | `blocked_start_url_ends_completed_with_exit_zero_and_a_warning` |
| Schreibweisen (`127.0.0.1`, `[::1]`, `[::ffff:127.0.0.1]`, `2130706433`, `0x7f.0.0.1`, `localhost`) | `loopback_spellings_are_blocked_without_request` (Binary), `execution_layer_uses_the_test_network_and_never_connects_to_loopback` (Ausführungsschicht, Verbindungszähler 0) |
| Jeder Abrufzweck (Link/externe Prüfung, Weiterleitung, Bild/CSS/JS, anderer Port, robots.txt-Sitemap eines abgelehnten Hosts) | `every_fetch_purpose_to_a_private_target_is_blocked` |
| `--crawl-list` mit Quelle auf privatem Ziel; Listeneintrag; Sitemap-Eintrag | `sitemap_and_list_entries_and_the_list_source_are_protected` |
| Positivliste: Port-Grenze, Groß-/Kleinschreibung, IDN (Unicode/Punycode), keine Subdomain | `allow_list_port_boundary_case_idn_and_subdomain`, Port-Grenze auch in `every_fetch_purpose…` |
| Vorrang Variable/Schalter mit Hinweis; ungültige Werte (auch leer) → 2 vor dem Crawl; Variable der Positivliste; ungültige Einträge nennen den Eintrag | `environment_precedence_and_invalid_values`; Einheit: `targets::tests::*` |
| `--set security.*`, Konfigurationsdatei mit `[security]` | `configuration_cannot_switch_the_protection_off` |
| Host-Auflösung in Datei ohne Port (je Anfrage geprüft), mit Port (Datei und `--resolve`) → 2; `Host`/`X-Forwarded-Host` → 2 | `configuration_cannot_switch_the_protection_off`; Einheit `configuration_detours_are_rejected_with_block_only` |
| Proxy: Variablen (auch `NO_PROXY=*`) → 2, 0 Requests; manueller Proxy nicht wirksam | `proxy_rule_rejects_an_effective_proxy_and_connects_directly_otherwise`; Einheit `effective_proxy_sources` |
| Geplanter Lauf mit Variable | `scheduled_run_takes_the_protection_from_its_process_environment` |
| MCP: Variable `block` schlägt `allow_private_targets = true`, 0 Requests | `mcp_environment_forces_the_protection_over_allow_private_targets`; Einheit `os-mcp` `cli::tests::block_in_the_environment_overrides_allow_private_targets` |
| MCP: ungültiger Wert → Startfehler; `OPENSPIDER_ALLOW_PRIVATE_HOSTS` → Hinweis | `mcp_rejects_invalid_values_and_notes_the_allow_list_variable`; Einheit `cli::tests::target_environment_values_and_hint` |
| Rendering mit `block` | `requires_chromium_rendering_with_block_reaches_no_private_target` |
| `TestNetwork` nur aus Tests (Quelltext-Prüfung) | `test_network_is_created_only_in_tests` |
| Gegentest über das Binary (Variablen/Datei schalten nichts frei) | `no_variable_or_file_unlocks_the_test_network` |
| Hilfe | `help_lists_the_switches_and_variables` |
| Werte exakt | `os-fetch` `guard::tests::private_targets_values_are_exact` |

Testschnittstelle: `Plan::test_network: Option<TestNetwork>` ist ein Feld, das kein Argument, keine Variable und
keine Datei setzt (`plan::build*` setzt immer `None`); nur Rust-Tests weisen es nach dem Bauen zu. Die
Quelltext-Prüfung durchsucht `crates/*/src` (ohne `#[cfg(test)]`-Module und nur so eingebundene Dateien) nach
Erzeugungen von `TestNetwork` außerhalb `crates/os-fetch/src/guard*` und nach Zuweisungen an `test_network` in
`os-cli/src`.

## Befehle und Exit-Codes (Mac mini, `CARGO_TARGET_DIR=$B/target-s1b`, je einzeln unter `heavy.lock`)

| Befehl | Exit | Ergebnis |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | |
| `cargo build -p os-cli --bin openspider` | 0 | |
| `cargo test -p os-cli -- --skip zeitbudget::` | 0 | 372 bestanden, 0 fehlgeschlagen (darin `zielschutz_cli`: 17, auch der Chromium-Test) |
| `cargo test -p os-mcp -- --skip zeitbudget::` | 0 | 269 bestanden, 0 fehlgeschlagen |
| `cargo test -p os-fetch -- --skip zeitbudget::` | 0 | 278 bestanden, 2 ignoriert (bestehende Benchmarks) |
| `cargo test -p os-engine --lib -- --skip zeitbudget::` | 0 | 133 bestanden |

`os-app` nicht angefasst, daher kein `os-app`-Testziel. Vorläufe: `cargo clippy -p os-fetch -p os-mcp -p os-cli
--all-targets` (1. Lauf Exit 101: Namensverdeckung im neuen Test, behoben; 2. Lauf 0); `cargo test -p os-cli --test
zielschutz_cli` (1. Lauf Exit 101: zwei eigene Testannahmen falsch – fremde Sitemap-Einträge werden vor dem Schutz
verworfen, der Browser lädt die Seite nicht ein zweites Mal –, Tests angepasst; 2. Lauf 0). `$B/target-s1b` danach
gelöscht.

## Geänderte Dateien

- `crates/os-fetch/src/guard.rs` – Konstanten `PRIVATE_TARGETS_ENV`, `ALLOW_PRIVATE_HOSTS_ENV`,
  `PrivateTargets::parse_exact` + Test. Begründung: CLI und `openspider mcp` brauchen dieselbe exakte Wertprüfung
  und dieselben Namen; kein Eingriff in die Prüfung.
- `crates/os-fetch/src/net.rs` – `pub fn platform_proxy()` (dünne Hülle um die vorhandene native Systemproxy-Abfrage)
  für die Proxy-Regel.
- `crates/os-mcp/src/cli.rs` – `TargetEnv` (Variable lesen, anwenden, Hinweis), `build_server_with_targets`, Tests.
- `crates/os-mcp/src/render_guard.rs` – `launch_with_guard`, gemeinsamer Startweg `launch_through`.
- `crates/os-cli/src/targets.rs` (neu), `lib.rs`, `args.rs`, `plan.rs`, `auth.rs`, `exec.rs`.
- `crates/os-cli/tests/zielschutz_cli.rs` (neu), `tests/fixtures/s1b-zielschutz/scenario.toml` (neu).

Keine neue Abhängigkeit; `Cargo.toml`/`Cargo.lock`, `crates/os-store`, Migrationen, `CHANGELOG.md`, `docs/release/`
und die Spec unverändert. `crates/os-mcp/tests/acceptance_f1_private_addresses.rs` und `f1_private_address_forms.rs`
unverändert und grün.

## Angepasste bestehende Tests

Keine gelockert. Einzige Änderung an bestehendem Testcode: die Liste `long_option_names` im Testmodul von
`args.rs` um die zwei neuen Schalter ergänzt (sie prüft, dass die Liste alle langen Optionen kennt).

## Abweichungen und Unklarheiten der Spec

1. **Sitemap-Einträge anderer Origins** verwirft die Sitemap-Auswertung schon vor dem Schutz (gleiche Origin); ein
   Eintrag einer abgerufenen Sitemap kann ein privates Ziel daher nur über die Sitemap-Datei als Liste
   (`--crawl-list liste.xml`) erreichen. Getestet sind beide Wege (Datei: „Blocked (private target)“; abgerufene
   Sitemap: 0 Requests an fremde Hosts). Falls das Kriterium eine Zeile je fremdem Sitemap-Eintrag erwartet, bitte
   klären.
2. **Weitere Weiterleitungs-Header** (`Forwarded`, `X-Forwarded-For`, `X-Real-IP`, `X-Original-Host`): Die Spec nennt
   nur `Host` und `X-Forwarded-Host`; nur diese werden abgelehnt.
3. **`NO_PROXY`** wird für die Proxy-Regel nicht ausgewertet (siehe oben); ein Proxy in der Variablen gilt als wirksam,
   auch wenn `NO_PROXY` alle Ziele ausnimmt. Bitte bestätigen.
4. **`--allow-private-host` ohne `block`**: Einträge werden geprüft (ungültig → Exit-Code 2) und es gibt einen
   Hinweis; die Spec sagt dazu nichts.
5. **Verborgene Variante `openspider mcp --http`** läuft über denselben Startweg und liest die Variable ebenfalls; die
   App nicht (Klärung 3).
6. **Warnungstext** der Start-URL: Hostname und Grund stammen aus der Ablehnung des Schutzes
   (`Blocked (private target): <host> löst auf <ip> auf (<grund>)`); ein fester Wortlaut ist in der Spec nicht
   vorgegeben.

## Nicht in S1b

- **S1c (nicht in S1b):** Rendering in der Engine-Sitzung absichern (statt Gateway-Start), alle Browser-Einstellungen
  übernehmen, „Blocked By = Private target“ in der Ressourcenliste.
- **S1d (nicht in S1b):** Fortsetzen-Regeln (CLI nur mit `block`, App lehnt ab, Engine weist ungeschützte Wege ab,
  Klärung 7), Manifest-Schlüssel und Migration (Klärung 8), Docker-Standard. `check_before_crawl` läuft heute auch bei
  `--resume`; die Pflicht zu `block` beim Fortsetzen fehlt noch.
- **S2 / `start_url_status`:** nicht angefasst.

## Hinweise für S1c/S1d

- `exec::guarded_renderer` ist die einzige Stelle, an der das CLI den Browser für `block` startet; S1c kann sie durch
  die abgesicherte Engine-Sitzung ersetzen und `os_mcp::render_guard::launch_with_guard` dann entfernen.
- `Plan::protection` (`targets::Protection`) trägt Modus und Positivliste – für das Manifest (S1d) die Quelle.
- `ProfileFetcher::guard()` liefert den gemeinsamen `TargetGuard`; `target_protection()` wird durchgereicht, die
  Engine kann darauf die Fortsetzen-Prüfung stützen.
