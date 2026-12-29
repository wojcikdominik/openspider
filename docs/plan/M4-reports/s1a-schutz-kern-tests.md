# S1a Schutz-Kern – unabhängige Abnahmetests

Testagent, nur aus der Spec: OUT-275 (`docs/spec/06-output-ops.md`, samt Klärungen 1 und 4), AGENT-020 (`docs/spec/10-agent-interface.md`), Paketschnitt `docs/plan/serverbetrieb.md`. Gelesen wurden nur der Nicht-Test-Quelltext von `os_fetch::guard` (Schnittstelle), `Fetch`/`FetchConfig` und bestehende Tests außerhalb des Pakets als Vorlage. Nicht gelesen: Tests und Bericht des Bauers.

## Testdateien

- `crates/os-fetch/tests/acceptance_s1a_address_classes.rs` (15 Tests, reine Funktionen)
- `crates/os-fetch/tests/acceptance_s1a_protected_fetch.rs` (16 Tests, geschützter Abruf mit `TestNetwork`, Fixture auf Loopback, `ManualClock`)
- `crates/os-engine/tests/acceptance_s1a_redirect_crawl.rs` (1 Test, Crawl über die Engine)

Ergebnis: **32 grün, 0 rot.**

## Prüfpunkte

| Prüfpunkt | Test | Ergebnis |
|---|---|---|
| 1 Tabellentest der Spec (21 gesperrt, 3 erlaubt), Dreiteilung nach Klärung 1 | `table_test_of_the_spec_is_blocked_and_three_way_class` | grün |
| 1 IPv4-Bereiche: erste/letzte Adresse, Nachbarn davor/dahinter, Metadaten-Nachbarn, Broadcast | `ipv4_ranges_first_last_and_neighbours` | grün |
| 1 IPv6-Bereiche: `::`, `::1`, `::2`, ULA, Link-local, Site-local, `64:ff9b:1::/48`, Ränder von NAT64/6to4/mapped/kompatibel | `ipv6_ranges_first_last_and_neighbours` | grün |
| 1 Eingebettete Formen (mapped, kompatibel, NAT64, 6to4) je mit privater, Link-local-/Metadaten- und öffentlicher IPv4 | `embedded_forms_with_private_link_local_metadata_and_public_ipv4` | grün |
| 1 Dreiteilung: `admits` je Klasse; `GuardRule::admits` gelistet/nicht gelistet/`allow` | `admits_follows_the_three_way_split`, `guard_rule_decision_without_network` | grün |
| 2 Ungültige Einträge (leer, Platzhalter, IP, `[::1]`, `localhost`, `.localhost`, Port 0/65536/leer/negativ/Text); Meldung nennt Eintrag | `invalid_allow_list_entries_are_rejected_with_the_entry` | grün |
| 2 IPv4 in anderer Schreibweise (`2130706433`, `0x7f.0.0.1`, `127.1`) nicht listbar | `numeric_ipv4_spellings_are_ip_addresses_not_hostnames` | grün |
| 2 Gültige Einträge (mit/ohne Port, Grenzen 1/65535, Unicode, Punycode, Punkt am Ende) | `valid_allow_list_entries` | grün |
| 2 Ohne Port genau 80 und 443; mit Port nur dieser | `entry_without_port_allows_exactly_80_and_443`, `entry_with_port_allows_only_that_port` | grün |
| 2 Groß-/Kleinschreibung, keine Subdomains | `comparison_is_exact_case_insensitive_and_without_subdomains` | grün |
| 2 IDN Unicode und Punycode treffen denselben Eintrag | `idn_in_unicode_and_punycode_hit_the_same_entry` | grün |
| 2 Punkt am Ende (Klärung 4), Eintrag und Anfrage | `trailing_dot_is_removed_before_comparison`, `trailing_dot_in_url_hostname_matches_listed_entry` | grün |
| 2 Vereinigung zweier Listen | `union_of_sources_counts_each_entry` | grün |
| 3 Nicht gelisteter Host auf Loopback → „Blocked (private target)“, 0 Versuche, 0 Verbindungen an der Fixture | `unlisted_hostname_resolving_to_loopback_is_blocked_without_connection` | grün |
| 3 Gelisteter Host auf Loopback → Fixture-Antwort (auch Großschreibung, IDN beide Richtungen) | `listed_hostname_resolving_to_loopback_reaches_the_fixture` | grün |
| 3 Port-Grenze am Abruf: Eintrag ohne Port, anderer Port (`port2`), Subdomain → abgelehnt, 0 Requests | `port_limit_and_subdomains_of_listed_hostnames_are_blocked` | grün |
| 3 Gelisteter Host auf Link-local, `100.100.100.200`, `fd00:ec2::254`, `fe80::1`, eingebettete Formen, `0.0.0.0`, `::`, `192.0.0.1`, `64:ff9b:1::…` → abgelehnt | `listed_hostname_resolving_to_always_blocked_address_is_rejected` | grün |
| 3 Antwort mit öffentlicher und privater Adresse (beide Reihenfolgen; gelistet mit Link-local/Metadaten) → als Ganzes abgelehnt | `answer_with_public_and_private_address_is_blocked_as_a_whole` | grün |
| 3 Wechselnde Antwort, simulierte Uhr: 1,999 s Wiederverwendung ohne neue Auflösung, 2,001 s neu aufgelöst und abgelehnt, Versuche = Verbindungen an der Fixture | `changing_answer_is_reused_at_most_two_seconds_then_rechecked_and_blocked` | grün |
| 3 Wörtliche IP-Adressen (5 Schreibweisen aus der Spec ohne Port, dazu 12 Formen mit Fixture-Port) → abgelehnt, 0 Versuche | `literal_ip_spellings_in_url_are_blocked_without_connection` | grün |
| 3 Modus `allow` lehnt nichts ab | `allow_mode_rejects_nothing` | grün |
| 3 `target_protection()`: Modus und Ausnahmen; `HttpFetcher` → `Unprotected`; Standard `allow` | `target_protection_reports_mode_and_exceptions` | grün |
| 4 Weiterleitung `/weiter` → `http://169.254.169.254/latest/` im Engine-Crawl: Statuscode 0, „Blocked (private target)“, `blocked_private_target`; Versuche = Verbindungen an der Fixture | `redirect_to_metadata_address_ends_blocked_without_connection` | grün |
| 5 Gleiches Verhalten HTTP (200, 301, 404): Status, Header ohne `Date`, Request-Header, Body, MD5, Größen | `same_behaviour_http_status_headers_body` | grün |
| 5 HTTPS mit Testzertifikat der Fixture (200, 404) | `same_behaviour_https_with_trusted_test_certificate` | grün |
| 5 HTTPS ohne vertrauenswürdiges Zertifikat: gleicher Fehlergrund | `same_behaviour_https_without_trusted_certificate_fails_alike` | grün |
| 5 HSTS-Zustand: synthetische Umleitung gleich | `same_behaviour_hsts_state` | grün |
| 5 Digest-Anmeldung (Challenge-Profil): gleiche Antwort, gleiche Zahl Requests | `same_behaviour_digest_authentication` | grün |
| 5 `.invalid`: gleicher Fehlergrund, kein „Blocked“, 0 Versuche | `same_behaviour_reserved_invalid_tld` | grün |

## Befunde gegen die Spec

Keine. Alle Erwartungen aus OUT-275/AGENT-020 im Umfang von S1a sind erfüllt.

## Nicht geprüft (mit Grund)

- CLI-Schalter, Umgebungsvariablen, Proxy-Ablehnung, Rendering, Manifest, Fortsetzen, Docker: nicht Teil von S1a (Auftrag).
- Gateway für den Browser (`guard::gateway`): gehört zum Rendering-Weg (S1c); im Auftrag nicht verlangt.
- NTLM und Basic im Vergleich „gleiches Verhalten“: Digest stellvertretend für Challenge-Anmeldung; NTLM bräuchte einen eigenen Handshake-Server.
- HTTP/2-Version wird nur mittelbar verglichen (`http_version` im HTTPS-Vergleich); kein eigener Fall mit erzwungenem HTTP/2.
- Wiederverwendung bei genau 2,000 s: bewusst ausgelassen (Grenzwert nicht eindeutig, siehe unten).
- Weitere Abrufzwecke der Engine (robots.txt, Sitemap, Ressourcen, Listenquelle): Kriterium „Für jeden Abrufzweck“ gehört zum Gesamtpaket; in S1a nur die Weiterleitung (Auftrag Punkt 4).

## Annahmen

- Öffentliche Adressen der Tabelle: `8.8.8.8`, `2001:4860:4860::8888` (die Spec nennt keine); sie werden nur klassifiziert, nie abgerufen.
- Adressen außerhalb aller Spec-Bereiche gelten als öffentlich, auch wenn sie sonst Sonderadressen sind (`255.255.255.254` aus `240.0.0.0/4`, Multicast `ff00::`, `fe00::`, `64:ff9b::1:a00:5`, `::1:0:a00:5`). Die Spec zählt die Bereiche abschließend auf.
- `::2` ist nach der Regel „IPv4-kompatibel `::/96` → eingebettete Adresse“ `0.0.0.2` ∈ `0.0.0.0/8` und damit immer gesperrt; `::1` dagegen ist ausdrücklich Loopback (privat).
- Zahlformen einer IPv4-Adresse (`2130706433`, `0x7f.0.0.1`, `127.1`) sind „IP-Adressen“ im Sinne der Positivliste und damit ungültige Einträge.
- „Fixture-Adresse als öffentlich eingestuft“ heißt `TestNetwork::treat_as_public(127.0.0.1)`; als „private“ Adresse für den Wechsel dient `127.0.0.2`, damit auch ein Fehler nie das lokale Netz verlässt.
- Der Engine-Test prüft „kein Request“ über die Gleichheit von Verbindungsversuchen des Schutzes und angenommenen Verbindungen der Fixture.

## Spec-Unklarheiten

1. **Grenze der 2 s:** „höchstens 2 s wiederverwendet“ lässt offen, ob eine Antwort bei genau 2,000 s noch gilt. Die Tests prüfen 1,999 s und 2,001 s.
2. **`::/96` umfasst `::1` und `::`:** Die Einbettungsregel würde `::1` als `0.0.0.1` (immer gesperrt) beurteilen. Klärung 1 nennt `::1` als Loopback, also privat. Ein Satz in der Spec, dass `::1` und `::` vor der Einbettungsregel gelten, würde das klarstellen.
3. **Zahlformen als Eintrag der Positivliste:** „ohne IP-Adresse“ nennt `2130706433`/`0x7f.0.0.1` nicht ausdrücklich (siehe Annahmen).
4. **Offener Punkt 5** (öffentliche IP-Adressen als Ziel generell ablehnen) bleibt offen; getestet ist der geltende Text: nur gesperrte Bereiche werden abgelehnt.

## Befehle (Build-Rechner, eigenes Zielverzeichnis `$B/target-s1a-tests`)

| Befehl | Exit |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy -p os-fetch --all-targets -- -D warnings` (erster Lauf: `cloned_ref_to_slice_refs` im eigenen Test, behoben) | 101, dann 0 |
| `cargo test -p os-fetch --test acceptance_s1a_address_classes --test acceptance_s1a_protected_fetch` | 0 (15 + 16 grün) |
| `cargo clippy -p os-engine --all-targets -- -D warnings` | 0 |
| `cargo test -p os-engine --test acceptance_s1a_redirect_crawl` | 0 (1 grün) |
| `rm -rf $B/target-s1a-tests` | 0 |
