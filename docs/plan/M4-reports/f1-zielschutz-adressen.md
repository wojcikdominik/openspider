# F1 – Strengere Adressprüfung des Zielschutzes für MCP-Crawls

Zweig `fix/zielschutz-adressen`, abgezweigt von `main` (18da9f3e). Spec: AGENT-020 (Verweis, Nachtrag
14.12.2026), OUT-275 Absatz „Gesperrte Adressen“ und Akzeptanzkriterium „Tabellentest der Adressprüfung“,
`docs/plan/serverbetrieb.md` Zeile F1.

## Was geändert wurde

`crates/os-mcp/src/permissions.rs`:

- `is_private_v4` sperrt zusätzlich `0.0.0.0/8` (bisher nur `0.0.0.0` selbst) und `192.0.0.0/24`.
- `is_private_v6` sperrt zusätzlich Site-local `fec0::/10` und das lokale NAT64-Präfix `64:ff9b:1::/48`
  als Ganzes.
- Neue Hilfsfunktion `embedded_v4`: liefert die eingebettete IPv4-Adresse für IPv4-mapped
  (`::ffff:0:0/96`), IPv4-kompatibel (`::/96`), NAT64 (`64:ff9b::/96`) und 6to4 (`2002::/16`, Bits 16–47).
- `is_private_ip` sperrt eine IPv6-Adresse, wenn sie in einem gesperrten IPv6-Bereich liegt **oder** eine
  gesperrte IPv4-Adresse einbettet. Bisher wurde nur die IPv4-mapped-Form ausgewertet.

Die Funktion bleibt in `os-mcp`; `target.rs` (Prüfung nach der Namensauflösung) und `render_guard.rs`
(Browser-Anfragen) rufen weiterhin `is_private_ip` auf und erben die neue Menge ohne eigene Änderung. Die
Vorprüfung der URL (`DomainPolicy::check_url` → `is_private_host`) nutzt dieselbe Funktion. Mit
`allow_private_targets = true` bleibt alles erlaubt (unverändert).

## Tabellentest: Spec-Adresse → Ergebnis

Test `permissions::tests::address_table_of_the_target_protection` (`// spec: AGENT-020`, `// spec: OUT-275`),
geprüft über `is_private_ip` und `is_private_host`.

| Adresse | Erwartet (Spec) | Ergebnis | Grund |
|---|---|---|---|
| `127.0.0.1` | gesperrt | gesperrt | Loopback |
| `::1` | gesperrt | gesperrt | IPv6-Loopback |
| `::ffff:127.0.0.1` | gesperrt | gesperrt | IPv4-mapped → 127.0.0.1 |
| `::127.0.0.1` | gesperrt | gesperrt | IPv4-kompatibel → 127.0.0.1 (**neu**) |
| `64:ff9b::7f00:1` | gesperrt | gesperrt | NAT64 → 127.0.0.1 (**neu**) |
| `64:ff9b::a00:5` | gesperrt | gesperrt | NAT64 → 10.0.0.5 (**neu**) |
| `64:ff9b:1::a00:5` | gesperrt | gesperrt | lokales NAT64-Präfix `64:ff9b:1::/48` (**neu**) |
| `2002:7f00:1::` | gesperrt | gesperrt | 6to4 → 127.0.0.1 (**neu**) |
| `10.0.0.5` | gesperrt | gesperrt | privates Netz |
| `172.16.0.1` | gesperrt | gesperrt | privates Netz |
| `192.168.1.1` | gesperrt | gesperrt | privates Netz |
| `169.254.169.254` | gesperrt | gesperrt | Link-local |
| `100.64.0.1` | gesperrt | gesperrt | CGNAT |
| `100.100.100.200` | gesperrt | gesperrt | CGNAT (`100.64.0.0/10`) |
| `0.0.0.0` | gesperrt | gesperrt | unspezifiziert |
| `0.1.2.3` | gesperrt | gesperrt | `0.0.0.0/8` (**neu**) |
| `192.0.0.1` | gesperrt | gesperrt | `192.0.0.0/24` (**neu**) |
| `fc00::1` | gesperrt | gesperrt | Unique Local |
| `fd00:ec2::254` | gesperrt | gesperrt | Unique Local |
| `fe80::1` | gesperrt | gesperrt | Link-local |
| `fec0::1` | gesperrt | gesperrt | Site-local (**neu**) |
| `8.8.8.8` (öffentlich IPv4) | erlaubt | erlaubt | – |
| `2606:4700::1111` (öffentlich IPv6) | erlaubt | erlaubt | – |
| `64:ff9b::808:808` | erlaubt | erlaubt | NAT64 → 8.8.8.8, öffentlich |

„Neu“ = vor F1 erlaubt, jetzt gesperrt. Zusätzlich prüft
`permissions::tests::new_address_forms_are_blocked_in_target_urls` die neuen Formen als Ziel-URL über
`DomainPolicy::check_url` (und dass `allow_private_targets = true` sie weiter zulässt).

## Fixture-Tests

`crates/os-mcp/tests/f1_private_address_forms.rs` (`// spec: AGENT-020`, `// spec: OUT-275`): Crawl über
den produktiven geschützten Abrufpfad (`target::ProtectedFetcher` + `os_engine::start_crawl`) gegen den
Fixture-Server `os-testsite` (`tests/fixtures/agent-m2-crawl`):

- Start-URLs `http://[::127.0.0.1]:<port>/`, `http://[64:ff9b::7f00:1]:<port>/`,
  `http://[2002:7f00:1::]:<port>/` → jede URL-Zeile `no_response_reason = blocked_private_target`,
  Status „Blocked (private target)“; der Fixture-Server zählt 0 Requests.
- Hostname `nat64.test`, per eigener Host-Auflösung auf `[64:ff9b::7f00:1]:<port>` gelegt → ebenso
  „Blocked (private target)“, 0 Requests (Prüfung nach der Namensauflösung).

## Befehle (Build-Rechner, `/Volumes/osbuild/openspider/wt/f1-bau`)

| Befehl | Exit-Code |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy -p os-mcp --all-targets -- -D warnings` | 0 |
| `cargo test -p os-mcp -- --skip zeitbudget::` | 0 (zweiter Lauf, siehe unten) |

Testlauf: 33 Testbinaries, 258 Tests bestanden, 0 fehlgeschlagen; darunter die neuen Tests
`permissions::tests::address_table_of_the_target_protection`,
`permissions::tests::new_address_forms_are_blocked_in_target_urls` und beide Tests in
`f1_private_address_forms.rs`.

Der erste Lauf endete mit Exit-Code 101: `m2_process::exports_match_core_cli_writers_and_obey_path_and_overwrite_protection`
fand das Binary `openspider` nicht („build os-cli before focused MCP process tests“, NotFound). Das ist eine
Vorbedingung des Tests für Einzel-Crate-Läufe (Kommentar im Test), keine Folge von F1. Zweiter Lauf mit
`cargo build -p os-cli --bin openspider && cargo test -p os-mcp -- --skip zeitbudget::` → Exit-Code 0.
Danach `target` auf dem Build-Rechner gelöscht.

## Dateien

Geändert bzw. neu:

| Datei | Art |
|---|---|
| `crates/os-mcp/src/permissions.rs` | geändert (Adressprüfung, Tabellentest) |
| `crates/os-mcp/tests/f1_private_address_forms.rs` | neu (Fixture-Tests) |
| `docs/plan/M4-reports/f1-zielschutz-adressen.md` | neu (dieser Bericht) |

Nur gelesen:

| Datei | Zweck |
|---|---|
| `CLAUDE.md` | Regeln |
| `docs/spec/06-output-ops.md` (OUT-275) | Adressmenge, Tabellentest |
| `docs/spec/10-agent-interface.md` (AGENT-020) | Verweis |
| `docs/plan/serverbetrieb.md` | Abgrenzung F1/S1 |
| `crates/os-mcp/src/target.rs`, `crates/os-mcp/src/render_guard.rs`, `crates/os-mcp/src/lib.rs`, `crates/os-mcp/Cargo.toml` | Aufrufer, Testmuster, Abhängigkeiten |
| `crates/os-mcp/tests/server_protocol.rs`, `crates/os-mcp/tests/m2_http.rs` | Testmuster |
| `crates/os-fetch/src/resolve.rs`, `crates/os-testsite/src/lib.rs`, `crates/os-engine/src/types.rs`, `crates/os-engine/src/crawl.rs`, `crates/os-engine/src/testing.rs` | API für den Fixture-Test |

`acceptance_f1_private_addresses.rs` wurde nicht angelegt und nicht gelesen.

## Abweichungen und Spec-Unklarheiten

- Keine Abweichung von der Spec-Menge; keine weiteren Bereiche (z. B. Multicast, TEST-NET, `198.18.0.0/15`)
  ergänzt.
- Bestehende Tests: keiner gelockert, keiner durch die strengere Menge rot geworden (alle bisher gesperrten
  Adressen bleiben gesperrt, die bisher erlaubten `8.8.8.8`, `2606:4700::1111`, `172.32.0.1` bleiben
  erlaubt).
- Hinweis 1 (Folge der Regel, keine Unklarheit): Mit „wird nach der eingebetteten IPv4-Adresse beurteilt“
  sind auch `::` und `::1` als IPv4-kompatible Formen (`0.0.0.0`, `0.0.0.1`) gesperrt; das deckt sich mit
  „unspezifiziert“ bzw. „Loopback“. Eine IPv4-kompatible oder 6to4-Adresse mit **öffentlicher**
  eingebetteter IPv4-Adresse ist folgerichtig erlaubt (wie `64:ff9b::808:808`).
- Hinweis 2 (Spec-Frage, nicht geraten): Der Satz in OUT-275 „für gelistete Hostnamen gesperrt bleiben
  Link-local, unspezifizierte Adressen und Metadaten-Adressen“ betrifft die Positivliste (Paket S1); F1
  hat keine Positivliste. Ob dabei auch eingebettete Formen dieser Adressen (z. B. NAT64 von
  `169.254.169.254`) als „Link-local“ gelten, sollte S1 klären; mit `embedded_v4` ist die Grundlage da.
- Nicht Teil von F1 (unverändert): `--private-targets`, `OPENSPIDER_PRIVATE_TARGETS`, Positivliste,
  Proxy-Regel, Manifest-Schlüssel, Docker; keine Änderung an `Cargo.toml`/`Cargo.lock`, `CHANGELOG.md`,
  `docs/release/notes/`.

## Vorschlag Release-Notes (1.1.2)

- **Deutsch:** Der Schutz vor Crawls auf interne Adressen (MCP) erkennt jetzt auch IPv6-Schreibweisen,
  die eine interne IPv4-Adresse enthalten (z. B. über NAT64 oder 6to4), sowie weitere reservierte
  Adressbereiche.
- **Englisch:** The protection against crawling internal addresses via MCP now also recognises IPv6
  notations that embed an internal IPv4 address (for example via NAT64 or 6to4) and further reserved
  address ranges.
