# Serverbetrieb als Crawl-Arbeiter – Paketschnitt

Stand: 14.12.2026. Führend für den Inhalt ist die Spec (`docs/spec/06-output-ops.md` OUT-275 und OUT-276, `docs/spec/01-crawl.md` CRAWL-152 bis CRAWL-157, `docs/spec/10-agent-interface.md` AGENT-020). Dieses Dokument hält nur Schnitt, Reihenfolge und Entscheidungen fest.

## Anlass

Das Linux-CLI soll auf einem Server als Crawl-Arbeiter der Cloud-Variante laufen und dort den bisherigen Crawler ablösen (`docs/plan/autonomo-abgleich.md`, Zeile A5 und Abschnitt 5). Dabei darf nichts verloren gehen, was der bisherige Crawler kann: Schutz vor internen Zielen, Zugriff auf den unveränderten Quelltext, Schutz vor Crawler-Fallen, eine ehrliche Aussage zur Vollständigkeit und getrennte Grenzen für eigene Seiten, externe Prüfungen und Ressourcen.

## Entscheidungen des Nutzers (14.12.2026)

1. Der Zielschutz im CLI wird vor den übrigen Server-Nachträgen gebaut.
2. Der Paketschnitt unten gilt; die Nachträge sind als Spec freigegeben. Die Reihenfolge gegenüber den übrigen Vorhaben nach 1.1 (Embeddings und folgende) legt die Planrunde fest.
3. Der Umbau der Warteschlange ist gewollt und kommt als letztes Paket (S6).
4. Die strengere Adressprüfung ist für den ausgelieferten Zielschutz der MCP-Crawls eine Fehlerbehebung und kommt mit 1.1.2 in den stabilen Kanal (Paket F1).
5. Das Docker-Image setzt den Zielschutz als Vorgabe; er lässt sich über die Umgebungsvariable abschalten.
6. Geplante Läufe bekommen den Schutz im ersten Schnitt nur aus der Umgebung ihres Prozesses.
7. Zielschutz zusammen mit einem Proxy wird abgelehnt.

Nachtrag 22.12.2026: S4 und S5 werden jetzt gebaut, parallel zur Anbindung an evnxt, die vor den Embeddings kommt. S6 bleibt das letzte Paket und ist noch nicht gestartet.

## Pakete

| Paket | Inhalt | Spec | Hängt ab von | Kanal |
|---|---|---|---|---|
| F1 | Strengere Adressprüfung des Zielschutzes für MCP-Crawls: IPv6-Adressen mit eingebetteter IPv4-Adresse (IPv4-kompatibel, NAT64, 6to4), `0.0.0.0/8`, `192.0.0.0/24`, `fec0::/10`, lokales NAT64-Präfix | AGENT-020 (Verweis), OUT-275 Absatz „Gesperrte Adressen“ und Tabellentest | – | stabil, 1.1.2 |
| S1 | Zielschutz im CLI: Schalter, Umgebungsvariable, Positivliste, Proxy-Regel, Fortsetzen, Rendering, Manifest-Schlüssel, Vorgabe im Docker-Image, Testschnittstelle für Namensauflösung | OUT-275, Nachträge in OUT-274 | F1 | Beta |
| S1e | Desktop-App führt einen geschützten Crawl geschützt weiter, statt abzulehnen (Nutzerentscheidung 14.12.2026) | OUT-275 Klärung 7 | S1d | Beta |
| F2 | Rendering von Seiten auf nicht öffentlichen Adressen lädt Unterressourcen im Browser; öffentliche Seiten bleiben abgeschottet (Altfehler seit Einführung des Renderings, Befund aus S1c) | CRAWL-078 Nachtrag | – | stabil, 1.1.2 |
| S2 | Lesesichten für Quelltext und Antwort-Header | OUT-276 | – | Beta |
| S2b | Lesesichten für robots.txt und Sitemap-Dateien (Nachtrag 22.12.2026, vor S45-0) | OUT-277 | S2 | Beta |
| S3 | Abweisungszähler und Einschränkungen im Manifest | CRAWL-154 | – | Beta |
| S4 | Musterschlüssel, Musterdeckel und Fallenwächter | CRAWL-152, CRAWL-153 | S3 | Beta |
| S5 | Budget und Body-Grenze für externe Prüfungen, Grenzen je Ressourcentyp | CRAWL-156 (`limits.*`), CRAWL-157 | S3 | Beta |
| S6 | Getrennte Warteschlangen mit gespeichertem Zweck, Seitengrenze für interne HTML-Seiten, eigenes Tempo für externe Prüfungen | CRAWL-155, CRAWL-156 (`speed.external_*`) | S5 | Beta |

### Teilpakete von S1 (Umsetzungsplan 14.12.2026)

S1 wird in vier Teilpaketen nacheinander gebaut. Der gemeinsame Schutz liegt in `os-fetch` (Modul `guard`), die Absicherung des Browsers in der Rendering-Sitzung der Engine; `os-mcp` behält seine Domainliste und ruft den gemeinsamen Schutz auf.

| Teilpaket | Inhalt | Migration |
|---|---|---|
| S1a | Gemeinsamer Schutz in `os-fetch` (Adressklassen, Positivliste, geschützter Abruf, Gateway für den Browser), Testschnittstelle für Namensauflösung und Verbindungsaufbau, gleiches Verhalten des geschützten Abrufs (Anmeldung, HSTS, Zertifikate, HTTP-Version); `os-mcp` darauf umgestellt, noch keine CLI-Oberfläche | nein |
| S1b | CLI: Schalter, Umgebungsvariablen, Positivliste, Schutz gegen Umwege über die Konfiguration, Proxy-Regel, Start-URL-Fall, Vorrang der Variable für `openspider mcp` | nein |
| S1c | Rendering über die Engine-Sitzung, „Blocked By = Private target“, Kriterium „Gleiches Verhalten“ | nein |
| S1d | Fortsetzen in allen Oberflächen, Manifest-Schlüssel, Vorgabe im Docker-Image | ja |

S2 läuft parallel zu S1a (andere Crates) und bekommt die nächste Migrationsnummer; S1d folgt danach.

S1 bis S3 reichen der Cloud-Seite für den Schattenbetrieb. S4 und S5 sind seit dem 22.12.2026 zum Bau freigegeben; S6 folgt danach.

### Teilpakete von S4 und S5 (Umsetzungsplan 22.12.2026)

S4 und S5 greifen an denselben Stellen der Engine ein. Ein gemeinsames Fundament kommt zuerst, damit es nur eine Migration gibt.

| Teilpaket | Inhalt | Hängt ab von | Migration |
|---|---|---|---|
| S45-0 | Fundament ohne Wirkung: Konfigurationsschlüssel, Gründe, Belegtabelle, Sicht `q_trap_evidence`, Manifest-Schlüssel, gemeinsame Einhängestelle in der Aufnahme | S2b | ja (Schema 11, nach S2b) |
| S4a | Musterschlüssel, Musterdeckel, Beleg `cap`, Fortsetzen, Fixture `crawl-trap` (CRAWL-152) | S45-0 | nein |
| S4b | Fallenwächter mit fünf Signalen (CRAWL-153) | S4a | nein |
| S5a | Zweck „extern“ bleibt erhalten, Budget und Body-Grenze (CRAWL-156 `limits.*`) | S45-0 | nein |
| S5b | Grenzen je Ressourcentyp (CRAWL-157) | S5a | nein |

S4a und S5a laufen parallel; gemergt wird in der Reihenfolge S45-0, S4a, S5a, S4b, S5b. S45-0 wird nicht allein ausgeliefert, weil die Schalter bis zum jeweiligen Paket nichts bewirken.

## Ausführungsregeln

- Je Paket ein Bauer und ein unabhängiger Testagent (`docs/plan/unabhaengige-tests.md`); der Testagent arbeitet nur aus der Spec auf dem Zweig `<bau-zweig>-tests`. Die Freigabe für den Merge gibt der Orchestrator.
- Jedes Paket arbeitet in seinem eigenen Worktree und committet nur eigene Pfade.
- F1 und F2 gehen zuerst nach `main` und dann per Cherry-Pick auf die stabile Linie. S1 bis S6 gehen nur nach `main` und erscheinen in Betas.
- **Schema:** Jede Migration hebt `SCHEMA_VERSION`; `READ_API_VERSION` bleibt 1, weil die Leseschnittstelle nur additiv wächst (OUT-234). Die Nummer einer Migration wird in der Reihenfolge der Merges vergeben, nicht beim Bauen. Vor jeder Auslieferung nennt der Orchestrator der Cloud-Seite die neue Schemaversion.
- Kein neues Crate und keine neue Abhängigkeit ohne Freigabe des Orchestrators.
- Die Pakete stehen noch nicht in einer `*-packages.json`; die Abdeckungsprüfung sieht ihre Spec-IDs deshalb nicht. Die Aufnahme folgt mit der Planrunde, wenn die Reihenfolge feststeht.

## Offene Punkte

Sie stehen in der Spec am jeweiligen Eintrag und halten kein Paket auf, weil überall eine geltende Regel genannt ist:

- OUT-275: IP-Adressen als Ziel generell ablehnen (Punkt 5); „Blocked By = Private target“ zählt nicht in die Befunde (Punkt 7, vorläufig festgelegt). Die Klärungen des Orchestrators vom 14.12.2026 stehen am Eintrag; der Nutzer kann jede davon ändern.
- Befund aus dem Umsetzungsplan, für die Planrunde: Das CLI wertet einen in den Einstellungen manuell eingetragenen Proxy für Crawls nicht aus (CRAWL-122).
- OUT-276: Kennzahlen zu Dateigröße und Tempo (Punkt 2), gerendertes DOM (Punkt 3), Sichtbarkeit für die KI-Abfrage (Punkt 5).
- CRAWL-152 bis 157: Standard für Musterdeckel und Fallenwächter (Punkt 3), Sitemap-URLs und Anteil je Herkunft (Punkt 4), Grund je URL in `q_urls` (Punkt 6), Zählweise von `urls_crawled` (Punkt 8), robots.txt mit mehr als 5 Weiterleitungen bei fremden Hosts (Punkt 10).
- Wünsche der Cloud-Seite für eine mögliche Wiedergabe-Bauweise des Importers (Sichten für robots.txt und Sitemap-Dateien, Rohwert des Sitemap-Eintrags) sind nicht Teil von S2, solange die Bauweise dort nicht entschieden ist.
