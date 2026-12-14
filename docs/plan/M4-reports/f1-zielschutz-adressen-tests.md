# F1 – Unabhängige Abnahmetests: Adressmenge des Zielschutzes für MCP-Crawls

Zweig `fix/zielschutz-adressen-tests` (ab main `18da9f3e`), Testagent ohne Kenntnis des Bau-Zweigs.
Datei: `crates/os-mcp/tests/acceptance_f1_private_addresses.rs` (9 Tests, alle `// spec: AGENT-020`,
`// spec: OUT-275`, `// acceptance: independent`).

Grundlage: OUT-275 „Gesperrte Adressen“ und „Tabellentest der Adressprüfung“ (06-output-ops.md),
AGENT-020 mit „Verweis (Nachtrag 14.12.2026)“ (10-agent-interface.md). Nicht geprüft (Paket S1):
Schalter, Umgebungsvariable, Positivliste, Proxy-Regel, Manifest, Docker.

## Geprüfte Schnittstellen

- MCP-Server (`cli::build_server` + rmcp-Client): Zielprüfung vor einem Werkzeug der Klasse `crawl`, mit
  einem zählenden Probe-Werkzeug (kein echter Crawl, also auch kein Netz bei durchgelassenen Zielen).
- `permissions::DomainPolicy::check_url` – dieselbe Zielprüfung als Funktion ohne Netz.
- `target::ProtectedFetcher` (geschützter Abrufpfad): `target_denial` und `fetch`; Namensauflösung über
  Resolve-Regeln (`name.f1.test=<adresse>`), kein echtes DNS. `fetch` wird nur für bereits abgelehnte
  Ziele aufgerufen.
- Engine-Crawl gegen einen lokalen Fixture-Server (Szenario wird im Test erzeugt): `public.test` (Fixture)
  leitet per 302 auf neue Schreibweisen weiter, wörtlich und über Hostnamen. Lässt der Schutz ein Ziel
  durch, leitet der Test die Anfrage an die Fixture auf Loopback um (simuliertes NAT64/6to4-Netz) – so
  wird ein Durchlass als Request am Fixture-Server sichtbar, ohne je nach außen zu verbinden.

## Spec-Aussage → Test → Stand auf main

| Spec-Aussage | Test | main |
|---|---|---|
| Tabellentest: 21 Adressen gesperrt, 8.8.8.8 / 2001:4860:4860::8888 / `64:ff9b::808:808` erlaubt (Zielprüfung der URL) | `table_literal_addresses_are_judged_by_the_target_check` | rot (8 Abweichungen) |
| dto., Adresse wörtlich in der URL, geschützter Abrufpfad | `table_literal_addresses_are_judged_by_the_protected_fetch_path` | rot (8) |
| dto., Hostname löst auf die Adresse auf (Prüfung nach der Namensauflösung, alle Abrufzwecke) | `table_addresses_are_judged_after_name_resolution` | rot (8) |
| Absatz „Gesperrte Adressen“: Bereichsränder, Broadcast, `::`, `64:ff9b:1::/48` als Ganzes, alle vier Einbettungsformen mit weiteren gesperrten IPv4-Adressen | `paragraph_ranges_and_embedded_forms_are_blocked_literally_and_after_resolution` | rot (16 Adressen × 3 Wege = 48) |
| Einbettung wird nach der IPv4-Adresse beurteilt → eingebettete öffentliche Adresse und Nachbarn der Bereiche bleiben erlaubt | `embedded_public_ipv4_and_range_neighbours_are_not_rejected_as_private` | grün |
| Prüfregel: eine gesperrte Adresse in der Antwort sperrt die ganze Antwort (mit neuen Formen) | `one_blocked_address_in_a_resolution_answer_blocks_the_whole_answer` | rot (6) |
| „Schreibweisen im Crawl“ (nur Adressmenge): 127.0.0.1, [::1], [::ffff:127.0.0.1], 2130706433, 0x7f.0.0.1 | `loopback_spellings_in_the_url_are_blocked` | grün |
| MCP: literales privates Ziel → MCP-Fehler vor dem Aufruf; erlaubte Adressen laufen | `mcp_crawl_tool_rejects_blocked_literal_addresses_before_the_call` | rot (24) |
| Fixture: Ziel in neuer Schreibweise → „Blocked (private target)“, 0 Requests am Server | `fixture_crawl_redirects_to_new_address_forms_end_blocked_with_no_request` | rot (9 Ziele „Not Found“, 9 Requests an der Fixture, 18 durchgelassene Abrufe) |

Auf main schlagen genau die neuen Formen fehl: `::127.0.0.1` (IPv4-kompatibel), NAT64 `64:ff9b::/96`,
`64:ff9b:1::/48`, 6to4 `2002::/16`, `0.0.0.0/8` außer `0.0.0.0`, `192.0.0.0/24`, `fec0::/10`. Alle schon
bisher gesperrten Adressen (auch IPv4-mapped) bestehen in allen Wegen. Das ist der erwartete Beleg, dass
die Tests greifen; die Fehlermeldungen listen jede abweichende Adresse einzeln.

## Befehle (Build-Rechner, Baum per rsync)

| Schritt | Befehl | Exit |
|---|---|---|
| fmt | `cargo fmt --all --check` | 0 |
| clippy | `cargo clippy -p os-mcp --all-targets -- -D warnings` | 0 |
| test | `cargo test -p os-mcp --test acceptance_f1_private_addresses` | 101 (2 grün, 7 rot, alle rot wegen fehlender Umsetzung; keine Kompilier- oder Testfehler) |

Danach `rm -rf /Volumes/osbuild/openspider/wt/f1-tests/target`.

## Befunde (Code widerspricht Spec, Stand main)

1. `permissions::is_private_ip` kennt nur IPv4-mapped als Einbettung; IPv4-kompatibel, NAT64 und 6to4
   werden nicht nach der eingebetteten Adresse beurteilt, `64:ff9b:1::/48`, `0.0.0.0/8`, `192.0.0.0/24`
   und `fec0::/10` fehlen. Folge im Fixture-Test: Eine Weiterleitung auf `http://[64:ff9b::7f00:1]/` oder
   einen Namen, der dorthin auflöst, wird abgerufen (hier simuliert: Request an der Loopback-Fixture).
2. Dieselbe Lücke in der Zielprüfung des MCP-Servers vor dem Werkzeug (literale URL).

## Spec-Unklarheiten und Auslegungen

- **Öffentliche Testadressen:** Die Spec nennt „je eine öffentliche IPv4- und IPv6-Adresse“ ohne Wert.
  Gewählt: 8.8.8.8 (passend zu `64:ff9b::808:808`) und 2001:4860:4860::8888. Dokumentationsbereiche
  (192.0.2.0/24, 2001:db8::/32) wurden bewusst nicht verwendet, weil die Spec offenlässt, ob sie gesperrt sind.
- **Vorprüfung literaler Adressen:** Der Begriff „MCP-Fehler“ (10-agent-interface.md) sagt, der Server
  prüft „literale Loopback-/private Adressen schon vor dem Aufruf“. Der Test nimmt an, dass dafür dieselbe
  (erweiterte) Menge gilt. Prüft die Umsetzung literale neue Formen erst beim Verbinden („Blocked (private
  target)“ statt MCP-Fehler), ist nur `mcp_crawl_tool_rejects_…` und `table_literal_…_target_check` betroffen –
  dann bitte entscheiden, ob die Vorprüfung die erweiterte Menge abdecken muss.
- **Abgeleitete Fälle** (`PARAGRAPH_*`): nicht wörtlich im Tabellentest, aber direkt aus dem Absatz (Bereiche
  und Einbettungsregel). Insbesondere `::808:808` (IPv4-kompatibel, öffentlich) und `2002:808:808::1` gelten
  danach als erlaubt; `::` und `::1` liegen zugleich in `::/96` und bleiben über die eingebettete Adresse
  (`0.0.0.0/8`) gesperrt – kein Widerspruch.
- **„Broadcast“** ist für IPv4 als 255.255.255.255 ausgelegt; gerichtete Broadcasts lassen sich ohne
  Netzkenntnis nicht bestimmen.

## Nicht von außen prüfbar

- **Browser-Anfragen beim Rendering:** Das SOCKS-Gateway in `render_guard` ist nicht öffentlich;
  `render_guard::launch` braucht Chromium. Ohne Browser ist der Schutz der Browser-Anfragen für die neuen
  Formen nicht prüfbar. Empfehlung: Fable prüft, dass Gateway und Abrufpfad dieselbe Adressprüfung nutzen.
- **„Keine Verbindung“** für nicht-lokale Adressen ist nur indirekt belegt (Ergebnis „Blocked“ ohne Antwort);
  ein Verbindungszähler kommt erst mit der Testschnittstelle aus OUT-275 (Paket S1).
- **Start-URL über echtes `start_crawl` mit Hostname**: `network.resolve` ist per Override gesperrt; der Weg
  über den Hostnamen ist deshalb auf Ebene Engine + `ProtectedFetcher` geprüft. Die Fixture wird dabei
  (wie im bestehenden Weiterleitungstest des Crates) ohne Schutz als öffentliche Start-Website abgerufen,
  weil die Einstufung „Loopback gilt als öffentlich“ noch fehlt.
