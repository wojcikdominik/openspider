# S1a – Gemeinsamer Zielschutz in `os-fetch` (OUT-275, AGENT-020)

Zweig `paket/s1a-schutz-kern` (Basis `f671587a`), Worktree `openspider-wt/s1a`. Grundlage: OUT-275
(06-output-ops.md) mit „Testfixture“, „Hinweis zur Umsetzung“ und Klärungen vom 14.12.2026 (Nr. 1), AGENT-020
(10-agent-interface.md), Plan `docs/plan/serverbetrieb.md` „Teilpakete von S1“. Keine CLI-Oberfläche (S1b–S1d).

## Aufbau des Moduls `os_fetch::guard`

Kein neues Crate, keine neue Abhängigkeit, `Cargo.toml` und `Cargo.lock` unverändert.

| Datei | Inhalt |
|---|---|
| `crates/os-fetch/src/guard.rs` | `PrivateTargets` (`Allow`/`Block`), `GuardRule` (Modus, Positivliste, eingehängte URL-Vorprüfung), `TargetGuard` (Namensauflösung, Prüfung, 2-s-Zwischenspeicher je (Host, Port)), `Denial`, `TargetProtection`, `ANSWER_TTL` |
| `guard/address.rs` | `classify(ip) -> AddressClass {Public, Private, Blocked}`, `is_blocked(ip)`, `embedded_v4(ip)`, `AddressClass::admits(listed)` |
| `guard/allowlist.rs` | `AllowEntry::parse`, `AllowList::{parse, push, extend, allows, entries, is_empty}`, `AllowListError {entry, reason}` |
| `guard/fetcher.rs` | `ProtectedFetcher` (aus `os-mcp` hierher gezogen) |
| `guard/gateway.rs` | `gateway::start(Arc<TargetGuard>) -> (Port, JoinHandle)`: SOCKS5-Gateway für den Browser (aus `os-mcp/render_guard.rs` hierher gezogen) |
| `guard/testing.rs` | `TestNetwork` (Testschnittstelle) |

### Adressklassen (OUT-275 „Gesperrte Adressen“ + Klärung 1)

- **Privat** (nur für gelistete Hostnamen): `127.0.0.0/8`, `::1`, `10/8`, `172.16/12`, `192.168/16`,
  CGNAT `100.64/10` außer `100.100.100.200`, `fc00::/7` außer `fd00:ec2::254`.
- **Immer gesperrt:** Link-local (v4/v6), unspezifiziert, `0.0.0.0/8`, Broadcast, `192.0.0.0/24`,
  `fec0::/10`, `64:ff9b:1::/48`, `100.100.100.200`, `fd00:ec2::254`.
- Eingebettete IPv4 (`::ffff:0:0/96`, `::/96`, `64:ff9b::/96`, `2002::/16`) wird nach der IPv4-Adresse
  beurteilt, also auch `64:ff9b::a9fe:a9fe` → immer gesperrt, `64:ff9b::7f00:1` → privat. `::1` und `::`
  gelten vorrangig als IPv6-Loopback bzw. unspezifiziert.
- Alles andere: öffentlich. Für nicht gelistete Hosts (und für MCP) gilt `is_blocked = Klasse != Public`.

### Prüfregel (`TargetGuard::approve`)

1. URL-Vorprüfung (`GuardRule::with_precheck`; MCP hängt hier `DomainPolicy::check_url` ein). Ein Fehler →
   `BlockedPrivateTarget`. Sie läuft vor jeder Namensauflösung, auch im Gateway.
2. Im Modus `Block`: `localhost`/`*.localhost` sofort abgelehnt (RFC 6761, nicht listbar), ohne Auflösung.
3. Auflösung: IP-Literal → Host-Auflösungen der Konfiguration (CRAWL-123, Portregel wie bisher) →
   reservierte TLD `.invalid` (sofort „DNS Lookup Failed“) → Testnetz, falls angehängt → Systemauflösung mit
   der Verbindungs-Zeitgrenze.
4. Im Modus `Block`: jede Adresse der Antwort muss `classify(ip).admits(allow_list.allows(host, port))`
   erfüllen; geprüft wird der Port, mit dem tatsächlich verbunden würde. **Eine gesperrte Adresse sperrt die
   ganze Antwort.** Das Log nennt Host, Adresse und Grund auf Stufe `warn`.
5. Ergebnis (auch Ablehnung oder Fehlschlag) wird höchstens `ANSWER_TTL` = 2 s nach der `Clock` der
   Abrufkonfiguration wiederverwendet; Schlüssel (Host, Port, Port steht in der URL), höchstens 64 Einträge.
   Das dritte Schlüsselelement ist nötig, weil ein Port in der URL gegen den Port einer Host-Auflösung gewinnt
   (CRAWL-123); fachlich ist der Schlüssel (Host, Port).
6. Verbunden wird nur mit den geprüften Adressen.

Im Modus `Allow` entfällt Schritt 4 (MCP mit `allow_private_targets = true`); Vorprüfung, Festlegung der
Adressen und `.invalid` gelten weiter.

### Öffentliche Schnittstelle für S1b–S1d

```rust
use os_fetch::guard::{AllowList, GuardRule, PrivateTargets, ProtectedFetcher, TargetProtection};

let list = AllowList::parse(["eigen.test:8080", "bücher.test"])?;   // AllowListError nennt den Eintrag
let rule = GuardRule::new(PrivateTargets::Block).with_allow_list(list);
let fetcher = ProtectedFetcher::from_fetcher(http_fetcher, rule)?;   // oder ProtectedFetcher::new(cfg, rule)
```

- `ProtectedFetcher::from_fetcher` übernimmt einen fertig eingerichteten `HttpFetcher` (z. B. mit
  `with_challenge_auth`/`with_auth_ids` aus einem Profil, wie `os-cli/src/auth.rs` ihn baut).
- `Fetch::target_protection()` (neu im Trait, Standard `TargetProtection::Unprotected`) meldet
  `Guarded { private_targets, exceptions }`; `blocks_private_targets()` für die Engine-Prüfung (S1c/S1d,
  Manifest `private_targets`/`private_targets_exceptions`). `PrivateTargets::as_str()` liefert `block`/`allow`.
  `os-engine::resume::PrimedFetch` reicht die Methode weiter.
- Gateway: `TargetGuard::new(rule, &cfg.resolve, timeout, clock)`, dann `gateway::start(Arc::new(guard))`.
  Fetcher und Gateway können sich einen Schutz teilen: `ProtectedFetcher::with_guard(inner, guard)`.
- `ProtectedFetcher::approved_addresses(&url)` liefert dieselbe Prüfung ohne Abruf.

### Testschnittstelle (OUT-275 „Testfixture“)

Nur als Rust-API über Konstruktoren, kein Weg über CLI, Umgebung oder Konfigurationsdatei:

```rust
let test = TestNetwork::new();
test.treat_as_public("127.0.0.1".parse()?);          // nur Loopback, sonst Panic
test.answer("wechsel.test", [loopback]);             // erste Antwort
test.answer("wechsel.test", ["10.0.0.5".parse()?]);  // nächste; die letzte gilt danach weiter
test.fail("kaputt.test", "Grund");
let f = ProtectedFetcher::with_test_network(http_fetcher, rule, test.clone())?;
// Gateway: TargetGuard::new(...)?.with_test_network(test.clone())
test.connection_attempts(); test.lookups();
```

- **Uhr:** der 2-s-Zwischenspeicher misst über `FetchConfig::clock` (z. B. `os_model::ManualClock`).
- **Ohne Eintrag** ist ein Hostname bei angehängtem Testnetz nicht auflösbar („DNS Lookup Failed“), damit
  kein Test die Systemauflösung erreicht. Host-Auflösungen der Konfiguration und `.invalid` gehen vor.
- **Zähler:** steigt im Abruf unmittelbar vor jedem Verbindungsaufbau (die Namensauflösung des festgelegten
  Clients wird von reqwest genau beim Aufbau einer neuen Verbindung gefragt; wiederverwendete Keep-Alive-
  Verbindungen zählen nicht) und im Gateway unmittelbar vor `TcpStream::connect`. **Einschränkung:** Bei einer
  IP-Adresse in der URL fragt hyper keine Namensauflösung; dann zählt jeder freigegebene Abruf (obere Schranke).
  „0 Verbindungsversuche“ ist in beiden Fällen exakt.

## Geschlossene Lücken des geschützten Abrufs

Der festgelegte Client entsteht jetzt aus derselben Bauanleitung wie der normale (`build_client` mit
`Transport::Pinned`); anders sind nur Proxy (keiner, Klärung 5) und Namensauflösung (nur geprüfte Adressen).

| Lücke vorher | jetzt |
|---|---|
| Challenge-Anmeldung (Digest, NTLM) zurückgesetzt | `challenge_digest`/`challenge_ntlm`, `auth_ids` übernommen; Digest-Zustand geteilt (`Arc`); NTLM-Pools je festgelegtem Client über die geprüften Adressen |
| HSTS-Zustand je Client leer | `Arc<hsts::Policies>` geteilt mit Abrufer und allen festgelegten Clients; eine ausstehende HSTS-Umleitung beantwortet der Abrufer ohne Verbindung (nach der Prüfung) |
| vertrauenswürdige Zertifikate (OUT-270) fehlten | Netzeinstellungen ohne Proxy an `client_builder_with_password` |
| `ignore_certificate_errors`, `retry(never)`, `http1_only` fehlten | gemeinsame Optionen |
| `.invalid` umgangen (direktes `lookup_host`) | Sonderregel im Schutz (`resolve::is_reserved_invalid`) |
| `network_settings()` nicht weitergereicht | weitergereicht (os-fetch und os-mcp) |
| Auflösung je URL | je (Host, Port) |

Proxy-Umgang unverändert (geschützt immer direkt). `resolve.rs`: Systemauflösung als `system_lookup`
herausgelöst, Verhalten des `Resolve`-Impls unverändert.

## `os-mcp` umgestellt

- `permissions.rs`: `DomainPolicy` bleibt; `is_private_ip` ruft `os_fetch::guard::is_blocked`. Die eigenen
  Bereichsfunktionen sind entfernt. Die MCP-Vorprüfung literaler Adressen bleibt ein MCP-Fehler vor dem Start.
- `target.rs`: `ProtectedFetcher::new(cfg, policy, allow_private)` unverändert; dünne Hülle um
  `os_fetch::guard::ProtectedFetcher` mit `guard_rule(policy, allow_private)` (Domainliste als Vorprüfung).
- `render_guard.rs`: `launch(cfg, policy)` unverändert; das Gateway kommt aus `os_fetch::guard::gateway`.
- Verhaltensänderungen für MCP-Crawls, jeweils von der Spec verlangt: gleiche Client-Optionen, Zertifikate,
  HSTS, Challenge-Anmeldung wie der normale Abruf; `.invalid`; `network_settings()`; Gateway-Auflösung mit
  Zeitgrenze und Wiederverwendung bis 2 s.

## Kriterium → Test

Alle Tests tragen `// spec: OUT-275`, wo passend zusätzlich `AGENT-020`, `OUT-270`, `CRAWL-018`, `CRAWL-118`,
`CRAWL-123`.

| Kriterium (OUT-275, Anteil S1a) | Test |
|---|---|
| Tabellentest der Adressprüfung (auch AGENT-020) | `guard::address::tests::address_table_of_the_target_protection`; weiter `os-mcp` `permissions::tests::address_table_of_the_target_protection` |
| drei Klassen, Klärung 1 (inkl. eingebetteter Formen) | `guard::address::tests::three_classes_follow_clarification_one` |
| Weiterleitung einer erlaubten Fixture-URL auf `169.254.169.254/latest/` → abgelehnt, kein Request | `tests/guard_protection.rs::redirect_of_an_allowed_fixture_url_to_metadata_is_blocked_without_request` (Fixture `agent-m2-crawl`); Engine-Crawl weiter in `os-mcp` `target::tests::engine_redirect_to_metadata_is_blocked_and_persisted_with_no_request` |
| gelisteter Host → Link-local / `100.100.100.200` / `fd00:ec2::254` → trotz Eintrag abgelehnt | `listed_host_resolving_to_link_local_or_metadata_is_blocked_despite_listing` |
| Auflösung wechselt; simulierte Uhr: 2 s Wiederverwendung, danach neu geprüft; nie ungeprüft verbunden | `changing_resolution_is_checked_again_after_two_seconds_of_simulated_time` (`ManualClock`, Fixture) |
| gemischte Antwort öffentlich + privat → abgelehnt | `mixed_public_and_private_answer_is_rejected_as_a_whole` |
| Schreibweisen von Loopback, Zähler 0 | `loopback_spellings_are_blocked_and_never_connect` |
| Positivliste: Port-Grenze, Groß-/Kleinschreibung, IDN Unicode/Punycode, Subdomain, fremde Namen (Fixture) | `allow_list_port_boundary_case_idn_and_subdomain_against_the_fixture` |
| Positivliste auf API-Ebene, ungültige Einträge (IP, Platzhalter, Port 0/65536, leer, `localhost`, `x.localhost` …) mit Eintrag in der Meldung | `guard::allowlist::tests::*` (5 Tests) |
| Gleiches Verhalten: Digest-Seite | `digest_page_is_the_same_through_the_protected_fetch` (Konfiguration und Profil, Nonce-Zähler) |
| Gleiches Verhalten: vertrauenswürdiges Testzertifikat (OUT-270), Zertifikatsfehler, `ignore_certificate_errors`, HTTP/1.1, HSTS über Clients hinweg | `trusted_certificate_hsts_and_client_options_are_the_same_through_the_protected_fetch` (Fixture `crawl-m2-http`) |
| `.invalid` und `network_settings()` im geschützten Pfad | `reserved_invalid_tld_and_network_settings_in_the_protected_path` |
| Meldung des Schutzes (`target_protection`) | `fetchers_report_their_protection` |
| eingehängte Vorprüfung, Modus `allow` | `precheck_hook_and_allow_mode` |
| Gateway: gleiche Prüfung, Zähler | `gateway_checks_like_the_fetch_and_counts_connection_attempts` |
| „gilt als öffentlich“ nur für Loopback | `only_loopback_addresses_can_be_treated_as_public` |

Die Digest-Seite läuft gegen den `MiniServer` aus `crates/os-fetch/tests/http_support.rs`, nicht gegen
`os-testsite`: `os-testsite` kann keine Digest-Anmeldung, und `os-testsite` zu ändern gehört nicht zum Paket.

## Befehle und Exit-Codes

Gebaut auf dem Build-Rechner, **alle Ergebnisse aus dem eigenen Zielverzeichnis `$B/target-s1a`**
(Korrektur des Orchestrators: frühere Läufe in `$B/target-server` sind nicht gewertet).

| Befehl | Exit |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| `cargo test -p os-fetch -- --skip zeitbudget::` | 0 (277 Tests, davon 7 Modul- und 13 Integrationstests des Schutzes) |
| `cargo build -p os-cli --bin openspider` | 0 (eine Linker-Warnung `__eh_frame section too large` im Dev-Profil, nicht aus diesem Paket) |
| `cargo test -p os-mcp -- --skip zeitbudget::` | 0 (267 Tests, darunter `f1_private_address_forms`, `acceptance_f1_private_addresses`, `k17_tools`) |
| `cargo test -p os-engine --lib -- --skip zeitbudget::` | 0 (133 Tests) |
| `cargo test -p os-app --test crawl_future_size --test cmd_mcp_service` | 0 (`crawl_future_size` 1, `cmd_mcp_service` 6) |

## Geänderte Dateien

- neu: `crates/os-fetch/src/guard.rs`, `crates/os-fetch/src/guard/{address,allowlist,fetcher,gateway,testing}.rs`,
  `crates/os-fetch/tests/guard_protection.rs`, dieser Bericht
- geändert: `crates/os-fetch/src/{client,http,lib,resolve}.rs`, `crates/os-mcp/src/{permissions,target,render_guard}.rs`,
  `crates/os-engine/src/resume.rs` (nur Weiterreichen von `target_protection`)

## Angepasste bestehende Tests

- `os-mcp/src/target.rs`, `approved_addresses_and_connections_are_reused_but_expire_and_change_safely`
  (die angekündigte Ausnahme): Er las die internen Zwischenspeicher (Schlüssel nach URL, `Instant`,
  `CACHE_CAPACITY`) und die interne Client-Liste aus. Neu prüft er über die öffentliche Hülle mit
  `ManualClock`: Keep-Alive hält eine Verbindung, nach 2 s wird neu aufgelöst, ohne den Abruf zu stören,
  und der Schutz meldet sich. Zwischenspeicher nach (Host, Port) und 2-s-Grenze prüft jetzt
  `changing_resolution_is_checked_again_after_two_seconds_of_simulated_time` in `os-fetch`.
- In den übrigen Modultests von `target.rs` und `render_guard.rs` sind nur `use`-Zeilen ergänzt (die Typen
  kamen vorher aus den Modulimporten), Inhalt und Zusicherungen unverändert.
- Nicht angepasst und grün: `os-mcp/tests/f1_private_address_forms.rs`,
  `os-mcp/tests/acceptance_f1_private_addresses.rs`, `os-mcp/tests/k17_tools.rs`,
  `os-app/tests/crawl_future_size.rs`.

## Abweichungen und Spec-Unklarheiten

1. **Zähler bei IP-Adressen in der URL:** siehe oben; obere Schranke statt exakter Verbindungszahl.
   Exakt wäre nur eine eigene Connector-Schicht (`tower`), also eine neue direkte Abhängigkeit.
2. **`localhost` im Modus `block`** wird ohne Namensauflösung abgelehnt (RFC 6761; der Name ist nicht
   listbar). Im Modus `allow` (MCP mit `allow_private_targets`) wird er wie bisher aufgelöst.
3. **Gecachte Fehlschläge:** Auch ein Fehlschlag der Namensauflösung wird bis 2 s wiederverwendet (wie bisher
   in MCP). Die Spec regelt nur geprüfte Antworten.
4. **HSTS im geschützten Pfad:** Zuerst wird geprüft, dann beantwortet der Abrufer eine ausstehende
   HSTS-Umleitung ohne Verbindung. Für ein abgelehntes Ziel steht also „Blocked (private target)“, nicht die
   synthetische 307; ein solches Ziel lehnt die Engine ohnehin über `target_denial` vorher ab.
5. **Port der Positivliste:** Maßgeblich ist der Port der tatsächlichen Verbindung. Er weicht vom URL-Port
   nur bei einer Host-Auflösung mit Port ab; die lehnt S1b im Modus `block` ohnehin vor dem Crawl ab.
6. Offen für S1b: Proxy-Ablehnung, Prüfung eigener Header und Host-Auflösungen, Einlesen von Schalter und
   Umgebung (Datenstruktur und Fehlermeldungen liefert `AllowList::parse`).
