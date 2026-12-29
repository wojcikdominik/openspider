# 01 – Crawl-Engine & Konfiguration (CRAWL)

Clean-Room-Spezifikation für OpenSpider. Grundlage: öffentliche Benutzerdokumentation, FAQ, Tutorials und Release-Notes mehrerer Hauptversionen des Referenzprodukts, in eigenen Worten zusammengefasst. Es wurde weder Code noch Bytecode des Referenzprodukts eingesehen.

Stand: 2026-10-13 (Revision 3, Konsolidierung nach PARITY.md) · Referenzstand: Oktober 2026 · ID-Präfix: `CRAWL` · Zuständige Crates laut `docs/ARCHITECTURE.md`: `os-engine`, `os-fetch`, `os-url`, `os-render`, `os-store`, `os-cli`.

**Revision 2:** Einträge CRAWL-138 bis CRAWL-144 ergänzt (HTML-Validierung, Green Hosting, Voreinstellungen/Grenzwerte, automatische Crawl-Analyse, Update-Prüfung/Fokus-Modus als Verweis, Kontextmenü der Crawl-Verwaltung, Vergleichs-Detailansichten). Korrigiert: Geltungsbereich der URL-Umschreibung (J), Include/Exclude-Abgleichsemantik (CRAWL-109/110), CLI-Syntax (CRAWL-036/135), Vergleich ohne Speichermodus-Bedingung (CRAWL-032), Kennzeichnung nicht belegter Defaults (CRAWL-018/047/062/065/100), Proxy-Abweichung (CRAWL-122). Bestehende IDs unverändert.

**Revision 3 (Konsolidierung nach PARITY.md, verbindliche Architektenentscheidungen):** Grundregel „eine Quelle je Funktion“ (siehe Konventionen). Auf Verweis-Stubs gekürzt (IDs bleiben, Priorität = die des führenden Eintrags): CRAWL-032 → OUT-142, CRAWL-033 → TECH-300, CRAWL-034 → OUT-146, CRAWL-035 → OUT-148, CRAWL-036 → OUT-152, CRAWL-037 → INTEG-012, CRAWL-094 → TECH-068, CRAWL-133 → OUT-224, CRAWL-135 → OUT-180, CRAWL-136 → OUT-160, CRAWL-137 → UI-121, CRAWL-138 → TECH-008, CRAWL-139 → TECH-292, CRAWL-142 → OUT-250, CRAWL-144 → OUT-149. Führend in diesem Dokument und um die Kriterien der bisherigen Parallel-Einträge ergänzt: Respect-Schalter CRAWL-089 bis CRAWL-093 (aus TECH-009/024/042/067; dazu CRAWL-046/056), Proxy CRAWL-122 (aus OUT-269/INTEG-016), Speichermodus CRAWL-124 (nur disk-first, Arbeitsspeichermodus entfällt), Segment-Definition CRAWL-134 (aus UI-068), Ablauf der Crawl-Analyse CRAWL-141 (aus UI-080/TECH-005), Cookie-Erfassung CRAWL-062, Schalter JS-Fehler CRAWL-084. CRAWL-128/143 auf die Pause-/Fortsetzen-Semantik eingegrenzt (Datei- und Projektverwaltung führend OUT-228/229). Jede ID trägt genau eine Priorität; Teilumfänge sind am Akzeptanzkriterium mit [P1]/[P2] markiert (CRAWL-024, CRAWL-027, CRAWL-077, CRAWL-122, CRAWL-123, CRAWL-140, CRAWL-115). Prioritäten geändert: CRAWL-051 P2 → P1, CRAWL-084 P2 → P1; Stubs übernehmen die Priorität des führenden Eintrags (CRAWL-036/037/094/136/142 → P1, CRAWL-135/137 → P0). Lücke G-3: Akzeptanzkriterium Shopify-Bot-Authentifizierungs-Header in CRAWL-115.

**Nacharbeit reviews-open-v1 (Architekten-/Planerentscheidungen, 2026-10-13):** CRAWL-131 P1 → P0 (UI-114 bleibt Layout-Eintrag); CRAWL-121 → Verweis-Stub auf OUT-223 (einziges Auth-Profilformat `.osauth`, P1); Regex-Dialekt verbindlich `fancy-regex` mit Schrittlimit für alle Regex-Stellen (Konventionen, Q23); Q36/Q37/Q39 entschieden; CRAWL-051 Standard „Speichern an, Crawlen aus“ und Spaltenname `Mobile Alternate Link`; CRAWL-062 Cookie-Herkunft `JavaScript` nach UI-043; CRAWL-091 … 093 nennen die Ausnahmen aus TECH-011/031/051; CRAWL-124 Determinismus-Kriterium; CRAWL-134 Neuzuordnungsbudget als OS-Festlegung.

## Konventionen dieses Dokuments

- **Priorität:** P0 = MVP-Kern (ohne das ist OpenSpider kein Crawler), P1 = für Funktionsparität nötig, P2 = später/Nische. Jede ID trägt genau **eine** Priorität (die ihres Kerns). Abweichende Teilumfänge stehen als Präfix `[P1]`/`[P2]` am betroffenen Akzeptanzkriterium.
- **Eine Quelle je Funktion (Revision 3):** Führend ist die Fachdomäne – Crawl-Verhalten, Konfiguration und Fetching in diesem Dokument; Tab-/Filter-/Spaltenlogik in 02/03; externe APIs, KI, Embeddings in 04; Darstellung, Interaktion und Detail-Tab-Layout in 05; Exporte, Reports, CLI, Planung, Vergleich, Update und Plattform in 06; Performance in 07. Nicht führende Duplikate bleiben mit ihrer ID als Verweis-Stub erhalten (Felder `Priorität` = Priorität des führenden Eintrags, `Verweis` = führende ID plus höchstens ein Satz zu bereichsspezifischen Besonderheiten).
- **„Referenz-Default“** heißt: Wert ist in der öffentlichen Doku ausdrücklich genannt. **„Referenz-Default (abgeleitet)“** heißt: die Doku nennt den Wert nicht wörtlich, er ergibt sich aber eindeutig aus der Beschreibung (z. B. „kann abgeschaltet werden“ ⇒ Standard an). **„OS-Default“** bzw. **„OS-Festlegung“** heißt: Verhalten oder Wert ist dort nicht dokumentiert, OpenSpider legt es selbst fest. Diese Stellen sind in [Abschnitt Q](#q-offene-punkte--zu-verifizieren) gesammelt und per Black-Box-Vergleich (normale Bedienung der Referenz-UI gegen dieselbe Fixture, kein Dekompilieren) zu bestätigen oder zu korrigieren.
- **Kein Lizenz-Gating:** Das Referenzprodukt sperrt einige Funktionen (Speichern/Öffnen, Profile, Formular-Login, JS-Rendering, Vergleich, > 500 URLs) hinter einer Lizenz. In OpenSpider ist alles immer verfügbar.
- **Speicherarchitektur:** Gemäß `docs/ARCHITECTURE.md` (disk-first) ist jeder Crawl eine SQLite-Datei (`*.ospider`). Es gibt genau einen Speichermodus; den Referenz-„Arbeitsspeichermodus“ gibt es in OpenSpider nicht (bewusste Abweichung, Begründung in CRAWL-124). Funktionen, die im Referenzprodukt nur im „Datenbankmodus“ verfügbar sind (Vergleich, Segmente, Auto-Save, Crawl-Verwaltung), sind daher immer verfügbar; keine Funktion ist von einem Speichermodus abhängig. Die Cache-Leistungsprofile aus CRAWL-124 sind kein Speichermodus und schränken keine Funktion ein.
- **Regex-Abgleichsemantik:** Include, Exclude (CRAWL-109/110) und die URL-Pfad-Limits (CRAWL-076) prüfen **Vollübereinstimmung** (das Muster muss die gesamte URL abdecken, intern implizit `^(?:…)$`). Regex-Ersetzung (CRAWL-104), Vergleichs-URL-Zuordnung (OUT-146) und der Segment-Operator „Regex passt“ (CRAWL-134) arbeiten mit **Suche** (Treffer irgendwo in der Zeichenkette). Siehe Q25.
- **Statuscode 0:** URLs ohne HTTP-Antwort (blockiert, DNS-Fehler, Timeout …) erhalten den Statuscode `0`; die Ursache steht in der Spalte `Status`.
- **Spaltennamen:** deutsche UI-Bezeichner; der stabile Export-/Datenmodell-Schlüssel steht beim ersten Vorkommen in `code`-Schrift dahinter.
- **Konfigurationsschlüssel:** Jede Option hat einen stabilen Schlüssel im Konfigurationsprofil (CRAWL-132), Schema `bereich.option` (z. B. `limits.max_depth`). Wo er nicht explizit genannt ist, leitet die Implementierung ihn aus Abschnitt und Optionsname ab und dokumentiert ihn im Profil-Schema.
- **Regex-Dialekt (verbindlich, Q23 entschieden):** Überall, wo OpenSpider Regex auswertet (Include/Exclude, Umschreibung, URL-Zuordnung im Vergleich OUT-146, Segmente, Custom Search/Extraction in 04, Tabellensuche UI-011 in 05, Filter- und Konfigurationsfelder), gilt **ein** Dialekt: die Backtracking-Engine `fancy-regex` (MIT) mit Lookahead/Lookbehind, Rückverweisen im Muster (`\1`) und im Ersatztext (`$1`), Inline-Flags `(?i)` und nicht-gierigen Quantoren. Jede Auswertung läuft mit einem **Schrittlimit** (Backtrack-Limit, Standard 1 000 000 Schritte je Abgleich, OS-Festlegung); wird es überschritten, gilt der Abgleich als „kein Treffer“, und die Stelle meldet die Regel einmal als Warnung („Ausdruck zu aufwendig“) – kein Absturz, kein Hängen. Ein Wechsel auf die Crate `regex` für einfache Ausdrücke ist eine interne Optimierung und darf das Ergebnis nicht ändern. Ausnahme sind nur Muster, die an externe Dienste gesendet werden (z. B. RE2 der Search Console, INTEG), dort gilt der Dialekt des Dienstes. Die Crate-Tabelle in `docs/ARCHITECTURE.md` führt bei `os-url` derzeit noch `regex`; maßgeblich ist diese Konvention, die Tabelle ist auf `fancy-regex` umzustellen (offene Nacharbeit R-02 außerhalb von docs/spec).

### Testfixture-Konvention

Fixtures liegen unter `tests/fixtures/crawl-<name>/` und werden vom Crate `os-testsite` (axum) ausgeliefert. Anforderungen an `os-testsite`, die sich aus diesem Dokument ergeben:
- lauscht auf `127.0.0.1` und `::1` auf zufälligem Port;
- bedient beliebig viele virtuelle Hosts unter der TLD `.test` (z. B. `site.test`, `www.site.test`, `blog.site.test`, `other.test`); die Engine löst sie im Test über die Host-Überschreibung (CRAWL-123) auf, echte DNS-Einträge sind nicht nötig;
- liest je Fixture eine `routes.toml`, die pro Host+Pfad festlegt: Statuscode, Header, Body-Datei, Verzögerung (`delay_ms`), Fehlerverhalten (`reset_mid_body`, `hang`, `fail_first_n`), Auth-Anforderung (Basic/Digest/NTLM/Formular-Session), optional TLS-Zertifikat je Host;
- führt ein Request-Log (Methode, Host, Pfad, Header, Zeitstempel, Verbindungs-ID), das Tests abfragen („wurde `/privat/` angefragt?“, „welcher `User-Agent` kam an?“, „wie viele TCP-Verbindungen?“);
- jede Fixture enthält eine `expected.json` (erwartete URL-Liste mit Adresse, Statuscode, Status, Tiefe, Weiterleitungsziel, intern/extern) als Golden-Output.

Jede Funktion unten nennt den Fixture-Namen und die Routen, die das Verhalten provozieren. Mehrere Funktionen teilen sich Fixtures.

---

## Inhaltsverzeichnis

**A. Crawl-Kern**
- [CRAWL-001 Crawl starten und Start-URL prüfen](#crawl-001-crawl-starten-und-start-url-prüfen) · P0
- [CRAWL-002 URL-Parsing und Auflösung relativer Links](#crawl-002-url-parsing-und-auflösung-relativer-links) · P0
- [CRAWL-003 URL-Normalisierung und Deduplizierung](#crawl-003-url-normalisierung-und-deduplizierung) · P0
- [CRAWL-004 Fragment-Bezeichner](#crawl-004-fragment-bezeichner) · P1
- [CRAWL-005 Crawl-Reihenfolge (Frontier) und Crawl-Tiefe](#crawl-005-crawl-reihenfolge-frontier-und-crawl-tiefe) · P0
- [CRAWL-006 Klassifikation intern/extern](#crawl-006-klassifikation-internextern) · P0
- [CRAWL-007 Crawl-Bereich: Subdomain (Standard)](#crawl-007-crawl-bereich-subdomain-standard) · P0
- [CRAWL-008 Crawl-Bereich: Alle Subdomains](#crawl-008-crawl-bereich-alle-subdomains) · P0
- [CRAWL-009 Crawl-Bereich: Unterordner](#crawl-009-crawl-bereich-unterordner) · P0
- [CRAWL-010 Links außerhalb des Startordners prüfen](#crawl-010-links-außerhalb-des-startordners-prüfen) · P1
- [CRAWL-011 HTTP-Abruf (Methode, Kompression, Header)](#crawl-011-http-abruf-methode-kompression-header) · P0
- [CRAWL-012 Statuscode-Erfassung und Klassen](#crawl-012-statuscode-erfassung-und-klassen) · P0
- [CRAWL-013 Klassifikation „Keine Antwort“](#crawl-013-klassifikation-keine-antwort) · P0
- [CRAWL-014 HTTP-Weiterleitungen (3xx)](#crawl-014-http-weiterleitungen-3xx) · P0
- [CRAWL-015 Meta-Refresh- und HTTP-Refresh-Weiterleitungen](#crawl-015-meta-refresh--und-http-refresh-weiterleitungen) · P0
- [CRAWL-016 JavaScript-Weiterleitungen](#crawl-016-javascript-weiterleitungen) · P1
- [CRAWL-017 Weiterleitungsketten und -schleifen](#crawl-017-weiterleitungsketten-und--schleifen) · P0
- [CRAWL-018 HSTS-Richtlinie respektieren](#crawl-018-hsts-richtlinie-respektieren) · P1
- [CRAWL-019 Inhaltstyp-Erkennung](#crawl-019-inhaltstyp-erkennung) · P0
- [CRAWL-020 „Seiten als HTML annehmen“](#crawl-020-seiten-als-html-annehmen) · P1
- [CRAWL-021 Zeichensatz-Erkennung](#crawl-021-zeichensatz-erkennung) · P0
- [CRAWL-022 Antwortzeit, Größe, Last-Modified](#crawl-022-antwortzeit-größe-last-modified) · P0
- [CRAWL-023 TLS und Zertifikate](#crawl-023-tls-und-zertifikate) · P1
- [CRAWL-024 HTTP-Versionen (HTTP/1.1, HTTP/2)](#crawl-024-http-versionen-http11-http2) · P1
- [CRAWL-025 IPv6](#crawl-025-ipv6) · P2

**B. Crawl-Modi**
- [CRAWL-026 Spider-Modus](#crawl-026-spider-modus) · P0
- [CRAWL-027 Listen-Modus: Eingabequellen](#crawl-027-listen-modus-eingabequellen) · P0
- [CRAWL-028 Listen-Modus: Verhalten](#crawl-028-listen-modus-verhalten) · P0
- [CRAWL-029 Listen-Modus: Export in Upload-Reihenfolge](#crawl-029-listen-modus-export-in-upload-reihenfolge) · P1
- [CRAWL-030 Weiterleitungen/Canonicals immer bis zum Ziel folgen](#crawl-030-weiterleitungencanonicals-immer-bis-zum-ziel-folgen) · P1
- [CRAWL-031 SERP-Modus](#crawl-031-serp-modus) · P1
- [CRAWL-032 Vergleichsmodus: Auswahl und Kategorien](#crawl-032-vergleichsmodus-auswahl-und-kategorien) · P1 → OUT-142
- [CRAWL-033 Vergleichsmodus: Änderungserkennung](#crawl-033-vergleichsmodus-änderungserkennung) · P1 → TECH-300
- [CRAWL-034 Vergleichsmodus: URL-Zuordnung](#crawl-034-vergleichsmodus-url-zuordnung) · P1 → OUT-146
- [CRAWL-035 Vergleichsmodus: Seitenstruktur-Ansicht](#crawl-035-vergleichsmodus-seitenstruktur-ansicht) · P2 → OUT-148
- [CRAWL-036 Vergleich automatisch (geplante/CLI-Crawls)](#crawl-036-vergleich-automatisch-geplantecli-crawls) · P1 → OUT-152
- [CRAWL-037 API-Modus (Daten ohne Crawl)](#crawl-037-api-modus-daten-ohne-crawl) · P1 → INTEG-012

**C. Spider-Konfiguration: Ressourcen- und Seitenlinks**
- [CRAWL-038 Grundprinzip „Speichern“ vs. „Crawlen“](#crawl-038-grundprinzip-speichern-vs-crawlen) · P0
- [CRAWL-039 Bilder](#crawl-039-bilder) · P0
- [CRAWL-040 CSS](#crawl-040-css) · P0
- [CRAWL-041 JavaScript-Dateien](#crawl-041-javascript-dateien) · P0
- [CRAWL-042 Medien (Audio/Video)](#crawl-042-medien-audiovideo) · P1
- [CRAWL-043 SWF](#crawl-043-swf) · P2
- [CRAWL-044 Interne Hyperlinks](#crawl-044-interne-hyperlinks) · P0
- [CRAWL-045 Externe Links](#crawl-045-externe-links) · P0
- [CRAWL-046 Canonicals](#crawl-046-canonicals) · P0
- [CRAWL-047 Paginierung (rel next/prev)](#crawl-047-paginierung-rel-nextprev) · P1
- [CRAWL-048 Hreflang](#crawl-048-hreflang) · P1
- [CRAWL-049 AMP](#crawl-049-amp) · P2
- [CRAWL-050 Meta Refresh und iframes](#crawl-050-meta-refresh-und-iframes) · P1
- [CRAWL-051 Mobile-Alternate-Links](#crawl-051-mobile-alternate-links) · P1
- [CRAWL-052 Link-Quellen im HTML (welche Elemente Links erzeugen)](#crawl-052-link-quellen-im-html-welche-elemente-links-erzeugen) · P0
- [CRAWL-053 Nicht crawlbare Links speichern](#crawl-053-nicht-crawlbare-links-speichern) · P1
- [CRAWL-054 Ungültige Links crawlen](#crawl-054-ungültige-links-crawlen) · P2
- [CRAWL-055 Bilder aus srcset extrahieren](#crawl-055-bilder-aus-srcset-extrahieren) · P1
- [CRAWL-056 Nofollow-Links folgen (intern/extern)](#crawl-056-nofollow-links-folgen-internextern) · P0
- [CRAWL-057 Links in PDF-Dokumenten](#crawl-057-links-in-pdf-dokumenten) · P1

**D. XML-Sitemaps**
- [CRAWL-058 Sitemap-Erkennung über robots.txt](#crawl-058-sitemap-erkennung-über-robotstxt) · P1
- [CRAWL-059 Verlinkte und vorgegebene Sitemaps crawlen](#crawl-059-verlinkte-und-vorgegebene-sitemaps-crawlen) · P1
- [CRAWL-060 Sitemap-Parser](#crawl-060-sitemap-parser) · P1

**E. Extraktion (crawl-seitige Schalter)**
- [CRAWL-061 Schalter für Seitendetails](#crawl-061-schalter-für-seitendetails) · P1
- [CRAWL-062 URL-Details: Antwortzeit, Last-Modified, HTTP-Header, Cookies](#crawl-062-url-details-antwortzeit-last-modified-http-header-cookies) · P1
- [CRAWL-063 HTML und gerendertes HTML speichern](#crawl-063-html-und-gerendertes-html-speichern) · P1
- [CRAWL-064 PDF speichern und Eigenschaften extrahieren](#crawl-064-pdf-speichern-und-eigenschaften-extrahieren) · P2
- [CRAWL-065 Direktiven- und Strukturdaten-Schalter](#crawl-065-direktiven--und-strukturdaten-schalter) · P1

**F. Limits**
- [CRAWL-066 Maximale Gesamtzahl URLs](#crawl-066-maximale-gesamtzahl-urls) · P0
- [CRAWL-067 Maximale Crawl-Tiefe](#crawl-067-maximale-crawl-tiefe) · P0
- [CRAWL-068 URLs pro Crawl-Tiefe](#crawl-068-urls-pro-crawl-tiefe) · P2
- [CRAWL-069 Maximale Ordnertiefe](#crawl-069-maximale-ordnertiefe) · P1
- [CRAWL-070 Maximale Anzahl Query-Parameter](#crawl-070-maximale-anzahl-query-parameter) · P1
- [CRAWL-071 Maximale URLs pro Subdomain](#crawl-071-maximale-urls-pro-subdomain) · P2
- [CRAWL-072 Maximale Anzahl verfolgter Weiterleitungen](#crawl-072-maximale-anzahl-verfolgter-weiterleitungen) · P0
- [CRAWL-073 Maximale URL-Länge](#crawl-073-maximale-url-länge) · P1
- [CRAWL-074 Maximale Links pro URL](#crawl-074-maximale-links-pro-url) · P1
- [CRAWL-075 Maximale Seitengröße](#crawl-075-maximale-seitengröße) · P1
- [CRAWL-076 Limit nach URL-Pfad](#crawl-076-limit-nach-url-pfad) · P2

**G. Rendering**
- [CRAWL-077 Rendering-Modus wählen](#crawl-077-rendering-modus-wählen) · P0
- [CRAWL-078 JavaScript-Rendering mit Headless-Chromium](#crawl-078-javascript-rendering-mit-headless-chromium) · P1
- [CRAWL-079 Link-Herkunft (Roh-HTML vs. gerendertes HTML)](#crawl-079-link-herkunft-roh-html-vs-gerendertes-html) · P1
- [CRAWL-080 AJAX-Timeout](#crawl-080-ajax-timeout) · P1
- [CRAWL-081 Viewport und Geräte-Voreinstellungen](#crawl-081-viewport-und-geräte-voreinstellungen) · P1
- [CRAWL-082 Gerenderte Screenshots](#crawl-082-gerenderte-screenshots) · P1
- [CRAWL-083 Blockierte Ressourcen beim Rendern](#crawl-083-blockierte-ressourcen-beim-rendern) · P1
- [CRAWL-084 JavaScript-Fehler / Konsolen-Log](#crawl-084-javascript-fehler--konsolen-log) · P1
- [CRAWL-085 Shadow DOM und iframes abflachen](#crawl-085-shadow-dom-und-iframes-abflachen) · P2
- [CRAWL-086 Website-Archiv (Ordner / WARC)](#crawl-086-website-archiv-ordner--warc) · P2
- [CRAWL-087 Altes AJAX-Crawling-Schema](#crawl-087-altes-ajax-crawling-schema) · P2

**H. Erweitert**
- [CRAWL-088 Cookie-Verhalten](#crawl-088-cookie-verhalten) · P0
- [CRAWL-089 Nicht indexierbare URLs bei Problemen ignorieren](#crawl-089-nicht-indexierbare-urls-bei-problemen-ignorieren) · P1
- [CRAWL-090 Paginierte URLs bei Duplikat-Filtern ignorieren](#crawl-090-paginierte-urls-bei-duplikat-filtern-ignorieren) · P2
- [CRAWL-091 noindex respektieren](#crawl-091-noindex-respektieren) · P1
- [CRAWL-092 Canonical respektieren](#crawl-092-canonical-respektieren) · P1
- [CRAWL-093 next/prev respektieren](#crawl-093-nextprev-respektieren) · P2
- [CRAWL-094 Selbstreferenzierenden Meta-Refresh respektieren](#crawl-094-selbstreferenzierenden-meta-refresh-respektieren) · P1 → TECH-068
- [CRAWL-095 Antwort-Timeout](#crawl-095-antwort-timeout) · P0
- [CRAWL-096 Wiederholung bei 5xx-Antworten](#crawl-096-wiederholung-bei-5xx-antworten) · P1
- [CRAWL-097 Wiederholung bei Netzwerkfehlern und 429](#crawl-097-wiederholung-bei-netzwerkfehlern-und-429) · P1

**I. robots.txt**
- [CRAWL-098 robots.txt abrufen und auswerten](#crawl-098-robotstxt-abrufen-und-auswerten) · P0
- [CRAWL-099 robots.txt-Modi](#crawl-099-robotstxt-modi) · P0
- [CRAWL-100 Fehlerfälle beim robots.txt-Abruf](#crawl-100-fehlerfälle-beim-robotstxt-abruf) · P0
- [CRAWL-101 Anzeige blockierter URLs (intern/extern)](#crawl-101-anzeige-blockierter-urls-internextern) · P1
- [CRAWL-102 Eigene robots.txt pro Subdomain und Tester](#crawl-102-eigene-robotstxt-pro-subdomain-und-tester) · P1

**J. URL-Umschreibung**
- [CRAWL-103 Parameter entfernen](#crawl-103-parameter-entfernen) · P1
- [CRAWL-104 Regex-Ersetzung](#crawl-104-regex-ersetzung) · P1
- [CRAWL-105 Gefundene URLs kleinschreiben](#crawl-105-gefundene-urls-kleinschreiben) · P2
- [CRAWL-106 Prozent-Kodierungsmodus](#crawl-106-prozent-kodierungsmodus) · P2
- [CRAWL-107 Testfeld für Umschreibungen](#crawl-107-testfeld-für-umschreibungen) · P1

**K. Bereichssteuerung**
- [CRAWL-108 CDNs als intern behandeln](#crawl-108-cdns-als-intern-behandeln) · P1
- [CRAWL-109 Include-Regeln (Regex)](#crawl-109-include-regeln-regex) · P0
- [CRAWL-110 Exclude-Regeln (Regex)](#crawl-110-exclude-regeln-regex) · P0
- [CRAWL-111 Regex-Tester für Include/Exclude](#crawl-111-regex-tester-für-includeexclude) · P1

**L. Geschwindigkeit, User-Agent, Header**
- [CRAWL-112 Parallele Threads](#crawl-112-parallele-threads) · P0
- [CRAWL-113 Maximale URLs pro Sekunde](#crawl-113-maximale-urls-pro-sekunde) · P0
- [CRAWL-114 User-Agent und Voreinstellungen](#crawl-114-user-agent-und-voreinstellungen) · P0
- [CRAWL-115 Eigene HTTP-Request-Header](#crawl-115-eigene-http-request-header) · P1
- [CRAWL-116 Accept-Language](#crawl-116-accept-language) · P1

**M. Authentifizierung und Proxy**
- [CRAWL-117 Standard-Authentifizierung: Basic](#crawl-117-standard-authentifizierung-basic) · P0
- [CRAWL-118 Standard-Authentifizierung: Digest](#crawl-118-standard-authentifizierung-digest) · P1
- [CRAWL-119 NTLM und Negotiate/Kerberos](#crawl-119-ntlm-und-negotiatekerberos) · P2
- [CRAWL-120 Formularbasierte Anmeldung (eingebetteter Browser)](#crawl-120-formularbasierte-anmeldung-eingebetteter-browser) · P1
- [CRAWL-121 Authentifizierungsprofile (verschlüsselt)](#crawl-121-authentifizierungsprofile-verschlüsselt) · P1 → OUT-223
- [CRAWL-122 Proxy](#crawl-122-proxy) · P1
- [CRAWL-123 Host-Auflösung überschreiben](#crawl-123-host-auflösung-überschreiben) · P1

**N. Speicher, Persistenz, Steuerung**
- [CRAWL-124 Speichermodus: nur disk-first (kein Arbeitsspeichermodus)](#crawl-124-speichermodus-nur-disk-first-kein-arbeitsspeichermodus) · P0
- [CRAWL-125 Automatisches Speichern und Wiederherstellung](#crawl-125-automatisches-speichern-und-wiederherstellung) · P0
- [CRAWL-126 Crawl pausieren und fortsetzen](#crawl-126-crawl-pausieren-und-fortsetzen) · P0
- [CRAWL-127 Crawl speichern, öffnen, importieren, exportieren](#crawl-127-crawl-speichern-öffnen-importieren-exportieren) · P0
- [CRAWL-128 Crawl-Verwaltung: Crawl-Zustände und Fortsetzbarkeit](#crawl-128-crawl-verwaltung-crawl-zustände-und-fortsetzbarkeit) · P1
- [CRAWL-129 Speicherwarnung und Ressourcenschutz](#crawl-129-speicherwarnung-und-ressourcenschutz) · P1
- [CRAWL-130 Fortschritt und Crawl-Statistik](#crawl-130-fortschritt-und-crawl-statistik) · P0
- [CRAWL-131 Einzelne URLs neu crawlen, entfernen, hinzufügen](#crawl-131-einzelne-urls-neu-crawlen-entfernen-hinzufügen) · P0
- [CRAWL-132 Konfigurationsprofile](#crawl-132-konfigurationsprofile) · P0
- [CRAWL-133 Konfigurations-Diff zum Standard](#crawl-133-konfigurations-diff-zum-standard) · P2 → OUT-224
- [CRAWL-134 Segmente](#crawl-134-segmente) · P1
- [CRAWL-135 Kommandozeile / Headless-Betrieb](#crawl-135-kommandozeile--headless-betrieb) · P0 → OUT-180
- [CRAWL-136 Geplante Crawls](#crawl-136-geplante-crawls) · P1 → OUT-160
- [CRAWL-137 Oberflächensprache](#crawl-137-oberflächensprache) · P0 → UI-121

**O. Ergänzungen (Revision 2)**
- [CRAWL-138 HTML-Validierung durchführen](#crawl-138-html-validierung-durchführen) · P1 → TECH-008
- [CRAWL-139 Green Hosting für die CO2-Berechnung](#crawl-139-green-hosting-für-die-co2-berechnung) · P2 → TECH-292
- [CRAWL-140 Voreinstellungen (crawl-relevante Grenzwerte)](#crawl-140-voreinstellungen-crawl-relevante-grenzwerte) · P0
- [CRAWL-141 Automatische Crawl-Analyse am Crawl-Ende](#crawl-141-automatische-crawl-analyse-am-crawl-ende) · P0
- [CRAWL-142 Update-Prüfung und Fokus-Modus (Abgrenzung)](#crawl-142-update-prüfung-und-fokus-modus-abgrenzung) · P1 → OUT-250
- [CRAWL-143 Kontextmenü der Crawl-Verwaltung: Wirkung auf den Crawl-Zustand](#crawl-143-kontextmenü-der-crawl-verwaltung-wirkung-auf-den-crawl-zustand) · P1
- [CRAWL-144 Vergleichsmodus: Detailansichten (Links, Issues, gerenderte Seite)](#crawl-144-vergleichsmodus-detailansichten-links-issues-gerenderte-seite) · P1 → OUT-149

**Nachtrag 09.11.2026: Funktionen für 1.x (nach 1.0)**
- [CRAWL-148 Relative Sitemap-Angaben bei manueller Eingabe](#crawl-148-relative-sitemap-angaben-bei-manueller-eingabe) · P1
- [CRAWL-149 Host-Pause bei Nichtantwort](#crawl-149-host-pause-bei-nichtantwort) · P1
- [CRAWL-150 Rendering: Warten auf Netzwerkruhe](#crawl-150-rendering-warten-auf-netzwerkruhe) · P1
- [CRAWL-151 Getrennte Verbindungen pro Host](#crawl-151-getrennte-verbindungen-pro-host) · P1
- [CRAWL-152 Musterschlüssel und Musterdeckel](#crawl-152-musterschlüssel-und-musterdeckel) · P1
- [CRAWL-153 Fallenwächter](#crawl-153-fallenwächter) · P1
- [CRAWL-154 Abweisungszähler und Einschränkungen im Manifest](#crawl-154-abweisungszähler-und-einschränkungen-im-manifest) · P1
- [CRAWL-155 Seitengrenze für interne HTML-Seiten](#crawl-155-seitengrenze-für-interne-html-seiten) · P1
- [CRAWL-156 Budget und Tempo für externe Prüfungen](#crawl-156-budget-und-tempo-für-externe-prüfungen) · P1
- [CRAWL-157 Grenzen für Ressourcen](#crawl-157-grenzen-für-ressourcen) · P1

**Q.** [Offene Punkte / zu verifizieren](#q-offene-punkte--zu-verifizieren)

**R.** [Quellen](#r-quellen)

---
## A. Crawl-Kern

### CRAWL-001 Crawl starten und Start-URL prüfen
- **Priorität:** P0
- **Beschreibung:** Der Nutzer gibt eine Start-URL ein und startet den Crawl. Die Engine bereinigt die Eingabe, ergänzt fehlende Schemata, prüft die Syntax und legt die URL als Tiefe 0 in die Warteschlange. Die URL-Leiste bietet eine Autovervollständigung aus zuvor gecrawlten Adressen.
- **Eingaben/Konfiguration:** URL-Feld; Schalter „Start“; Crawl-Bereich (CRAWL-007/008/009); aktive Konfiguration.
- **Ausgabe:** Start-URL erscheint als erste Zeile im Tab „Intern“ mit `Crawl-Tiefe` `crawl_depth` = 0.
- **Akzeptanzkriterien:**
  - [ ] Führende/abschließende Leerzeichen werden entfernt.
  - [ ] Eingabe ohne Schema (`site.test`) wird zu `http://site.test/` ergänzt; folgt eine Weiterleitung auf HTTPS, wird diese normal verarbeitet (CRAWL-014).
  - [ ] Eingabe ohne Pfad erhält den Pfad `/`.
  - [ ] Großbuchstaben im Schema/Host werden kleingeschrieben (`HTTPS://Site.TEST/a` → `https://site.test/a`); der Pfad bleibt unverändert.
  - [ ] Ungültige Eingaben (`htp:/x`, leerer Host, Leerzeichen im Host, nicht unterstütztes Schema wie `ftp:`) werden vor dem Start mit einer Fehlermeldung abgewiesen; es wird kein Crawl angelegt. Leerzeichen im Pfad sind dagegen gültig und werden prozentkodiert (`site.test/a b` → `http://site.test/a%20b`) (OS-Festlegung 13.10.2026, K-23).
  - [ ] Internationalisierte Domainnamen (`müller.test`) werden per IDNA/Punycode aufgelöst, in der Oberfläche aber in Unicode angezeigt.
  - [ ] Ein laufender Crawl muss pausiert oder gelöscht werden, bevor eine neue Start-URL gestartet werden kann; der vorherige Crawl ist dabei bereits in seiner Crawl-Datei gesichert (CRAWL-125) und bleibt in der Crawl-Verwaltung verfügbar.
  - [ ] Die Start-URL wird unabhängig von Include-/Exclude-Regeln gecrawlt (CRAWL-109/110).
  - [ ] Die zuletzt verwendeten 50 Start-URLs werden als Autovervollständigung angeboten (OS-Default).
  - [ ] **Klarstellung 29.12.2026 (Festlegung des Orchestrators), Zugangsdaten in der Start-URL:** `https://nutzer:kennwort@site.test/a` startet als `https://site.test/a`; Name und Kennwort werden vor dem Anlegen des Crawls entfernt, denn Adressen dienen nie zur Anmeldung. Sie stehen danach weder in der Crawl-Datei noch in Autovervollständigung, zuletzt verwendeten Adressen, Protokoll oder Ausgabe (OUT-225). App, CLI und MCP melden einmal, dass die Zugangsdaten entfernt wurden und Anmeldungen unter Authentifizierung eingestellt werden (CRAWL-117 ff.). Dasselbe gilt für eine Start-URL, die selbst eine Sitemap ist. Einträge im Listenmodus und Links auf Seiten bleiben unverändert. Eine als Listenquelle angegebene Sitemap (`--crawl-sitemap`) wird ebenso bereinigt. Aufgaben speichern die bereinigte Adresse; vorhandene Aufgaben und Crawl-Dateien werden nicht umgeschrieben, funktionieren weiter und zeigen in Meldungen keine Zugangsdaten. Das URL-Feld der App nimmt solche Adressen an und zeigt danach die bereinigte. Eine Angabe ohne Schema (`nutzer:kennwort@site.test`) darf abgewiesen werden, dann ohne die Zugangsdaten zu wiederholen.
- **Testfixture:** `crawl-start-url`: `site.test/` (200, 3 Links), `http://site.test/` → 301 auf `https://site.test/`; Testfälle für Eingaben `site.test`, `  HTTPS://SITE.test  `, `htp:/x`, `müller.test`.

### CRAWL-002 URL-Parsing und Auflösung relativer Links
- **Priorität:** P0
- **Beschreibung:** Gefundene Link-Ziele werden nach WHATWG-URL-Standard gegen die Basis-URL aufgelöst. Die Basis ist das erste gültige `<base href>` im Dokument, sonst die finale URL nach Weiterleitungen. „Gültig“ heißt: das `href` löst gegen die Dokument-URL zu einer `http(s)`-URL auf; `<base>`-Elemente ohne oder mit unbrauchbarem `href` werden übersprungen (OS-Festlegung 13.10.2026, K-26).
- **Eingaben/Konfiguration:** keine (immer aktiv).
- **Ausgabe:** absolute URL in Spalte `Adresse` `address`; die Originalschreibweise steht im Outlinks-Detail als `Link-Pfad` (OS-Erweiterung, nur bei aktivierter Speicherung).
- **Akzeptanzkriterien:**
  - [ ] Relative Pfade (`a.html`, `../b/`, `./c`, `/d`), protokollrelative URLs (`//cdn.test/x.js`) und reine Query-Links (`?p=2`) werden korrekt aufgelöst.
  - [ ] `<base href>` wird berücksichtigt; ein relatives `base href` wird selbst gegen die Dokument-URL aufgelöst; ab dem zweiten `<base>`-Element wird ignoriert.
  - [ ] Ein `<base>` außerhalb von `<head>` wird trotzdem ausgewertet (Browser-Verhalten).
  - [ ] HTML-Entities im Attribut (`&amp;`) werden vor dem Auflösen dekodiert.
  - [ ] Führende/abschließende Whitespaces sowie Tabs/Zeilenumbrüche innerhalb des `href` werden wie im Browser entfernt.
  - [ ] Pfadsegmente `.` und `..` werden aufgelöst; `..` über die Wurzel hinaus bleibt bei `/`.
  - [ ] Links mit Schemata `mailto:`, `tel:`, `javascript:`, `data:`, `about:`, `file:` werden nicht gecrawlt; `javascript:`-Links werden als nicht crawlbar gezählt (CRAWL-053).
  - [ ] Leere `href=""` verweist auf die aktuelle Seite (Selbstlink) und wird nicht erneut gecrawlt.
- **Testfixture:** `crawl-url-resolve`: `/dir/sub/page.html` mit allen genannten Link-Formen, `<base href="/other/">` auf `/based.html`, zweites `<base>`, `href=" /spaces "`, `href="a&amp;b"`.

### CRAWL-003 URL-Normalisierung und Deduplizierung
- **Priorität:** P0
- **Beschreibung:** Bevor eine URL in die Warteschlange kommt, wird sie in eine kanonische Schlüsselform gebracht. Zwei URLs mit gleichem Schlüssel gelten als dieselbe URL und werden nur einmal abgerufen. Die Normalisierung ist bewusst konservativ: Sie ändert nichts, was ein Server anders interpretieren könnte.
- **Eingaben/Konfiguration:** URL-Umschreibung (CRAWL-103–106) wird vor der Normalisierung angewendet.
- **Ausgabe:** Spalte `Adresse` `address` zeigt die normalisierte URL in lesbarer Form (Nicht-ASCII-Zeichen und IDN dekodiert); Spalte `URL-kodierte Adresse` `url_encoded_address` (Referenz-Spalte des Tabs „Intern“) zeigt dieselbe URL exakt so, wie sie im Request gesendet wurde (Punycode-Host, prozentkodierter Pfad/Query).
- **Akzeptanzkriterien:**
  - [ ] `/café` erscheint in `Adresse` als `https://site.test/café` und in `URL-kodierte Adresse` als `https://site.test/caf%C3%A9`; `müller.test` erscheint in `URL-kodierte Adresse` als `xn--mller-kva.test`.
  - [ ] Für reine ASCII-URLs ohne zu kodierende Zeichen sind `Adresse` und `URL-kodierte Adresse` byte-identisch.
  - [ ] Schema und Host werden kleingeschrieben; Pfad und Query bleiben in der Groß-/Kleinschreibung erhalten (`/Page` ≠ `/page`).
  - [ ] Standardports werden entfernt (`:80` bei http, `:443` bei https); andere Ports bleiben Bestandteil der URL.
  - [ ] Ein abschließender Punkt im Hostnamen (`site.test.`) wird entfernt.
  - [ ] Nicht-ASCII-Zeichen und unzulässige Zeichen in Pfad/Query werden prozentkodiert (Großbuchstaben-Hex als Standard, CRAWL-106); bereits kodierte Sequenzen werden nicht doppelt kodiert.
  - [ ] Prozentkodierte unreservierte Zeichen (`%41` → `A`, `%7E` → `~`) werden dekodiert.
  - [ ] Reihenfolge der Query-Parameter bleibt unverändert (`?a=1&b=2` ≠ `?b=2&a=1`).
  - [ ] Ein leerer Query-String (`/x?`) bleibt als eigene URL erhalten und unterscheidet sich von `/x` (OS-Default, siehe Q).
  - [ ] `http://` und `https://` derselben Seite sind zwei verschiedene URLs.
  - [ ] `/ordner` und `/ordner/` sind zwei verschiedene URLs.
  - [ ] Fragment wird standardmäßig entfernt (CRAWL-004).
  - [ ] Eine URL wird nie zweimal abgerufen, auch nicht, wenn sie von mehreren Threads gleichzeitig entdeckt wird (Test mit 50 Seiten, die alle auf dieselbe URL verlinken, 20 Threads: genau 1 Request im Request-Log).
- **Testfixture:** `crawl-normalize`: Seite mit Links auf `HTTP://SITE.TEST:80/a`, `/a`, `/%7Euser`, `/~user`, `/A`, `/a?`, `/a?b=2&a=1`, `/a?a=1&b=2`, `/ordner`, `/ordner/`, `/caf%C3%A9`, `/café`.

### CRAWL-004 Fragment-Bezeichner
- **Priorität:** P1
- **Beschreibung:** Standardmäßig wird der Teil ab `#` ignoriert. Optional können Fragment-URLs als eigenständige URLs behandelt werden (für Single-Page-Apps mit Hash-Routing).
- **Eingaben/Konfiguration:** Erweitert › „Fragment-Bezeichner crawlen“ (Standard: aus).
- **Ausgabe:** bei aktivierter Option eigene Zeilen je Fragment-URL.
- **Akzeptanzkriterien:**
  - [ ] Option aus: `/a#x`, `/a#y`, `/a` ergeben eine einzige URL `/a`, ein Request.
  - [ ] Option an: drei unterschiedliche Zeilen; jede URL erzeugt einen eigenen Request (mit identischem Pfad, da Fragmente nicht übertragen werden) bzw. bei JS-Rendering einen eigenen Render-Durchlauf mit gesetztem Fragment.
  - [ ] Hashbang-URLs (`#!`) werden nur über CRAWL-087 behandelt, nicht über diese Option.
  - [ ] Ein reiner Sprunglink `#oben` erzeugt bei ausgeschalteter Option keinen Outlink-Eintrag auf eine neue URL, sondern einen Selbstlink.
- **Testfixture:** `crawl-fragments`: `/spa.html` mit Links `#/produkte`, `#/kontakt`, `#oben`; JS-Router, der je nach Hash einen anderen `<title>` setzt.

### CRAWL-005 Crawl-Reihenfolge (Frontier) und Crawl-Tiefe
- **Priorität:** P0
- **Beschreibung:** Der Crawl läuft in Breitensuche: Alle URLs der Tiefe n werden vor denen der Tiefe n+1 eingeplant. Die Crawl-Tiefe einer URL ist die minimale Anzahl Klicks von der Start-URL über gecrawlte Links. Weiterleitungen und Canonicals zählen jeweils als ein Schritt (OS-Festlegung analog Referenzverhalten: Ziel einer Weiterleitung hat Tiefe Quelle + 1).
- **Eingaben/Konfiguration:** keine.
- **Ausgabe:** Spalte `Crawl-Tiefe` `crawl_depth`; Wert leer für URLs, die nicht über Links erreicht wurden (z. B. nur über Sitemap, im Listenmodus = 0).
- **Akzeptanzkriterien:**
  - [ ] Bei einer Kette Start → A → B → C hat C Tiefe 3.
  - [ ] Wird C zusätzlich direkt von der Startseite verlinkt, hat C Tiefe 1 (Minimum), auch wenn die Verlinkung über A zuerst entdeckt wurde.
  - [ ] Breitensuche: Im Request-Log erscheint keine URL der Tiefe 2, bevor alle URLs der Tiefe 1 angefragt wurden (bei 1 Thread streng; bei mehreren Threads gilt: kein Tiefe-n+1-Request, solange Tiefe-n-URLs noch nicht gestartet sind).
  - [ ] URLs, die ausschließlich über eine XML-Sitemap gefunden wurden, haben keine Crawl-Tiefe (leer) und werden nach allen per Link erreichbaren URLs gecrawlt.
  - [ ] Ressourcen (Bilder, CSS, JS) erhalten die Tiefe der einbindenden Seite + 1.
- **Testfixture:** `crawl-depth`: lineare Kette `/` → `/1` → `/2` → … → `/10`; zusätzlicher Direktlink `/` → `/7`; `/sitemap.xml` mit `/nur-sitemap`.

### CRAWL-006 Klassifikation intern/extern
- **Priorität:** P0
- **Beschreibung:** Jede URL wird als intern oder extern eingestuft. Intern ist alles, was im aktuellen Crawl-Bereich liegt (CRAWL-007–009) oder als CDN freigegeben ist (CRAWL-108). Alles andere ist extern.
- **Eingaben/Konfiguration:** Crawl-Bereich, CDN-Liste.
- **Ausgabe:** Tabs „Intern“ und „Extern“; jede URL erscheint in genau einem davon.
- **Akzeptanzkriterien:**
  - [ ] Externe URLs werden nur einmal abgerufen (Status prüfen), ihre Links werden nie weiterverfolgt (keine Tiefe > Quelle + 1 auf fremden Hosts).
  - [ ] Externe HTML-Seiten werden nicht nach Links geparst; Titel etc. werden nicht extrahiert (OS-Festlegung, siehe Q).
  - [ ] Ein Wechsel nur des Schemas (`http` ↔ `https`) auf demselben Host bleibt intern.
  - [ ] Ein anderer Port auf demselben Host gilt als intern (OS-Default, siehe Q).
  - [ ] `www.site.test` und `site.test` sind unterschiedliche Subdomains; im Modus „Subdomain“ ist die jeweils andere extern.
- **Testfixture:** `crawl-scope-basic`: Start auf `www.site.test/`, das auf `site.test/`, `blog.site.test/`, `other.test/`, `https://www.site.test/`, `www.site.test:8081/` verlinkt; `other.test/` enthält weitere Links, die nicht verfolgt werden dürfen. **OS-Festlegung 13.10.2026 (K-21):** Die Fixture startet auf `www`, nicht auf der Stammdomain – ein Start auf `site.test` macht nach der Ausnahme in CRAWL-007 alle Subdomains intern, das Kriterium „die jeweils andere Subdomain ist extern“ wäre dort nicht prüfbar. Die Stammdomain-Ausnahme prüft `crawl-scope-subdomains`.

### CRAWL-007 Crawl-Bereich: Subdomain (Standard)
- **Priorität:** P0
- **Beschreibung:** Standardbereich. Gecrawlt wird nur der exakte Host der Start-URL. Links auf andere Subdomains derselben Domain werden als extern behandelt.
- **Eingaben/Konfiguration:** Bereichsumschalter in der Hauptleiste: „Subdomain“ (Standard) / „Alle Subdomains“ / „Unterordner“. Zusätzlich existiert in der Referenz unter Spider › Crawl ein Kontrollkästchen „Alle Subdomains crawlen“ (Referenz-Default: aus). Beide Bedienorte schreiben in **denselben** Konfigurationsschlüssel: `scope.all_subdomains` (bool). Der Unterordner-Modus ist ein davon unabhängiger Schlüssel `scope.subfolder_only` (bool), sodass die Kombination „Alle Subdomains + Unterordner“ (CRAWL-009) abbildbar ist.
- **Ausgabe:** Tab „Intern“ enthält ausschließlich URLs des Start-Hosts (plus CDNs).
- **Akzeptanzkriterien:**
  - [ ] Wird „Alle Subdomains crawlen“ im Konfigurationsdialog angehakt, zeigt der Bereichsumschalter der Hauptleiste sofort „Alle Subdomains“ – und umgekehrt; im gespeicherten Profil existiert nur `scope.all_subdomains`, kein zweiter Schlüssel.
  - [ ] Ein Profil mit `scope.all_subdomains = true` lädt den Umschalter auf „Alle Subdomains“.
  - [ ] Start `https://www.site.test/`: `https://blog.site.test/` landet im Tab „Extern“ mit Statuscode, wird aber nicht weitergecrawlt.
  - [ ] Ausnahme: Startet man auf der Stammdomain ohne Subdomain (`https://site.test/`), werden im Standardbereich alle Subdomains als intern behandelt (Referenzverhalten). Beim Start auf `www.site.test` gilt das nicht.
- **Testfixture:** `crawl-scope-subdomains`: Hosts `site.test`, `www.site.test`, `blog.site.test`, `shop.site.test` mit gegenseitiger Verlinkung; zwei Testläufe (Start Stammdomain / Start `www`).

### CRAWL-008 Crawl-Bereich: Alle Subdomains
- **Priorität:** P0
- **Beschreibung:** Alle Hosts, die auf dieselbe registrierbare Domain (eTLD+1 nach Public Suffix List) enden, sind intern.
- **Eingaben/Konfiguration:** Bereichsumschalter „Alle Subdomains“.
- **Ausgabe:** Tab „Intern“ enthält alle Subdomains.
- **Akzeptanzkriterien:**
  - [ ] Start `https://www.site.test/` mit „Alle Subdomains“: `blog.site.test`, `shop.site.test`, `a.b.site.test` sind intern und werden vollständig gecrawlt.
  - [ ] Die registrierbare Domain wird über die Public Suffix List bestimmt: Bei `www.example.co.uk` ist `foo.example.co.uk` intern, `other.co.uk` extern. Bei `user.github.io` ist `other.github.io` extern.
  - [ ] Die robots.txt wird pro Subdomain separat abgerufen und angewandt (CRAWL-098).
- **Testfixture:** `crawl-scope-subdomains` (wie oben) + Host `a.b.site.test`; zusätzlich Unit-Tests der eTLD+1-Berechnung mit `co.uk`, `github.io`, `.test`.

### CRAWL-009 Crawl-Bereich: Unterordner
- **Priorität:** P0
- **Beschreibung:** Gecrawlt werden nur URLs, deren Pfad mit dem Ordner der Start-URL beginnt. Ordner ist der Pfad bis einschließlich des letzten `/`.
- **Eingaben/Konfiguration:** Bereichsumschalter „Unterordner“; Option „Außerhalb des Startordners crawlen“ (Standard: aus); kombinierbar mit „Alle Subdomains“.
- **Ausgabe:** Tab „Intern“ enthält Ordner-URLs; URLs außerhalb erscheinen gemäß CRAWL-010.
- **Akzeptanzkriterien:**
  - [ ] Start `https://site.test/blog/`: `/blog/a/` und `/blog/b.html` werden gecrawlt; `/shop/` nicht.
  - [ ] Start `https://site.test/blog` (ohne abschließenden Schrägstrich): Startordner ist `/`; die Oberfläche zeigt einen Hinweis, dass ein Schrägstrich für die Ordnererkennung fehlt. **OS-Festlegung 13.10.2026 (K-22):** Der Hinweis erscheint, wenn der Unterordner-Modus aktiv ist, der Pfad der Start-URL nicht mit `/` endet und das letzte Pfadsegment keinen Punkt enthält (`/blog` → Hinweis, `/blog/index.html` → kein Hinweis). Der Kern liefert den Startordner (`Scope::start_folder`); der Hinweis selbst ist UI (M2).
  - [ ] Die Start-URL muss mit 2xx antworten und auf Seiten im Ordner verlinken; antwortet sie mit 3xx in einen anderen Ordner, wird der Crawl nach dem Abruf des Ziels beendet und ein Hinweis angezeigt.
  - [ ] Mit „Außerhalb des Startordners crawlen“ = an wird die ganze Subdomain gecrawlt, der Start erfolgt aber im Ordner.
  - [ ] Kombination mit „Alle Subdomains“: Ordnerbeschränkung gilt auf jeder Subdomain (OS-Festlegung; siehe Q).
- **Testfixture:** `crawl-scope-folder`: `/blog/` (Links auf `/blog/a/`, `/blog/b.html`, `/shop/`, `/`), `/blog/a/` (Link auf `/blog/a/tief/`), `/blogger/` (darf trotz Präfix-Ähnlichkeit nicht als Teil von `/blog/` gelten).

### CRAWL-010 Links außerhalb des Startordners prüfen
- **Priorität:** P1
- **Beschreibung:** Beim Ordner-Crawl werden Links aus dem Ordner heraus standardmäßig einmal abgerufen (Status), aber nicht weiterverfolgt – analog zu externen Links.
- **Eingaben/Konfiguration:** Spider › Crawl › „Links außerhalb des Startordners prüfen“ (Standard: an).
- **Ausgabe:** Solche URLs erscheinen im Tab „Intern“ mit Statuscode, aber ohne eigene Outlinks.
- **Akzeptanzkriterien:**
  - [ ] Standard: `/shop/` wird angefragt (genau ein Request), die Links auf `/shop/` werden nicht angefragt.
  - [ ] Option aus: `/shop/` wird nicht angefragt und erscheint nicht in den Tabellen; der Link auf `/shop/` erscheint aber in den Outlinks von `/blog/` ohne Statuscode.
  - [ ] Ressourcen (Bilder/CSS/JS) außerhalb des Ordners werden immer geprüft, wenn ihr Ressourcentyp gecrawlt wird.
- **Testfixture:** `crawl-scope-folder` (wie oben), `/shop/` verlinkt auf `/shop/produkt/`.

### CRAWL-011 HTTP-Abruf (Methode, Kompression, Header)
- **Priorität:** P0
- **Beschreibung:** Alle URLs werden per `GET` abgerufen. Die Engine sendet einen festen Satz Standard-Header, dekomprimiert transparent und liest den Body bis zur maximalen Seitengröße (CRAWL-075).
- **Eingaben/Konfiguration:** User-Agent (CRAWL-114), eigene Header (CRAWL-115), Accept-Language (CRAWL-116).
- **Ausgabe:** Spalten `Statuscode`, `Status`, `Inhaltstyp`, `Größe (Bytes)` `size`, `Übertragen (Bytes)` `transferred`, `Gesamt übertragen (Bytes)` `total_transferred` (Definition in CRAWL-022), `HTTP-Version` `http_version` (CRAWL-024), `URL-kodierte Adresse` (CRAWL-003).
- **Akzeptanzkriterien:**
  - [ ] Standardheader: `User-Agent`, `Accept` (HTML bevorzugt, `*/*` als Rückfall), `Accept-Encoding: gzip, deflate, br`, `Connection: keep-alive`; keine Cookies außer gemäß CRAWL-088.
  - [ ] Antworten mit `Content-Encoding` gzip, deflate (zlib und raw) und br werden dekomprimiert; `Größe` ist die dekomprimierte, `Übertragen` die übertragene Byte-Zahl.
  - [ ] `Transfer-Encoding: chunked` wird unterstützt.
  - [ ] Defekte Kompression (falscher Header, kaputte Daten) führt nicht zum Absturz: Status „Verbindungsfehler“ mit Detailtext, Statuscode bleibt der empfangene.
  - [ ] Keep-Alive-Verbindungen werden pro Host wiederverwendet (Test: 20 Seiten auf einem Host erzeugen bei 1 Thread höchstens 2 TCP-Verbindungen).
  - [ ] HEAD-Requests werden nie verwendet (einige Server antworten darauf anders).
- **Testfixture:** `crawl-http-basic`: `/gzip` (gzip), `/br` (Brotli), `/deflate-raw`, `/chunked`, `/broken-gzip` (Header gzip, Body unkomprimiert), `/echo-headers` (gibt empfangene Header als JSON zurück).

### CRAWL-012 Statuscode-Erfassung und Klassen
- **Priorität:** P0
- **Beschreibung:** Für jede URL werden HTTP-Statuscode und Statustext gespeichert und einer Klasse zugeordnet.
- **Eingaben/Konfiguration:** keine.
- **Ausgabe:** Spalten `Statuscode` `status_code`, `Status` `status` (Reason-Phrase bzw. Standardtext); Klassen für die Filter des Tabs „Antwortcodes“: Erfolgreich (2xx), Weiterleitung (3xx), Weiterleitung (Meta Refresh), Weiterleitung (HTTP Refresh), Weiterleitung (JavaScript), Clientfehler (4xx), Serverfehler (5xx), Keine Antwort, Durch robots.txt blockiert, Blockierte Ressource, **Sonstige** (OS-Erweiterung, nur Codes außerhalb 100–599; der Filter wird im Tab „Antwortcodes“ nur angezeigt, wenn er mindestens einen Treffer hat). Die Filterdefinitionen des Tabs „Antwortcodes“ selbst gehören zum Bereich Technik (`03-tabs-technical.md`); dieser muss den Filter „Sonstige“ übernehmen.
- **Akzeptanzkriterien:**
  - [ ] Jeder Statuscode 100–599 wird unverändert übernommen, auch nicht registrierte wie 218, 299, 418, 499, 520–530.
  - [ ] Fehlt die Reason-Phrase (HTTP/2 oder leer), wird der Standardtext laut IANA-Registry eingesetzt; für unbekannte Codes bleibt `Status` leer.
  - [ ] Reason-Phrasen mit Bytes außerhalb von ASCII liefert der HTTP-Stack nicht; dann gilt ebenfalls der IANA-Standardtext (OS-Festlegung 13.10.2026, Welle-2-Sichtung, K-39). Gespeichert wird die gesendete Phrase nur, wenn sie vom IANA-Text abweicht; `Status` ist in jedem Fall gefüllt (Phrase, sonst IANA, sonst leer).
  - [ ] 1xx-Zwischenantworten (z. B. 103 Early Hints) werden übersprungen; gespeichert wird die finale Antwort.
  - [ ] Codes außerhalb 100–599 (z. B. 600, 999) werden gespeichert und der Klasse „Sonstige“ zugeordnet (OS-Festlegung; die Referenz kennt diese Klasse nicht). Sie erscheinen im Filter „Sonstige“ und in keinem anderen Statuscode-Filter (insbesondere nicht unter „Serverfehler (5xx)“ oder „Keine Antwort“).
  - [ ] Ohne Codes außerhalb 100–599 ist der Filter „Sonstige“ ausgeblendet; die Summe aller Klassenfilter entspricht der Zeilenzahl des Filters „Alle“.
  - [ ] 304 ohne vorherige bedingte Anfrage wird als 3xx-Klasse geführt, erzeugt aber keine Weiterleitung (kein `Location`).
- **Testfixture:** `crawl-status-codes`: Route `/code/{n}` liefert Status n für n ∈ {200, 201, 204, 206, 218, 299, 301, 302, 303, 304, 307, 308, 400, 401, 403, 404, 410, 418, 429, 451, 499, 500, 502, 503, 504, 520, 600, 999}; `/early-hints` (103 dann 200).

### CRAWL-013 Klassifikation „Keine Antwort“
- **Priorität:** P0
- **Beschreibung:** Kommt keine HTTP-Antwort zustande, wird die URL mit Statuscode 0 und einer klar unterscheidbaren Ursache gespeichert.
- **Eingaben/Konfiguration:** Antwort-Timeout (CRAWL-095).
- **Ausgabe:** `Statuscode` = 0; `Status` ∈ {„DNS-Auflösung fehlgeschlagen“, „Verbindung abgelehnt“, „Verbindungs-Timeout“, „Antwort-Timeout“, „Verbindungsfehler“, „TLS-Fehler“, „Ungültige URL“, „Durch robots.txt blockiert“, „Zu viele Weiterleitungen“}.
- **Akzeptanzkriterien:**
  - [ ] Nicht auflösbarer Host → „DNS-Auflösung fehlgeschlagen“.
  - [ ] Port geschlossen (RST) → „Verbindung abgelehnt“.
  - [ ] TCP-Aufbau hängt → „Verbindungs-Timeout“ nach Ablauf des Timeouts.
  - [ ] Verbindung steht, aber keine Antwort innerhalb des Antwort-Timeouts → „Antwort-Timeout“.
  - [ ] Verbindung wird mitten im Body abgebrochen → „Verbindungsfehler“ (bereits empfangener Statuscode wird verworfen, OS-Festlegung).
  - [ ] Ungültiges/abgelaufenes Zertifikat → „TLS-Fehler“ (sofern nicht CRAWL-023 anders konfiguriert).
  - [ ] Alle diese Fälle erscheinen im Filter „Keine Antwort“; „Durch robots.txt blockiert“ erscheint ausschließlich im eigenen Filter, nicht zusätzlich unter „Keine Antwort“ (Referenz-Fix).
- **Testfixture:** `crawl-no-response`: Links auf `nicht-existent.invalid`, `site.test:1` (geschlossen), `/hang-response` (antwortet nie), `/reset-mid-body`, `https://expired.site.test/` (abgelaufenes Zertifikat). **OS-Festlegung 13.10.2026 (K-24):** Die frühere Route `/hang-connect` (Blackhole-Port) entfällt, weil ein hängender TCP-Aufbau plattformübergreifend nicht deterministisch herstellbar ist. Das Kriterium „TCP-Aufbau hängt“ wird über die Klassifikation (Unit-Test) und die Berechnung des Verbindungs-Timeouts (min(10 s, Antwort-Timeout), Test gegen einen nicht annehmenden Mini-Server bzw. simulierte Zeit) geprüft.

### CRAWL-014 HTTP-Weiterleitungen (3xx)
- **Priorität:** P0
- **Beschreibung:** Bei 301, 302, 303, 307, 308 wird das `Location`-Ziel aufgelöst und – sofern im Bereich und nicht ausgeschlossen – als neue URL eingeplant. Die weiterleitende URL wird selbst als Zeile mit Ziel gespeichert.
- **Eingaben/Konfiguration:** Limits › „Max. Weiterleitungen“ (CRAWL-072); Include/Exclude; Crawl-Bereich.
- **Ausgabe:** Spalten `Weiterleitungs-URL` `redirect_url`, `Weiterleitungstyp` `redirect_type` = „HTTP-Weiterleitung“.
- **Akzeptanzkriterien:**
  - [ ] Relatives `Location` wird gegen die anfragende URL aufgelöst.
  - [ ] 3xx ohne `Location` wird als 3xx gespeichert, `Weiterleitungs-URL` leer, kein Folge-Request.
  - [ ] Weiterleitungsziel auf externen Host: Ziel landet im Tab „Extern“ und wird einmal geprüft.
  - [ ] Weiterleitungsziel, das per Exclude ausgeschlossen ist, wird nicht angefragt; `Weiterleitungs-URL` ist trotzdem befüllt.
  - [ ] Weiterleitungsziel wird über die normale Deduplizierung eingeplant (ein bereits gecrawltes Ziel wird nicht erneut angefragt).
  - [ ] Der Body einer 3xx-Antwort wird nicht nach Links geparst (OS-Festlegung, siehe Q).
  - [ ] `Location` mit Leerzeichen oder Nicht-ASCII-Zeichen wird prozentkodiert.
- **Testfixture:** `crawl-redirects`: `/r301`→`/ziel`, `/r302`, `/r303`, `/r307`, `/r308`, `/r-relativ` (Location `../ziel`), `/r-leer` (301 ohne Location), `/r-extern` → `https://other.test/`, `/r-excluded` → `/privat/` (Exclude `.*/privat/.*`), `/r-umlaut` → `/zïel`.

### CRAWL-015 Meta-Refresh- und HTTP-Refresh-Weiterleitungen
- **Priorität:** P0
- **Beschreibung:** Ein `<meta http-equiv="refresh" content="N; url=…">` im HTML sowie ein HTTP-Header `Refresh: N; url=…` werden als Weiterleitungen erkannt.
- **Eingaben/Konfiguration:** Spider › Crawl › „Meta Refresh“ speichern/crawlen (CRAWL-050).
- **Ausgabe:** Weiterleitungstyp „Meta Refresh“ bzw. „HTTP Refresh“; Filter „Weiterleitung (Meta Refresh)“ und „Weiterleitung (HTTP Refresh)“; der Statuscode der Seite bleibt (meist 200).
- **Akzeptanzkriterien:**
  - [ ] Varianten werden erkannt: `0;url=/x`, `0; URL='/x'`, `5;url="/x"`, ohne Leerzeichen, mit Großbuchstaben im `http-equiv`.
  - [ ] Ein Meta Refresh ohne URL (`content="30"`) oder ein Refresh (Meta oder Header) mit der eigenen URL als Ziel ist ein Selbst-Refresh. Er wird wie eine Weiterleitung auf die eigene URL geführt: `Weiterleitungs-URL` = eigene Adresse, Linkzeile Meta Refresh bzw. HTTP Refresh mit Quelle = Ziel, Kette mit Schleife (OUT-081). Die URL wird nicht erneut angefragt. Die Indexierbarkeit richtet sich allein nach TECH-068 (Paritätsbefund M1 vom 14.10.2026, K-57; ersetzt „keine Weiterleitung“).
  - [ ] Ein `Refresh`-Header ohne URL (`Refresh: 10`) ist keine Weiterleitung: keine Weiterleitungs-URL, kein Weiterleitungstyp, keine Linkzeile, kein Eintrag in Redirect Loop (Paritätsbefund M1-P31, `parity-response` `/http-refresh-nourl.html`, K-69). Er bleibt ein Refresh im Sinne von TECH-064.
  - [ ] Nur das erste Meta-Refresh-Tag im Dokument zählt.
  - [ ] Bei gleichzeitiger HTTP-3xx-Antwort hat die HTTP-Weiterleitung Vorrang.
  - [ ] HTTP-Refresh-Header wird mit derselben Syntax geparst.
  - [ ] Die Verzögerung in Sekunden wird in der Spalte `Meta-Refresh-Verzögerung` (OS-Erweiterung) gespeichert.
- **Testfixture:** `crawl-refresh`: `/meta0` (0;url=/ziel), `/meta5`, `/meta-quotes`, `/meta-self` (nur „30“), `/meta-two` (zwei Tags), `/http-refresh` (Header), `/meta-and-301`.

### CRAWL-016 JavaScript-Weiterleitungen
- **Priorität:** P1
- **Beschreibung:** Nur bei JS-Rendering: Navigiert die Seite während des Renderns per Skript (`location.href`, `location.replace`, `window.location = …`) auf eine andere URL, wird dies als Weiterleitung erfasst.
- **Eingaben/Konfiguration:** Rendering = JavaScript.
- **Ausgabe:** Weiterleitungstyp „JavaScript-Weiterleitung“; Filter „Weiterleitung (JavaScript)“.
- **Akzeptanzkriterien:**
  - [ ] Navigation innerhalb des AJAX-Timeouts wird erkannt; Ziel wird als neue URL eingeplant.
  - [ ] Reine `history.pushState`-Änderungen gelten nicht als Weiterleitung.
  - [ ] Navigation nach Ablauf des Timeouts wird ignoriert.
  - [ ] Im Text-Modus wird keine JS-Weiterleitung gemeldet.
- **Testfixture:** `crawl-js-redirect`: `/js-href` (sofort), `/js-replace` (nach 1 s), `/js-late` (nach 10 s, AJAX-Timeout 5 s), `/js-pushstate`.

### CRAWL-017 Weiterleitungsketten und -schleifen
- **Priorität:** P0
- **Beschreibung:** Folgen mehrere Weiterleitungen aufeinander, wird die Kette erfasst. Eine Schleife liegt vor, wenn ein Ziel auf eine frühere URL der Kette zurückführt.
- **Eingaben/Konfiguration:** Limits › „Max. Weiterleitungen“.
- **Ausgabe:** Filter „Weiterleitungskette“ (URL leitet auf URL, die selbst weiterleitet) und „Weiterleitungsschleife“; die vollständige Kette ist über den Bericht „Weiterleitungen › Ketten“ verfügbar (Spalten: `Quelle`, `Anzahl Weiterleitungen`, `Schleife` ja/nein, je Hop `Adresse n`, `Statuscode n`, `Weiterleitungstyp n`, `Finale Adresse`, `Finaler Statuscode`).
- **Akzeptanzkriterien:**
  - [ ] Kette `/a`→`/b`→`/c`→`/d`(200): `/a` und `/b` im Filter „Weiterleitungskette“, `/c` nicht (leitet auf 200 weiter).
  - [ ] Schleife `/x`→`/y`→`/x`: beide im Filter „Weiterleitungsschleife“; kein endloses Anfragen (je URL genau ein Request).
  - [ ] Selbstweiterleitung `/s`→`/s` ist eine Schleife.
  - [ ] Ketten über verschiedene Typen (301 → Meta Refresh → 302) werden zusammenhängend erfasst.
  - [ ] Ketten über Hosts hinweg (intern → extern → intern) werden erfasst; externe Zwischenschritte werden abgerufen, deren Ziel wieder intern ist, wird normal gecrawlt.
- **Testfixture:** `crawl-redirect-chains`: `/a`…`/d`, `/x`↔`/y`, `/s`→`/s`, `/mix1` (301) → `/mix2` (Meta Refresh) → `/mix3` (302) → `/ok`, `/ext-hop` → `other.test/back` → `site.test/ok`.

### CRAWL-018 HSTS-Richtlinie respektieren
- **Priorität:** P1
- **Beschreibung:** Sendet ein HTTPS-Host einen `Strict-Transport-Security`-Header, werden spätere `http://`-Links auf diesen Host intern auf HTTPS umgeschrieben, ohne den HTTP-Request auszuführen – wie ein Browser.
- **Eingaben/Konfiguration:** Erweitert › „HSTS-Richtlinie respektieren“ (Referenz-Default (abgeleitet): an – die Doku beschreibt nur, dass die Option abgeschaltet werden kann, nennt den Standard aber nicht ausdrücklich; siehe Q26).
- **Ausgabe:** Die `http://`-URL erhält Statuscode 307, Status `HSTS Policy`, Weiterleitungstyp `HSTS Policy` (englische Spaltenwerte wie in ONPAGE-064, Annahme A-21).
- **Akzeptanzkriterien:**
  - [ ] Option an: Nach dem ersten HTTPS-Abruf mit HSTS-Header wird `http://site.test/x` nicht angefragt (Request-Log leer für Port 80), aber als 307 → `https://site.test/x` gespeichert.
  - [ ] `includeSubDomains` wird für Subdomains berücksichtigt; `max-age=0` hebt die Richtlinie auf.
  - [ ] HSTS-Header über HTTP (nicht HTTPS) wird ignoriert.
  - [ ] Option aus: Der echte HTTP-Request wird ausgeführt und dessen wirklicher Statuscode (z. B. 301) gespeichert.
  - [ ] HSTS-Zustand gilt nur für den laufenden Crawl (keine Persistenz zwischen Crawls, keine Preload-Liste).
- **Testfixture:** `crawl-hsts`: `https://site.test/` mit `Strict-Transport-Security: max-age=31536000; includeSubDomains`, verlinkt auf `http://site.test/x` und `http://blog.site.test/`; `http://site.test/x` liefert 301.

### CRAWL-019 Inhaltstyp-Erkennung
- **Priorität:** P0
- **Beschreibung:** Der Inhaltstyp jeder URL wird aus dem `Content-Type`-Header bestimmt und einer Kategorie zugeordnet, die Parsing und Filterzuordnung steuert.
- **Eingaben/Konfiguration:** CRAWL-020.
- **Ausgabe:** Spalte `Inhaltstyp` `content_type` (Header-Wert ohne Parameter-Änderung); Kategorien für die Filter der Tabs „Intern“/„Extern“: HTML, JavaScript, CSS, Bilder, PDF, Flash, Medien, Schriftarten, XML, Sonstige, Unbekannt.
- **Akzeptanzkriterien:**
  - [ ] HTML: `text/html`, `application/xhtml+xml`.
  - [ ] JavaScript: `application/javascript`, `text/javascript`, `application/x-javascript`, `application/ecmascript`, `text/ecmascript`, `module`.
  - [ ] CSS: `text/css`. Bilder: `image/*`. PDF: `application/pdf`. Flash: `application/x-shockwave-flash`. Medien: `audio/*`, `video/*`. Schriftarten: `font/*`, `application/font-*`, `application/vnd.ms-fontobject`. XML: `application/xml`, `text/xml`, `application/rss+xml`, `application/atom+xml`.
  - [ ] Header-Vergleich ist case-insensitiv; Parameter (`; charset=…`) werden für die Kategorie ignoriert.
  - [ ] Fehlender oder leerer `Content-Type` → Kategorie „Unbekannt“; ebenso URLs ohne Antwort und durch robots.txt blockierte URLs.
  - [ ] Kein Content-Sniffing am Body, außer bei aktivem CRAWL-020 (OS-Festlegung: auch kein Sniffing bei offensichtlich falschem Header).
  - [ ] Nur Kategorie HTML wird nach Links geparst (plus PDF gemäß CRAWL-057, XML-Sitemaps gemäß CRAWL-060, CSS gemäß CRAWL-040).
- **Testfixture:** `crawl-content-types`: je eine Route pro oben genanntem MIME-Typ, `/kein-ct` (ohne Header, HTML-Body), `/falscher-ct` (`text/plain` mit HTML-Body), `/HTML-upper` (`Text/HTML; Charset=UTF-8`).

### CRAWL-020 „Seiten als HTML annehmen“
- **Priorität:** P1
- **Beschreibung:** Liefert ein Server keinen `Content-Type`, kann die Engine solche Antworten als HTML behandeln und parsen.
- **Eingaben/Konfiguration:** Erweitert › „Seiten als HTML annehmen“ (Standard: aus).
- **Ausgabe:** Kategorie HTML statt „Unbekannt“; `Inhaltstyp` bleibt leer.
- **Akzeptanzkriterien:**
  - [ ] Option aus: `/kein-ct` erscheint unter „Unbekannt“, seine Links werden nicht gecrawlt.
  - [ ] Option an: `/kein-ct` erscheint unter „HTML“, Titel wird extrahiert, Links werden gecrawlt.
  - [ ] Option wirkt nicht auf Antworten mit gesetztem, aber falschem Content-Type (`/falscher-ct` bleibt „Sonstige“).
- **Testfixture:** `crawl-content-types` (`/kein-ct` mit Link auf `/nur-von-kein-ct`).

### CRAWL-021 Zeichensatz-Erkennung
- **Priorität:** P0
- **Beschreibung:** Der Zeichensatz eines HTML-Dokuments wird in fester Reihenfolge bestimmt: BOM, `charset` im `Content-Type`-Header, `<meta charset>` bzw. `<meta http-equiv="Content-Type">` in den ersten 1024 Bytes, sonst UTF-8 mit Rückfall auf Windows-1252 bei ungültigen Sequenzen (OS-Festlegung nach WHATWG-Encoding-Standard).
- **Eingaben/Konfiguration:** keine.
- **Ausgabe:** Spalte `Zeichensatz` `charset` (OS-Erweiterung); korrekt dekodierte Titel, Überschriften, Linktexte.
- **Akzeptanzkriterien:**
  - [ ] BOM hat Vorrang vor Header und Meta.
  - [ ] Header-Charset hat Vorrang vor Meta-Charset.
  - [ ] ISO-8859-1-, Windows-1252-, Shift_JIS-, EUC-KR-, GB18030- und UTF-16-Seiten werden korrekt dekodiert (Titel enthält erwartete Zeichen).
  - [ ] Unbekannter Charset-Name (`charset=foo`) fällt auf die nächste Stufe zurück.
  - [ ] Aliase gemäß WHATWG werden aufgelöst (`latin1` → Windows-1252).
  - [ ] Ungültige Bytefolgen werden durch U+FFFD ersetzt, nie Absturz.
- **Testfixture:** `crawl-charsets`: `/utf8-bom`, `/latin1-header`, `/meta-sjis`, `/header-vs-meta` (Header UTF-8, Meta latin1, Body UTF-8), `/utf16le-bom`, `/unknown-charset`, `/invalid-bytes`; Titel enthält jeweils „Grüße ÄÖÜ ß“ bzw. passende CJK-Zeichen.

### CRAWL-022 Antwortzeit, Größe, Last-Modified
- **Priorität:** P0
- **Beschreibung:** Für jede URL werden Zeitmessung und Größenangaben erfasst.
- **Eingaben/Konfiguration:** Extraktion › URL-Details (CRAWL-062): Antwortzeit und Last-Modified sind abschaltbar; Größen und Zeitstempel werden immer erfasst.
- **Ausgabe:**
  - `Antwortzeit (s)` `response_time`: Zeit vom Absenden des ersten Request-Bytes (nach Verbindungsaufbau aus dem Pool bzw. inkl. DNS/TCP/TLS, wenn eine neue Verbindung nötig ist) bis zum Empfang des letzten Body-Bytes; ohne Warteschlangen-, Drossel- und Renderzeit.
  - `Größe (Bytes)` `size`: Länge des dekomprimierten Bodys (ohne Header).
  - `Übertragen (Bytes)` `transferred`: tatsächlich über die Leitung empfangene Bytes des Bodys für diese eine URL (komprimierter Body ohne Statuszeile, Header und Chunk-Rahmen; OS-Festlegung 14.10.2026, Welle-3-Sichtung, K-02 – ONPAGE-012 führt; Antworten ohne Body → 0).
  - `Gesamt übertragen (Bytes)` `total_transferred` (Referenz-Spalte des Tabs „Intern“): Summe aus `Übertragen` der Seite und `Übertragen` aller Ressourcen, die zum Darstellen der Seite geladen werden. Im JS-Modus = alle vom Browser für diese Seite geladenen Ressourcen (Netzwerk-Mitschnitt, Cache-Treffer zählen mit ihrer Originalgröße); im Textmodus = `Übertragen` der Seite (K-02, ONPAGE-012: „ohne Rendering = Transferred“). [P1] Die Summe aus Seite und allen eingebundenen, gecrawlten Bildern/CSS/JS/Medien/Schriftarten (je Ressource einmal) entsteht erst mit dem JS-Rendering (M2). Grundlage für die CO2-Schätzung (CRAWL-139).
  - `Last-Modified` `last_modified`: Header-Wert als Datum (UTC), `Gecrawlt am` `crawl_timestamp` (UTC, ISO 8601, Zeitpunkt des Request-Beginns).
- **Akzeptanzkriterien:**
  - [ ] Antwort mit 800 ms künstlicher Verzögerung vor dem ersten Byte zeigt `Antwortzeit` ≥ 0,800 s und ≤ 1,000 s (unbelastete Testmaschine, 1 Thread).
  - [ ] Bei aktiver URL-Drosselung (CRAWL-113, 0,5 URLs/s) steigt die gemessene `Antwortzeit` der `/fast`-Route nicht über 0,100 s (Wartezeit wird nicht mitgemessen).
  - [ ] Zeit wird auf Millisekunden genau gespeichert und mit drei Nachkommastellen angezeigt (`0,812`).
  - [ ] `/gzip-50k` (50 000 Bytes HTML, gzip auf ca. 5 000 Bytes): `Größe` = 50 000; `Übertragen` = komprimierte Body-Bytes (gleich dem Body-Byte-Zähler des Fixture-Servers, ohne Header und Chunk-Rahmen; K-02).
  - [ ] Textmodus: `Gesamt übertragen` = `Übertragen` für jede URL (K-02).
  - [ ] [P1] `/with-assets` (HTML 10 000 B unkomprimiert, bindet `a.png` 20 000 B und `b.css` 5 000 B ein, keine Kompression) mit JS-Rendering: `Gesamt übertragen` = Summe der drei `Übertragen`-Werte; bindet die Seite `a.png` zweimal ein, ändert sich der Wert nicht.
  - [ ] [P1] Ist das Crawlen von Bildern abgeschaltet, zählen Bilder nicht zu `Gesamt übertragen` (Wert = Seite + geladene Ressourcen); die Spalte trägt dann den Tooltip „unvollständig – Ressourcen nicht gecrawlt“.
  - [ ] Für Nicht-HTML-URLs (Bild, CSS) gilt `Gesamt übertragen` = `Übertragen`.
  - [ ] Ungültiges `Last-Modified` (`gestern`) → Spalte leer, kein Fehler; gültiges RFC-1123-Datum wird als `2015-10-21 07:28:00` (UTC) gespeichert.
  - [ ] Bei Weiterleitungen gilt die Zeit des jeweiligen einzelnen Requests, nicht der ganzen Kette (`/r301` → `/slow-800`: Zeile `/r301` < 0,100 s).
  - [ ] Antwortzeit-Erfassung aus (CRAWL-062): Spalte `Antwortzeit` leer für alle URLs, kein Wert 0.
- **Testfixture:** `crawl-timing`: `/slow-800` (delay 800 ms), `/fast`, `/gzip-50k`, `/with-assets` (+ `a.png`, `b.css`), `/r301` → `/slow-800`, `/lm-valid` (`Last-Modified: Wed, 21 Oct 2015 07:28:00 GMT`), `/lm-invalid` (`Last-Modified: gestern`).

### CRAWL-023 TLS und Zertifikate
- **Priorität:** P1
- **Beschreibung:** HTTPS-Verbindungen werden standardmäßig gegen den Betriebssystem-Zertifikatsspeicher geprüft. Für Firmennetze mit TLS-Inspektion (MITM-Proxy) können zusätzliche vertrauenswürdige Zertifikate hinterlegt werden.
- **Eingaben/Konfiguration:** Einstellungen › „Vertrauenswürdige Zertifikate“ (Liste von PEM/DER-Dateien; Schaltfläche „Zertifikate ermitteln“, die die Kette einer frei wählbaren Test-URL ausliest und zum Übernehmen anbietet); Erweitert › „Zertifikatsfehler ignorieren“ (OS-Erweiterung, Standard: aus).
- **Ausgabe:** Bei Fehlern Status „TLS-Fehler“ mit Detail (abgelaufen, falscher Hostname, unbekannte CA, selbstsigniert).
- **Akzeptanzkriterien:**
  - [ ] Abgelaufenes, selbstsigniertes und Hostname-falsches Zertifikat erzeugen jeweils „TLS-Fehler“ mit unterscheidbarem Detail.
  - [ ] Nach Import des selbstsignierten CA-Zertifikats wird die Seite mit 200 gecrawlt.
  - [ ] „Zertifikatsfehler ignorieren“ an: alle drei Fälle werden mit dem echten HTTP-Status gecrawlt; im UI ist ein Warnhinweis sichtbar.
  - [ ] TLS 1.2 und 1.3 werden unterstützt; SNI wird gesendet.
- **Testfixture:** `crawl-tls`: `expired.site.test`, `selfsigned.site.test`, `wronghost.site.test` (Zertifikat für `other.test`), CA-Datei `tests/fixtures/crawl-tls/ca.pem`.

### CRAWL-024 HTTP-Versionen (HTTP/1.1, HTTP/2)
- **Priorität:** P1
- **Beschreibung:** Die Referenz führt im Tab „Intern“ bereits eine Spalte `HTTP-Version` mit der Protokollversion der Antwort; diese Spalte und die automatische Protokollwahl per ALPN sind damit **Paritätsumfang** (Kern, P1). Eine **wählbare** HTTP-Version dokumentiert die Referenz dagegen nicht – der Auswahlschalter ist eine OS-Erweiterung und Teilumfang `[P2]`. OpenSpider unterstützt HTTP/1.1 und HTTP/2 (per ALPN).
- **Eingaben/Konfiguration:** [P2] Erweitert › „HTTP-Version“ (OS-Erweiterung): Automatisch (Standard, ALPN) / Nur HTTP/1.1 / HTTP/2 bevorzugen. Ohne den Schalter gilt immer „Automatisch“.
- **Ausgabe:** Spalte `HTTP-Version` `http_version` (Referenz-Spalte; Werte `HTTP/1.0`, `HTTP/1.1`, `HTTP/2`; leer bei Statuscode 0).
- **Akzeptanzkriterien:**
  - [ ] Server mit h2-ALPN wird im Modus „Automatisch“ mit HTTP/2 angesprochen; Spalte zeigt `HTTP/2`.
  - [ ] [P2] „Nur HTTP/1.1“ erzwingt HTTP/1.1 auch gegen h2-fähige Server.
  - [ ] Statuscodes und Header-Auswertung sind zwischen HTTP/1.1 und HTTP/2 identisch (gleiche Fixture, gleiche Ergebnisse).
  - [ ] Unverschlüsseltes HTTP/2 (h2c) wird nicht verwendet.
- **Testfixture:** `crawl-http2`: `https://h2.site.test/` (h2 + http/1.1), `https://h1only.site.test/`.

### CRAWL-025 IPv6
- **Priorität:** P2
- **Beschreibung:** Hosts mit AAAA-Einträgen und IPv6-Literal-URLs werden unterstützt. Bei Dual-Stack-Hosts wird „Happy Eyeballs“ verwendet.
- **Eingaben/Konfiguration:** Erweitert › „IP-Version“: Automatisch (Standard) / Nur IPv4 / Nur IPv6.
- **Ausgabe:** Spalte `IP-Adresse` `ip_address` (OS-Erweiterung, tatsächlich verbundene Adresse).
- **Akzeptanzkriterien:**
  - [ ] `http://[::1]:PORT/` wird gecrawlt; Host-Darstellung in eckigen Klammern bleibt erhalten.
  - [ ] Host nur mit AAAA-Eintrag wird im Modus „Automatisch“ erreicht.
  - [ ] „Nur IPv4“ bei einem reinen IPv6-Host führt zu „DNS-Auflösung fehlgeschlagen“.
- **Testfixture:** `crawl-ipv6`: Fixture-Server zusätzlich auf `::1`; Host-Überschreibung `v6only.site.test` → `::1`.

---
## B. Crawl-Modi

### CRAWL-026 Spider-Modus
- **Priorität:** P0
- **Beschreibung:** Standardmodus. Ausgehend von einer Start-URL werden Links rekursiv im gewählten Bereich verfolgt, bis die Warteschlange leer ist oder ein Limit greift.
- **Eingaben/Konfiguration:** Menü „Modus“ › Spider (Standard); Start-URL; gesamte Konfiguration.
- **Ausgabe:** alle Tabs; Statusleiste mit Fortschritt (CRAWL-130).
- **Akzeptanzkriterien:**
  - [ ] Nach Moduswechsel bleibt die Konfiguration erhalten; die Ergebnistabellen werden nach Rückfrage geleert; der bisherige Crawl bleibt als Datei in der Crawl-Verwaltung erhalten (CRAWL-125).
  - [ ] Der Crawl endet automatisch, wenn keine URL mehr in der Warteschlange ist und alle Threads idle sind; Statusleiste zeigt „Abgeschlossen“.
  - [ ] Eine Fixture mit 100 zusammenhängenden Seiten ergibt exakt 100 Zeilen im Filter „Intern › HTML“.
- **Testfixture:** `crawl-site-100`: generierte Website mit 100 Seiten, Baumstruktur Tiefe 4, plus 10 Bilder, 3 CSS, 3 JS.

### CRAWL-027 Listen-Modus: Eingabequellen
- **Priorität:** P0
- **Beschreibung:** Statt einer Start-URL wird eine Liste von URLs geprüft. Die Liste kann eingefügt, aus Dateien geladen oder aus einer XML-Sitemap gelesen werden.
- **Eingaben/Konfiguration:** Modus › Liste; Schaltfläche „Hochladen“ mit den Quellen: **Aus Datei**, **Manuell eingeben** (mehrzeiliges Textfeld zum Tippen/Bearbeiten vor der Übernahme), **Einfügen** (übernimmt den Zwischenablage-Inhalt direkt ohne Zwischendialog), **XML-Sitemap herunterladen** (eine URL), **Mehrere XML-Sitemaps herunterladen** (mehrere URLs ohne Index-Datei), **Google-Tabelle** (Teilumfang [P2]; Konto + Tabellen-URL, Integration im API-Bereich).
- **Ausgabe:** Zusammenfassungsdialog mit Zählern: `Gelesen` (alle als URL erkannten Zeichenketten), `Ungültig` (erkannte, aber nicht parsbare URLs), `Ignorierte Zeilen` (ohne URL), `Duplikate entfernt`, `Durch Exclude entfernt`, `Durch Include entfernt`, `Zu crawlen` (= Gelesen − Ungültig − Duplikate − Exclude − Include). Schaltflächen „OK“ (Crawl starten) und „Abbrechen“.
- **Akzeptanzkriterien:**
  - [ ] Dateiformate `.txt`, `.csv`, `.tsv`, `.xls`, `.xlsx`, `.xml` (Sitemap oder Sitemap-Index), `.xml.gz` werden gelesen; andere Endungen werden als Text versucht.
  - [ ] Aus beliebigem Text werden alle Zeichenketten extrahiert, die mit `http://` oder `https://` beginnen (Schema case-insensitiv, `HTTPS://` wird erkannt) und bis zum nächsten Whitespace, `"`, `<`, `>` oder Zeilenende reichen; mehrere URLs in einer Zeile ergeben mehrere Einträge.
  - [ ] Eingaben ohne Schema (`www.site.test/a`) werden nicht erkannt und als `Ignorierte Zeilen` gezählt (Abweichung zur Start-URL in CRAWL-001, OS-Festlegung, siehe Q27).
  - [ ] In CSV/Excel werden alle Zellen aller Spalten und aller Tabellenblätter durchsucht; Kopfzeilen ohne URL werden ignoriert.
  - [ ] Sitemap-Index wird rekursiv aufgelöst; gzip-komprimierte Sitemaps werden gelesen; die Sitemap-Dateien selbst erscheinen nicht als zu crawlende Listen-URLs.
  - [ ] „Einfügen“ und „Manuell eingeben“ liefern bei gleichem Text dieselbe Zählung.
  - [ ] Fixture `dupes.txt` (10 URLs, 3 Duplikate) mit Exclude `.*/privat/.*` (1 Treffer): Dialog zeigt `Gelesen` 10, `Duplikate entfernt` 3, `Durch Exclude entfernt` 1, `Zu crawlen` 6.
  - [ ] Die Duplikat-Erkennung nutzt die normalisierte Form (CRAWL-003): `HTTPS://SITE.test/a` und `https://site.test/a` sind Duplikate.
  - [ ] Eine Liste mit 100 000 URLs wird in unter 10 s eingelesen (Referenzmaschine: 8 Kerne, SSD).
  - [ ] [P2] Quelle „Google-Tabelle“: Nach Kontoauswahl und Eingabe der Tabellen-URL werden alle Zellen aller Blätter wie bei `.xlsx` durchsucht und dieselben Zähler ausgegeben (Kontoanbindung im API-Bereich).
  - [ ] Nach einem Listen-Crawl aus einer XML-Sitemap sind die sitemapbezogenen Filter (z. B. „In Sitemap“, „Nicht in Sitemap“, „Verwaiste URLs“) erst nach Abschluss der Crawl-Analyse (CRAWL-141) befüllt; vorher zeigen sie den Hinweis „Crawl-Analyse erforderlich“ statt 0.
- **Testfixture:** `crawl-list-input`: Dateien `urls.txt` (gemischt mit Kommentarzeilen, zwei URLs in einer Zeile, `HTTPS://`, `www.site.test/ohne-schema`), `urls.csv` (URLs in Spalte 3), `urls.xlsx` (zwei Blätter), `sitemap-index.xml` → zwei Kind-Sitemaps (eine davon `.gz`), `dupes.txt` (10 URLs, 3 doppelt, 1 unter `/privat/`).

### CRAWL-028 Listen-Modus: Verhalten
- **Priorität:** P0
- **Beschreibung:** Im Listenmodus werden genau die gelieferten URLs geprüft. Andere Standardwerte gelten als im Spider-Modus.
- **Eingaben/Konfiguration:** Limits › Crawl-Tiefe (im Listenmodus Standard 0); robots.txt-Modus (im Listenmodus Standard „Ignorieren“).
- **Ausgabe:** Tabs wie im Spider-Modus; `Crawl-Tiefe` = 0 für alle Listen-URLs.
- **Akzeptanzkriterien:**
  - [ ] Standard: nur die Listen-URLs werden angefragt; Links aus den Seiten werden extrahiert und in den Outlinks gespeichert, aber nicht angefragt.
  - [ ] Ressourcen der Seiten (Bilder/CSS/JS) werden ebenfalls nicht angefragt (Tiefe-Limit 0 gilt; OS-Festlegung, siehe Q).
  - [ ] Wird die Tiefe auf 1 gesetzt, werden zusätzlich alle direkt verlinkten URLs geprüft.
  - [ ] robots.txt wird standardmäßig ignoriert; wird im Listenmodus „Respektieren“ gewählt, werden blockierte Listen-URLs als „Durch robots.txt blockiert“ gemeldet.
  - [ ] Listen-URLs auf verschiedenen Hosts werden alle als intern behandelt (jeder Host der Liste ist im Bereich).
  - [ ] Doppelte URLs werden einmal gecrawlt.
  - [ ] Weiterleitungen werden nicht verfolgt, außer CRAWL-030 ist aktiv oder Tiefe ≥ 1.
- **Testfixture:** `crawl-list-behavior`: Liste aus `site.test/a`, `site.test/robots-blocked`, `other.test/b`, `site.test/r301`; `/a` verlinkt `/a-kind` und bindet `bild.png` ein.

### CRAWL-029 Listen-Modus: Export in Upload-Reihenfolge
- **Priorität:** P1
- **Beschreibung:** Ein eigener Export im Listenmodus gibt die Ergebnisse exakt in der Reihenfolge und Anzahl der hochgeladenen Liste aus – inklusive Duplikaten und automatisch korrigierter Eingaben.
- **Eingaben/Konfiguration:** Schaltfläche „Exportieren“ neben „Hochladen“ im Listenmodus.
- **Ausgabe:** CSV/XLSX mit Spalte `Originaleingabe` und allen Spalten des Tabs „Intern“; eine Zeile pro Eingabezeile.
- **Akzeptanzkriterien:**
  - [ ] Eingabe mit 10 Zeilen (3 Duplikate) → Export mit 10 Datenzeilen in Originalreihenfolge.
  - [ ] Eingabe, die normalisiert wurde (`HTTPS://SITE.test/a`), zeigt in `Originaleingabe` den Rohwert und in `Adresse` die normalisierte URL.
  - [ ] Durch Exclude entfernte Eingaben erscheinen mit leerem Statuscode und Status „Ausgeschlossen“ (OS-Festlegung).
- **Testfixture:** `crawl-list-input/dupes.txt`.

### CRAWL-030 Weiterleitungen/Canonicals immer bis zum Ziel folgen
- **Priorität:** P1
- **Beschreibung:** Für Migrationsprüfungen: Weiterleitungen bzw. Canonical-Ketten werden unabhängig vom Tiefenlimit bis zum Endziel verfolgt; jeder Zwischenschritt wird erfasst.
- **Eingaben/Konfiguration:** Erweitert › „Weiterleitungen immer folgen“ (Standard: aus), „Canonicals immer folgen“ (Standard: aus).
- **Ausgabe:** Bericht „Weiterleitungen › Ketten“ bzw. „Canonicals › Ketten“; Spalten `Finale Adresse`, `Finaler Statuscode`, `Anzahl Weiterleitungen`.
- **Akzeptanzkriterien:**
  - [ ] Listenmodus Tiefe 0, Option an: `/a`→`/b`→`/c`(200) – alle drei werden angefragt; ohne Option nur `/a`.
  - [ ] Das Limit „Max. Weiterleitungen“ (CRAWL-072) gilt weiterhin.
  - [ ] Canonical-Option: `/p1` (canonical `/p2`), `/p2` (canonical `/p3`), `/p3` (selbstreferenzierend) – alle drei werden angefragt.
  - [ ] Externe Ziele werden ebenfalls bis zum Ende verfolgt.
  - [ ] Im Spider-Modus wirkt die Option ebenso (Ziele jenseits des Tiefenlimits werden trotzdem verfolgt).
- **Testfixture:** `crawl-migration`: Liste mit `/a`, `/p1`; Ketten wie beschrieben; `/ext` → `other.test/x` → `other.test/y`.

### CRAWL-031 SERP-Modus
- **Priorität:** P1
- **Beschreibung:** Ohne zu crawlen werden hochgeladene Titel und Meta-Beschreibungen auf Zeichenlänge und Pixelbreite geprüft – etwa für Entwürfe vor dem Livegang. Die Längen-/Pixellogik selbst ist im Bereich Seitentitel/Meta-Beschreibung spezifiziert; hier geht es um den Modus.
- **Eingaben/Konfiguration:** Modus › SERP; Upload von `.txt`, `.csv`, `.xls`, `.xlsx` mit Kopfzeilen `URL`, `Title`, `Description` (zusätzlich deutsche Aliase `Titel`, `Beschreibung`; case-insensitiv).
- **Ausgabe:** Tabs „Seitentitel“ und „Meta-Beschreibung“ mit Längen-, Pixel- und Duplikat-Filtern; Bericht „SERP-Zusammenfassung“ im wieder hochladbaren Format (Spalten `URL`, `Title`, `Description` plus Längen- und Pixelspalten).
- **Akzeptanzkriterien:**
  - [ ] Es wird keine einzige HTTP-Anfrage gesendet (Request-Log bleibt leer).
  - [ ] Zeilen ohne URL werden mit generischem Platzhalter (`Zeile 7`) geführt (OS-Festlegung).
  - [ ] Ein Export der SERP-Zusammenfassung kann unverändert erneut hochgeladen werden und ergibt identische Werte (Round-Trip).
  - [ ] Fehlende Pflichtkopfzeile führt zu einer verständlichen Fehlermeldung, welche Spalte fehlt.
  - [ ] Unicode-Inhalte (Umlaute, Emoji, CJK) werden korrekt gemessen.
- **Testfixture:** `crawl-serp`: `serp.csv` mit 5 Zeilen (zu kurzer, zu langer, passender Titel; doppelte Beschreibung; Emoji-Titel), `serp-missing-header.csv`.

### CRAWL-032 Vergleichsmodus: Auswahl und Kategorien
- **Priorität:** P1
- **Verweis:** siehe OUT-142 (führend). Auswahl, Tausch und gespeicherte Vergleiche regeln OUT-140, OUT-141 und OUT-150.

### CRAWL-033 Vergleichsmodus: Änderungserkennung
- **Priorität:** P1
- **Verweis:** siehe TECH-300 (führend). Crawl-seitig gilt nur, dass das Element „Inhalt“ in beiden Crawls gespeichertes HTML bzw. gespeicherte Inhalts-Signaturen voraussetzt (CRAWL-063), während der Vergleichsablauf selbst in OUT-140 ff. liegt.

### CRAWL-034 Vergleichsmodus: URL-Zuordnung
- **Priorität:** P1
- **Verweis:** siehe OUT-146 (führend). Für die Zuordnungsregeln gelten der gemeinsame Regex-Dialekt und die Suchsemantik aus den Konventionen dieses Dokuments.

### CRAWL-035 Vergleichsmodus: Seitenstruktur-Ansicht
- **Priorität:** P2
- **Verweis:** siehe OUT-148 (führend).

### CRAWL-036 Vergleich automatisch (geplante/CLI-Crawls)
- **Priorität:** P1
- **Verweis:** siehe OUT-152 (führend). Eine Abhängigkeit von einem Speichermodus gibt es nicht (CRAWL-124).

### CRAWL-037 API-Modus (Daten ohne Crawl)
- **Priorität:** P1
- **Verweis:** siehe INTEG-012 (führend). Crawl-seitig gilt nur, dass die Engine im APIs-Modus keine Anfrage an die hochgeladenen URLs sendet und der Upload dieselben Quellen und Zähler wie der Listenmodus nutzt (CRAWL-027).

---

## C. Spider-Konfiguration: Ressourcen- und Seitenlinks

### CRAWL-038 Grundprinzip „Speichern“ vs. „Crawlen“
- **Priorität:** P0
- **Beschreibung:** Für jeden Linktyp gibt es zwei unabhängige Schalter: **Speichern** (die gefundenen URLs bzw. Beziehungen werden in Tabellen und Inlinks/Outlinks geführt) und **Crawlen** (die URLs werden angefragt und – falls HTML und intern – weiter verfolgt). „Crawlen“ ohne „Speichern“ bedeutet: Die URL wird abgerufen und für die Entdeckung genutzt, erscheint aber nicht in den Tabellen.
- **Eingaben/Konfiguration:** Konfiguration › Spider › Crawl, Abschnitte „Ressourcenlinks“ und „Seitenlinks“.
- **Ausgabe:** abhängig vom Linktyp.
- **Akzeptanzkriterien:**
  - [ ] Speichern an, Crawlen aus: URL erscheint in den Tabellen ohne Statuscode (leer), wird nicht angefragt. Ausnahme (K2-85, SQ-12): Ziele, die nur über rel next/prev (CRAWL-047) oder hreflang (TECH-071, K-62) bekannt sind, erscheinen wie nofollow-Ziele (CRAWL-056) nicht als URL-Zeile in den Tabellen und zählen nicht im Crawl Overview; die Beziehung bleibt in den Spalten und Detailzeilen der Quellseite (Beleg Referenz `parity-m2-technical` `pagination-unlinked.html`).
  - [ ] Speichern aus, Crawlen an: URL wird angefragt, erscheint nicht in Tabellen; über sie gefundene Seiten erscheinen normal.
  - [ ] Beide aus: URL wird weder angefragt noch angezeigt; der Link ist in den Outlinks der Quellseite nicht vorhanden.
  - [ ] Änderungen während eines pausierten Crawls wirken auf alle noch nicht abgerufenen URLs.
- **Zuordnung der Linktypen zu den Schaltern (OS-Festlegung 13.10.2026, Welle-2-Sichtung, K-40):** Hyperlink (`<a>`, `<area>`) und PDF-Link → „Interne Hyperlinks“ bzw. „Externe Links“; Bild, CSS, JavaScript, Medien, iframe, Canonical, rel next/prev, hreflang, Meta Refresh, AMP, Mobile Alternate → jeweils eigener Schalter; Typ „Sonstige“ (Schriftarten aus `@font-face`, `<object>`/`<embed>`, `preload` mit unbekanntem `as`) → Schalter CSS; HTTP Refresh → Schalter Meta Refresh; HTTP-Weiterleitung und JavaScript-Weiterleitung → immer speichern und crawlen (Weiterleitungen folgen nach CRAWL-014); HSTS Policy und XML Sitemap → nur speichern (Sitemap-Dateien ruft ausschließlich der Sitemap-Ingest ab, TECH-210). Ist für einen Typ „Speichern“ aus, entstehen weder Link-Zeile noch Detailzeile (Canonicals, hreflang, Paginierung) noch Spaltenwerte. Eine robots.txt eines internen Hosts erscheint als eigene URL in den Tabellen (CRAWL-098); robots.txt-Dateien externer Hosts und Sitemap-Dateien sind eigene URL-Zeilen mit Statuscode, erscheinen aber nicht in den Tabellen (Sitemap-Dateien stehen im Sitemaps-Bereich, TECH-210). Der Paritätslauf (M1-P29) prüft diese Festlegung gegen die Referenz.
- **Testfixture:** `crawl-store-crawl-matrix`: Seite mit je einem Link jedes Typs (Bild, CSS, JS, Medien, intern, extern, Canonical, next/prev, hreflang, AMP, Meta Refresh, iframe, mobile alternate); Testmatrix über alle 4 Schalterkombinationen je Typ.

### CRAWL-039 Bilder
- **Priorität:** P0
- **Beschreibung:** Bilder, die über `<img src>`, `<picture><source srcset>` (siehe CRAWL-055), `<input type="image">` und Bild-Links `<a href="x.jpg">` eingebunden sind. `<link rel="icon">` wird nicht als Bild erfasst (OS-Festlegung 13.10.2026, K-25: maßgeblich ist die verbindliche Linkquellen-Liste in CRAWL-052; ONPAGE-170 schließt Icons als Bild-Instanz ebenfalls aus).
- **Eingaben/Konfiguration:** Ressourcenlinks › Bilder: Speichern (Standard: an), Crawlen (Standard: an).
- **Ausgabe:** Tab „Intern/Extern › Bilder“; Bilddaten im Bereich „Bilder“.
- **Akzeptanzkriterien:**
  - [ ] Ein per `<a href>` verlinktes Bild wird als Hyperlink gezählt, nicht als eingebettetes Bild (Spalte `Linktyp` in Inlinks: „Hyperlink“ vs. „Bild“).
  - [ ] CSS-Hintergrundbilder werden nur entdeckt, wenn CSS gecrawlt wird (CRAWL-040) oder JS-Rendering aktiv ist; aus `style`-Attributen ohne Rendering nur mit `spider.css_style_attributes` (Standard aus, K2-85, SQ-02).
  - [ ] Lazy-Load-Attribute (`data-src`) werden im Textmodus nicht als Bild erkannt (OS-Festlegung, siehe Q).
  - [ ] Bilder von externen Hosts werden nur geprüft, wenn „Externe Links › Crawlen“ an ist (CRAWL-045).
- **Testfixture:** `crawl-resources`: `/` mit `<img src>`, `<a href="foto.jpg">`, `<input type=image>`, `<img data-src>`, `style="background:url(bg.png)"` (Standard: `bg.png` wird nicht entdeckt, K2-85), externes Bild `cdn.other.test/x.png`.

### CRAWL-040 CSS
- **Priorität:** P0
- **Beschreibung:** Stylesheets aus `<link rel="stylesheet">`. Gecrawlte CSS-Dateien werden nach `url(…)` und `@import` durchsucht, die als Links (Bilder, Schriften, weitere CSS) behandelt werden.
- **Eingaben/Konfiguration:** Ressourcenlinks › CSS: Speichern/Crawlen (Standard: an/an); „`style`-Attribute nach `url()` durchsuchen“ `spider.css_style_attributes` (bool, Standard aus; K2-85, SQ-02).
- **Ausgabe:** Filter „CSS“.
- **Akzeptanzkriterien:**
  - [ ] `@import url("b.css")` und `@import "c.css"` werden gefunden und relativ zur CSS-Datei aufgelöst.
  - [ ] `url(bild.png)`, `url('bild.png')`, `url("bild.png")` werden gefunden; `url(data:…)` nicht.
  - [ ] `<style>`-Blöcke im HTML werden ebenfalls nach `url()` durchsucht. `style`-Attribute werden ohne Rendering nur bei `spider.css_style_attributes = true` durchsucht (Standard aus wie die Referenz, Beleg `parity-m2-onpage` `images.html`: `background.png` fehlt in allen Referenzexporten; K2-85, SQ-02; vorher immer). Im Rendering-Modus gilt ONPAGE-178; `images.parse_inline_css_backgrounds` bleibt davon unabhängig.
  - [ ] Schriftarten aus `@font-face` landen unter Kategorie „Schriftarten“.
- **Testfixture:** `crawl-resources/style.css` mit `@import`, Hintergrundbild, `@font-face`, Data-URI.

### CRAWL-041 JavaScript-Dateien
- **Priorität:** P0
- **Beschreibung:** Skripte aus `<script src>` sowie `<link rel="modulepreload">`. Im Textmodus werden JS-Dateien nicht ausgeführt und nicht nach URLs durchsucht.
- **Eingaben/Konfiguration:** Ressourcenlinks › JavaScript: Speichern/Crawlen (Standard: an/an).
- **Ausgabe:** Filter „JavaScript“.
- **Akzeptanzkriterien:**
  - [ ] `<script src>`, `<script type="module" src>`, `<link rel="modulepreload" href>` werden gefunden.
  - [ ] Bei JS-Rendering werden zur Laufzeit nachgeladene Skripte ebenfalls erfasst (Netzwerk-Mitschnitt).
  - [ ] Ist JS-Crawlen aus und Rendering aktiv, zeigt die Oberfläche eine Warnung, weil das Rendering die Dateien trotzdem benötigt (der Renderer lädt sie, sie erscheinen aber nicht in den Tabellen).
- **Testfixture:** `crawl-resources`: `app.js`, `module.mjs`, `lazy.js` (per `import()` nachgeladen).

### CRAWL-042 Medien (Audio/Video)
- **Priorität:** P1
- **Beschreibung:** URLs aus `<video src>`, `<audio src>`, `<source src>` in Video/Audio, `<track src>`, `<video poster>` (als Bild).
- **Eingaben/Konfiguration:** Ressourcenlinks › Medien: Speichern/Crawlen (Standard: an/an; OS-Default, siehe Q).
- **Ausgabe:** Filter „Medien“.
- **Akzeptanzkriterien:**
  - [ ] Alle genannten Attribute werden gefunden; `poster` wird als Bild kategorisiert.
  - [ ] Medien-URLs werden mit `Range`-loser GET-Anfrage geprüft, der Body aber nach den ersten 64 KB abgebrochen (OS-Festlegung, spart Bandbreite); `Größe` stammt dann aus `Content-Length`.
- **Testfixture:** `crawl-resources`: `/media.html` mit Video (zwei `<source>`), Audio, Track, Poster; `video.mp4` 5 MB.

### CRAWL-043 SWF
- **Priorität:** P2
- **Beschreibung:** Flash-Dateien aus `<object data>`, `<embed src>`, `<param name="movie">`.
- **Eingaben/Konfiguration:** Ressourcenlinks › SWF: Speichern/Crawlen (Standard: an/an).
- **Ausgabe:** Filter „Flash“.
- **Akzeptanzkriterien:**
  - [ ] Alle drei Einbindungsarten werden gefunden.
- **Testfixture:** `crawl-resources/flash.html`.

### CRAWL-044 Interne Hyperlinks
- **Priorität:** P0
- **Beschreibung:** Links aus `<a href>` und `<area href>` auf interne URLs.
- **Eingaben/Konfiguration:** Seitenlinks › Interne Hyperlinks: Speichern/Crawlen (Standard: an/an).
- **Ausgabe:** Tab „Intern“; Inlinks/Outlinks.
- **Akzeptanzkriterien:**
  - [ ] Crawlen aus: nur die Start-URL (und ggf. Ressourcen) wird angefragt.
  - [ ] `<area>` in `<map>` wird wie `<a>` behandelt.
  - [ ] `<a>` ohne `href` oder mit `href="#"` erzeugt keine neue URL.
  - [ ] Mehrfachlinks auf dieselbe Ziel-URL von einer Seite werden in Outlinks einzeln gezählt (Spalte `Anzahl Outlinks`) und in `Eindeutige Outlinks` einfach.
- **Testfixture:** `crawl-links-basic`: `/` mit 3 Links auf `/a` (verschiedene Ankertexte), `<area>`, `<a>` ohne `href`.

### CRAWL-045 Externe Links
- **Priorität:** P0
- **Beschreibung:** Links auf URLs außerhalb des Bereichs. Ist „Crawlen“ an, wird jede externe URL einmal abgerufen (Status). Die Einstellung gilt auch für externe Bilder, CSS, JS, Hreflang- und Canonical-Ziele.
- **Eingaben/Konfiguration:** Seitenlinks › Externe Links: Speichern/Crawlen (Standard: an/an).
- **Ausgabe:** Tab „Extern“.
- **Akzeptanzkriterien:**
  - [ ] Crawlen aus: keine einzige Anfrage an externe Hosts (Request-Log der externen Hosts leer); externe URLs erscheinen ohne Statuscode.
  - [ ] Externe Seiten werden nie geparst, ihre Links nie verfolgt (CRAWL-006).
  - [ ] Externe URLs respektieren deren eigene robots.txt nur, wenn „Externe blockierte URLs anzeigen“ aktiv ist bzw. robots.txt respektiert wird (CRAWL-101).
- **Testfixture:** `crawl-scope-basic` (externer Host mit Link-Kette).

### CRAWL-046 Canonicals
- **Priorität:** P0
- **Beschreibung:** Canonical-Ziele aus `<link rel="canonical">` und HTTP-Header `Link: <…>; rel="canonical"` werden erfasst; wird „Crawlen“ aktiviert, werden die Ziele auch abgerufen und zur Entdeckung genutzt. Die Auswertung (Filter des Canonical-Tabs) ist in einem anderen Bereich spezifiziert.
- **Eingaben/Konfiguration:** Seitenlinks › Canonicals: Speichern/Crawlen (Standard: an/an).
- **Ausgabe:** Spalten `Canonical-Link-Element 1`, `Canonical-Link-Element 2`, `HTTP-Canonical 1`, …
- **Akzeptanzkriterien:**
  - [ ] Crawlen aus: Canonical-Ziel, das nur über das Canonical-Element erreichbar ist, wird nicht angefragt, aber in der Spalte geführt.
  - [ ] `rel="Canonical"` (Großbuchstaben) und `rel="canonical nofollow"` (mehrere Tokens) werden erkannt.
  - [ ] Canonical im `<body>` wird erfasst und als „außerhalb von head“ markiert (für den Canonical-Bereich).
  - [ ] Mehrere Canonical-Elemente werden alle erfasst.
  - [ ] Speichern aus: Canonical-Spalten und Canonicals-Tab bleiben leer, und es wird kein Indexierbarkeitsstatus „Kanonisiert“ gesetzt (übernommen aus TECH-024, das hierher verweist).
- **Testfixture:** `crawl-canonicals`: `/c1` (canonical auf `/nur-canonical`), `/c2` (Header-Canonical), `/c3` (zwei Elemente), `/c4` (im body).

### CRAWL-047 Paginierung (rel next/prev)
- **Priorität:** P1
- **Beschreibung:** `<link rel="next">`/`<link rel="prev">` sowie entsprechende HTTP-Link-Header.
- **Eingaben/Konfiguration:** Seitenlinks › Paginierung: Speichern (OS-Default: an; die Referenz-Doku sagt nur, dass rel=next/prev standardmäßig weder gecrawlt noch zur Entdeckung genutzt werden, über das Speichern schweigt sie – mögliche Lesart „beides aus“, siehe Q28), Crawlen (Referenz-Default: aus). Begründung des OS-Defaults: Ohne Speichern bleiben die Paginierungsfilter (anderer Bereich) leer.
- **Ausgabe:** Spalten `rel="next" 1`, `rel="prev" 1`, `HTTP rel="next" 1`, `HTTP rel="prev" 1`.
- **Akzeptanzkriterien:**
  - [ ] Standard: `/seite/3`, nur per `rel=next` von `/seite/2` erreichbar, wird nicht angefragt.
  - [ ] Crawlen an: `/seite/3` wird angefragt.
  - [ ] `<a rel="next">` ist ein normaler Hyperlink, kein Paginierungs-Element.
- **Testfixture:** `crawl-pagination`: `/seite/1`…`/seite/5`, verbunden nur per `<link rel=next/prev>`, plus `/seite/1` mit `<a rel="next" href="/seite/2">` als Kontrollfall.

### CRAWL-048 Hreflang
- **Priorität:** P1
- **Beschreibung:** Hreflang-Annotationen aus `<link rel="alternate" hreflang>`, HTTP-Link-Header und XML-Sitemaps (`xhtml:link`) werden extrahiert. Die Ziele werden nur abgerufen, wenn „Hreflang crawlen“ an ist.
- **Eingaben/Konfiguration:** Seitenlinks › Hreflang: Speichern (Standard: an), Crawlen (Standard: aus).
- **Ausgabe:** Spalten `Hreflang-Sprache n`, `Hreflang-URL n`; Hreflang-Tab (anderer Bereich).
- **Akzeptanzkriterien:**
  - [ ] Speichern an, Crawlen aus: Alternativ-URL nur über Hreflang erreichbar → nicht angefragt, aber in den Spalten gelistet.
  - [ ] Crawlen an: Alternativ-URL wird angefragt, auch auf anderer Subdomain/ccTLD (als extern, sofern nicht im Bereich).
  - [ ] Hreflang aus Sitemaps wird nur gelesen, wenn Sitemaps gecrawlt werden (CRAWL-059).
- **Testfixture:** `crawl-hreflang`: `/de/` mit Alternates auf `/en/`, `/fr/` (nur per Hreflang erreichbar), `x-default`, HTTP-Header-Variante auf `/header-hreflang`.

### CRAWL-049 AMP
- **Priorität:** P2
- **Beschreibung:** AMP-Varianten aus `<link rel="amphtml">`.
- **Eingaben/Konfiguration:** Seitenlinks › AMP: Speichern (Standard: aus), Crawlen (Standard: aus).
- **Ausgabe:** Spalte `amphtml-Link-Element`; AMP-Tab (anderer Bereich).
- **Akzeptanzkriterien:**
  - [ ] Standard: AMP-URL wird weder angefragt noch gespeichert.
  - [ ] Beide an: AMP-URL wird angefragt und als AMP-Seite markiert.
- **Testfixture:** `crawl-amp`: `/artikel` mit `amphtml` → `/artikel/amp`.

### CRAWL-050 Meta Refresh und iframes
- **Priorität:** P1
- **Beschreibung:** Ziele aus Meta-Refresh (CRAWL-015) und Quellen aus `<iframe src>`/`<frame src>`.
- **Eingaben/Konfiguration:** Seitenlinks › Meta Refresh: Speichern/Crawlen (Standard: an/an); iframes: Speichern/Crawlen (Standard: an/an).
- **Ausgabe:** Inlinks mit `Linktyp` „Meta Refresh“ bzw. „iframe“.
- **Akzeptanzkriterien:**
  - [ ] iframe-Ziel `/eingebettet` wird angefragt; Inlink-Typ „iframe“.
  - [ ] `<iframe srcdoc>` erzeugt keine URL.
  - [ ] Crawlen aus: iframe-Ziel nicht angefragt.
- **Testfixture:** `crawl-frames`: `/mit-iframe`, `/frameset` (`<frame>`), `/srcdoc`.

### CRAWL-051 Mobile-Alternate-Links
- **Priorität:** P1
- **Beschreibung:** Separate Mobilversionen aus `<link rel="alternate" media="only screen and (max-width: 640px)">`.
- **Eingaben/Konfiguration:** Seitenlinks › Mobile Alternate: Speichern/Crawlen (Standard: Speichern an, Crawlen aus; OS-Default, die Referenz-Doku nennt keinen Standard – Festlegung analog Paginierung Q28, damit Spalte und P1-Filter aus TECH-237 ohne Konfigurationsänderung befüllt sind).
- **Ausgabe:** Spalte `Mobile Alternate Link` (Spaltenname führend TECH-231/TECH-237). Filter „Mobile Alternate Link“, Bedingung und Einstufung: TECH-237 (führend für die Filterlogik); dieser Eintrag ist führend für den Crawl-Schalter.
- **Akzeptanzkriterien:**
  - [ ] Welche `rel="alternate"`-Angaben zählen (Bildschirmbreiten-`media` bzw. `handheld`, ohne `hreflang`/`type`, auch per HTTP-`Link`-Header), legt TECH-237 fest; `hreflang`-Alternates werden nicht verwechselt.
  - [ ] Standard: Spalte befüllt, Mobil-URL nicht angefragt; mit Speichern aus bleiben Spalte und Filter leer.
- **Testfixture:** `crawl-mobile-alt`: `www.site.test/` mit Alternate auf `m.site.test/`.

### CRAWL-052 Link-Quellen im HTML (welche Elemente Links erzeugen)
- **Priorität:** P0
- **Beschreibung:** Verbindliche Liste, aus welchen HTML-Elementen und Attributen URLs entnommen werden, und welcher `Linktyp` vergeben wird. Alle Elemente werden auch in Groß-/Mischschreibung erkannt; Parser ist HTML5-konform (fehlerhaftes Markup wie ein Browser).
- **Eingaben/Konfiguration:** Schalter aus CRAWL-039–051.
- **Ausgabe:** Inlinks/Outlinks mit Spalten `Typ` (Hyperlink, Bild, CSS, JavaScript, Medien, Canonical, Hreflang, Next/Prev, AMP, Meta Refresh, iframe, Mobile Alternate, Sonstige), `Quelle`, `Ziel`, `Alt-Text`, `Ankertext`, `Folgen` (true/false), `Rel`, `Ziel-Attribut` (`target`), `Pfadtyp` (absolut, relativ zum Stamm, relativ zum Pfad, protokollrelativ), `Link-Pfad` (XPath), `Link-Position` (Kopf/Navigation/Inhalt/Seitenleiste/Fuß – Logik im Bereich Links), `Link-Herkunft` (CRAWL-079).
- **Akzeptanzkriterien:**
  - [ ] Hyperlinks: `a[href]`, `area[href]`.
  - [ ] Bilder: `img[src]`, `img[srcset]`*, `picture source[srcset]`*, `input[type=image][src]`, `video[poster]` (*nur mit CRAWL-055).
  - [ ] CSS: `link[rel~=stylesheet][href]`; JS: `script[src]`, `link[rel=modulepreload]`.
  - [ ] Medien: `video[src]`, `audio[src]`, `source[src]`, `track[src]`; Flash: `object[data]`, `embed[src]`.
  - [ ] Frames: `iframe[src]`, `frame[src]`.
  - [ ] `link[rel=preload|prefetch][href]` → Typ nach `as`-Attribut, sonst „Sonstige“ (OS-Festlegung).
  - [ ] Links in HTML-Kommentaren, `<template>`, `<noscript>` (im Textmodus: `<noscript>` wird geparst, OS-Festlegung siehe Q) und `<script>`-Inhalten werden nicht extrahiert.
  - [ ] Der Ankertext ist der normalisierte Textinhalt des `<a>`; bei Bildlinks ohne Text wird der `alt` des Bildes in `Alt-Text` geführt.
  - [ ] `Folgen` = false, wenn `rel` eines der Tokens `nofollow`, `sponsored`, `ugc` enthält oder die Seite meta-/header-seitig nofollow ist.
- **Testfixture:** `crawl-link-sources`: eine Seite mit je einem Element jeder Zeile oben, Großschreibung (`<A HREF>`), kaputtem Markup (nicht geschlossene Tags), Link im Kommentar, in `<template>`, in `<noscript>`, `rel="sponsored"`, `rel="ugc"`, `rel="nofollow noopener"`.

### CRAWL-053 Nicht crawlbare Links speichern
- **Priorität:** P1
- **Beschreibung:** Elemente, die wie Links wirken, aber keinen von Suchmaschinen verfolgbaren Link darstellen, werden optional gesammelt und gemeldet. Sie werden nie angefragt.
- **Eingaben/Konfiguration:** Spider › Crawl › „Nicht crawlbare Links“ › Speichern (Standard: aus).
- **Ausgabe:** Outlinks-Spalte `Link-Crawlbarkeit` (`Crawlbar` / `Nicht crawlbar`); Filter im Links-Tab „Seiten mit nicht crawlbaren internen Outlinks“; Sammelexport „Links › Seiten mit nicht crawlbaren internen Outlinks“.
- **Akzeptanzkriterien:**
  - [ ] Als nicht crawlbar gelten: `span[href]`, `div[href]`, jedes andere Nicht-`a`/`area`-Element mit `href`; `a` ohne `href`, aber mit `onclick`, das Navigation auslöst (`location`/`window.open` im Handler-Text); `a[href^="javascript:"]`; `a` mit `href` und `onclick`, das `return false` enthält oder navigiert (OS-Heuristik).
  - [ ] Ziele werden, soweit aus dem Attribut ableitbar, aufgelöst und angezeigt; sonst bleibt `Ziel` leer und das Roh-Attribut steht in `Link-Pfad`.
  - [ ] Option aus: keine solchen Einträge, Filter leer.
  - [ ] Kein Request an die Ziele, auch wenn sie sonst intern wären.
- **Testfixture:** `crawl-uncrawlable`: `/` mit `<span href="/s">`, `<div href="/d">`, `<a onclick="location.href='/o'">`, `<a href="javascript:go('/j')">`, Kontrolllink `<a href="/ok">`.

### CRAWL-054 Ungültige Links crawlen
- **Priorität:** P2
- **Beschreibung:** Syntaktisch ungültige Link-Ziele (z. B. Tippfehler im Schema wie `hppts://`, Leerzeichen im Host) werden standardmäßig verworfen. Optional werden sie geparst, gemeldet und – soweit möglich – angefragt.
- **Eingaben/Konfiguration:** Spider › Crawl › „Ungültige Links crawlen“ (Standard: aus).
- **Ausgabe:** Zeilen mit Status „Ungültige URL“ unter „Antwortcodes › Keine Antwort“.
- **Akzeptanzkriterien:**
  - [ ] Option aus: `hppts://site.test/x` erscheint nirgends.
  - [ ] Option an: Eintrag mit Statuscode 0, Status „Ungültige URL“, Inlink von der Quellseite.
  - [ ] `http://site test/` (Leerzeichen im Host) und `http://:80/` werden ebenso behandelt.
  - [ ] Ein relatives `hppts://…` wird nicht als relativer Pfad interpretiert.
- **Testfixture:** `crawl-invalid-links`: `/` mit `hppts://site.test/x`, `http://site test/`, `http://:80/`, `http//site.test/fehlt-doppelpunkt` (wird als relativer Pfad aufgelöst – Kontrollfall).

### CRAWL-055 Bilder aus srcset extrahieren
- **Priorität:** P1
- **Beschreibung:** Neben `src` werden alle Kandidaten aus `srcset` (an `<img>` und `<picture><source>`) als Bilder erfasst.
- **Eingaben/Konfiguration:** Erweitert › „Bilder aus img srcset extrahieren“ (Standard: aus; OS-Default, siehe Q).
- **Ausgabe:** zusätzliche Bild-URLs mit Inlink-Typ „Bild“.
- **Akzeptanzkriterien:**
  - [ ] `srcset="a.jpg 1x, b.jpg 2x"` → `a.jpg`, `b.jpg`.
  - [ ] `srcset="a.jpg 480w, b.jpg 800w"` → beide; URLs mit Kommas in Query (`img.jpg?x=1,2 2x`) werden korrekt getrennt (Parser nach HTML-Spezifikation).
  - [ ] Option aus: nur `src`.
- **Testfixture:** `crawl-srcset`: `/` mit beiden Formaten, `<picture>` mit zwei `<source>`, Komma-in-URL-Fall.

### CRAWL-056 Nofollow-Links folgen (intern/extern)
- **Priorität:** P0
- **Beschreibung:** Links mit `rel` nofollow/sponsored/ugc sowie alle Links einer Seite mit Meta-Robots- oder X-Robots-Tag-`nofollow` werden standardmäßig gespeichert, aber nicht verfolgt. Getrennte Optionen für intern und extern heben das auf.
- **Eingaben/Konfiguration:** Spider › Crawl › „Internem nofollow folgen“ (Standard: aus), „Externem nofollow folgen“ (Standard: aus).
- **Ausgabe:** Outlinks-Spalte `Folgen` = false; URLs, die ausschließlich über nofollow-Links erreichbar sind, fehlen in der Crawl-Tabelle.
- **Akzeptanzkriterien:**
  - [ ] `/nur-nofollow` (einziger Link mit `rel="nofollow"`) wird standardmäßig nicht angefragt.
  - [ ] Wird dieselbe URL zusätzlich irgendwo per Follow-Link verlinkt, wird sie angefragt.
  - [ ] Seite mit `<meta name="robots" content="nofollow">`: keiner ihrer Links wird verfolgt; ebenso mit Header `X-Robots-Tag: nofollow`.
  - [ ] User-Agent-spezifische Direktiven (`<meta name="googlebot" content="nofollow">`, `X-Robots-Tag: googlebot: nofollow`) gelten, wenn der eingestellte robots-User-Agent passt (CRAWL-114); `name="robots"` gilt immer.
  - [ ] „Internem nofollow folgen“ an: interne nofollow-Ziele werden angefragt, externe nicht (und umgekehrt).
  - [ ] `rel="sponsored"` und `rel="ugc"` verhalten sich wie `nofollow`.
  - [ ] Auch wenn eine Folgen-Option nofollow-Links verfolgen lässt, behalten diese Links in den Outlinks `Folgen` = false (Anzeige unverändert; übernommen aus TECH-067, das hierher verweist).
  - [ ] Nofollow (am Link wie als Seiten-Direktive) wirkt nur auf Hyperlinks (inkl. `<area>`) und PDF-Links; Bilder, CSS, JavaScript, Canonicals, hreflang, Paginierung und Refresh-Ziele sind nicht betroffen. Die Folgen-Optionen heben Seiten-nofollow ebenso auf wie `rel`-nofollow (OS-Festlegung 13.10.2026, Welle-2-Sichtung, K-40).
- **Testfixture:** `crawl-nofollow`: `/` mit `rel=nofollow`, `rel=sponsored`, `rel=ugc` auf interne und externe Ziele; `/meta-nofollow`, `/header-nofollow`, `/googlebot-nofollow`.

### CRAWL-057 Links in PDF-Dokumenten
- **Priorität:** P1
- **Beschreibung:** Gecrawlte PDFs werden geparst: Link-Annotationen (URI-Aktionen) werden als Outlinks erfasst, der Dokumenttitel wird als Seitentitel verwendet.
- **Eingaben/Konfiguration:** greift, wenn PDFs gecrawlt werden (sie sind HTML-Links bzw. Ressourcen); Extraktion › PDF (CRAWL-064).
- **Ausgabe:** Outlinks einer PDF mit `Ankertext` (Text im Link-Rechteck, falls extrahierbar) und `PDF-Seite` (Seitennummer).
- **Akzeptanzkriterien:**
  - [ ] Interne Links aus der PDF werden gecrawlt; externe geprüft.
  - [ ] Nur absolute URLs aus URI-Aktionen werden verwendet; relative oder dateilokale Verweise werden ignoriert.
  - [ ] URLs mit Leerzeichen/Zeilenumbrüchen innerhalb der Annotation werden bereinigt.
  - [ ] Verschlüsselte oder defekte PDFs führen zu keinem Absturz; Hinweis in Spalte `Status`-Detail.
  - [ ] Titel aus PDF-Metadaten `Title`; fehlt er, bleibt der Titel leer.
- **Testfixture:** `crawl-pdf`: `/doc.pdf` (3 Seiten, 2 interne + 1 externer Link, Titel „Testdokument“), `/broken.pdf`, `/encrypted.pdf`.

---
## D. XML-Sitemaps

### CRAWL-058 Sitemap-Erkennung über robots.txt
- **Priorität:** P1
- **Beschreibung:** `Sitemap:`-Zeilen der robots.txt jeder gecrawlten Subdomain werden ausgelesen und die dort genannten Sitemaps automatisch abgerufen.
- **Eingaben/Konfiguration:** Spider › Crawl › XML-Sitemaps: „Verlinkte XML-Sitemaps crawlen“ (Standard: aus); darunter „XML-Sitemaps automatisch über robots.txt finden“ (Standard: an, nur wirksam, wenn die übergeordnete Option an ist).
- **Ausgabe:** Sitemap-URLs im Tab „Intern › XML“ (bzw. Sitemaps-Tab, anderer Bereich); jede in Sitemaps gefundene URL erhält die Zuordnung `In Sitemap` = ja und die Liste der Sitemaps, in denen sie steht.
- **Akzeptanzkriterien:**
  - [ ] `Sitemap:` wird case-insensitiv erkannt, unabhängig von seiner Position in der Datei und von User-Agent-Gruppen.
  - [ ] Relative Sitemap-Angaben werden gegen die robots.txt-URL aufgelöst (OS-Festlegung; laut Standard sollen sie absolut sein).
  - [ ] Sitemaps auf einem anderen Host werden ebenfalls abgerufen, ihre Einträge aber nur übernommen, wenn sie im Crawl-Bereich liegen.
  - [ ] Option aus: robots.txt-Sitemaps werden nicht abgerufen (Request-Log).
  - [ ] Wird robots.txt ignoriert (CRAWL-099 „Ignorieren“), findet keine Autodiscovery statt.
- **Testfixture:** `crawl-sitemaps`: `robots.txt` mit `Sitemap: /sitemap_index.xml` und `sitemap: https://site.test/news.xml`; Index → `pages.xml`, `pages2.xml.gz`; `pages.xml` enthält eine verwaiste URL `/nur-in-sitemap` und eine externe URL.

### CRAWL-059 Verlinkte und vorgegebene Sitemaps crawlen
- **Priorität:** P1
- **Beschreibung:** Zusätzlich zur Autodiscovery können Sitemap-URLs manuell vorgegeben werden. Die darin enthaltenen URLs werden in die Warteschlange aufgenommen, sodass auch nicht verlinkte (verwaiste) Seiten gecrawlt werden. Die Auswertung (Filter „Nicht in Sitemap“, „Verwaist“ usw.) erfolgt in der Crawl-Analyse (Nachlauf, CRAWL-141 / UI-080); bis sie gelaufen ist, zeigen diese Filter den Hinweis „Crawl-Analyse erforderlich“.
- **Eingaben/Konfiguration:** Spider › Crawl › XML-Sitemaps: „Diese Sitemaps crawlen“ (Textfeld, eine URL pro Zeile).
- **Ausgabe:** wie CRAWL-058.
- **Akzeptanzkriterien:**
  - [ ] `/nur-in-sitemap` wird gecrawlt, hat `Crawl-Tiefe` leer und keine Inlinks aus HTML.
  - [ ] Sitemap-URLs werden nach allen über Links erreichbaren URLs eingereiht (CRAWL-005), damit Tiefenwerte nicht verfälscht werden.
  - [ ] Sitemap-Einträge unterliegen Include/Exclude, robots.txt, URL-Umschreibung und Limits wie normale URLs.
  - [ ] Doppelte Angabe derselben Sitemap (manuell + robots.txt) führt zu genau einem Abruf.
  - [ ] Eine spät entdeckte Sitemap (z. B. erst aus einer Kind-Sitemap) blockiert den Crawl nicht (Referenz-Fix).
- **Testfixture:** `crawl-sitemaps` (manuelle Angabe `/extra-sitemap.xml`, nicht in robots.txt).
- **Nachtrag 09.11.2026 (1.x):** Manuell eingetragene Sitemaps dürfen relativ sein und werden gegen die Start-URL aufgelöst; verworfene Einträge werden gemeldet statt stillschweigend übergangen. Führend dafür ist CRAWL-148.

### CRAWL-060 Sitemap-Parser
- **Priorität:** P1
- **Beschreibung:** Robuster Parser für XML-Sitemaps und Sitemap-Indizes nach sitemaps.org-Protokoll inklusive gängiger Erweiterungen.
- **Eingaben/Konfiguration:** keine.
- **Ausgabe:** je Eintrag: `loc`, `lastmod`, `changefreq`, `priority`; Erweiterungen: `image:loc`, `xhtml:link rel=alternate hreflang` (für Hreflang-Bereich), `video:*`, `news:*` (nur gespeichert, P2-Auswertung). M1 liefert `loc`, `lastmod` und hreflang; `changefreq`, `priority`, `image:loc`, `video:*`, `news:*` werden in M1 überlesen (K-27, M2).
- **Akzeptanzkriterien:**
  - [ ] `<urlset>` und `<sitemapindex>` werden erkannt; verschachtelte Indizes (Index in Index) werden bis Tiefe 3 verfolgt (OS-Festlegung 13.10.2026, K-27: angeglichen an TECH-210), darüber Warnung.
  - [ ] gzip-Dateien werden anhand Magic-Bytes erkannt, unabhängig von Endung und Content-Type.
  - [ ] Whitespace um `loc` wird entfernt; XML-Entities (`&amp;`) werden dekodiert.
  - [ ] Ungültiges XML: alle bis zum Fehler gelesenen Einträge werden verwendet; Fehler wird an der Sitemap vermerkt. [M2: Vermerk des Fehlers; M1 verwendet die gelesenen Einträge, K-27]
  - [ ] Sitemaps über 50 000 URLs bzw. 50 MB (unkomprimiert) werden vollständig gelesen, aber für den Sitemaps-Bereich als Verstoß markiert.
  - [ ] Plain-Text-Sitemaps (eine URL pro Zeile) und RSS/Atom-Feeds werden als Sitemap akzeptiert (OS-Festlegung, siehe Q).
  - [ ] Speicherverbrauch beim Parsen einer 50-MB-Sitemap bleibt unter 100 MB (Streaming-Parser).
- **Testfixture:** `crawl-sitemaps`: `index-nested.xml` (3 Ebenen), `big.xml` (50 001 Einträge, generiert), `broken.xml` (Abbruch nach 10 Einträgen), `entities.xml`, `sitemap.txt`, `feed.rss`, `image-sitemap.xml`, `hreflang-sitemap.xml`.

---

## E. Extraktion (crawl-seitige Schalter)

Dieser Abschnitt legt nur fest, **dass** und **wann** die Engine Daten erhebt und speichert. Die fachliche Auswertung (Filter, Grenzwerte) steht in den Spezifikationen der jeweiligen Tabs.

### CRAWL-061 Schalter für Seitendetails
- **Priorität:** P1
- **Beschreibung:** Einzelne Extraktionen können abgeschaltet werden, um Speicher und Zeit zu sparen. Abgeschaltete Elemente verschwinden aus der Oberfläche; davon abhängige Filter werden ausgeblendet.
- **Eingaben/Konfiguration:** Spider › Extraktion › Seitendetails: Seitentitel, Meta-Beschreibung, Meta-Keywords, H1, H2, Indexierbarkeit, Wortanzahl, Lesbarkeit, Text-zu-Code-Verhältnis, Hash-Wert, Seitengröße, Formulare, Barrierefreiheit (erfordert JS-Rendering). Standard: alle an außer Barrierefreiheit (OS-Default, siehe Q).
- **Ausgabe:** entsprechende Spalten/Filter vorhanden oder nicht.
- **Akzeptanzkriterien:**
  - [ ] „Hash-Wert“ aus: Spalte `Hash` fehlt; Filter „Exakte Duplikate“ ist ausgeblendet.
  - [ ] „Seitentitel“ aus: Tab „Seitentitel“ zeigt einen Hinweis „Extraktion deaktiviert“ statt leerer Filter.
  - [ ] „Barrierefreiheit“ an ohne JS-Rendering: Konfigurationsdialog warnt und bietet an, Rendering zu aktivieren.
  - [ ] Abschalten während eines pausierten Crawls wirkt nur auf noch nicht gecrawlte URLs; bereits erhobene Daten bleiben.
- **Testfixture:** `crawl-site-100` mit Profilen „alles an“ / „Hash aus“ / „Titel aus“.

### CRAWL-062 URL-Details: Antwortzeit, Last-Modified, HTTP-Header, Cookies
- **Priorität:** P1
- **Beschreibung:** Optional werden alle Response-Header und alle gesetzten Cookies je URL gespeichert. Dieser Eintrag ist führend für die **Erfassung** von Cookies; Detail-Tab „Cookies“ (Inhalt und Layout): UI-043 (P1); Exporte: OUT-049 („Alle Cookies“) und OUT-111 („Cookie-Übersicht“).
- **Eingaben/Konfiguration:** Spider › Extraktion › URL-Details: Antwortzeit (OS-Default: an), Last-Modified (OS-Default: an), HTTP-Header (OS-Default: aus), Cookies (OS-Default: aus). Die Referenz-Doku beschreibt die Optionen, nennt aber keine Standardwerte (siehe Q29).
- **Ausgabe:** Detailbereich „HTTP-Header“ (Request- und Response-Header als Liste); Rohdaten je Cookie (alle Attribute aus `Set-Cookie` bzw. `document.cookie` sowie die Herkunft `HTTP` oder `JavaScript`) für den Detail-Tab UI-043 und die Exporte OUT-049/OUT-111 – Spaltennamen und Wertelisten legt ausschließlich UI-043 fest; bei HTTP-Header-Speicherung zusätzlich je Header-Name eine Spalte im Tab „Intern“ (z. B. `Header: Cache-Control`).
- **Akzeptanzkriterien:**
  - [ ] Mehrfach-Header (z. B. zwei `Set-Cookie`, zwei `Link`) werden einzeln gespeichert, Reihenfolge erhalten.
  - [ ] Cookies, die per JavaScript gesetzt werden, erscheinen nur bei JS-Rendering (Herkunft `JavaScript`, Spalte `Type` nach UI-043).
  - [ ] Ist Cookie-Speicherung an, werden Analytics-Skripte beim Rendern nicht mehr automatisch blockiert (sonst fehlen deren Cookies). Standard (aus): bekannte Analytics-/Tag-Manager-Endpunkte werden beim Rendern blockiert, damit Crawls die Statistik der Website nicht verfälschen (OS-Liste: google-analytics.com, googletagmanager.com, analytics.google.com; erweiterbar).
  - [ ] Header-Spalten erscheinen dynamisch für jeden beobachteten Header-Namen (case-insensitiv zusammengeführt).
- **Testfixture:** `crawl-headers-cookies`: `/set-cookies` (drei `Set-Cookie`, eines mit allen Attributen), `/js-cookie` (setzt `document.cookie`), `/many-headers`, `/ga.html` (lädt Fake-Analytics-Skript von `www.google-analytics.test`, über Host-Überschreibung auf Fixture gemappt).

### CRAWL-063 HTML und gerendertes HTML speichern
- **Priorität:** P1
- **Beschreibung:** Rohes HTML und (bei JS-Rendering) das serialisierte DOM nach dem Rendern werden pro URL gespeichert, um sie anzuzeigen, zu vergleichen und massenhaft zu exportieren.
- **Eingaben/Konfiguration:** Spider › Extraktion: „HTML speichern“ (Standard: aus), „Gerendertes HTML speichern“ (Standard: aus; nur mit JS-Rendering wählbar).
- **Ausgabe:** Detailbereich „Quelltext“ mit Ansichten Roh/Gerendert/Diff; Sammelexport aller HTML-Dateien.
- **Akzeptanzkriterien:**
  - [ ] Gespeichertes HTML ist byte-identisch zum dekomprimierten Response-Body (vor Zeichensatz-Konvertierung, Zeichensatz wird mitgespeichert).
  - [ ] Speicherung erfolgt komprimiert (zstd) in der Crawl-Datei; ein Crawl mit 1 000 Seiten à 100 KB wächst um < 40 MB.
  - [ ] Ohne Speicherung ist der Quelltext-Bereich leer mit Hinweis, wie man ihn aktiviert.
  - [ ] Nur HTML-Inhalte werden gespeichert (keine Bilder/CSS/JS).
- **Testfixture:** `crawl-site-100`.

### CRAWL-064 PDF speichern und Eigenschaften extrahieren
- **Priorität:** P2
- **Beschreibung:** PDFs können gespeichert und ihre Metadaten extrahiert werden.
- **Eingaben/Konfiguration:** Spider › Extraktion › PDF: „PDF speichern“ (aus), „PDF-Eigenschaften extrahieren“ (aus; Titel und Schlüsselwörter werden immer gelesen), „Linktext aus PDF extrahieren“ (aus; speicher-/zeitintensiv).
- **Ausgabe:** Spalten `PDF-Titel`, `PDF-Thema`, `PDF-Autor`, `PDF-Erstellt`, `PDF-Geändert`, `PDF-Seitenzahl`, `PDF-Wortanzahl`, `PDF-Schlüsselwörter`.
- **Akzeptanzkriterien:**
  - [ ] Eigenschaften aus: nur `PDF-Titel` und `PDF-Schlüsselwörter` befüllt.
  - [ ] Eigenschaften an: alle Spalten befüllt (Fixture-Werte exakt).
  - [ ] Linktext aus: Ankertexte von PDF-Outlinks sind leer.
- **Testfixture:** `crawl-pdf/doc.pdf` mit allen Metadaten.

### CRAWL-065 Direktiven- und Strukturdaten-Schalter
- **Priorität:** P1
- **Beschreibung:** Erhebung von Meta-Robots, X-Robots-Tag und strukturierten Daten ist schaltbar. Auswertung siehe jeweilige Bereiche.
- **Eingaben/Konfiguration:** Spider › Extraktion › Direktiven: Meta Robots (OS-Default: an), X-Robots-Tag (OS-Default: an). Strukturierte Daten: JSON-LD (OS-Default: aus), Microdata (aus), RDFa (aus), Schema.org-Validierung (aus), Google-Rich-Result-Validierung (aus), Groß-/Kleinschreibung beachten (aus). Sämtliche Standardwerte dieses Eintrags sind OS-Defaults (in der Referenz-Doku nicht genannt, siehe Q29).
- **Ausgabe:** abhängige Spalten/Tabs.
- **Akzeptanzkriterien:**
  - [ ] X-Robots-Tag aus: ein `X-Robots-Tag: noindex` beeinflusst die Indexierbarkeit nicht und `nofollow` im Header verhindert das Folgen nicht.
  - [ ] Meta Robots aus: analog für das Meta-Tag.
  - [ ] Validierungsoptionen sind nur wählbar, wenn mindestens ein Format aktiviert ist.
- **Testfixture:** `crawl-nofollow/header-nofollow`, `crawl-nofollow/meta-nofollow`.

---

## F. Limits

Gemeinsame Regeln: Ein Limit von 0 oder leer bedeutet „unbegrenzt“, sofern nicht anders angegeben. Durch Limits nicht gecrawlte URLs erscheinen nicht in den Tabellen, bleiben aber als Outlinks der Quellseite sichtbar (ohne Statuscode). Die Statusleiste zeigt am Ende, wie viele URLs je Limit übersprungen wurden (Bericht „Crawl-Übersicht“, Abschnitt „Durch Limits übersprungen“; OS-Erweiterung).

### CRAWL-066 Maximale Gesamtzahl URLs
- **Priorität:** P0
- **Beschreibung:** Obergrenze für die Anzahl gecrawlter URLs (angefragte URLs, inklusive Ressourcen und externer URLs).
- **Eingaben/Konfiguration:** Limits › „Gesamtzahl begrenzen“ (Standard: 5 000 000; Referenz-Default).
- **Ausgabe:** Crawl endet mit Status „Limit erreicht“.
- **Akzeptanzkriterien:**
  - [ ] Limit 10 bei Site mit 100 Seiten: genau 10 Requests (Request-Log), danach Ende; keine weiteren Requests durch noch laufende Threads.
  - [ ] Weiterleitungsziele und Ressourcen zählen mit.
  - [ ] Die robots.txt-Abrufe zählen nicht mit.
  - [ ] Wird das Limit nach Pause erhöht, setzt „Fortsetzen“ den Crawl fort.
- **Testfixture:** `crawl-site-100`.

### CRAWL-067 Maximale Crawl-Tiefe
- **Priorität:** P0
- **Beschreibung:** URLs mit größerer Crawl-Tiefe als der Grenzwert werden nicht angefragt.
- **Eingaben/Konfiguration:** Limits › „Crawl-Tiefe begrenzen“ (Standard: unbegrenzt im Spider-Modus, 0 im Listenmodus).
- **Ausgabe:** —
- **Akzeptanzkriterien:**
  - [ ] Tiefe 2 bei Kette `/`→`/1`→`/2`→`/3`: `/`, `/1`, `/2` werden angefragt, `/3` nicht; `/3` erscheint als Outlink von `/2`.
  - [ ] Tiefe 0: nur die Start-URL.
  - [ ] Ressourcen der Seiten auf maximaler Tiefe werden trotzdem geprüft (OS-Festlegung, damit Bild-/CSS-Status der letzten Ebene vorhanden ist; siehe Q).
  - [ ] Bei „Weiterleitungen immer folgen“ werden Weiterleitungsziele unabhängig von der Tiefe verfolgt (CRAWL-030).
- **Testfixture:** `crawl-depth`.

### CRAWL-068 URLs pro Crawl-Tiefe
- **Priorität:** P2
- **Beschreibung:** Begrenzt die Anzahl angefragter URLs je Tiefenstufe – sinnvoll für Stichproben großer Sites.
- **Eingaben/Konfiguration:** Limits › „URLs pro Crawl-Tiefe begrenzen“ (Standard: aus).
- **Akzeptanzkriterien:**
  - [ ] Wert 5 bei Startseite mit 30 Kindlinks: auf Tiefe 1 werden genau 5 URLs angefragt (die ersten 5 in Dokumentreihenfolge).
  - [ ] Die Grenze gilt je Tiefe unabhängig (Tiefe 2 erhält wieder bis zu 5).
- **Testfixture:** `crawl-depth` (Seite mit 30 Kindern).

### CRAWL-069 Maximale Ordnertiefe
- **Priorität:** P1
- **Beschreibung:** Begrenzt nach Anzahl Verzeichnisebenen im URL-Pfad. Ordner sind Pfadsegmente, die mit `/` abgeschlossen sind; die Wurzel `/` hat Ordnertiefe 0; ein Dateiname zählt nicht als Ordner.
- **Eingaben/Konfiguration:** Limits › „Max. Ordnertiefe begrenzen“ (Standard: aus).
- **Ausgabe:** Spalte `Ordnertiefe` `folder_depth` (immer berechnet, unabhängig vom Limit).
- **Akzeptanzkriterien:**
  - [ ] `/` → 0; `/a/` → 1; `/a/b/` → 2; `/a/datei.html` → 1; `/a/b/c/index.html` → 3; `/a?x=/y/` → 1 (Query zählt nicht).
  - [ ] Limit 1: `/a/b/` und tiefer werden nicht angefragt; `/a/datei.html` wird angefragt.
- **Testfixture:** `crawl-folders`: `/`, `/a/`, `/a/x.html`, `/a/b/`, `/a/b/c/index.html`.

### CRAWL-070 Maximale Anzahl Query-Parameter
- **Priorität:** P1
- **Beschreibung:** URLs mit mehr als n Query-Parametern werden nicht gecrawlt (Schutz vor Facetten-Explosion).
- **Eingaben/Konfiguration:** Limits › „Anzahl Query-Strings begrenzen“ (Standard: aus).
- **Akzeptanzkriterien:**
  - [ ] Wert 2: `?a=1&b=2` wird gecrawlt, `?a=1&b=2&c=3` nicht.
  - [ ] Gezählt werden durch `&` getrennte nichtleere Paare; `?a=1&&b=2` zählt 2; `?a` zählt 1; `;` gilt nicht als Trenner (OS-Festlegung).
  - [ ] Wert 0: keine URL mit Query wird gecrawlt (Abweichung von der allgemeinen 0-Regel; 0 ist hier ein gültiger Wert, „aus“ ist ein eigener Zustand).
  - [ ] Zählung erfolgt nach URL-Umschreibung (CRAWL-103).
- **Testfixture:** `crawl-facets`: `/kategorie` mit Links auf Kombinationen von 0–4 Filterparametern.

### CRAWL-071 Maximale URLs pro Subdomain
- **Priorität:** P2
- **Beschreibung:** Begrenzt die gecrawlten URLs je Subdomain getrennt, z. B. um im Listenmodus aus vielen Domains je eine Stichprobe zu ziehen.
- **Eingaben/Konfiguration:** Limits › „Gesamtzahl je Subdomain begrenzen“ (Standard: aus).
- **Akzeptanzkriterien:**
  - [ ] Wert 3 mit „Alle Subdomains“: von `www`, `blog`, `shop` werden jeweils höchstens 3 URLs angefragt.
  - [ ] Im Listenmodus mit Tiefe 1 und Liste aus 5 Domains: je Domain höchstens n URLs.
- **Testfixture:** `crawl-scope-subdomains`.

### CRAWL-072 Maximale Anzahl verfolgter Weiterleitungen
- **Priorität:** P0
- **Beschreibung:** Begrenzt die Länge einer verfolgten Weiterleitungskette ab der zuerst entdeckten URL.
- **Eingaben/Konfiguration:** Limits › „Max. Weiterleitungen“ (OS-Default: 10, angelehnt an Googlebot; Referenz-Default nicht dokumentiert, siehe Q).
- **Ausgabe:** letzte nicht mehr verfolgte Ziel-URL steht als `Weiterleitungs-URL` der letzten Hop-Zeile; Kette im Bericht mit Hinweis „Limit erreicht“.
- **Akzeptanzkriterien:**
  - [ ] Limit 3, Kette mit 5 Hops: es werden die Start-URL und 3 Ziele angefragt; das 4. Ziel nicht.
  - [ ] Die Zählung beginnt pro Kette neu, nicht pro Crawl.
  - [ ] Erreicht eine Kette das Limit, erscheint sie zusätzlich im Filter „Weiterleitungskette“.
- **Testfixture:** `crawl-redirect-chains`: `/hop1`…`/hop6`.

### CRAWL-073 Maximale URL-Länge
- **Priorität:** P1
- **Beschreibung:** URLs, deren Zeichenzahl (nach Normalisierung, inkl. Schema und Host) den Grenzwert überschreitet, werden nicht gecrawlt.
- **Eingaben/Konfiguration:** Limits › „Max. URL-Länge“ (Standard: 10 000 Zeichen; Referenz-Default).
- **Akzeptanzkriterien:**
  - [ ] Limit 100: URL mit 100 Zeichen wird gecrawlt, mit 101 nicht.
  - [ ] Gezählt wird die prozentkodierte Form.
  - [ ] Unabhängig davon meldet der URL-Tab überlange URLs ab 115 Zeichen (Grenzwert dort konfigurierbar; anderer Bereich).
- **Testfixture:** `crawl-url-length`: generierte Links mit 99/100/101/10 001 Zeichen.

### CRAWL-074 Maximale Links pro URL
- **Priorität:** P1
- **Beschreibung:** Pro Seite werden höchstens n Links extrahiert; weitere werden verworfen (Schutz vor Linkfarmen/Endlos-Kalendern).
- **Eingaben/Konfiguration:** Limits › „Max. Links pro URL“ (Standard: 10 000; Referenz-Default).
- **Akzeptanzkriterien:**
  - [ ] Seite mit 15 000 Links, Limit 10 000: Outlinks enthalten exakt die ersten 10 000 in Dokumentreihenfolge.
  - [ ] Der Abbruch wird an der Seite vermerkt (Spalte `Links gekappt` = ja; OS-Erweiterung).
  - [ ] Ressourcen-Links (Bilder/CSS/JS) zählen mit (OS-Festlegung, siehe Q).
- **Testfixture:** `crawl-many-links`: `/viele` mit 15 000 generierten Links.

### CRAWL-075 Maximale Seitengröße
- **Priorität:** P1
- **Beschreibung:** Bodies über dem Grenzwert werden nicht weiter heruntergeladen; die Seite wird bis zur Grenze verarbeitet.
- **Eingaben/Konfiguration:** Limits › „Max. Seitengröße (KB)“ (Standard: 51 200 KB = 50 MB; Referenz-Default). `0` bedeutet unbegrenzt (gemeinsame Regel der Limits); der Body wird dann vollständig gelesen, der Zip-Bomben-Schutz greift weiter über das Speicherlimit der Engine.
- **Ausgabe:** `Größe` zeigt die tatsächliche Größe aus `Content-Length`, sofern vorhanden, sonst die gelesene; Vermerk `Abgeschnitten` = ja.
- **Akzeptanzkriterien:**
  - [ ] Limit 1 MB, Seite 3 MB: höchstens 1 MB + 64 KB Puffer werden gelesen (Byte-Zähler im Fixture-Server), Links aus dem ersten MB sind vorhanden.
  - [ ] Bei Kompression gilt das Limit für die dekomprimierten Bytes (Schutz vor Zip-Bomben): eine gzip-Bombe (1 MB → 1 GB) wird nach Grenzwert abgebrochen, Speicherverbrauch bleibt begrenzt.
- **Testfixture:** `crawl-big-page`: `/3mb.html` (Links am Anfang und Ende), `/gzip-bomb`.

### CRAWL-076 Limit nach URL-Pfad
- **Priorität:** P2
- **Beschreibung:** Liste aus Regex-Muster + Höchstzahl: Für URLs, die auf ein Muster passen, werden höchstens n gecrawlt – z. B. 50 Produktseiten als Stichprobe.
- **Eingaben/Konfiguration:** Limits › „Nach URL-Pfad begrenzen“: Tabelle (Muster, Max. URLs).
- **Akzeptanzkriterien:**
  - [ ] Muster `.*/produkt/.*` mit Max 5 bei 40 Produktseiten: genau 5 angefragt; andere Bereiche unbeeinflusst.
  - [ ] Abgleich als Vollübereinstimmung (Konventionen): Muster `/produkt/` ohne `.*` begrenzt keine einzige URL; der Konfigurationsdialog zeigt dazu einen Hinweis „Muster passt auf keine vollständige URL – `.*` ergänzen?“, sobald es auf keine bisher gecrawlte URL passt.
  - [ ] Passt eine URL auf mehrere Muster, zählt sie gegen das erste passende (Reihenfolge der Tabelle).
- **Testfixture:** `crawl-shop`: `/produkt/1`…`/produkt/40`, `/blog/1`…`/blog/10`.

---

## G. Rendering

### CRAWL-077 Rendering-Modus wählen
- **Priorität:** P0
- **Beschreibung:** Drei Modi: **Nur Text** (rohes HTML wird geparst, kein JS; Standard), **JavaScript** (Headless-Chromium rendert, siehe CRAWL-078), **Altes AJAX-Crawling-Schema** (veraltet, siehe CRAWL-087). Kern (P0) ist der Textmodus; die Umschaltung auf andere Modi ist Teilumfang `[P1]`.
- **Eingaben/Konfiguration:** Spider › Rendering › Modus.
- **Ausgabe:** abhängig vom Modus.
- **Akzeptanzkriterien:**
  - [ ] Textmodus startet keinen Browserprozess (Prozessliste während des Crawls).
  - [ ] [P1] Wechsel des Modus während eines pausierten Crawls wird verweigert (Hinweis: neuer Crawl nötig) (OS-Festlegung).
  - [ ] [P1] Ist JavaScript gewählt und Chromium nicht verfügbar, erscheint vor dem Start eine Fehlermeldung mit Download-/Pfad-Option; kein stiller Rückfall auf Text.
- **Testfixture:** `crawl-js`: `/csr.html` (Inhalt und Links nur per JS), `/ssr.html`.

### CRAWL-078 JavaScript-Rendering mit Headless-Chromium
- **Priorität:** P1
- **Beschreibung:** Jede interne HTML-Seite wird zuerst roh abgerufen und geparst, dann in einem Headless-Chromium mit derselben URL geladen, nach Ablauf des AJAX-Timeouts als DOM serialisiert und erneut geparst. Ressourcen lädt der Browser selbst; die Engine schneidet die Netzwerkanfragen mit.
  - **Seiten auf privaten Adressen (Nachtrag 14.12.2026, Fehlerbehebung; Entscheidung des Nutzers vom 14.12.2026):** Weil die Engine dem Browser das Hauptdokument aus ihrem eigenen Abruf liefert, kennt der Browser die Adresse des Servers nicht, hält jede Seite für öffentlich und verweigert ihr Anfragen an Loopback- und private Adressen. Für eine Seite, die selbst auf einer solchen Adresse liegt (Intranet, localhost, Entwicklungsserver), heißt das: kein externes Skript, kein Stylesheet, kein `fetch()`, auch nicht vom selben Server, und keine Fehlermeldung. Deshalb gilt: Liegt die gerenderte Seite auf einer nicht öffentlichen Adresse (Loopback, private IPv4-Netze, CGNAT, Link-local, ULA), lädt der Browser ihre Unterressourcen wie bei einer öffentlichen Seite, auch von nicht öffentlichen Adressen. Für eine Seite auf einer öffentlichen Adresse bleibt die Abschottung des Browsers bestehen: Ein Skript einer öffentlichen Seite erreicht über den Browser kein Ziel auf einer nicht öffentlichen Adresse. Maßgeblich ist die Adresse, von der die Engine das Hauptdokument erhalten hat. Lässt sich das nicht je Seite umsetzen, ist der Mindestumfang die Entscheidung je Crawl nach der Adresse der Start-URL; welcher Umfang gebaut ist, steht im Ergebnis. Mit Zielschutz (OUT-275) entscheidet der Schutz, siehe dort Klärung 15.
  - **Umsetzung (vom Nutzer am 16.12.2026 bestätigt):** Die Abschottung des Browsers lässt sich nicht je Seite abschalten. Gebaut ist deshalb der Umfang je Seite auf diesem Weg: Hat die Engine das Hauptdokument von einer nicht öffentlichen Adresse erhalten, lädt der Browser dieses Hauptdokument selbst von der Website – ein zweiter Abruf zusätzlich zum Abruf der Engine, genau einer je gerenderter Seite. Die Antwort-Wiederverwendung für das Hauptdokument gilt für diese Seiten nicht; für Seiten auf öffentlichen Adressen bleibt sie unverändert. Ein Browser unter Zielschutz (OUT-275) und ein Browser mit manuell eingetragenem Proxy laden das Hauptdokument nie selbst; dort wird immer die Antwort der Engine verwendet.
  - **Kein Rückschritt:** Lädt der Browser das Hauptdokument einer Seite auf nicht öffentlicher Adresse selbst und bekommt er nicht dasselbe Dokument wie die Engine – Netz- oder Zertifikatsfehler, anderer Statuscode, anderer Medientyp, oder keine Antwort innerhalb der halben Antwortzeit (Antwort-Timeout, `advanced.response_timeout_s`) –, wird die Seite wie vor dem Nachtrag aus der Antwort der Engine gerendert; ihre Unterressourcen auf nicht öffentlichen Adressen bleiben dann wie vor dem Nachtrag blockiert. Es entsteht dadurch kein Renderfehler, und die Antwortzeit gilt insgesamt nur einmal (beide Versuche teilen sie sich). Gleicher Statuscode und gleicher Medientyp mit anderem Inhalt gelten als dasselbe Dokument.
  - **Klarstellungen (16.12.2026, nach Umsetzung und unabhängiger Abnahme):**
    1. **Welche Adresse maßgeblich ist** (vorläufig, Entscheidung steht aus): Gebaut ist die Adresse, unter der die Engine den Host der Seite erreicht: eine IP-Adresse in der URL, sonst die eigene Host-Auflösung des Crawls (CRAWL-123), sonst die erste Adresse der Namensauflösung, je Host einmal je Crawl ermittelt. Das ist nicht in jedem Fall die Gegenstelle des Abrufs der Engine. Lädt der Browser das Hauptdokument selbst, ordnet er die Seite nach seiner eigenen Verbindung ein; eine öffentliche Seite kann durch eine falsch bestimmte Adresse deshalb höchstens ein zweites Mal geladen werden, ihre Abschottung wird dadurch nie aufgehoben. Offen ist, ob die Adresse aus der Namensauflösung genügt oder die Gegenstellenadresse des Abrufs verlangt wird.
    2. **Unbekannte Adresse** (Stand der Umsetzung): Lässt sich die Adresse der Seite nicht bestimmen, wird die Seite wie eine öffentliche behandelt: Der Browser bekommt die Antwort der Engine, die Abschottung bleibt.
    3. **Manueller Proxy** (vorläufig, Entscheidung steht aus): Mit manuell eingetragenem Proxy lädt der Browser das Hauptdokument nicht selbst (siehe „Umsetzung“); eine Seite auf nicht öffentlicher Adresse bleibt dort deshalb wie vor dem Nachtrag eingeschränkt. Geprüft ist nur, dass das Hauptdokument nicht ein zweites Mal geladen wird. Offen ist, ob Seiten hinter einem Proxy eine eigene Regel bekommen.
    4. **Prüfung „gilt als öffentlich“ beim Rendering** (Stand der Umsetzung): Die Einstufung der Testschnittstelle aus OUT-275 wirkt nur im Zielschutz, nicht bei der Adresse der Seite für das Rendering. Tests übergeben dem Renderer deshalb selbst eine öffentliche Dokumentationsadresse als Adresse der Seite – direkt am Renderer oder über einen Renderer, den der Engine-Test umhüllt. Kein Schalter, keine Umgebungsvariable und kein Konfigurationsschlüssel führt dorthin.
    5. **Antwortzeit und AJAX-Wartezeit** (Stand der Umsetzung): Die Antwortzeit, die sich beide Versuche teilen, endet mit dem Laden der Seite; der Browser hat davon die erste Hälfte für sein eigenes Hauptdokument. Die AJAX-Wartezeit (CRAWL-080) beginnt danach und gehört nicht dazu. Eine Seite, deren Server dem Browser nicht antwortet, braucht damit höchstens Antwortzeit plus AJAX-Wartezeit.
    6. **Weiterleitung** (Stand der Umsetzung): Beurteilt wird die erste Antwort, die der Browser auf die URL der Seite erhält. Eine Weiterleitung ist ein anderer Statuscode, auch wenn sie am Ende zu einem Dokument mit Statuscode 200 führt; die Seite wird dann aus der Antwort der Engine gerendert.
- **Eingaben/Konfiguration:** Rendering = JavaScript; Anzahl paralleler Browser-Tabs = Threads (CRAWL-112), gedeckelt auf die Anzahl CPU-Kerne (OS-Default).
- **Ausgabe:** Felder aus dem gerenderten DOM (Titel, Meta, H1, Canonical, Directives, Links); zusätzlich Original-Werte für den JavaScript-Tab (anderer Bereich): Filter wie „Nur im gerenderten HTML“, „Durch JS geändert“, „noindex nur im Original-HTML“ basieren auf dem Vergleich beider Fassungen.
- **Akzeptanzkriterien:**
  - [ ] `/csr.html` liefert im JS-Modus Titel und Links aus dem Skript; im Textmodus nicht.
  - [ ] Der Browser verwendet denselben User-Agent, dieselben Header, Cookies, Auth-Daten und Proxy wie der HTTP-Client.
  - [ ] robots.txt gilt auch für Ressourcen, die der Browser anfordert (blockierte werden nicht geladen, CRAWL-083).
  - [ ] Externe Seiten werden nicht gerendert.
  - [ ] Ein abgestürzter Browser-Tab führt zu einem Neustart des Tabs und einer erneuten Verarbeitung der URL (max. 1 Wiederholung), danach Status „Rendering fehlgeschlagen“ mit den Rohdaten.
  - [ ] Service Worker, Benachrichtigungen, Geolokalisierung und Downloads sind im Browser deaktiviert.
  - [ ] Der Browser lädt keine URL zweimal von der Website, wenn die Engine die Antwort bereits hat (Antwort-Wiederverwendung für das Hauptdokument; OS-Festlegung zur Lastreduzierung). Ausnahme seit dem Nachtrag vom 14.12.2026: Das Hauptdokument einer Seite auf nicht öffentlicher Adresse lädt der Browser genau einmal selbst (siehe „Umsetzung“ oben).
  - [ ] Seite auf einem Hostnamen, der auf Loopback zeigt, mit externem Skript, Stylesheet und `fetch()` – je einmal vom selben Ursprung, von einem anderen Port desselben Hostnamens und von einem zweiten Hostnamen auf Loopback: Der Browser stellt jede dieser Anfragen (am Server von den Abrufen der Engine unterscheidbar), das externe Skript läuft und verändert das DOM, und das gerenderte Ergebnis enthält die Änderung.
  - [ ] Seite, die für den Test als öffentlich gilt, mit einem Skript, das per `fetch()` und per eingefügtem `<img>` ein Ziel auf Loopback anspricht: 0 Anfragen des Browsers an dieses Ziel; die Seite wird trotzdem gerendert.
  - [ ] Ein Crawl mit öffentlicher Start-URL und einer internen Seite auf einer nicht öffentlichen Adresse und umgekehrt verhält sich nach dem gebauten Umfang (je Seite oder je Crawl); der Test nennt den Umfang.
- **Testfixture:** `crawl-js`: `/csr.html`, `/title-changed-by-js.html`, `/noindex-only-raw.html` (noindex im Roh-HTML, per JS entfernt), `/crash.html` (löst `while(true){}` aus).

### CRAWL-079 Link-Herkunft (Roh-HTML vs. gerendertes HTML)
- **Priorität:** P1
- **Beschreibung:** Jeder Link erhält eine Herkunft, damit sichtbar ist, welche Links erst durch JavaScript entstehen. Im JS-Modus werden Links aus beiden Fassungen vereinigt.
- **Eingaben/Konfiguration:** —
- **Ausgabe:** Outlinks-Spalte `Link-Herkunft` ∈ {„HTML“ (nur Roh), „Gerendertes HTML“ (nur gerendert), „HTML & gerendertes HTML“}; Grundlage für Filter „Enthält JavaScript-Links“ (anderer Bereich).
- **Akzeptanzkriterien:**
  - [ ] Link nur im Roh-HTML (per JS entfernt): Herkunft „HTML“ – er wird trotzdem gecrawlt.
  - [ ] Link nur per JS eingefügt: „Gerendertes HTML“.
  - [ ] Link in beiden: „HTML & gerendertes HTML“, nur einmal gezählt.
- **Testfixture:** `crawl-js/link-origins.html` mit allen drei Fällen.

### CRAWL-080 AJAX-Timeout
- **Priorität:** P1
- **Beschreibung:** Zeit, die nach dem Laden der Seite gewartet wird, bevor das DOM übernommen wird.
- **Eingaben/Konfiguration:** Spider › Rendering › „AJAX-Timeout (Sekunden)“ (Standard: 5; Referenz-Default). Bereich 0–60.
- **Akzeptanzkriterien:**
  - [ ] Inhalt, der 2 s nach `load` eingefügt wird, ist bei 5 s vorhanden, bei 1 s nicht.
  - [ ] Die Wartezeit beginnt mit dem `load`-Ereignis; eine Seite, deren `load` nie feuert, wird nach Antwort-Timeout + AJAX-Timeout abgebrochen und mit dem bis dahin vorliegenden DOM verarbeitet.
  - [ ] Wert ist auf Zehntelsekunden einstellbar.
- **Testfixture:** `crawl-js/delayed.html?ms=2000`, `/never-load.html`.
- **Verweis (Nachtrag 09.11.2026):** Alternative Warte-Strategie „Netzwerkruhe“ als Option: CRAWL-150 (1.x); die feste Wartezeit bleibt Standard.

### CRAWL-081 Viewport und Geräte-Voreinstellungen
- **Priorität:** P1
- **Beschreibung:** Fenstergröße des Headless-Browsers. Voreinstellungen für Google-Smartphone und -Desktop werden nach dem Laden auf die Inhaltshöhe vergrößert (bis 8 192 px), damit Lazy-Loading im sichtbaren Bereich ausgelöst wird; andere Geräte bleiben bei ihrem festen Viewport.
- **Eingaben/Konfiguration:** Spider › Rendering › Fenstergröße: Googlebot Mobil (411 × 731, Standard), Googlebot Desktop (1024 × 768), weitere Geräte (z. B. gängige Smartphones/Tablets/Desktop-Auflösungen), Benutzerdefiniert (Breite, Höhe, Skalierungsfaktor, Mobil-Flag, Touch-Flag).
- **Akzeptanzkriterien:**
  - [ ] Im Rendering ist `window.innerWidth` = 411 bei „Googlebot Mobil“ (vor Vergrößerung).
  - [ ] Nach Vergrößerung ist die Fensterhöhe = Dokumenthöhe, max. 8 192 px.
  - [ ] Mobil-Flag setzt `navigator.maxTouchPoints > 0` (bei Touch-Flag) und die Mobil-Emulation im Browser.
  - [ ] Bild mit `loading="lazy"` bei y = 5 000 px wird bei Google-Mobil geladen, bei festem Viewport 375 × 667 ohne Vergrößerung nicht.
- **Testfixture:** `crawl-js/viewport.html` (gibt `innerWidth`/`innerHeight` in den Titel aus), `/lazy-5000.html`.

### CRAWL-082 Gerenderte Screenshots
- **Priorität:** P1
- **Beschreibung:** Beim JS-Rendering wird pro Seite ein Screenshot gespeichert.
- **Eingaben/Konfiguration:** Spider › Rendering › „Gerenderte Seiten-Screenshots aktivieren“ (OS-Default: an, sobald der JS-Modus gewählt wird; im Textmodus nicht wählbar); Screenshot-Breite/-Höhe in px (OS-Default: Viewport aus CRAWL-081), „An Inhalt anpassen“ (Höhe = Dokumenthöhe, max. 8 192 px), Wartezeit nach Größenänderung (ms, OS-Default 300, Bereich 0–10 000), Format PNG (Standard) / JPEG (Qualität 80, OS-Erweiterung).
- **Ausgabe:** Detailbereich „Gerenderte Seite“ mit Bild und Liste blockierter Ressourcen; Sammelexport der Screenshots (je Seite eine Datei, Dateiname aus der URL abgeleitet und dateisystemsicher kodiert).
- **Akzeptanzkriterien:**
  - [ ] Einstellung 1024 × 768 ohne „An Inhalt anpassen“: Bilddatei ist exakt 1024 × 768 px (× Skalierungsfaktor des Viewports, falls ≠ 1).
  - [ ] „An Inhalt anpassen“ bei einer 3 000 px hohen Seite: Bildhöhe 3 000 px (± 1 px); bei einer 20 000 px hohen Seite: 8 192 px.
  - [ ] Inhalt, der 1 000 ms nach der Größenänderung nachgeladen wird, ist bei Wartezeit 1 500 ms im Bild sichtbar, bei 0 ms nicht (Pixelprüfung einer farbigen Fläche; K2-82: Abstand groß genug für GPU-lose Runner).
  - [ ] Screenshots werden in der Crawl-Datei gespeichert (komprimiert) und sind nach Schließen und erneutem Öffnen verfügbar (Byte-Vergleich).
  - [ ] Option aus: es wird kein Screenshot erzeugt (Anzahl gespeicherter Bilder = 0), die Detailansicht zeigt „Screenshots deaktiviert“; die mittlere Renderzeit je Seite sinkt messbar (Benchmark: ≥ 10 % schneller bei 100 Seiten).
  - [ ] Sammelexport von 100 Seiten erzeugt 100 Dateien; URLs mit Query-String erzeugen keine Kollision.
  - [ ] Im Textmodus ist die Option ausgegraut und der Detailbereich zeigt „Nur im JavaScript-Rendering-Modus verfügbar“.
- **Testfixture:** `crawl-js/ssr.html`, `/tall-3000.html`, `/tall-20000.html`, `/late-paint.html` (färbt 1 000 ms nach `resize` eine Fläche rot), `/q.html?a=1` und `/q.html?a=2`.

### CRAWL-083 Blockierte Ressourcen beim Rendern
- **Priorität:** P1
- **Beschreibung:** Ressourcen, die der Browser für das Rendern benötigt, die aber durch robots.txt gesperrt sind oder mit Fehler antworten, werden je Seite erfasst.
- **Eingaben/Konfiguration:** —
- **Ausgabe:** Filter „Antwortcodes › Blockierte Ressource“; je Seite Liste im Detailbereich „Gerenderte Seite“; Filter „Seiten mit blockierten Ressourcen“ im JavaScript-Tab (anderer Bereich).
- **Akzeptanzkriterien:**
  - [ ] JS-Datei unter einem `Disallow`-Pfad wird vom Browser nicht geladen und als blockierte Ressource gemeldet.
  - [ ] Wird robots.txt ignoriert, gibt es keine blockierten Ressourcen durch robots.txt.
  - [ ] Ressource mit 404/500 erscheint ebenfalls als blockiert (Status mitgespeichert).
  - [ ] Eigene robots.txt (CRAWL-102) kann eine Ressource freigeben – Testlauf zeigt danach keine Blockierung.
- **Testfixture:** `crawl-js/blocked.html` lädt `/private-js/app.js` (robots `Disallow: /private-js/`) und `/missing.css` (404).

### CRAWL-084 JavaScript-Fehler / Konsolen-Log
- **Priorität:** P1
- **Beschreibung:** Crawl-Schalter: Während des Renderns werden Konsolenmeldungen und unbehandelte Ausnahmen je Seite erhoben und in der Crawl-Datei gespeichert. Dieser Eintrag ist führend für den Schalter und die Erhebung. Filterlogik („Seiten mit JavaScript-Fehlern“), Einstufung, Spaltennamen und Bulk-Export: TECH-114 (führend); Layout des Detail-Tabs „Konsolen-Log“: UI-040.
- **Eingaben/Konfiguration:** Spider › Rendering › „JavaScript-Fehlerberichte aktivieren“ (Schlüssel `rendering.js_error_reporting`; OS-Default: an, wirksam nur im JavaScript-Modus; im Textmodus ausgegraut). Die Referenz-Doku nennt keinen Standardwert (Q39); der OS-Default ist mit TECH-114 abgestimmt, weil das Mitschneiden der Konsolen-Ereignisse kaum Kosten verursacht.
- **Ausgabe:** Rohdaten je Konsoleneintrag: Ebene (Fehler/Warnung/Info), Meldung, Quell-URL, Zeile, Spalte, Zeitpunkt (ms seit Navigationsbeginn). Darstellung und Spaltenbezeichner siehe TECH-114/UI-040.
- **Akzeptanzkriterien:**
  - [ ] `throw new Error("x")` wird als Ebene „Fehler“ mit Quell-URL, Zeile und Spalte gespeichert.
  - [ ] Pro Seite werden höchstens 500 Meldungen gespeichert (OS-Default), der Rest wird gezählt.
  - [ ] Interne Browser-Meldungen (z. B. zu blockierten Analytics-Endpunkten, CRAWL-062) werden herausgefiltert (Referenz-Fix).
  - [ ] Schalter aus: Es werden keine Konsolendaten gespeichert (Tabellenzeilen = 0); der Filter aus TECH-114 zeigt „Erfassung deaktiviert“ statt 0.
  - [ ] Erfasst werden Meldungen bis zum Ende des AJAX-Timeouts (CRAWL-080); spätere Meldungen nicht.
- **Testfixture:** `crawl-js/errors.html`.

### CRAWL-085 Shadow DOM und iframes abflachen
- **Priorität:** P2
- **Beschreibung:** Inhalte aus Shadow-Roots (offen und deklarativ) und aus gleichartigen iframes werden in das serialisierte DOM übernommen, so wie Google sie beim Indexieren einbezieht.
- **Eingaben/Konfiguration:** Spider › Rendering › „Shadow DOM abflachen“ (Standard: an), „iframes abflachen“ (Standard: an).
- **Akzeptanzkriterien:**
  - [ ] Link in einem offenen Shadow-Root eines Web-Components wird gefunden (Herkunft „Gerendertes HTML“).
  - [ ] Text eines iframes erscheint in der Wortanzahl der Elternseite, wenn abflachen an; sonst nicht.
  - [ ] Per JS in den `<head>` eingefügte iframes werden nicht in den Body übernommen (Referenz-Fix).
- **Testfixture:** `crawl-js/shadow.html`, `/iframe-parent.html`.

### CRAWL-086 Website-Archiv (Ordner / WARC)
- **Priorität:** P2
- **Beschreibung:** Alle beim Rendern geladenen Dateien werden als Archiv abgelegt – wahlweise als Verzeichnisbaum (unkomprimiert) oder als WARC-Datei.
- **Eingaben/Konfiguration:** Spider › Rendering › „Website-Archiv aktivieren“ (Standard: aus), Format: Ordner / WARC.
- **Ausgabe:** Sammelexport „Web › Archivierte Website“.
- **Akzeptanzkriterien:**
  - [ ] WARC-Datei ist mit gängigen Werkzeugen lesbar (Validierung mit einem WARC-Parser im Test) und enthält Request- und Response-Records je Ressource.
  - [ ] Ordnerformat bildet Host/Pfad ab; Query-Strings werden in Dateinamen sicher kodiert.
- **Testfixture:** `crawl-site-100` (JS-Modus).

### CRAWL-087 Altes AJAX-Crawling-Schema
- **Priorität:** P2
- **Beschreibung:** Unterstützt das veraltete Schema, bei dem `#!`-URLs bzw. Seiten mit `<meta name="fragment" content="!">` über `?_escaped_fragment_=` abgerufen werden. Gibt es keine Escaped-Fragment-Fassung, wird das rohe HTML verwendet.
- **Eingaben/Konfiguration:** Rendering-Modus „Altes AJAX-Crawling-Schema“.
- **Akzeptanzkriterien:**
  - [ ] Link `/#!seite=2` wird als `/?_escaped_fragment_=seite=2` angefragt, aber unter der `#!`-URL gemeldet.
  - [ ] Seite mit Meta-Fragment wird zusätzlich als `?_escaped_fragment_=` angefragt.
- **Testfixture:** `crawl-ajax-scheme`.

---

## H. Erweitert

### CRAWL-088 Cookie-Verhalten
- **Priorität:** P0
- **Beschreibung:** Steuert, ob und wie Cookies zwischen Requests weitergegeben werden.
- **Eingaben/Konfiguration:** Erweitert › „Cookies“: **Nur Sitzung** (Standard; Cookies gelten nur für den einzelnen Seitenabruf inkl. dessen Weiterleitungen und – bei Rendering – dessen Ressourcen, danach verworfen), **Dauerhaft** (ein gemeinsamer Cookie-Speicher für alle Threads über den ganzen Crawl), **Nicht speichern** (Cookies werden nie zurückgesendet).
- **Ausgabe:** —
- **Akzeptanzkriterien:**
  - [ ] Nur Sitzung: `/set` setzt Cookie und leitet auf `/check` weiter → `/check` erhält das Cookie; ein späterer, separater Abruf von `/check2` erhält es nicht.
  - [ ] Dauerhaft: `/check2` erhält das Cookie, auch aus einem anderen Thread.
  - [ ] Nicht speichern: `/check` erhält kein Cookie.
  - [ ] Zu Beginn jedes neuen Crawls ist der Cookie-Speicher leer; Cookies aus Formular-Login (CRAWL-120) werden danach eingespielt.
  - [ ] Domain-/Pfad-/Secure-/Ablauf-Regeln nach RFC 6265 werden eingehalten (Secure-Cookie nicht über http).
  - [ ] Dauerhafte Cookies werden nicht in der Crawl-Datei gespeichert (nur auf Wunsch über CRAWL-062 als Daten).
- **Testfixture:** `crawl-cookies`: `/set` (Set-Cookie + 302 → `/check`), `/check`, `/check2` (Body zeigt empfangene Cookies), `/secure-only`.

### CRAWL-089 Nicht indexierbare URLs bei Problemen ignorieren
- **Priorität:** P1
- **Beschreibung:** Problemfilter (z. B. fehlender Titel, doppelte Beschreibung, zu hohe Crawl-Tiefe) betrachten nur indexierbare Seiten. Die Option kann abgeschaltet werden, z. B. für Staging-Sites mit sitewidem `noindex`. Dieser Eintrag ist führend für den Schalter (TECH-009 und die On-Page-Spec verweisen hierher); ob ein einzelner Filter eingeschränkt wird, steht in seiner Filterdefinition.
- **Eingaben/Konfiguration:** Erweitert › „Nicht indexierbare URLs bei Issues ignorieren“ (Schlüssel `issues.ignore_non_indexable`; Standard: an; OS-Default, Referenz-Doku nennt keinen Standard, siehe Q16/Q36). Entscheidung des Architekten: Der Wert „an“ gilt für alle Bereiche (02-tabs-onpage.md 0.3/A-51 und TECH-009 sind angeglichen).
- **Wirkungsbereich (abschließend für 03, für 02/04 gepflegt in den Filterdefinitionen):** in 03 genau TECH-015 (Canonicals › Missing), TECH-132 (hohe Crawl-Tiefe), TECH-133 (Links › Pages Without Internal Outlinks), TECH-214 (verwaiste URLs), TECH-184 (nur „Missing Structured Data“), TECH-186, TECH-187, TECH-188 (strukturierte Daten), alle übrigen Issue-Filter von 03 nie (u. a. TECH-018, TECH-038, TECH-053, TECH-079, TECH-162, TECH-215; übernommen aus TECH-009, 03 Anhang A Punkt 19); On-Page-Filter für Seitentitel, Meta-Beschreibung, Meta-Keywords, H1, H2 und geringen Inhalt (ONPAGE); Analytics-/Search-Console-Orphan-Filter (INTEG). Filter, deren Definition Nicht-Indexierbarkeit voraussetzt oder die sich gerade auf nicht indexierbare Seiten beziehen, werden nie eingeschränkt. TECH-015 und TECH-133 sind seit dem Paritätslauf M1 enthalten: die Referenz schließt nicht indexierbare Seiten dort aus (Befund B-05, K-56). Die frühere Abgrenzung „alle übrigen Issue-Filter von 03 nie“ war keine begründete Festlegung, sondern eine Lückenfüllung (03 Anhang A Punkt 19). Weitere Filter kommen nur nach einem Referenzbeleg hinzu.
- **Akzeptanzkriterien:**
  - [ ] An: Seite mit `noindex` und fehlendem Titel erscheint nicht im Filter „Titel fehlt“.
  - [ ] An: Eine indexierbare 200-HTML-Seite ohne Canonical steht in Canonicals › Missing, eine `noindex`-Seite ohne Canonical nicht. Eine `noindex`-Seite ohne interne Outlinks fehlt in Links › Pages Without Internal Outlinks. Aus: beide stehen in den Filtern (K-56).
  - [ ] Aus: Sie erscheint.
  - [ ] An: Die Spaltenwerte der ausgeschlossenen URLs bleiben im Tab bzw. Filter „Alle“ sichtbar; nur die Problemfilter schließen sie aus.
  - [ ] An: Filter, die gerade nicht indexierbare Seiten auflisten (z. B. „Nicht indexierbar“, „noindex“), sind von der Option nie betroffen.
  - [ ] Umschalten nach dem Crawl wirkt sofort auf die Filter (keine Neucrawl nötig; Neuberechnung der Filter).
- **Testfixture:** `crawl-indexability`: `/noindex-notitle`, `/canonicalised-dupe`, `/ok`; für die TECH-Filter `tests/fixtures/tech/ignore-nonindexable/` (übernommen aus TECH-009).

### CRAWL-090 Paginierte URLs bei Duplikat-Filtern ignorieren
- **Priorität:** P2
- **Beschreibung:** Seiten einer Paginierungsserie (mit `rel=prev`) werden bei Duplikatfiltern von Titel/Beschreibung nicht gemeldet.
- **Eingaben/Konfiguration:** Erweitert › „Paginierte URLs bei Duplikat-Filtern ignorieren“ (Standard: an; OS-Default).
- **Akzeptanzkriterien:**
  - [ ] An: `/seite/2` und `/seite/3` mit identischem Titel wie `/seite/1` erscheinen nicht in „Doppelter Titel“.
  - [ ] Aus: Sie erscheinen.
- **Testfixture:** `crawl-pagination`.

### CRAWL-091 noindex respektieren
- **Priorität:** P1
- **Beschreibung:** Seiten mit `noindex` werden weiterhin abgerufen und ihre Links verfolgt, aber aus den Ergebnistabellen ausgeblendet – zur Sicht „wie ein Suchmaschinen-Index“. Führend für den Schalter; TECH-067 verweist hierher.
- **Eingaben/Konfiguration:** Erweitert › „noindex respektieren“ (Standard: aus).
- **Akzeptanzkriterien:**
  - [ ] An: `/noindex` fehlt in allen Tabs außer den Filtern des Direktiven-Tabs (Ausnahme nach TECH-051); `/nur-von-noindex` (nur dort verlinkt) wird gecrawlt und angezeigt.
  - [ ] Kombination mit dem Selbst-Refresh-Schalter (TECH-068): ausgeblendet werden nur Seiten mit dem Grund `noindex`, nicht Seiten, die nur wegen eines Selbst-Refreshs nicht indexierbar sind.
  - [ ] Die Ausblendung gilt auch für Exporte und Berichte.
  - [ ] Request-Log enthält `/noindex` (wurde abgerufen).
- **Testfixture:** `crawl-indexability`: `/noindex` (Meta), `/noindex-header` (X-Robots-Tag), beide verlinken exklusiv `/nur-von-noindex`.

### CRAWL-092 Canonical respektieren
- **Priorität:** P1
- **Beschreibung:** Kanonisierte Seiten (Canonical zeigt auf andere URL) werden abgerufen und ihre Links verfolgt, aber ausgeblendet. Führend für den Schalter; TECH-024 verweist hierher.
- **Eingaben/Konfiguration:** Erweitert › „Canonical respektieren“ (Standard: aus).
- **Akzeptanzkriterien:**
  - [ ] An: `/variante?farbe=rot` (canonical → `/variante`) fehlt in den Tabellen und Exporten außer im Canonicals-Filter „Canonicalised“ (Ausnahme nach TECH-011); `/variante` wird angezeigt.
  - [ ] Selbstreferenzierende Canonicals führen nicht zur Ausblendung.
- **Testfixture:** `crawl-canonicals`: `/variante`, `/variante?farbe=rot`.

### CRAWL-093 next/prev respektieren
- **Priorität:** P2
- **Beschreibung:** Nur die erste Seite einer Paginierungsserie (Seite mit `rel=next`, ohne `rel=prev`) wird angezeigt; Folgeseiten werden gecrawlt, aber ausgeblendet. Führend für den Schalter; TECH-042 verweist hierher.
- **Eingaben/Konfiguration:** Erweitert › „next/prev respektieren“ (Standard: aus).
- **Akzeptanzkriterien:**
  - [ ] An: `/seite/1` sichtbar; `/seite/2`…`/seite/5` in allen Tabellen außer dem Paginierungs-Tab (Ausnahme nach TECH-031) ausgeblendet, aber im Request-Log; ihre Links werden verfolgt.
- **Testfixture:** `crawl-pagination`.

### CRAWL-094 Selbstreferenzierenden Meta-Refresh respektieren
- **Priorität:** P1
- **Verweis:** siehe TECH-068 (führend). Der Schalter steht unter Spider › Erweitert neben den Respect-Schaltern CRAWL-089 bis CRAWL-093.

### CRAWL-095 Antwort-Timeout
- **Priorität:** P0
- **Beschreibung:** Höchstdauer, die auf eine Antwort gewartet wird.
- **Eingaben/Konfiguration:** Erweitert › „Antwort-Timeout (Sekunden)“ (Standard: 20; Referenz-Default). Zusätzlich intern: Verbindungsaufbau-Timeout = min(10 s, Antwort-Timeout) (OS-Default).
- **Ausgabe:** Status „Antwort-Timeout“ bzw. „Verbindungs-Timeout“ (CRAWL-013).
- **Akzeptanzkriterien:**
  - [ ] Timeout 2 s, Server antwortet nach 3 s: Status „Antwort-Timeout“ nach 2–2,5 s.
  - [ ] Server antwortet nach 1 s: normaler 200.
  - [ ] Ein langsam tröpfelnder Body (1 Byte/s) wird nach Ablauf des Timeouts abgebrochen (Timeout gilt für die gesamte Antwort, nicht nur das erste Byte; OS-Festlegung).
- **Testfixture:** `crawl-timing`: `/slow?ms=3000`, `/slow?ms=1000`, `/trickle`.

### CRAWL-096 Wiederholung bei 5xx-Antworten
- **Priorität:** P1
- **Beschreibung:** URLs mit 5xx-Antwort werden automatisch erneut angefragt.
- **Eingaben/Konfiguration:** Erweitert › „5xx-Wiederholungen“ (Anzahl; OS-Default: 0, siehe Q); Pause zwischen Versuchen: exponentiell ab 1 s (1 s, 2 s, 4 s …; OS-Default).
- **Ausgabe:** gespeichert wird die letzte Antwort; Spalte `Versuche` `attempts` (OS-Erweiterung).
- **Akzeptanzkriterien:**
  - [ ] Wiederholungen 2, Server liefert 503, 503, 200: Ergebnis 200, `Versuche` = 3.
  - [ ] Wiederholungen 2, Server liefert dreimal 500: Ergebnis 500, `Versuche` = 3.
  - [ ] Wiederholungen 0: genau ein Request.
  - [ ] `Retry-After` (Sekunden oder HTTP-Datum) bei 503 wird beachtet, gedeckelt auf 60 s.
  - [ ] Wiederholungen blockieren keine anderen Threads (Wartezeit nicht im Worker).
- **Testfixture:** `crawl-retries`: `/flaky?fail_first=2&code=503`, `/always500`, `/retry-after`.

### CRAWL-097 Wiederholung bei Netzwerkfehlern und 429
- **Priorität:** P1
- **Beschreibung:** OpenSpider-Erweiterung zur Robustheit: Verbindungsfehler und Timeouts sowie 429 (Too Many Requests) können ebenfalls wiederholt werden; bei 429 wird zusätzlich das Tempo gedrosselt.
- **Eingaben/Konfiguration:** Erweitert › „Wiederholungen bei Verbindungsfehlern“ (OS-Default: 1), „Bei 429 automatisch drosseln“ (OS-Default: an).
- **Akzeptanzkriterien:**
  - [ ] Verbindung, die beim ersten Versuch zurückgesetzt wird und beim zweiten klappt, ergibt 200.
  - [ ] Nach einem 429 halbiert sich die effektive Rate für diesen Host für 60 s (sichtbar in der Statusleiste: „Gedrosselt“), `Retry-After` wird beachtet.
  - [ ] DNS-Fehler werden nicht wiederholt.
- **Testfixture:** `crawl-retries`: `/reset-once`, `/rate-limited` (429 bei mehr als 2 Anfragen/s).

---
## I. robots.txt

### CRAWL-098 robots.txt abrufen und auswerten
- **Priorität:** P0
- **Beschreibung:** Vor der ersten Anfrage an einen Host (Schema + Host + Port) wird dessen `/robots.txt` abgerufen und nach RFC 9309 sowie dem dokumentierten Google-Verhalten ausgewertet. Jede URL wird vor dem Einreihen gegen die Regeln des eingestellten robots-User-Agents geprüft.
- **Eingaben/Konfiguration:** robots.txt-Modus (CRAWL-099); robots-User-Agent-Token (CRAWL-114).
- **Ausgabe:** blockierte URLs mit Statuscode 0, Status „Durch robots.txt blockiert“; Spalten `Gesperrt durch Zeile` (Zeilennummer und Regeltext) und `robots.txt-URL` (OS-Erweiterung, auch im Tester CRAWL-102).
- **Akzeptanzkriterien:**
  - [ ] Gruppenauswahl: Die spezifischste passende `User-agent`-Gruppe gewinnt (Token-Vergleich case-insensitiv); mehrere Gruppen für denselben Agent werden zusammengeführt; `*` nur, wenn keine spezifische passt. Gruppengrenzen wie im Google-Parser: aufeinanderfolgende `User-agent`-Zeilen bilden eine Gruppe, auch wenn dazwischen `Sitemap:`- oder unbekannte Zeilen stehen; eine neue Gruppe beginnt erst mit einer `User-agent`-Zeile nach einer Regelzeile (`Allow`/`Disallow`) (OS-Festlegung 13.10.2026, K-29).
  - [ ] Regelvorrang: längste passende Regel (nach Zeichenzahl des Musters) gewinnt; bei Gleichstand gewinnt `Allow`.
  - [ ] Platzhalter `*` und Ende-Anker `$` werden unterstützt; Vergleich auf dem prozentkodierten Pfad inklusive Query.
  - [ ] `Disallow:` (leer) erlaubt alles.
  - [ ] Unbekannte Direktiven werden ignoriert; `Crawl-delay` wird gelesen und als Hinweis angezeigt; angewandt wird er nach CRAWL-145 (Option, OS-Default aus seit K2-76; im Paritätsprofil aus). Der Hinweis steht je nach `robots.respect_crawl_delay` als Text „Crawl-delay: <n> s (angewandt)“ bzw. „Crawl-delay: <n> s (nicht angewandt)“ im Hinweisfeld der robots.txt-Zeile (`robots_files.note`); die Anzeige ist M2 (K-29).
  - [ ] BOM, CRLF/LF/CR-Zeilenenden, Kommentare (`#`) und Leerzeichen vor dem Doppelpunkt werden toleriert.
  - [ ] Nur die ersten 500 KiB werden ausgewertet (RFC 9309).
  - [ ] Weiterleitungen beim robots.txt-Abruf werden bis zu 5 Hops verfolgt.
  - [ ] Ein Host-Wechsel (anderer Port, http vs. https) bedeutet eine eigene robots.txt.
  - [ ] Jeder Content-Type mit Textinhalt wird als robots.txt gelesen (Referenz-Fix).
  - [ ] Sehr große robots.txt (mehrere MB) führen zu keinem Absturz (Referenz-Fix).
  - [ ] Die robots.txt wird je Host genau einmal pro Crawl abgerufen.
  - [ ] Die robots.txt interner und externer Hosts wird für die Regelprüfung abgerufen und als URL-Zeile **ohne Tabellen-Sichtbarkeit** gespeichert. Sie erscheint in keinem Tab, keinem Filter, keinem Zähler des Crawl Overview und in keinem Export. Das entspricht der Referenz: der Paritätslauf M1 hat gezeigt, dass sie die robots.txt in keinem Tab führt (Befund B-01, K-54; ersetzt die frühere Festlegung „interne robots.txt in den Tabellen“ aus K-40). Abrufstatus und Hinweis je Host bleiben über CRAWL-100 (Crawl-Übersicht) sichtbar.
- **Testfixture:** `crawl-robots`: `robots.txt` mit Gruppen für `*`, `OpenSpider`, `Googlebot`; Regeln `Disallow: /privat/`, `Allow: /privat/oeffentlich`, `Disallow: /*.pdf$`, `Disallow: /*?sessionid=`, `Allow: /seite$`, `Disallow: /seite`; Links auf alle Grenzfälle; Varianten-Hosts `bom.site.test` (BOM + CRLF), `big.site.test` (3 MB), `redirect.site.test` (robots → 301 → andere Datei).

### CRAWL-099 robots.txt-Modi
- **Priorität:** P0
- **Beschreibung:** Drei Modi: **Respektieren** (Standard im Spider-Modus), **Ignorieren** (Datei wird nicht abgerufen, keine Regeln), **Ignorieren, aber melden** (Datei wird abgerufen, URLs werden trotzdem gecrawlt, aber als „wäre blockiert“ gekennzeichnet).
- **Eingaben/Konfiguration:** Konfiguration › robots.txt › Einstellungen.
- **Ausgabe:** im Modus „Ignorieren, aber melden“ Spalte `Durch robots.txt blockiert` = ja und `Gesperrt durch Zeile` gefüllt, Statuscode = echter Code.
- **Akzeptanzkriterien:**
  - [ ] Respektieren: `/privat/x` nicht im Request-Log; Zeile mit Status „Durch robots.txt blockiert“.
  - [ ] Ignorieren: kein Abruf von `/robots.txt` im Request-Log; `/privat/x` mit 200 gecrawlt.
  - [ ] Ignorieren, aber melden: `/robots.txt` und `/privat/x` im Request-Log; `/privat/x` hat Statuscode 200 und Markierung „wäre blockiert“.
  - [ ] Im Listenmodus ist „Ignorieren“ voreingestellt (CRAWL-028).
- **Testfixture:** `crawl-robots`.

### CRAWL-100 Fehlerfälle beim robots.txt-Abruf
- **Priorität:** P0
- **Paritätsbefund M1 (14.10.2026, Befund B-02, K-55):** Die Referenz (Referenzprodukt Free, Standardkonfiguration) crawlt URLs eines Hosts, dessen robots.txt wegen eines Verbindungsfehlers nicht erreichbar ist, trotzdem (`http://localhost:1/` → `Connection Timeout`). Die OS-Voreinstellung „Host als gesperrt behandeln“ bleibt als **bewusste OS-Festlegung** bestehen. Grund: RFC 9309, Abschnitt 2.3.1.4 verlangt bei Server- oder Netzwerkfehlern „complete disallow“ (MUST). Das Paritätsprofil `tests/parity/profiles/parity.osconfig` stellt mit `robots.unreachable_policy = "allow_all"` das Referenzverhalten nach. Diese Profilangleichung ist keine Paritätsabweichung, weil sie eine dokumentierte Option nutzt, die genau dafür vorgesehen ist.
- **Beschreibung:** Verhalten, wenn die robots.txt nicht regulär abrufbar ist. **Die Referenz-Doku sagt hierzu nichts.** Das gesamte Verhalten dieses Eintrags ist eine **OS-Festlegung**, angelehnt an RFC 9309 und Googles veröffentlichte Praxis; es ist per Black-Box-Test gegen die Referenz zu prüfen (Q30). Risiko: Die Referenz crawlt bei 5xx womöglich einfach weiter; dann wäre OpenSpider strenger. Damit Nutzer das Referenzverhalten nachstellen können, ist der Umgang mit Serverfehlern konfigurierbar.
- **Eingaben/Konfiguration:** robots.txt › „Bei nicht erreichbarer robots.txt“ (OS-Erweiterung, Schlüssel `robots.unreachable_policy`): **Host als gesperrt behandeln** (OS-Default) / **Alles erlauben**. Wiederholungen: 2 (OS-Default), Abstand 5 s.
- **Ausgabe:** Hinweis in der Crawl-Übersicht je Host mit Abrufstatus, z. B. „robots.txt: 503 – Host gesperrt“ bzw. „robots.txt: 404 – keine Regeln“; Spalte `robots.txt-Status` (OS-Erweiterung) in der Host-Übersicht.
- **Akzeptanzkriterien:**
  - [ ] 2xx mit Regeln: Regeln gelten (CRAWL-098).
  - [ ] 404, 410, 401, 403 und alle übrigen 4xx außer 429: alles erlaubt; Request-Log zeigt `/seite` angefragt; Hinweis „keine Regeln“.
  - [ ] 500, 503, 429, Timeout, Verbindungsabbruch, DNS-Fehler bei Policy „Host als gesperrt behandeln“: Request-Log zeigt genau 3 Abrufe von `/robots.txt` (1 + 2 Wiederholungen, Abstand ≥ 5 s) und **keinen** Abruf von `/seite`; `/seite` erscheint mit Statuscode 0 und Status „Durch robots.txt blockiert (robots.txt nicht erreichbar)“ im Filter „Durch robots.txt blockiert“.
  - [ ] Liefert die robots.txt beim 2. Versuch 200, gelten deren Regeln und `/seite` wird normal gecrawlt.
  - [ ] Dieselben Fehlerfälle bei Policy „Alles erlauben“: `/seite` wird angefragt; Hinweis „robots.txt nicht erreichbar – ohne Regeln gecrawlt“.
  - [ ] Weiterleitung der robots.txt auf eine Fehlerantwort wird wie diese Fehlerantwort behandelt (`→ 404` = alles erlaubt, `→ 503` = Policy greift); mehr als 5 Weiterleitungen = wie 404.
  - [ ] Leere Datei (200, 0 Bytes): alles erlaubt.
  - [ ] HTML statt robots.txt (200, `text/html`, Soft-404-Seite): wird zeilenweise geparst, enthält keine gültigen Regeln, also alles erlaubt.
  - [ ] Im robots.txt-Modus „Ignorieren“ (CRAWL-099) werden keine dieser Abrufe ausgeführt.
- **Testfixture:** `crawl-robots-errors`: Hosts `r404.site.test`, `r403.site.test`, `r500.site.test`, `r503-once.site.test` (`fail_first_n=1`, dann 200 mit `Disallow: /seite`), `r429.site.test`, `rtimeout.site.test` (`hang`), `rempty.site.test`, `rhtml.site.test`, `rredir404.site.test`, `rredir503.site.test`, je mit `/seite`.

### CRAWL-101 Anzeige blockierter URLs (intern/extern)
- **Priorität:** P1
- **Beschreibung:** Steuert, ob durch robots.txt blockierte URLs in den Tabellen erscheinen.
- **Eingaben/Konfiguration:** robots.txt › „Interne durch robots.txt blockierte URLs anzeigen“ (Standard: an), „Externe durch robots.txt blockierte URLs anzeigen“ (Standard: aus). Beide nur im Modus „Respektieren“ aktiv.
- **Akzeptanzkriterien:**
  - [ ] Standard: intern blockierte URLs erscheinen im Tab „Intern“ mit Statuscode 0; extern blockierte erscheinen nicht (die externe robots.txt wird dafür trotzdem abgerufen, damit der Status bestimmt werden kann – nur wenn externe Links gecrawlt werden).
  - [ ] Externe Option an: extern blockierte URLs erscheinen im Tab „Extern“ mit Statuscode 0.
  - [ ] Interne Option aus: blockierte interne URLs erscheinen nicht; Outlinks auf sie bleiben sichtbar.
  - [ ] Externe Option aus: Die externe URL wird nicht angefragt, wenn ihre robots.txt sie sperrt (Respekt gegenüber Dritten).
- **Testfixture:** `crawl-robots` + `other.test/robots.txt` mit `Disallow: /`.

### CRAWL-102 Eigene robots.txt pro Subdomain und Tester
- **Priorität:** P1
- **Beschreibung:** Für jede Subdomain kann eine eigene robots.txt hinterlegt werden, die statt der Live-Datei gilt – nur für diesen Crawl, ohne die Website zu ändern. Ein Tester prüft einzelne URLs.
- **Eingaben/Konfiguration:** robots.txt › „Eigene robots.txt“: Liste von Subdomains (Hinzufügen/Entfernen), je Subdomain ein Editor (vorbefüllbar mit der Live-Datei über „Live-Datei laden“); Tester-Feld (URL) mit Ergebnis.
- **Ausgabe:** Tester zeigt „Erlaubt“/„Blockiert“, die entscheidende Zeile hervorgehoben und den verwendeten User-Agent.
- **Akzeptanzkriterien:**
  - [ ] Eigene Datei mit `Disallow: /blog/` sperrt `/blog/` beim Crawl, obwohl die Live-Datei es erlaubt.
  - [ ] Subdomains ohne eigene Datei verwenden weiterhin die Live-Datei.
  - [ ] Tester verwendet den in der Konfiguration eingestellten robots-User-Agent; Änderung des UA ändert das Testergebnis sofort.
  - [ ] Eigene Dateien werden im Konfigurationsprofil gespeichert.
  - [ ] Die eigene Datei überschreibt auch das Verhalten aus CRAWL-100 (Live-Datei liefert 500 → eigene Datei gilt).
- **Testfixture:** `crawl-robots`, `crawl-robots-errors/r500`.

---

## J. URL-Umschreibung

Gemeinsame Regeln: Umschreibungen gelten ausschließlich für URLs, die **während des Crawls entdeckt** werden (aus Links, Weiterleitungs-Zielen, Canonicals, Hreflang, Sitemaps). Sie gelten **nicht** für die Start-URL im Spider-Modus und **nicht** für die im Listenmodus hochgeladenen URLs (Referenzverhalten). Links, die aus Listen-URLs heraus entdeckt werden (Listenmodus mit Tiefe ≥ 1), werden dagegen umgeschrieben. Reihenfolge: (1) Parameter entfernen, (2) Regex-Ersetzung, (3) Kleinschreibung, (4) Prozent-Kodierung, danach Normalisierung (CRAWL-003). Die ursprüngliche URL bleibt im Outlink-Datensatz erhalten (Spalte `Original-URL`, OS-Erweiterung).

### CRAWL-103 Parameter entfernen
- **Priorität:** P1
- **Beschreibung:** Liste von Parameternamen, die aus jeder gefundenen URL entfernt werden (z. B. Sitzungs-IDs, Tracking-Parameter).
- **Eingaben/Konfiguration:** URL-Umschreibung › „Parameter entfernen“: eine Zeile pro Parametername (exakte Übereinstimmung, case-sensitiv); Schalter „Alle Parameter entfernen“ (OS-Komfortoption, entspricht Entfernen des gesamten Query-Strings).
- **Akzeptanzkriterien:**
  - [ ] `sid` entfernt: `/a?sid=1&x=2` → `/a?x=2`; `/a?sid=1` → `/a` (kein `?` übrig).
  - [ ] Mehrfach vorkommender Parameter wird überall entfernt.
  - [ ] `utm_source` entfernt nicht `utm_source2`.
  - [ ] Reihenfolge der übrigen Parameter bleibt erhalten.
  - [ ] Fragment bleibt unberührt (wird separat behandelt).
- **Testfixture:** `crawl-rewrite`: Seite mit Links `/a?sid=1&x=2`, `/a?x=2&sid=9`, `/b?sid=1`, `/c?utm_source=x&utm_source2=y`.

### CRAWL-104 Regex-Ersetzung
- **Priorität:** P1
- **Beschreibung:** Liste von Regeln (Regex → Ersetzung), die nacheinander auf jede gefundene URL angewendet werden. Typische Fälle: http→https umschreiben, `www` ergänzen/entfernen, Staging-Links auf Live mappen, Query vollständig entfernen.
- **Eingaben/Konfiguration:** URL-Umschreibung › „Regex ersetzen“: Tabelle (Regex, Ersetzung), Reihenfolge änderbar.
- **Akzeptanzkriterien:**
  - [ ] `http://` → `https://` macht aus jedem http-Link einen https-Link.
  - [ ] `\?.*` → `` (leer) entfernt jeden Query-String.
  - [ ] Rückreferenzen `$1` funktionieren: `(.*)/index\.html$` → `$1/`.
  - [ ] Jede Regel ersetzt alle Vorkommen (global), nicht nur das erste.
  - [ ] Ist das Ergebnis keine gültige URL, bleibt die Original-URL erhalten und eine Warnung wird protokolliert.
  - [ ] Die Start-URL wird nicht umgeschrieben: Start `http://site.test/` mit Regel `http://` → `https://` erzeugt im Request-Log einen Abruf von `http://site.test/`.
  - [ ] Listenmodus: Eine hochgeladene URL `http://site.test/x/index.html` wird unverändert angefragt; bei Tiefe 1 werden die von ihr verlinkten URLs umgeschrieben.
  - [ ] Ungültige Regex wird beim Speichern abgewiesen.
- **Testfixture:** `crawl-rewrite`: Links mit `http://site.test/…`, `/x/index.html`, `/y?foo=bar`; Liste `rewrite-list.txt` mit `http://site.test/x/index.html`.

### CRAWL-105 Gefundene URLs kleinschreiben
- **Priorität:** P2
- **Beschreibung:** Konvertiert Pfad und Query aller gefundenen URLs in Kleinbuchstaben – für Server, die Groß-/Kleinschreibung ignorieren und so Duplikate erzeugen.
- **Eingaben/Konfiguration:** URL-Umschreibung › „Alle gefundenen URLs kleinschreiben“ (Standard: aus).
- **Akzeptanzkriterien:**
  - [ ] `/Produkt/ABC?Farbe=Rot` → `/produkt/abc?farbe=rot`; `/produkt/abc` wird danach nur einmal gecrawlt.
  - [ ] Prozent-Escapes bleiben in Großbuchstaben (`%C3%A9` bleibt, sofern Kodierungsmodus Großbuchstaben).
- **Testfixture:** `crawl-rewrite/case.html`.

### CRAWL-106 Prozent-Kodierungsmodus
- **Priorität:** P2
- **Beschreibung:** Legt fest, ob Hex-Ziffern in Prozent-Escapes groß (Standard, `%C3%A9`) oder klein (`%c3%a9`) geschrieben werden – für Server, die nur eine Schreibweise akzeptieren und sonst weiterleiten oder Fehler liefern.
- **Eingaben/Konfiguration:** URL-Umschreibung › „Prozent-Kodierung“: Großbuchstaben (Standard) / Kleinbuchstaben / Unverändert (so wie im Quelltext).
- **Akzeptanzkriterien:**
  - [ ] Großbuchstaben: `/caf%c3%a9` wird als `/caf%C3%A9` angefragt.
  - [ ] Kleinbuchstaben: umgekehrt.
  - [ ] Unverändert: genau die Schreibweise des Quelltexts wird angefragt.
  - [ ] Alte Profile ohne diese Einstellung laden mit „Großbuchstaben“ (Referenz-Fix).
- **Testfixture:** `crawl-rewrite/encoding.html`; Server antwortet auf `%c3%a9` mit 301 auf `%C3%A9`.

### CRAWL-107 Testfeld für Umschreibungen
- **Priorität:** P1
- **Beschreibung:** Im Umschreibungsdialog kann eine Beispiel-URL eingegeben werden; das Ergebnis aller aktiven Umschreibungen wird sofort angezeigt.
- **Eingaben/Konfiguration:** Feld „Test-URL“.
- **Ausgabe:** „Umgeschriebene URL“ und Zwischenergebnisse je Schritt.
- **Akzeptanzkriterien:**
  - [ ] Ergebnis aktualisiert sich bei jeder Änderung einer Regel ohne Speichern.
  - [ ] Das Testfeld nutzt exakt dieselbe Funktion wie die Engine (gemeinsamer Code in `os-url`; Unit-Test vergleicht beide).
- **Testfixture:** Unit-Tests in `os-url` mit den Fällen aus CRAWL-103–106.

---

## K. Bereichssteuerung

### CRAWL-108 CDNs als intern behandeln
- **Priorität:** P1
- **Beschreibung:** Liste von Domains oder Domain+Pfad-Präfixen, die wie interne URLs behandelt werden (in Tab „Intern“, Links werden verfolgt), z. B. ein CDN für Bilder oder ein Unterordner einer anderen Domain.
- **Eingaben/Konfiguration:** Konfiguration › CDNs: eine Zeile pro Eintrag (`cdn.other.test` oder `other.test/assets/`).
- **Akzeptanzkriterien:**
  - [ ] Eintrag `cdn.other.test`: Bilder von dort erscheinen unter „Intern › Bilder“.
  - [ ] Eintrag `other.test/assets/`: `other.test/assets/a.css` intern, `other.test/blog/` extern.
  - [ ] HTML-Seiten auf CDN-Hosts werden wie interne Seiten geparst und ihre Links verfolgt.
  - [ ] Vergleich ist case-insensitiv für Host, case-sensitiv für Pfad; Schema wird ignoriert.
- **Testfixture:** `crawl-cdn`: `site.test` bindet `cdn.other.test/img.png`, `other.test/assets/a.css`, verlinkt `other.test/blog/` und `cdn.other.test/seite.html` (mit Link auf `cdn.other.test/seite2.html`).

### CRAWL-109 Include-Regeln (Regex)
- **Priorität:** P0
- **Beschreibung:** Liste von Regex-Mustern. Ist sie nicht leer, werden nur URLs gecrawlt, die auf mindestens ein Muster passen. Die Start-URL wird immer gecrawlt; damit ein Include-Crawl in Gang kommt, muss sie auf passende URLs verlinken.
- **Eingaben/Konfiguration:** Konfiguration › Include: eine Regex pro Zeile.
- **Abgleichsemantik:** Die Referenz-Doku verlangt für Include ausdrücklich, dass das Muster die **gesamte** URL abdeckt (Teilstücke müssen mit `.*` eingerahmt werden). OpenSpider übernimmt das als **Vollübereinstimmung** und wendet dieselbe Semantik auf Exclude an (CRAWL-110), damit beide Listen gleich gelesen werden. Die Exclude-Beispiele der Referenz-Doku lassen sich ebenfalls als Vollübereinstimmung lesen, sind in verkürzten Wiedergaben aber mehrdeutig – Q25 hält die Black-Box-Bestätigung für beide Listen fest. Ein Schalter „Teilübereinstimmung genügt“ (OS-Erweiterung, Schlüssel `scope.regex_partial_match`, Standard: aus) erlaubt die Suchsemantik für Nutzer, die sie bevorzugen; er gilt für Include und Exclude gemeinsam.
- **Akzeptanzkriterien:**
  - [ ] Abgeglichen wird gegen die vollständige, prozentkodierte, umgeschriebene URL (inkl. Schema, Host, Query), so wie sie in `URL-kodierte Adresse` (CRAWL-003) steht.
  - [ ] Vollübereinstimmung: Muster `.*/blog/.*` passt auf `https://site.test/blog/a`; Muster `/blog/` passt auf **keine** URL; Muster `https://site\.test/blog/a` passt nur auf genau diese URL, nicht auf `https://site.test/blog/a?x=1`.
  - [ ] Mit `scope.regex_partial_match = true` passt `/blog/` auf `https://site.test/blog/a` und `https://site.test/blog/a?x=1`.
  - [ ] Muster `.*/blog/.*`: `/blog/a`, `/blog/b` gecrawlt, `/shop/x` nicht; `/shop/x` erscheint aber als Outlink der Startseite (ohne Statuscode).
  - [ ] Start-URL `/` passt nicht auf `.*/blog/.*`, wird aber gecrawlt.
  - [ ] Include wirkt auch auf Ressourcen: `/img/a.png` wird bei Muster `.*/blog/.*` nicht angefragt.
  - [ ] Im Listenmodus werden nicht passende Listen-URLs vor dem Start entfernt und im Upload-Dialog unter `Durch Include entfernt` gezählt.
  - [ ] Leere Zeilen werden ignoriert; Groß-/Kleinschreibung wird beachtet (`/Blog/c` passt nicht auf `.*/blog/.*`), `(?i).*/blog/.*` passt auch auf `/Blog/c`.
  - [ ] Ein Muster, das nach dem Crawl auf keine URL gepasst hat, wird in der Crawl-Übersicht als „Include-Zeile n ohne Treffer“ gemeldet (Hilfe bei vergessenem `.*`).
- **Testfixture:** `crawl-include-exclude`: `/` verlinkt `/blog/a`, `/blog/a?x=1`, `/blog/b`, `/shop/x`, `/Blog/c`; `/blog/a` bindet `/img/a.png`.

### CRAWL-110 Exclude-Regeln (Regex)
- **Priorität:** P0
- **Beschreibung:** Liste von Regex-Mustern. URLs, die auf ein Muster passen, werden nicht angefragt und erscheinen nicht in den Tabellen (wohl aber als Outlinks). Exclude hat Vorrang vor Include. Die Start-URL ist ausgenommen.
- **Eingaben/Konfiguration:** Konfiguration › Exclude: eine Regex pro Zeile. Abgleichsemantik wie CRAWL-109 (Vollübereinstimmung, gemeinsamer Schalter für Teilübereinstimmung).
- **Akzeptanzkriterien:**
  - [ ] `.*\.pdf` schließt `https://site.test/handbuch.pdf` aus, aber nicht `https://site.test/handbuch.pdf?v=2` (Vollübereinstimmung endet am Ende der URL).
  - [ ] `.*[?&]sortierung=.*` schließt `/liste?sortierung=preis` und `/liste?seite=2&sortierung=preis` aus, nicht `/liste?seite=2`.
  - [ ] `.*/artikel/[0-9]{4}/.*` schließt `/artikel/2024/titel` aus, nicht `/artikel/24/titel`.
  - [ ] `https://site\.test/kalender/.*` schließt den gesamten Kalender-Ordner aus, aber nicht `https://blog.site.test/kalender/x`.
  - [ ] Abgleich gegen die kodierte URL: Ein Link auf `/a b` (Leerzeichen) wird durch `.*%20.*` ausgeschlossen, nicht durch `.* .*`; ein Link auf `/über` durch `.*%C3%BC.*`.
  - [ ] Ohne `.*` wirkt ein Teilmuster nicht: `\.pdf` schließt nichts aus (außer `scope.regex_partial_match = true`).
  - [ ] URL, die sowohl Include als auch Exclude erfüllt, wird nicht gecrawlt.
  - [ ] Ein Weiterleitungsziel, das ausgeschlossen ist, wird nicht angefragt (CRAWL-014).
  - [ ] Exclude-Treffer werden pro Crawl gezählt (Crawl-Übersicht „Durch Exclude übersprungen“).
  - [ ] Exclude kann während einer Pause geändert werden und wirkt auf alle noch nicht abgerufenen URLs der Warteschlange (sie werden entfernt).
- **Testfixture:** `crawl-include-exclude`: zusätzlich `/handbuch.pdf`, `/handbuch.pdf?v=2`, `/liste?sortierung=preis`, `/liste?seite=2&sortierung=preis`, `/liste?seite=2`, `/artikel/2024/titel`, `/artikel/24/titel`, `/kalender/2025-01`, `blog.site.test/kalender/x`, `/a b`, `/über`.

### CRAWL-111 Regex-Tester für Include/Exclude
- **Priorität:** P1
- **Beschreibung:** In den Include-/Exclude-Dialogen kann eine Test-URL eingegeben werden; angezeigt wird, ob und durch welche Zeile sie ein-/ausgeschlossen wird.
- **Eingaben/Konfiguration:** Feld „Test-URL“.
- **Ausgabe:** „Eingeschlossen“/„Ausgeschlossen“/„Nicht eingeschlossen“ und Nummer der passenden Zeile.
- **Akzeptanzkriterien:**
  - [ ] Der Tester kodiert die Eingabe wie die Engine, bevor er abgleicht (Eingabe `https://site.test/a b` passt auf `.*%20.*`).
  - [ ] Der Tester verwendet dieselbe Abgleichsemantik wie die Engine (Vollübereinstimmung bzw. Teilübereinstimmung laut Schalter) und zeigt bei einem Muster, das nur als Teilstück passen würde, den Hinweis „passt nur teilweise – `.*` ergänzen?“.
  - [ ] Syntaxfehler in einer Zeile werden zeilengenau markiert; die übrigen Zeilen werden trotzdem getestet.
- **Testfixture:** Unit-Tests in `os-url`.

---

## L. Geschwindigkeit, User-Agent, Header

### CRAWL-112 Parallele Threads
- **Priorität:** P0
- **Beschreibung:** Anzahl gleichzeitig laufender Abrufe.
- **Eingaben/Konfiguration:** Konfiguration › Geschwindigkeit › „Max. Threads“ (Standard: 5; Referenz-Default; Bereich 1–200, OS-Grenze). Zusätzlich OS-Erweiterung „Max. gleichzeitige Verbindungen pro Host“ (Standard: = Threads). Diese Grenze zählt gleichzeitige Anfragen an einen Host; wie viele TCP-Verbindungen dafür geöffnet werden, regelt CRAWL-151 (Nachtrag 11.11.2026).
- **Akzeptanzkriterien:**
  - [ ] Threads 1: Fixture-Server sieht nie mehr als 1 gleichzeitige Anfrage.
  - [ ] Threads 5: höchstens 5 gleichzeitige Anfragen, bei ausreichend Arbeit mindestens 4 im Mittel (Auslastungstest mit 200 ms Verzögerung je Seite, 100 Seiten: Dauer ≤ 100 × 0,2 / 5 × 1,3 s).
  - [ ] Änderung während des Crawls wirkt innerhalb von 2 s ohne Neustart.
  - [ ] Ab 20 Threads zeigt die Oberfläche einen Hinweis zur Serverlast.
- **Testfixture:** `crawl-site-100` mit `delay_ms=200`; Server zählt gleichzeitige Verbindungen.

### CRAWL-113 Maximale URLs pro Sekunde
- **Priorität:** P0
- **Beschreibung:** Drosselt die Anfragerate unabhängig von der Thread-Zahl.
- **Eingaben/Konfiguration:** Geschwindigkeit › „Max. URLs/s begrenzen“ (Standard: aus) + Wert (Dezimalzahl, z. B. 0,5 = eine Anfrage alle 2 s).
- **Akzeptanzkriterien:**
  - [ ] 2,0 URLs/s, 20 Seiten: Gesamtdauer ≥ 9,5 s; in keinem 1-s-Fenster mehr als 2 Requestanfänge (Token-Bucket ohne Burst > 1; OS-Festlegung).
  - [ ] 0,5 URLs/s: Abstand zwischen Requests ≥ 2 s.
  - [ ] Die Grenze gilt für alle Requests einschließlich Ressourcen und externer URLs; robots.txt-Abrufe zählen mit (OS-Festlegung).
  - [ ] Im JS-Modus zählen nur Engine-Abrufe, nicht die vom Browser nachgeladenen Ressourcen (diese werden aber ebenfalls durch ein eigenes Limit gedrosselt: gleiche Rate × 10; OS-Default).
  - [ ] Statusleiste zeigt die tatsächlich erreichte Rate (gleitender Mittelwert über 10 s).
- **Testfixture:** `crawl-site-100` (Request-Log mit Zeitstempeln).

### CRAWL-114 User-Agent und Voreinstellungen
- **Priorität:** P0
- **Beschreibung:** Der HTTP-User-Agent ist frei wählbar oder aus Voreinstellungen. Getrennt davon wird das Token festgelegt, unter dem robots.txt-Gruppen und agentenspezifische Meta-Robots ausgewertet werden.
- **Eingaben/Konfiguration:** Konfiguration › User-Agent: Voreinstellung (Liste), Feld „HTTP-User-Agent“, Feld „robots.txt-User-Agent“ (Token). Voreinstellungen mindestens: OpenSpider (Standard: `Mozilla/5.0 (compatible; OpenSpider/<Version>; +https://…)`, Token `OpenSpider`), Googlebot Smartphone, Googlebot Desktop, Googlebot Image, Googlebot News, Googlebot Video, Google-InspectionTool, Google-Extended (nur Token), Bingbot Mobil, Bingbot Desktop, Yandex, Baiduspider, DuckDuckBot, Applebot, GPTBot, ClaudeBot, PerplexityBot, Chrome Desktop, Chrome Mobil, Safari iPhone, Firefox, Edge, Benutzerdefiniert. Die Liste liegt als Datendatei vor und kann ohne Code-Änderung aktualisiert werden. [M4] **KI-Crawler aus dem Katalog (übernommen aus 08):** Ab M4 werden die Voreinstellungen für KI-Crawler aus dem AI-Crawler-Katalog AI-120 (`resources/ai/ai-crawlers.json`) gespeist: zusätzlich zu den festen Einträgen oben erscheint jeder nicht veraltete Katalogeintrag der Kategorien `search` und `user-fetch` als Voreinstellung (HTTP-User-Agent = `ua_example`, robots-Token = `token`), gruppiert unter „KI-Crawler“; feste Einträge mit einem Katalog-Token (GPTBot, ClaudeBot, PerplexityBot, Applebot, Google-Extended) übernehmen ihre Werte aus dem Katalog und erscheinen nicht doppelt. Benutzereinträge des Katalogs (AI-120) erscheinen ebenfalls, wenn sie diese Kategorien haben.
- **Akzeptanzkriterien:**
  - [ ] `/echo-headers` zeigt exakt den eingestellten UA-String.
  - [ ] Bei Voreinstellung „Googlebot Smartphone“ wird als robots-Token `Googlebot` verwendet; die Gruppe `User-agent: Googlebot` der Fixture greift.
  - [ ] Ein frei eingegebener UA ohne gesetztes Token verwendet das Token `*`-Fallback und eine Warnung erscheint. Ohne explizites Token gilt bei Voreinstellungen deren Token aus der Datendatei (nie die Kennung der Voreinstellung, K-29).
  - [ ] Derselbe UA wird für Rendering, Formular-Login und Sitemaps verwendet.
  - [ ] Chrome-Version in Browser-Voreinstellungen entspricht der mitgelieferten Chromium-Version.
  - [ ] [M4] Die Menge der KI-Crawler-Voreinstellungen ist gleich {nicht veraltete `search`- und `user-fetch`-Tokens des Katalogs} ∪ {`GPTBot`, `ClaudeBot`, `Google-Extended`} (Gleichheitstest gegen `ai-crawlers.json`, Gegenstück in AI-120); veraltete Einträge (z. B. `anthropic-ai`, `Google-NotebookLM`) erscheinen nicht. Ein im Katalog ergänzter `search`-Eintrag erscheint nach Neustart ohne Code-Änderung; Voreinstellung `OAI-SearchBot` sendet den `ua_example` des Katalogs und wertet die robots.txt-Gruppe `User-agent: OAI-SearchBot` aus. Nachtrag 25.11.2026: Voreinstellungen ohne `ua_example` und die Unabhängigkeit vom Schalter „KI (Vorschau)“ regelt AI-120 (Nachtrag 25.11.2026).
- **Testfixture:** `crawl-http-basic/echo-headers`, `crawl-robots` (Googlebot-Gruppe); [M4] `crawl-robots` um eine Gruppe `User-agent: OAI-SearchBot` erweitert, Test-Katalog mit zusätzlichem `search`-Eintrag.

### CRAWL-115 Eigene HTTP-Request-Header
- **Priorität:** P1
- **Beschreibung:** Beliebige zusätzliche Request-Header (Name/Wert) werden jeder Anfrage hinzugefügt, z. B. Bot-Authentifizierung, Bypass-Tokens, `Referer`, `Cookie`, `X-Forwarded-For`. Voreinstellungen für häufige Header-Namen (u. a. `Accept-Language`, `Cookie`, `Referer`, `Authorization`, Header-Namen für Bot-Authentifizierung von Shop-Plattformen und Web-Bot-Auth-Signaturen) erleichtern die Eingabe.
- **Eingaben/Konfiguration:** Konfiguration › HTTP-Header: Tabelle (Name, Wert); optional Einschränkung auf Host (OS-Erweiterung, Standard: alle Hosts der Crawl-Domain; extern: nicht senden).
- **Akzeptanzkriterien:**
  - [ ] `/echo-headers` enthält jeden konfigurierten Header genau einmal.
  - [ ] Ein eigener `User-Agent`-Eintrag wird abgewiesen mit Hinweis auf CRAWL-114.
  - [ ] Ein eigener `Cookie`-Header wird mit Cookies aus dem Cookie-Speicher zusammengeführt (nicht überschrieben).
  - [ ] Header mit Zeilenumbrüchen im Wert werden abgewiesen (Header-Injection).
  - [ ] Standardmäßig werden eigene Header nicht an externe Hosts gesendet (Schutz von Tokens; OS-Festlegung, siehe Q).
  - [ ] Der Renderer sendet dieselben Header.
  - [ ] [P2] Die Voreinstellungsliste enthält die Header-Namen der Web-Bot-Authentifizierung, mit der Shopify verifizierten Crawlern Zugriff gewährt (Referenzstand): `Signature`, `Signature-Input` und `Signature-Agent` (Namen nach HTTP Message Signatures, RFC 9421, und dem Web-Bot-Auth-Entwurf; die Referenz-Release-Notes nennen die Namen nicht, Abgleich Q38). Die Auswahl der Voreinstellung legt alle drei Zeilen mit leerem Pflicht-Wert an; `/echo-headers` zeigt danach alle drei Header mit den eingetragenen Werten, ein externer Host keinen.
- **Klarstellung 28.12.2026 (Festlegung des Orchestrators) – fremde Hosts:** Die Regel „extern: nicht senden“ gilt für jeden Abruf des Programms: Seiten, Ressourcen, externe Prüfungen, robots.txt, Sitemaps, verfolgte Canonicals, llms.txt, das Live-Bild und die Anmeldung einer Ressource im Rendering. Bei Weiterleitungen wird jeder Sprung neu beurteilt.
  1. Intern ist, was zur Crawl-Domain gehört; es zählt der Host, nicht der Startordner (CRAWL-009). Im Listenmodus sind es die Hosts der Liste (CRAWL-028); dazu zählt auch der Host einer Sitemap, die der Nutzer selbst als Quelle der Liste angibt (CRAWL-027).
  2. CDN-Einträge (CRAWL-108) zählen als intern, ein Eintrag mit Pfad nur für URLs unter diesem Pfad. Die robots.txt des CDN-Hosts liegt außerhalb und bekommt dann keine eigenen Header.
  3. Die Angabe eines Hosts schränkt nur ein. Nennt sie einen externen Host, wird der Header dort trotzdem nicht gesendet.
  - [ ] robots.txt, Sitemap, Link, Bild und Canonical auf einem fremden Host: kein eigener Header; dieselben Abrufe auf dem gecrawlten Host: jeder Header genau einmal.
  - [ ] Weiterleitung intern → extern → intern, auch bei robots.txt und Sitemap: Nur die internen Stationen erhalten die Header.
- **Testfixture:** `crawl-http-basic/echo-headers`, `other.test/echo-headers`.

### CRAWL-116 Accept-Language
- **Priorität:** P1
- **Beschreibung:** Sprach-Header für sprachabhängig ausliefernde Websites. Standardmäßig wird kein `Accept-Language` gesendet (wie Googlebot); er kann über eine Voreinstellung gesetzt werden.
- **Eingaben/Konfiguration:** HTTP-Header › Voreinstellung „Accept-Language“ mit Auswahlliste gängiger Sprach-Tags (z. B. `de-DE,de;q=0.9`) oder freiem Wert.
- **Akzeptanzkriterien:**
  - [ ] Ohne Konfiguration enthält `/echo-headers` keinen `Accept-Language`.
  - [ ] Mit `de-DE` liefert die Fixture-Route `/lang` die deutsche Fassung (Titel „Startseite“), sonst die englische („Home“).
  - [ ] Im Rendering wird die Browsersprache (`navigator.language`) passend gesetzt.
- **Klarstellung 28.12.2026:** Bei Abrufen ohne Browser gilt der Wert wie ein eigener Header und wird nicht an fremde Hosts gesendet (CRAWL-115, Klarstellung vom selben Tag). Im Rendering ist er die Sprache des Browsers: Wie in jedem Browser geht er an alle Hosts, von denen die Seite etwas lädt.
- **Testfixture:** `crawl-http-basic/lang` (wählt Inhalt anhand `Accept-Language`).

---

## M. Authentifizierung und Proxy

### CRAWL-117 Standard-Authentifizierung: Basic
- **Priorität:** P0
- **Beschreibung:** HTTP-Basic-Authentifizierung. Erhält die Engine 401 mit `WWW-Authenticate: Basic`, fragt die Oberfläche nach Zugangsdaten (Dialog mit Host und Realm) – oder verwendet vorab hinterlegte Daten.
- **Eingaben/Konfiguration:** Konfiguration › Authentifizierung › Standardbasiert: Tabelle (URL-Präfix bzw. Host, Benutzername, Passwort); Schalter „Bei Bedarf nachfragen“ (Standard: an; im Headless-Betrieb aus).
- **Akzeptanzkriterien:**
  - [ ] Mit hinterlegten Daten: geschützte Seite liefert 200; die Zugangsdaten werden nur an den passenden Host gesendet, nie an andere Hosts oder nach einer Weiterleitung auf einen fremden Host.
  - [ ] Ohne Daten und mit Nachfragen: Crawl pausiert die betroffenen URLs, Dialog erscheint einmal pro Host/Realm; nach Eingabe werden alle wartenden URLs fortgesetzt; „Abbrechen“ speichert die 401-Antworten.
  - [ ] Headless ohne Daten: 401 wird gespeichert, kein Blockieren.
  - [ ] Benutzernamen und Passwörter mit Nicht-ASCII-Zeichen werden UTF-8-kodiert (Referenz-Fix).
  - [ ] Passwörter werden im Betriebssystem-Schlüsselbund gespeichert, nicht im Klartext im Profil.
  - [ ] Basic-Daten werden über unverschlüsseltes HTTP nur nach Bestätigung gesendet (OS-Festlegung).
- **Testfixture:** `crawl-auth`: `basic.site.test` (Realm „Test“, Benutzer `prüfer`/`geheim`), Weiterleitung von dort auf `other.test/echo-headers`.

### CRAWL-118 Standard-Authentifizierung: Digest
- **Priorität:** P1
- **Beschreibung:** HTTP-Digest nach RFC 7616 (MD5, SHA-256, `qop=auth`).
- **Eingaben/Konfiguration:** wie CRAWL-117 (Verfahren wird aus der Server-Challenge erkannt).
- **Akzeptanzkriterien:**
  - [ ] Digest MD5 und SHA-256 mit `qop=auth` liefern 200.
  - [ ] Nonce-Wiederverwendung mit `nc`-Zähler; `stale=true` führt zu einem neuen Versuch ohne Nutzerabfrage.
- **Testfixture:** `crawl-auth`: `digest-md5.site.test`, `digest-sha256.site.test`.

### CRAWL-119 NTLM und Negotiate/Kerberos
- **Priorität:** P2
- **Beschreibung:** Für Intranet-Sites. Die öffentliche Referenzdoku nennt nur Basic, Digest und Formular-Login; NTLM/Negotiate ist eine OpenSpider-Erweiterung für Unternehmensumgebungen.
- **Eingaben/Konfiguration:** wie CRAWL-117, zusätzlich Feld „Domäne“ (NTLM); Schalter „Anmeldedaten des angemeldeten Benutzers verwenden“ (Negotiate; Windows: SSPI, macOS: GSS-API mit vorhandenem Kerberos-Ticket). Das Verfahren wird aus der `WWW-Authenticate`-Challenge gewählt; bietet der Server mehrere an, gilt die Reihenfolge Negotiate > NTLM > Digest > Basic (OS-Festlegung).
- **Ausgabe:** Spalte `Auth-Verfahren` (OS-Erweiterung, Detailbereich HTTP-Header): `Basic`, `Digest`, `NTLM`, `Negotiate` bzw. leer.
- **Akzeptanzkriterien:**
  - [ ] NTLMv2-Handshake (Typ-1 → Typ-2 → Typ-3) gegen den Fixture-Server liefert 200; alle drei Nachrichten laufen über **dieselbe** TCP-Verbindung (Verbindungs-ID im Request-Log identisch).
  - [ ] Falsches Passwort → 401 wird gespeichert, kein Endlos-Wiederholen (höchstens 1 Handshake je URL); im Nachfrage-Modus erscheint der Zugangsdaten-Dialog einmal je Host.
  - [ ] Nach erfolgreichem Handshake werden weitere URLs desselben Hosts auf der authentifizierten Verbindung ohne erneuten Handshake abgerufen, solange die Verbindung offen ist (Request-Log: 10 Seiten = 1 Handshake bei 1 Thread).
  - [ ] Server bietet `Negotiate, NTLM` an, Schalter „angemeldeter Benutzer“ aus und NTLM-Daten hinterlegt: NTLM wird verwendet.
  - [ ] NTLMv1 wird nicht angeboten (Sicherheit); ein Server, der nur v1 akzeptiert, liefert 401.
  - [ ] Negotiate/Kerberos: manueller Test gegen eine Windows-Domäne nach Checkliste im Testplan (nicht automatisierbar) – Ergebnis 200 auf einer IIS-Seite mit „Windows-Authentifizierung“.
- **Testfixture:** `crawl-auth`: `ntlm.site.test` (Fixture implementiert NTLMv2-Server-Seite mit festem Benutzer `DOM\\prüfer`, verlangt Verbindungs-Persistenz), `ntlm-v1only.site.test`, `multi-auth.site.test` (`WWW-Authenticate: Negotiate` und `NTLM`).

### CRAWL-120 Formularbasierte Anmeldung (eingebetteter Browser)
- **Priorität:** P1
- **Beschreibung:** Für Login-Formulare: Der Nutzer öffnet die Login-Seite in einem eingebetteten Browserfenster und meldet sich manuell an. Die entstandenen Cookies sowie Local-/Session-Storage werden übernommen und für den Crawl verwendet (bei JS-Rendering auch im Renderer).
- **Eingaben/Konfiguration:** Authentifizierung › Formularbasiert: Tabelle (Login-URL, Status, Zeitpunkt der Anmeldung, Anzahl Cookies), „Hinzufügen“ öffnet den eingebetteten Browser mit der eingegebenen Login-URL; der Browser nutzt den konfigurierten User-Agent und Proxy. „OK“ im Browserfenster übernimmt den Zustand, „Abbrechen“ verwirft ihn. Zusätzlich Liste „Sitzungsschutz-Muster“ (OS-Erweiterung, siehe unten).
- **Ausgabe:** Status je Eintrag („Angemeldet, n Cookies“, „Abgelaufen“ – sobald das früheste Ablaufdatum der übernommenen Cookies überschritten ist, „Sitzung im Crawl verloren“).
- **Sitzungsschutz (eigene Herleitung):** Ein angemeldeter Crawler verhält sich wie ein Nutzer, der nacheinander jeden Link anklickt. Links, die eine Zustandsänderung auslösen (Abmelden, Löschen, Freigeben, Konto-Aktionen), werden dadurch tatsächlich ausgeführt – je nach Anwendung mit Datenverlust oder Sitzungsende. OpenSpider schützt deshalb aktiv statt nur zu warnen: Beim Hinzufügen einer Formular-Anmeldung wird die Liste „Sitzungsschutz-Muster“ vorbefüllt und als Exclude-Regeln (Vollübereinstimmung, `(?i)`) wirksam, solange mindestens eine Formular-Anmeldung aktiv ist. Vorbefüllung (OS-Liste, editierbar): `(?i).*(log-?out|sign-?out|abmelden|ausloggen).*`, `(?i).*(delete|remove|loeschen|löschen|entfernen).*`, `(?i).*/(admin|wp-admin|backend)/.*`, `(?i).*[?&](action|do)=(delete|remove|logout).*`.
- **Akzeptanzkriterien:**
  - [ ] Nach Login auf `form.site.test/login` liefert `/mitglieder/` im Crawl 200 statt 302 auf `/login`.
  - [ ] Local Storage und Session Storage aus dem Login werden beim Rendern wiederhergestellt: `/mitglieder/app` zeigt im gerenderten Titel „Token ok“.
  - [ ] Sitzungsschutz aktiv (Standard): `/logout` und `/konto/loeschen?id=1` erscheinen nicht im Request-Log; die Crawl-Übersicht zählt sie unter „Durch Sitzungsschutz übersprungen“; die Sitzung bleibt bis zum Crawl-Ende gültig (letzte gecrawlte `/mitglieder/`-Seite liefert 200).
  - [ ] Sitzungsschutz vom Nutzer geleert: vor dem Start erscheint eine Bestätigungsabfrage, die die Gefahr in einem Satz benennt; nach Bestätigung wird `/logout` angefragt und Folgeseiten liefern 302 auf `/login`.
  - [ ] Erkennt die Engine während des Crawls, dass die Sitzung verloren ging (≥ 3 Antworten mit Weiterleitung auf die Login-URL), meldet die Statusleiste „Sitzung verloren“ und der Eintrag erhält den Status „Sitzung im Crawl verloren“; der Crawl läuft weiter (OS-Festlegung).
  - [ ] Zwei-Faktor-Anmeldungen funktionieren, weil der Nutzer selbst im Browser handelt (Fixture `/login-2fa` mit festem Code).
  - [ ] Die übernommenen Cookies werden im Konfigurationsprofil nicht im Klartext gespeichert (nur über Auth-Profil OUT-223).
- **Testfixture:** `crawl-auth`: `form.site.test` mit `/login` (Formular, setzt Session-Cookie und `localStorage.token`), `/login-2fa`, `/mitglieder/` (prüft Cookie, verlinkt `/logout`, `/konto/loeschen?id=1` und 20 Unterseiten), `/mitglieder/app` (prüft Token per JS), `/logout` (löscht Session).

### CRAWL-121 Authentifizierungsprofile (verschlüsselt)
- **Priorität:** P1
- **Verweis:** siehe OUT-223 (führend). Crawl-seitig gilt nur, dass ein importiertes Profil dieselben Zugangsdaten und Formular-Cookies liefert wie die interaktive Konfiguration (CRAWL-117 ff.).

### CRAWL-122 Proxy
- **Priorität:** P1
- **Beschreibung:** Alle Netzwerkzugriffe der App laufen über eine app-weite Proxy-Einstellung: Crawl (einschließlich Renderer, robots.txt und Sitemaps), API-Integrationen, Update-Prüfung sowie Google- und E-Mail-Versand. Dieser Eintrag ist führend für den Proxy; OUT-269 (App-Einstellung) und INTEG-016 (API-Verbindungen) verweisen hierher. Zusätzliche vertrauenswürdige Zertifikate für TLS-inspizierende Proxys: CRAWL-023/OUT-270.
- **Paritätsabgleich (bewusste Abweichungen):** Die Referenz unterstützt genau **einen** Proxy-Server, **keine Ausnahmen** (entweder läuft der gesamte Verkehr über den Proxy oder keiner) und übernimmt Änderungen erst nach einem **Neustart der App**. OpenSpider ist eine Obermenge: Die Referenz-Konfiguration (ein HTTP-Proxy, keine Ausnahmen) ist vollständig abbildbar; zusätzlich gibt es SOCKS5, Ausnahmeliste, System-Proxy und Wirksamkeit ohne Neustart. Keine Referenz-Funktion fehlt.
- **Eingaben/Konfiguration:** Einstellungen › Proxy, Modus: **System-Proxy verwenden** (Standard; OS-Erweiterung, übernimmt die Proxy-Einstellung des Betriebssystems), **Kein Proxy**, **Manuell**: Typ (HTTP, HTTPS, SOCKS5; SOCKS5 = OS-Erweiterung), Host, Port, optional Benutzername/Passwort (Schlüsselbund, OUT-225), Ausnahmeliste (OS-Erweiterung, Standard leer). Genau ein manueller Proxy (wie Referenz). App-Einstellung, nicht Teil des Crawl-Profils (CRAWL-132). Wirksam ab dem nächsten Crawl-Start bzw. der nächsten API-/Update-Anfrage (kein App-Neustart nötig, OS-Festlegung); ein laufender oder pausierter Crawl behält den Proxy, mit dem er gestartet wurde.
- **Akzeptanzkriterien:**
  - [ ] Manueller Proxy: Fixture-Proxy protokolliert jede Anfrage; Ziel-Fixture sieht die Proxy-IP.
  - [ ] HTTPS über HTTP-Proxy nutzt `CONNECT`.
  - [ ] Proxy-Authentifizierung (Basic) funktioniert; falsche Daten → Status „Proxy-Authentifizierung fehlgeschlagen“ (407) je URL.
  - [ ] Hosts in der Ausnahmeliste werden direkt angesprochen.
  - [ ] Proxy nicht erreichbar → klarer Fehler vor dem Start (Verbindungstest), nicht Tausende „Keine Antwort“-Zeilen.
  - [ ] Proxy-Änderung während eines pausierten Crawls: „Fortsetzen“ nutzt weiterhin den alten Proxy; ein neu gestarteter Crawl nutzt den neuen (Fixture-Proxy-Log), ohne dass die App neu gestartet wurde.
  - [ ] Paritätskonfiguration (HTTP-Proxy, leere Ausnahmeliste): ausnahmslos jede Anfrage einschließlich robots.txt, Sitemaps und Renderer-Ressourcen erscheint im Proxy-Log.
  - [ ] App-weit: Bei manuellem Proxy erscheinen auch Anfragen an den Mock-API-Server (Integrationen) und an den Mock-Update-Server im Proxy-Log.
  - [ ] System-Proxy (Standard): Ist im Betriebssystem kein Proxy gesetzt, gehen Anfragen direkt; ist einer gesetzt, laufen sie über ihn (Test je Plattform mit simulierter Systemeinstellung).
  - [ ] [P2] PAC-Dateien der Systemeinstellung werden ausgewertet (macOS/Windows).
- **Testfixture:** `crawl-proxy`: Fixture-Proxy (HTTP CONNECT, SOCKS5, Basic-Auth) in `os-testsite`; Mock-API- und Mock-Update-Server hinter demselben Proxy.

### CRAWL-123 Host-Auflösung überschreiben
- **Priorität:** P1
- **Beschreibung:** Zuordnung Hostname → IP-Adresse, die die DNS-Auflösung ersetzt (wie ein Eintrag in der Hosts-Datei). Nutzen: Staging-Server unter der Live-Domain crawlen; Grundlage aller Fixture-Tests mit `.test`-Domains. Die Zuordnung gilt nicht nur für Crawler und Renderer, sondern im Testbetrieb auch für die HTTP-Clients der API-Integrationen (`os-integrations`, ab M4 `os-ai`, ab M5 DataForSEO), damit deren Mocks unter `.test`-Hostnamen erreichbar sind (übernommen aus 08, Konventionen „Hostnamen im Test“). „Testbetrieb“ heißt: Test-/Debug-Build oder Flag `--allow-api-override` (INTEG-019); in Release-Builds ohne dieses Flag wirkt die Zuordnung nur auf Crawl-Requests, Rendering, Sitemaps und robots.txt, nicht auf API-Clients.
- **Eingaben/Konfiguration:** Profil-Schlüssel und CLI `--resolve host=ip` (Kern P1, wegen Testbarkeit aller Fixtures); [P2] Erweitert › „Host-Auflösung“: Tabelle (Host oder `*.domain`, IP) im Konfigurationsdialog.
- **Akzeptanzkriterien:**
  - [ ] `*.site.test → 127.0.0.1` lässt alle Fixture-Hosts lokal auflösen.
  - [ ] TLS-SNI und `Host`-Header verwenden weiterhin den Hostnamen.
  - [ ] Der Renderer verwendet dieselbe Zuordnung (Chromium-Host-Resolver-Regeln).
  - [ ] Im Testbetrieb lösen auch die API-Clients die Zuordnung auf: mit `*.mock.test → 127.0.0.1` und `OPENSPIDER_API_BASE_PSI=http://psi.mock.test:<port>` erreicht der PSI-Client den Mock; der Mock sieht `Host: psi.mock.test:<port>`. [M4] Dasselbe für `openai.mock.test` und `openrouter.mock.test` (`ai-mock`, 08); [M5] für den DataForSEO-Mock (09).
  - [ ] In einem Release-Build ohne `--allow-api-override` ignorieren die API-Clients die Zuordnung (Negativtest: Auflösung von `psi.mock.test` scheitert).
  - [ ] [P2] Die Tabelle im Konfigurationsdialog legt dieselben Einträge an wie `--resolve`; ist eine Überschreibung aktiv, zeigt die Statusleiste ein Symbol mit Hinweis.
- **Testfixture:** alle Fixtures; zusätzlich Test, dass ohne Überschreibung `site.test` „DNS-Auflösung fehlgeschlagen“ liefert.

---

## N. Speicher, Persistenz, Steuerung

### CRAWL-124 Speichermodus: nur disk-first (kein Arbeitsspeichermodus)
- **Priorität:** P0
- **Beschreibung:** Das Referenzprodukt kennt einen Datenbankmodus (Standard, Daten auf SSD, unbegrenzt große Crawls, automatisch gespeichert) und einen Arbeitsspeichermodus (Daten nur im RAM, für kleinere Crawls, manuelles Speichern). OpenSpider hat genau **einen** Speichermodus: disk-first gemäß `docs/ARCHITECTURE.md` – jeder Crawl schreibt fortlaufend in seine SQLite-Crawl-Datei (`*.ospider`, WAL). Dieser Eintrag ist führend für den Speichermodus; UI-122 beschreibt nur die Darstellung der Einstellungsseite.
- **Bewusste Abweichung – der Arbeitsspeichermodus entfällt. Begründung:** (1) SQLite hält mit seinem Seiten-Cache die heißen Daten ohnehin im RAM; der Geschwindigkeitsvorteil eines reinen RAM-Modus ist gering, während er die Crawl-Größe an den Arbeitsspeicher bindet und bei Absturz alle Daten verliert. (2) Ein zweiter Modus verdoppelt Speicherpfade, Fehlerfälle und Testmatrix. (3) In der Referenz hängen Vergleich, Segmente, Auto-Save und Crawl-Verwaltung am Datenbankmodus; mit nur einem Modus sind sie in OpenSpider immer verfügbar und Abstürze verlieren keine Daten (CRAWL-125). Zur Anpassung an die Hardware gibt es Cache-Leistungsprofile; sie sind **kein** Speichermodus, ändern keine Funktion und emulieren den Arbeitsspeichermodus nicht (die Daten liegen immer in der Datei).
- **Eingaben/Konfiguration:** Einstellungen › Speicher: Speicherort für Crawls (Standard: Benutzer-Datenverzeichnis über `dirs`), Leistungsprofil „Ausgewogen“ (Standard; SQLite-Cache 256 MB) / „Maximale Geschwindigkeit“ (großer Cache, z. B. 25 % des RAM, synchrone Schreibvorgänge reduziert) / „Minimaler Speicher“ (Cache 64 MB); RAM-Obergrenze für den Prozess (Warnschwelle, CRAWL-129). Es gibt keine Einstellung, keinen Profil-Schlüssel und keinen CLI-Schalter für einen Arbeitsspeichermodus.
- **Ausgabe:** Einstellungsseite zeigt das aktive Profil und den Speicherort; Hilfe › Diagnose (CRAWL-129) zeigt den tatsächlich gesetzten SQLite-Cache.
- **Akzeptanzkriterien:**
  - [ ] Profil-Parameter sind überprüfbar: „Ausgewogen“ setzt `PRAGMA cache_size` auf −262144 (256 MiB) und `synchronous = NORMAL`; „Minimaler Speicher“ −65536 (64 MiB), `synchronous = NORMAL`; „Maximale Geschwindigkeit“ −(25 % des physischen RAM in KiB, höchstens 4 GiB – angeglichen an PERF-001 „max. 4 GB“, M1-Plan K-16), `synchronous = OFF` während des Crawls, `NORMAL` nach Abschluss. Test liest die PRAGMAs der offenen Crawl-Datei aus.
  - [ ] Ein Crawl von 1 000 000 URLs (synthetische Fixture) läuft mit Profil „Ausgewogen“ bei < 2 GB RSS durch.
  - [ ] Ein Crawl von 100 000 URLs ist mit „Maximale Geschwindigkeit“ mindestens so schnell wie mit „Ausgewogen“ (Benchmark im CI-Nightly; Toleranz 5 %).
  - [ ] Mit „Minimaler Speicher“ bleibt der RSS-Spitzenwert beim 1-Mio.-Crawl mindestens 20 % unter dem von „Ausgewogen“.
  - [ ] Alle Funktionen (Vergleich, Segmente, Verwaltung, Fortsetzen nach Absturz) sind in allen drei Profilen verfügbar (Test durchläuft OUT-140 ff., CRAWL-125 und CRAWL-134 je Profil).
  - [ ] Es existiert kein Arbeitsspeichermodus: Ein Profil mit einem Schlüssel wie `storage.mode = "memory"` wird wie jeder unbekannte Schlüssel ignoriert und gemeldet (CRAWL-132); auch mit Profil „Maximale Geschwindigkeit“ liegt nach SIGKILL ein konsistenter, fortsetzbarer Crawl vor (CRAWL-125).
  - [ ] Speicherort auf Netzlaufwerken (SMB/AFP/NFS), Sync-Ordnern (Pfade unter den bekannten Dropbox-, OneDrive-, iCloud-Drive-, Google-Drive-Wurzeln) oder Dateisystemen ohne zuverlässige Dateisperren (FAT32/exFAT) wird beim Auswählen erkannt: Dialog mit Warnung und den Optionen „Anderen Ordner wählen“ / „Trotzdem verwenden“; die Wahl wird gespeichert.
  - [ ] Startwarnung: Sind beim Start eines Crawls weniger als 2 GB auf dem Laufwerk des Speicherorts frei, erscheint vor dem ersten Abruf ein Hinweis „Wenig freier Speicherplatz (x,x GB) – der Crawl wird bei < 1 GB automatisch pausiert“ mit den Optionen „Trotzdem starten“ / „Abbrechen“; im CLI-Betrieb wird stattdessen eine Warnung auf stderr ausgegeben und der Crawl startet (Exit-Code unverändert).
  - [ ] Fehlender Speicherplatz (< 1 GB frei auf dem Laufwerk des Speicherorts, geprüft alle 5 s) pausiert den Crawl automatisch mit Meldung „Speicherplatz knapp“; die Datei bleibt konsistent (`PRAGMA integrity_check` = ok). Die Pausenschwelle 1 GB ist eine OS-Festlegung (bewusst höher als die frühere Angabe von 500 MB): SQLite benötigt beim WAL-Checkpoint und bei Index-Aufbau bzw. Crawl-Analyse (CRAWL-141) temporär zusätzlichen Platz in der Größenordnung mehrerer hundert MB, und das geordnete Pausieren muss Warteschlange und WAL noch vollständig schreiben können; bei 500 MB wäre ein konsistentes Pausieren großer Crawls nicht sicher.
  - [ ] Determinismus (OS-Festlegung, Voraussetzung für UI-005 und Golden-Tests): Engine und Speicherschicht beziehen Zeitstempel und Crawl-ID (UUID v7, CRAWL-128) aus injizierbaren Quellen; mit fixierter Uhr, festem Seed, Parallelität 1 und deterministischer Fixture erzeugen zwei Crawls nach dem abschließenden WAL-Checkpoint byte-identische Crawl-Dateien.
  - [ ] Ändern des Speicherorts verschiebt bestehende Crawls nicht automatisch, sondern bietet „Vorhandene Crawls verschieben“ an; die Crawl-Verwaltung findet Crawls an beiden Orten bis zur Verschiebung.
- **Testfixture:** `crawl-synthetic` (Generator-Route `/gen/{n}` mit 10 Links je Seite, deterministisch, beliebig groß).

### CRAWL-125 Automatisches Speichern und Wiederherstellung
- **Priorität:** P0
- **Beschreibung:** Da jeder Crawl fortlaufend in seine Datei schreibt, gehen bei Absturz, Stromausfall oder versehentlichem Schließen keine Daten verloren. Beim nächsten Start wird ein unterbrochener Crawl erkannt und zum Fortsetzen angeboten.
- **Eingaben/Konfiguration:** —
- **Akzeptanzkriterien:**
  - [ ] Prozess wird während eines Crawls mit SIGKILL beendet: Beim nächsten Start ist der Crawl in der Verwaltung mit Status „Unterbrochen“ gelistet; alle bis ≤ 2 s vor dem Abbruch gecrawlten URLs sind vorhanden; Datei ist konsistent (`PRAGMA integrity_check` = ok).
  - [ ] „Fortsetzen“ eines unterbrochenen Crawls crawlt keine bereits gespeicherte URL erneut und vervollständigt die Warteschlange.
  - [ ] Neuer Crawl, Löschen der Ansicht oder Beenden der App sichern den laufenden Crawl ohne Rückfrage.
- **Testfixture:** `crawl-synthetic` (10 000 Seiten, Abbruch nach 5 s).
- **Nachtrag 26.11.2026 (Klärung K4-22) – Heartbeat und Besitzerangaben des Writer-Prozesses.** Beschreibt das Verhalten der veröffentlichten Version 1.0 (unverändert in 1.0.3 und auf `main` vom 26.11.2026); der Nachtrag ändert kein Verhalten. AGENT-020, OUT-286 und 08 AI-020 verweisen hierher.
  - **Felder:** Schlüssel in `crawl_meta` der Crawl-Datei; es gibt keine Sperr- oder Nebendatei und keine Sperre des Betriebssystems (gleichzeitiges Schreiben ordnet SQLite). `heartbeat_at` – Zeitpunkt (UTC, Datenbankform der übrigen Zeitpunkte); `owner_kind` – `app`, `cli` oder `mcp-stdio`; `owner_pid` – Prozess-ID als Dezimalzahl, leer, sobald kein Prozess den Crawl führt; dazu der gespeicherte Zustand `state`.
  - **Wer schreibt:** ausschließlich die Engine des Prozesses, der den Crawl führt – die App mit `owner_kind` = `app` (auch für Crawls über den In-App-HTTP-MCP-Server), die CLI mit `cli` (auch geplante Läufe, `--run-task`, OUT-209), der MCP-Server über STDIO mit `mcp-stdio`. Einen eigenen Wert für geplante Läufe schreibt kein Prozess.
  - **Wann:** Start und Fortsetzen schreiben im ersten Batch `state` = `Running`, `heartbeat_at` = jetzt sowie `owner_kind` und `owner_pid` des eigenen Prozesses (das Fortsetzen leert dabei `ended_at`, `end_reason`, `paused_at` und `pause_reason`). Solange die Steuerschleife des Laufs läuft, schreibt sie **alle 2 s** `heartbeat_at` mit der Uhr des Prozesses; der erste Schlag folgt 2 s nach Beginn der Schleife, ein verspäteter Schlag verschiebt die folgenden (kein Nachholen). Der Heartbeat geht wie die Seitendaten über die Schreibwarteschlange der Engine (Gruppen-Commit) und hat keinen eigenen Commit. Jedes Ende des Laufs – Pause, Stoppen, Ende, Limit, Fehler – schreibt einen letzten Batch mit `state`, `heartbeat_at` = jetzt, leerem `owner_pid` und `paused_at` (Pause) bzw. `ended_at` (sonst); er ist dauerhaft geschrieben, bevor der Endzustand gemeldet wird (CRAWL-126). „Stoppen“ eines pausierten oder unterbrochenen Crawls ohne laufende Engine (UI-003, AGENT-020 `stop_crawl`) setzt in einem Commit `heartbeat_at` = jetzt und leert `owner_pid`. `owner_kind` wird nie geleert und nennt nach dem Ende den letzten Besitzer.
  - **Kein Heartbeat** wird geschrieben, solange keine Steuerschleife läuft: im Zustand `Paused`, nach dem Ende des Laufs und während der Crawl-Analyse danach (CRAWL-141).
  - **Aktuell bzw. veraltet:** Ausgewertet wird nur ein gespeichertes `Running`. Es gilt als laufend, solange jetzt − Bezugszeit ≤ 10 000 ms (Grenze eingeschlossen), sonst als „Unterbrochen“ (`Incomplete`). Bezugszeit ist `heartbeat_at`, ersatzweise `started_at`, ersatzweise `created_at`; fehlt alles, gilt der Crawl als unterbrochen. Eine Bezugszeit in der Zukunft gilt als aktuell. „Jetzt“ ist die Uhr des lesenden Prozesses (in der Leseschnittstelle `q_manifest`, OUT-233, die SQLite-Zeit `now`). Der Zustand wird bei jedem Lesen neu abgeleitet, auch für zwischengespeicherte Einträge der Crawl-Verwaltung, und nicht in die Datei geschrieben. Alle anderen gespeicherten Zustände gelten unabhängig vom Alter des Heartbeats. Ob der Prozess `owner_pid` noch existiert, wird nicht geprüft; `owner_pid` dient der Anzeige und dem Vergleich mit dem eigenen Prozess.
  - **Wer liest** (alle mit dieser Regel): die Crawl-Verwaltung der App sowie die Listen von CLI und MCP (`list_crawls`, `crawl_overview`) für Zustand und Fortsetzbarkeit (CRAWL-128); Löschen, Verschieben, Exportieren, Sperren und Entsperren in der Verwaltung weisen einen laufenden Crawl ab (Fehler `busy`, OUT-228), die Aufbewahrung (OUT-229) übergeht ihn; beim Öffnen in der App ist ein laufender Crawl, dessen `owner_pid` nicht der eigene Prozess ist, nur lesend (AGENT-020) – die Schreibberechtigung der Sitzung wird beim Öffnen festgelegt; Fortsetzen, erneutes Crawlen von URLs und Stoppen ohne Engine weisen einen laufenden Crawl in der Engine mit dem Hinweis „Der Crawl läuft noch (Prozess <pid>) …“ ab (in einer nur lesend geöffneten App-Sitzung sind diese Aktionen vorher schon gesperrt), die CLI ergänzt, dass ein abgestürzter Crawl erst mehr als 10 s nach dem letzten Heartbeat fortgesetzt werden kann, und endet mit Exit-Code 1; die MCP-Werkzeuge `pause_crawl` und `stop_crawl` antworten bei einem in einem anderen Prozess laufenden Crawl mit einem MCP-Fehler, der `owner_kind` und `owner_pid` nennt, **ohne** den Code `busy`; `q_manifest` liefert `state` = `Incomplete` nach derselben Grenze.
  - **Pause:** wie CRAWL-126; der letzte Batch leert `owner_pid`, danach folgt kein Heartbeat; `Paused` bleibt `Paused`, gleich wie alt `heartbeat_at` ist.
  - **Geordnetes Beenden:** Das Beenden der App pausiert jeden eigenen laufenden Crawl (CRAWL-126), das erste SIGINT/SIGTERM der CLI ebenso (OUT-206); danach gilt „Pause“.
  - **Absturz bzw. hartes Beenden** (SIGKILL, zweites SIGINT, Stromausfall): Der letzte Batch fehlt; `state` bleibt `Running` und `owner_pid` gesetzt. Mehr als 10 s nach dem letzten geschriebenen Heartbeat zeigen alle Leser „Unterbrochen“. **Übernahme** geschieht nicht automatisch: Erst Fortsetzen (App, `--load-crawl <ID> --resume`, MCP `resume_crawl`) trägt den fortsetzenden Prozess als Besitzer ein, „Stoppen“ beendet den Crawl ohne Besitzer; innerhalb der 10 s werden beide abgewiesen (oben).
  - **Abgrenzung:** Die Laufhistorie geplanter Aufgaben (OUT-169) führt einen eigenen Herzschlag in ihrer Laufdatei (`heartbeat_at`, `pid`; alle 5 s, veraltet nach 60 s, dann `Failed` mit „unexpected termination“; Überlappung OUT-167). Er ist vom Heartbeat der Crawl-Datei unabhängig.
  - **Akzeptanzkriterien** (Beschreibung von 1.0; in Klammern der vorhandene Test bzw. „kein Test“):
    - [ ] Der erste Batch eines Crawls enthält `state`, `started_at`, `owner_kind`, `owner_pid` und `heartbeat_at` (`crates/os-engine/tests/core_sim.rs`, `start_writes_owner_state_and_the_start_url_first`).
    - [ ] Laufender Crawl, simulierte Uhr, Stopp nach 7 s: mindestens vier Werte `heartbeat_at` (Start, 2 s, 4 s, 6 s, Ende) (`core_sim.rs`, `heartbeat_is_written_every_two_seconds`; prüft die Anzahl, nicht die Abstände – der Abstand von 2 s selbst: kein Test).
    - [ ] Nach einer Pause: `state` = `Paused`, `paused_at` gesetzt, `owner_pid` leer, kein `ended_at` (`crates/os-engine/tests/lifecycle_pause.rs`, `after_pause_no_request_starts_and_the_running_ones_are_stored`, `a_paused_file_holds_state_queue_pause_time_and_no_owner`).
    - [ ] Sobald ein Endzustand gemeldet ist, ist `owner_pid` dauerhaft leer; ebenso nach „Stoppen“ ohne Engine (`crates/os-engine/tests/b4_resume.rs`, `the_reported_end_state_is_already_durable_with_the_owner_released`, `stopping_a_paused_crawl_without_an_engine_ends_it_for_good_and_runs_the_hook`).
    - [ ] Grenze: `Running` mit Bezugszeit 1 ms in der Zukunft, jetzt, 9 999 ms und 10 000 ms alt → laufend; 10 001 ms → `Incomplete`; Rückfall auf `started_at`, dann `created_at`, ohne alle drei → `Incomplete`; Datei und Verwaltungseintrag gleich (`crates/os-store/tests/registry_management.rs`, `file_and_cached_listing_share_heartbeat_boundaries_and_fallbacks`).
    - [ ] `q_manifest`: `Running` mit veraltetem Heartbeat → `state` = `Incomplete` (`crates/os-store/tests/read_api_manifest.rs`, `completeness_follows_the_rule_for_every_state`).
    - [ ] Verwaltung: Ein laufender Crawl lässt sich nicht löschen, verschieben oder exportieren (`busy`); mit veraltetem Heartbeat erscheint er als `Incomplete` und fortsetzbar (`crates/os-app/tests/cmd_crawls_management.rs`, `list_evaluates_heartbeat_and_prevents_running_file_actions`; `crates/os-store/tests/registry_management.rs`, `running_crawls_reject_destructive_actions_and_export`). Sperren und Entsperren eines live fremd geführten Crawls werden abgewiesen (`crates/os-app/tests/wal_live_owner_app.rs`, `lock_and_unlock_reject_a_live_foreign_owner_before_changing_any_selected_file`). Die Aufbewahrung übergeht laufende Crawls (`registry_management.rs`, `retention_uses_end_or_last_change_and_protects_open_running_and_locked`).
    - [ ] Fortsetzen eines `Running` mit aktuellem Heartbeat wird mit „läuft noch“ und der PID abgewiesen (`lifecycle_pause.rs`, `only_paused_interrupted_and_unfinished_crawls_can_be_resumed`); die CLI endet dabei mit Exit-Code 1 (`crates/os-cli/tests/cli_load.rs`, `exit_code_1_when_a_running_crawl_is_resumed_within_the_heartbeat_window`).
    - [ ] Die App öffnet einen fremden laufenden Crawl nur lesend, auch wenn der Prozess `owner_pid` nicht existiert; 11 s ohne neuen Heartbeat später zeigt sie `Incomplete` (`crates/os-app/tests/session_feed.rs`, `live_foreign_crawl_is_read_only_and_uses_persisted_progress`; E2E `apps/desktop/e2e/alpha/foreign-crawl.spec.ts`).
    - [ ] SIGKILL während des Crawls: nach Ausbleiben des Heartbeats `Incomplete`, Datei konsistent, Fortsetzen ergibt das Referenzergebnis (`crates/os-engine/tests/lifecycle_crash.rs`, `a_killed_crawl_is_incomplete_and_consistent_and_resumes_to_the_reference_result`; MCP: `crates/os-mcp/tests/acceptance_resume.rs`). Dass `owner_pid` nach dem Absturz gesetzt bleibt: kein Test.
    - [ ] Beenden der App mit eigenem laufendem Crawl: danach `state` = `Paused`, `owner_pid` leer (`crates/os-app/tests/quit_cmd_lifecycle.rs`, `quit_cancel_keeps_engine_running_and_confirmation_drains_before_exit`).
    - [ ] MCP `pause_crawl`/`stop_crawl` auf einem in einem anderen Prozess laufenden Crawl: MCP-Fehler mit `owner_kind` und `owner_pid`, ohne Code `busy` (kein Test).

### CRAWL-126 Crawl pausieren und fortsetzen
- **Priorität:** P0
- **Beschreibung:** Ein laufender Crawl kann pausiert und später – auch nach Neustart der App oder auf einem anderen Rechner – fortgesetzt werden. Während der Pause können Konfiguration (Limits, Include/Exclude, Geschwindigkeit, Erfassungsschalter) geändert werden.
- **Eingaben/Konfiguration:** Schaltflächen „Pause“/„Fortsetzen“ (Tastenkürzel siehe UI-Bereich); CLI: erstes SIGINT/Strg+C pausiert, speichert und beendet den Prozess mit Exit-Code 130; zweites SIGINT innerhalb von 5 s erzwingt sofortiges Beenden ohne Abwarten laufender Anfragen (OS-Festlegung, Details OUT-206). Fortsetzen per CLI: `--load-crawl <ID> --resume` (OS-Erweiterung).
- **Ausgabe:** Status „Pausiert“ in der Statusleiste; Warteschlangenlänge; Zeitpunkt der Pause in der Crawl-Übersicht.
- **Änderbar während der Pause** (wirken auf noch nicht abgerufene URLs): Limits, Include/Exclude, URL-Umschreibung (nur für neu entdeckte URLs), Geschwindigkeit/Threads, Erfassungsschalter, Speichern/Crawlen-Schalter, User-Agent, Header, Authentifizierung. **Nicht änderbar** (Felder ausgegraut mit Tooltip „neuer Crawl nötig“): Modus, Start-URL, Crawl-Bereich, Rendering-Modus (CRAWL-077), Proxy (CRAWL-122).
- **Änderbar während „Läuft“** (Entscheidung (Fable-Empfehlung) vom 13.10.2026; OS-Festlegung): Der Konfigurationsdialog ist während eines laufenden Crawls geöffnet, aber nur diese Gruppen sind editierbar: Schwellwerte/Voreinstellungen (02 §0.3, `duplicates.*`, `content.low_word_count`, `links.*`, `issues.ignore_non_indexable`), Segmente (reine Sicht), Schalter der Crawl-Analyse (`analysis.*`) und `speed.threads` (wirkt live, CRAWL-112). Alle übrigen Felder sind ausgegraut mit Tooltip „Crawl pausieren, um zu ändern“ und der Schaltfläche „Pausieren und bearbeiten“. Strukturelle Änderungen (alles, was die Menge oder Art der Abrufe beeinflusst) bleiben der Pause vorbehalten; die laufende Engine arbeitet bis zur Pause mit ihrer Konfigurationskopie (nur die Thread-Zahl ändert sich live). Betroffene Analyse-Teilschritte werden als veraltet markiert (UI-082).
- **OS-Festlegung (Entscheidung (Fable-Empfehlung) vom 01.11.2026):** Der Status „Pausiert“ wird gemeldet, sobald Warteschlange und Metadaten dauerhaft geschrieben sind (Commit mit `synchronous = FULL`); die Rückführung des WAL in die Hauptdatei wartet höchstens 100 ms auf laufende Lesezugriffe und wird sonst im Hintergrund abgeschlossen. Beenden der App und „Im Finder zeigen“ warten auf diesen Abschluss; der Export per `VACUUM INTO` ist davon unabhängig.
- **OS-Festlegung „Stoppen“ während der Rückführung (Entscheidung (Fable-Empfehlung) vom 01.11.2026):** „Stoppen“ aus „Pausiert“ bricht eine laufende Rückführung des WAL weder ab noch wartet es auf sie. Der Stopp-Commit (Status „Gestoppt“, `synchronous = FULL`) wartet höchstens auf die Schreibsperre der Datei (Busy-Timeout der Schreibwarteschlange, 5 s) und wird gemeldet, sobald er dauerhaft ist. Verbleiben danach Frames im WAL – auch nur die des Stopp-Commits –, wird die Rückführung im Hintergrund fortgesetzt bzw. neu angestoßen; die Statusleiste zeigt bis dahin „Gestoppt – Datei wird zusammengeführt“. Beenden der App (3 s), „Im Finder zeigen“ (2 s) und Verschieben warten wie nach einer Pause auf diesen Abschluss; Löschen bricht sie ab. Dasselbe gilt für „Stoppen“ aus „Läuft“ (Checkpoint der Engine wartet höchstens 100 ms auf Lesezugriffe, der Rest wird im Hintergrund zurückgeführt).
- **OS-Festlegung robots.txt beim Fortsetzen (Entscheidung (Fable-Empfehlung) vom 07.11.2026):** Beim Fortsetzen wird die robots.txt bekannter Hosts aus der Crawl-Datei verwendet und nicht erneut abgerufen; neue Hosts holen sie regulär.
- **Akzeptanzkriterien:**
  - [ ] Nach „Pause“ startet innerhalb von 1 s keine neue Anfrage mehr (Request-Log); laufende Anfragen werden zu Ende geführt und gespeichert (höchstens Threads-viele zusätzliche Zeilen).
  - [ ] Pausieren eines Crawls mit 1 Mio. Warteschlangeneinträgen dauert < 3 s bis zum Status „Pausiert“ (Referenz-Fix zeigt, dass das relevant ist).
  - [ ] Fortsetzen nach App-Neustart: Gesamtergebnis identisch zu einem ununterbrochenen Crawl (Golden-Vergleich der URL-Menge, Statuscodes und Tiefen); keine URL im Request-Log doppelt.
  - [ ] Fortsetzen auf einem anderen Rechner: Crawl-Datei kopieren, öffnen, „Fortsetzen“ → gleiches Ergebnis wie oben.
  - [ ] Wird während der Pause ein Exclude ergänzt, werden passende Warteschlangeneinträge verworfen; der Zähler „verbleibend“ sinkt sofort nach „OK“ im Konfigurationsdialog.
  - [ ] Hält ein Lesezugriff beim Pausieren einen älteren Stand, erscheint „Pausiert“ trotzdem nach dem dauerhaften Commit; die WAL-Datei wird im Hintergrund in die Hauptdatei zurückgeführt, die Statusleiste zeigt bis dahin „Pausiert – Datei wird zusammengeführt“ (OS-Festlegung vom 01.11.2026).
  - [ ] Beenden der App führt zuerst ausstehende eigene Schreibaufträge (Schreibwarteschlange, View-Cache) aus und wartet dann innerhalb von 3 s auf die Rückführung; danach hat die WAL-Datei keinen Inhalt, unabhängig davon, welcher Dienst der App zuletzt geschrieben hat (OS-Festlegung vom 01.11.2026). Reicht das Budget nicht, wird dies protokolliert; die Datei bleibt konsistent und wird beim nächsten Öffnen zurückgeführt.
  - [ ] „Im Finder zeigen“ wartet höchstens 2 s auf die Rückführung und zeigt die Datei danach in jedem Fall, gegebenenfalls mit dem Hinweis, dass sie noch zusammengeführt wird.
  - [ ] „Stoppen“ aus „Pausiert“, während ein Lesezugriff einen älteren Stand hält: „Gestoppt“ erscheint nach dem dauerhaften Commit ohne Fehlermeldung; nach Ende des Lesezugriffs ist die WAL-Datei ohne weitere Nutzeraktion leer (OS-Festlegung vom 01.11.2026).
  - [ ] Wird das URL-Limit erhöht, setzt „Fortsetzen“ fort; wird es unter die bereits gecrawlte Anzahl gesenkt, endet der Crawl beim Fortsetzen sofort mit Status „Limit erreicht“.
  - [ ] Threads von 5 auf 1 geändert: nach dem Fortsetzen sieht der Fixture-Server nie mehr als 1 gleichzeitige Anfrage.
  - [ ] Versuch, während der Pause den Rendering-Modus zu ändern: Feld ist ausgegraut; per Profil-Laden erzwungene Änderung wird mit Meldung abgewiesen.
  - [ ] Während einer Pause können API-Daten angefordert werden, ohne den Crawl fortzusetzen (Schnittstelle für den API-Bereich).
  - [ ] Fallen Pause und natürliches Crawl-Ende zusammen, gilt der Zustand, den die Engine zuerst feststellt: War der Crawl schon fertig, ist der Endzustand „Fertig“, die Pause wird ohne Meldung quittiert und die automatische Crawl-Analyse startet wie nach einem regulären Ende; hat die Engine die Pause zuerst gesehen, ist der Zustand „Pausiert“, und „Fortsetzen“ endet sofort mit „Fertig“. In keinem Fall erscheint eine Fehlermeldung, und die Kopfleiste verlässt „Pausiere …“ mit dem gemeldeten Zustand (OS-Festlegung, Nachtrag 05.11.2026, B3-FLAKES). Tests, die „Pausiert“ erwarten, nutzen eine Fixture, die vor der Pause nicht enden kann.
  - [ ] CLI: SIGINT nach 30 URLs → Exit-Code 130, Crawl in der Verwaltung mit Status „Pausiert“; `--load-crawl <ID> --resume` führt ihn bis zum Ende.
  - [ ] CLI: Das Limit lässt sich beim Fortsetzen mit `--max-urls <n>` erhöhen (Kurzform von `--set limits.max_urls`, OUT-186). Ohne Erhöhung endet `--resume` eines durch das Limit beendeten Crawls mit Exit-Code 0 und einem Hinweis (Entscheidung Fable, B4-RESUME).
- **Testfixture:** `crawl-site-100` mit `delay_ms=100`; Pause nach 30 URLs, Neustart, Fortsetzen; Variante mit Exclude-Ergänzung `.*/bereich-b/.*` während der Pause.

### CRAWL-127 Crawl speichern, öffnen, importieren, exportieren
- **Priorität:** P0
- **Beschreibung:** Crawls liegen als `*.ospider`-Dateien vor und können geöffnet, unter neuem Namen gespeichert, als Datei exportiert (für Weitergabe) und importiert werden. Die Konfiguration des Crawls ist in der Datei enthalten.
- **Eingaben/Konfiguration:** Menü Datei › Öffnen, Zuletzt geöffnet (10 Einträge, neueste oben, nicht mehr vorhandene Dateien werden beim Anklicken mit Hinweis entfernt), Speichern unter, Exportieren (Kopie der Crawl-Datei an frei wählbaren Ort, ohne den Crawl aus der Verwaltung zu entfernen), Importieren (Kopie in den Speicherort und Aufnahme in die Verwaltung); Doppelklick auf `.ospider` im Dateimanager öffnet die App (Dateizuordnung macOS/Windows, OUT-232). Format- und Migrationsdetails: OUT-230, OUT-226.
- **Akzeptanzkriterien:**
  - [ ] Speichern und Öffnen eines Crawls ergibt identische Tabelleninhalte (Golden-Vergleich aller Tabs, aller Filter, aller Detailbereiche).
  - [ ] Export → Import auf einem zweiten Rechner (anderes Betriebssystem: macOS → Windows) ergibt identische Tabelleninhalte; die importierte Datei erhält eine neue Datenbank-ID, wenn die ID dort bereits existiert.
  - [ ] Öffnen einer Datei mit 1 Mio. URLs zeigt die erste Tabellenseite in < 3 s (Referenzmaschine: 8 Kerne, SSD).
  - [ ] Dateien einer älteren Schema-Version werden beim Öffnen migriert; vorher wird eine Sicherheitskopie `<name>.v<alt>.bak.ospider` angelegt; Dateien einer neueren Schema-Version werden mit der Meldung „Mit OpenSpider ≥ x.y erstellt – bitte aktualisieren“ abgelehnt, ohne die Datei zu verändern (Prüfsumme vorher = nachher).
  - [ ] Ein geöffneter Crawl enthält die damalige Konfiguration; „Konfiguration übernehmen“ macht sie zur aktuellen; ohne diese Aktion bleibt die aktuelle Konfiguration unverändert.
  - [ ] Eine beschädigte Datei (abgeschnitten nach 50 %) oder eine fremde Datei (umbenannte PNG) führt zu einer Fehlermeldung mit Dateiname und Ursache („keine OpenSpider-Datei“ / „Datei beschädigt“), nicht zu einem Absturz; die App bleibt bedienbar.
  - [ ] Eine bereits geöffnete Datei wird beim zweiten Öffnen nur in den Vordergrund geholt, nicht doppelt geöffnet.
  - [ ] Import von Crawl-Dateien des Referenzprodukts ist **nicht** Teil der Spezifikation (proprietäres Format; siehe Q21).
  - [ ] **(OS-Festlegung, Nutzerwunsch 09.11.2026)** Einträge unter „Zuletzt geöffnet“ (Crawl-Verwaltung und Menü Datei) sind lesbar: Hauptzeile ist der Crawl-Name (ersatzweise die Domain der Start-URL) mit Datum und Uhrzeit des Crawls, aus dem Eintrag der Crawl-Verwaltung mit gleichem Pfad (Index, keine Abfrage je Datei); ein dort unbekannter Crawl zeigt den Dateinamen. Darunter steht klein und gedämpft der Pfad, einzeilig und in der Mitte gekürzt („…“), sodass Anfang und Dateiname mit `.ospider` sichtbar bleiben (`/` und `\` als Trenner). In der Verwaltung passt sich die Kürzung der verfügbaren Breite an, die Einträge sind gleich breit und linksbündig; das Menü zeigt eine Zeile (`<Name> – <Datum Uhrzeit>`, unbekannt: gekürzter Pfad mit höchstens 64 Zeichen). In der Verwaltung bleibt der volle Pfad als Tooltip und im zugänglichen Namen erhalten (das native Menü kennt keine Tooltips). Verwaltung und Menü zeigen dieselbe, im UI-Zustand gespeicherte Liste; das Menü Datei hat genau ein Untermenü „Zuletzt geöffnet“. Abnahme: ein Pfad mit 150 Zeichen erscheint im 640 px breiten Fenster in einer Zeile mit vollständigem Dateinamen; ein Pfad mit höchstens 64 Zeichen bleibt im Menü unverändert.
- **Testfixture:** `crawl-site-100`; beschädigte Datei `tests/fixtures/crawl-files/corrupt.ospider` (abgeschnitten), `not-a-crawl.ospider` (PNG-Inhalt), `schema-v1.ospider`, `schema-v99.ospider` (künstlich hohe Version).

### CRAWL-128 Crawl-Verwaltung: Crawl-Zustände und Fortsetzbarkeit
- **Priorität:** P1
- **Beschreibung:** Legt fest, in welchem Zustand ein Crawl in der Crawl-Verwaltung erscheint, wodurch er in diesen Zustand kommt und ob er fortgesetzt werden kann (Zusammenspiel mit CRAWL-125, CRAWL-126, CRAWL-129). Dieser Eintrag ist führend nur für die Pause-/Fortsetzen-Semantik der Verwaltung; führend für die Datei- und Projektverwaltung (Liste, Spalten, Projekte, Umbenennen, Löschen, Sperren, Import/Export, Suche) ist OUT-228, für die Aufbewahrung OUT-229, die Darstellung beschreibt UI-124.
- **Eingaben/Konfiguration:** —
- **Ausgabe:** Spalte `Status` der Verwaltung mit den Zuständen (Export-Schlüssel wie OUT-228): **Läuft** (`Running`), **Pausiert** (`Paused`), **Abgeschlossen** (`Completed`), **Unterbrochen** (`Incomplete`), **Fehlgeschlagen** (`Failed`); Spalte `Datenbank-ID` `crawl_id`.
- **Zustandsregeln:**
  - Läuft: die Engine arbeitet die Warteschlange ab.
  - Pausiert: geordnet angehalten durch „Pause“, SIGINT (CRAWL-126), Ressourcenschutz (CRAWL-129) oder Speicherplatzmangel (CRAWL-124); Warteschlange vollständig gespeichert.
  - Unterbrochen: der Prozess endete ohne geordnetes Pausieren (Absturz, SIGKILL, Stromausfall; CRAWL-125).
  - Abgeschlossen: Warteschlange leer, Ende durch ein Limit oder durch „Stoppen“ (UI-003) (Status der Crawl-Analyse wird getrennt geführt, CRAWL-141). Der Endgrund (`queue_empty`, `limit_reached`, `stopped`) steht in den Metadaten (OUT-233 `completeness`) und ist kein eigener Zustand; Export-Schlüssel bleibt `Completed`. Die Verwaltung zeigt bei `stopped` den Anzeigenamen „Abgeschlossen (gestoppt)“ (Englisch „Completed (stopped)“, Entscheidung Fable, B4-RESUME) und bietet „Fortsetzen“ nicht an (Entscheidung (Fable-Empfehlung) vom 05.11.2026; Umsetzung in der Verwaltung mit beta.4).
  - Fehlgeschlagen: der Crawl konnte nicht starten oder brach mit fatalem Fehler ab (z. B. Start-URL nicht erreichbar). „Nicht erreichbar“ heißt DNS, Verbindung verweigert, Timeout, Verbindungsfehler oder TLS, jeweils für die Start-URL oder ihre robots.txt; es gilt für einen Spider-Crawl, dessen einzige abgerufene Seite die Start-URL ist. Kein Fehlschlag: eine ungültige Antwort (`malformed`), eine robots.txt, die mit 5xx oder 429 antwortet, Sperre per robots.txt (`Disallow`), zu viele Weiterleitungen und `blocked_private_target` (Entscheidung Fable, B4-RESUME; Ergebnis und Exit-Code OUT-182).
- **Akzeptanzkriterien:**
  - [ ] Status-Abbildung: ein per SIGKILL abgebrochener Crawl erscheint als „Unterbrochen“ (CRAWL-125), ein per Pause/SIGINT beendeter als „Pausiert“, ein durch den Ressourcenschutz angehaltener als „Pausiert“.
  - [ ] „Fortsetzen“ ist für „Pausiert“ und „Unterbrochen“ möglich und führt zum selben Ergebnis wie ein ununterbrochener Crawl (CRAWL-126); für „Fehlgeschlagen“, für „Abgeschlossen“ mit leerer Warteschlange und für jeden Crawl mit Endgrund `stopped` (UI-003, unabhängig von der Warteschlange) ist es ausgegraut; CLI `--load-crawl <ID> --resume` endet dann mit Exit 1 und Meldung des Zustands (bei `stopped`: „gestoppt – endgültig beendet“), MCP `resume_crawl` liefert einen MCP-Fehler mit demselben Hinweis (Entscheidung (Fable-Empfehlung) vom 05.11.2026: „Gestoppt ist endgültig“ gilt für alle Oberflächen; Angleichung von CLI und MCP mit beta.4).
  - [ ] Ein durch ein Limit beendeter Crawl lässt sich nach Erhöhen des Limits fortsetzen (CRAWL-126); ohne Erhöhung endet „Fortsetzen“ sofort wieder mit „Limit erreicht“.
  - [ ] Die Spalte `Datenbank-ID` enthält eine stabile, eindeutige Kennung (UUID v7, OS-Festlegung), die sich durch Umbenennen, Verschieben, Sperren, Pausieren und Fortsetzen nicht ändert; Duplizieren vergibt eine neue ID.
  - [ ] Die per Kontextmenü kopierte ID ist byte-identisch mit dem Wert in `--list-crawls` und wird von `--load-crawl <ID>` und `--load-crawl <ID> --resume` akzeptiert (End-to-End-Test: UI-Zwischenablage → CLI).
  - [ ] Ein Crawl im Zustand „Läuft“ kann weder gelöscht noch von der Aufbewahrung (OUT-229) erfasst werden; ein pausierter Crawl wird von der Aufbewahrung nach seiner letzten Änderung bewertet.
- **Testfixture:** Integrationstest in `os-store` mit generierten Crawl-Dateien in allen fünf Zuständen; `crawl-site-100` mit `delay_ms=100` für Pause/SIGINT/SIGKILL.

### CRAWL-129 Speicherwarnung und Ressourcenschutz
- **Priorität:** P1
- **Beschreibung:** Überwachung von Arbeitsspeicher und Speicherplatz. Bei Engpässen wird der Crawl automatisch pausiert, statt abzustürzen.
- **Eingaben/Konfiguration:** Einstellungen › Speicher › „RAM-Obergrenze“ (OS-Default: 50 % des physischen RAM, höchstens physischer RAM − 2 GB, mindestens 1 GB; Eingabe in GB mit einer Nachkommastelle). Gemessen wird der RSS-Wert des Engine-Prozesses **plus** aller Renderer-Prozesse (Chromium) zusammen, Messintervall 1 s. Plattenplatz-Schwelle aus CRAWL-124 (1 GB). Zusammenhang mit PERF-001 (`07-performance.md`): dort die nicht-funktionale Obergrenze, hier die Laufzeitreaktion.
- **Ausgabe:** Warnbanner „Wenig Arbeitsspeicher – Crawl pausiert“ mit drei konkreten Hinweisen (Threads reduzieren, Rendering abschalten, HTML-Speicherung abschalten) und je einem Link direkt zur Einstellung; Eintrag im Log mit Messwert.
- **Akzeptanzkriterien:**
  - [ ] Stufe 1: Ab 80 % der Obergrenze erscheint ein gelber Hinweis in der Statusleiste („Arbeitsspeicher 80 %“), der Crawl läuft weiter.
  - [ ] Stufe 2: Ab 90 % der Obergrenze wird der Crawl innerhalb von 2 s pausiert (keine neuen Requests im Request-Log) und das Banner angezeigt (Test mit Obergrenze 300 MB und `crawl-synthetic`).
  - [ ] „Fortsetzen“ bei weiterhin ≥ 90 % pausiert erneut sofort und zeigt das Banner wieder; nach Senken der Threads und Speicherfreigabe < 80 % läuft der Crawl weiter.
  - [ ] Die Warnung erscheint in allen Phasen: Crawl, Crawl-Analyse (Referenz-Fix), Export, Vergleichsberechnung; während der Analyse wird diese pausiert statt abgebrochen.
  - [ ] Renderer-Prozesse werden mitgezählt: JS-Crawl mit künstlich speicherhungriger Seite (`/mem-hog.html` alloziert 200 MB) löst Stufe 2 aus, obwohl der Engine-Prozess allein darunter liegt.
  - [ ] Hilfe › Diagnose zeigt aktuelle RAM-Nutzung (Engine, Renderer, Summe), Obergrenze, Crawl-Dateigröße, freien Speicherplatz, aktives Leistungsprofil (CRAWL-124).
  - [ ] Obergrenze: Standard = 50 % des physischen RAM, begrenzt auf [1 GB, physischer RAM − 2 GB] (16-GB-Rechner → 8,0 GB; 3-GB-Rechner → 1,0 GB); Eingaben über physischer RAM − 2 GB oder unter 1 GB werden nicht übernommen, sondern mit Hinweis auf den zulässigen Bereich abgelehnt (übernommen aus UI-123).
  - [ ] Eine geänderte RAM-Obergrenze wirkt ohne Neustart der App ab der nächsten Messung (≤ 1 s), auch während eines laufenden Crawls (Test: Obergrenze während des Crawls von 4 GB auf 300 MB senken → Stufe 2 innerhalb von 2 s); einen Neustart-Hinweis gibt es daher nicht (OS-Festlegung zu „sonst Hinweis“ aus UI-123).
  - [ ] Ein Speicherengpass führt nie zu einem Prozessabsturz ohne vorherige Pause (Stresstest: 10 Läufe mit Obergrenze 300 MB, 0 Abstürze, alle Crawl-Dateien konsistent).
- **Testfixture:** `crawl-synthetic` mit Obergrenze 300 MB; `crawl-js/mem-hog.html`.

### CRAWL-130 Fortschritt und Crawl-Statistik
- **Priorität:** P0
- **Beschreibung:** Während und nach dem Crawl werden Fortschritt und Kennzahlen angezeigt.
- **Eingaben/Konfiguration:** —
- **Ausgabe:** Statusleiste: Modus, Status (Läuft/Pausiert/Abgeschlossen/Limit erreicht/Gestoppt/Unterbrochen), gecrawlte URLs, verbleibende URLs (Warteschlange), Fortschritt in %, aktuelle Rate (URLs/s), mittlere Antwortzeit, verstrichene Zeit, geschätzte Restzeit, Startzeitpunkt, aktive Threads; aufklappbare Detailansicht. Dieselben Werte im Bericht „Crawl-Übersicht“ und im CLI-Fortschritt.
- **Definitionen:** „gecrawlt“ = Anzahl der URL-Zeilen mit `state='done'`, die nicht robots-gesperrt sind, ohne Hilfsabrufe (robots.txt-Zeilen, Sitemap-Dateien), unabhängig von der Tabellensichtbarkeit; Statuscode 0 (Verbindungsfehler) zählt. Statusleiste, Overview `Total URLs Crawled`, Bericht „Crawl-Übersicht“ und CLI verwenden dieselbe Zahl (Entscheidung (Fable-Empfehlung) vom 05.11.2026); „Limit erreicht“ in CRAWL-126/128/130 und `state` von `--json-progress` bezeichnet den Endgrund `limit_reached`, UI-Anzeigename ist „Fertig (Grenze erreicht)“ (UI-013); „Warteschlange“ = eingeplante, noch nicht gestartete URLs; „Rate“ = gleitender Mittelwert der abgeschlossenen Abrufe über die letzten 10 s; „mittlere Antwortzeit“ = arithmetisches Mittel von `Antwortzeit` (CRAWL-022) aller bisher gecrawlten URLs; „Restzeit“ = Warteschlange / Rate.
- **Akzeptanzkriterien:**
  - [ ] Zähler „gecrawlt“ entspricht nach Abschluss exakt der Datenbankabfrage aus „Definitionen“, unabhängig von Tab-Filtern und verborgenen Zeilen (Entscheidung (Fable-Empfehlung) vom 05.11.2026).
  - [ ] Prozent = gecrawlt / (gecrawlt + Warteschlange) × 100, ganzzahlig abgerundet; ist ein URL-Limit gesetzt und gecrawlt / Limit größer, wird dieser Wert verwendet; nach Abschluss immer 100.
  - [ ] Bei `crawl-site-100` mit 1 Thread und `delay_ms=100` zeigt die Rate nach 20 s einen Wert zwischen 7 und 10 URLs/s.
  - [ ] Restzeit wird erst nach 30 s Laufzeit **und** mindestens 100 gecrawlten URLs angezeigt (vorher „–“); bei Rate 0 (Pause) zeigt sie „–“.
  - [ ] Status wechselt korrekt: Läuft → Pausiert (Pause) → Läuft (Fortsetzen) → Abgeschlossen; bei Erreichen eines Limits „Limit erreicht“; nach Absturz und Neustart „Unterbrochen“.
  - [ ] UI-Aktualisierung höchstens 10× pro Sekunde (Architektur-Vorgabe); kein Einbruch der Crawl-Rate durch die Oberfläche (Crawl mit und ohne geöffnete UI unterscheidet sich < 10 % in der Dauer).
  - [ ] Die Werte der Statusleiste, des Berichts „Crawl-Übersicht“ und des CLI-Fortschritts (`--json-progress`, Felder `crawled`, `queued`, `percent`, `rate`, `avg_response_time`, `elapsed_s`, `eta_s`, `state`) sind zum selben Zeitpunkt identisch.
- **Nachtrag 28.12.2026 (Ja des Nutzers, „Crawl wird abgeschlossen“):** Sind alle Abrufe fertig und schreibt OpenSpider nur noch den Abschluss in die Crawl-Datei (bei sehr großen Crawls rund eine Minute), sagt die Anzeige das, statt ohne Bewegung „Läuft“ zu zeigen.
  - Der Fortschritt trägt dafür das Zusatzfeld `finishing` (Wahrheitswert, Standard `false`). `state` bleibt `running`, bis der Endzustand in der Datei steht (AGENT-020); es gibt keinen neuen Zustand, die Pflichtfelder bleiben unverändert.
  - `finishing` ist `true` vom Ende des letzten Abrufs bis zum Endzustand, auch nach Stopp oder erreichtem Limit. Beim Pausieren und im Endzustand ist es `false`.
  - Statusleiste und Statuskarte der Kopfleiste zeigen dann „Crawl wird abgeschlossen“ (en: „Finishing crawl“) statt „Läuft“, die Restzeit „–“ (der Kern liefert in dieser Phase kein `eta_s`; die Anzeige zeigt „–“ auch dann, wenn ein Wert käme). Damit kleine Crawls nicht flackern, erscheint der Text erst, wenn `finishing` seit 1 s gilt.
  - Der Fortschritt wird in dieser Phase weiter im üblichen Takt gemeldet: Die verstrichene Zeit läuft weiter, die aktuelle Rate fällt nach UI-013 auf 0. Nach dem Endzustand kommt keine Meldung mit `finishing = true` mehr.
  - Bricht der Crawl mit einem Fehler ab, gilt dasselbe bis zum Endzustand. Die Crawl-Liste zeigt weiter „Läuft“; `pause_crawl` und `stop_crawl` über MCP bleiben ohne Fehlermeldung wirkungslos.
  - „Pause“ und „Stopp“ sind zusammen mit dem Text gesperrt (also nach 1 s), weil es nichts mehr anzuhalten gibt; der Hinweis am Knopf nennt den Grund. Trifft eine der beiden Anweisungen trotzdem noch nach dem letzten Abruf ein, ändert sie das Ende des Crawls nicht.
  - Der CLI-Fortschritt zeigt in der Textausgabe denselben Text, dort ohne die Wartezeit von 1 s, `--json-progress` nennt `finishing`.
  - [ ] Letzter Schreibaufruf angehalten → Fortschritt meldet `state = running`, `finishing = true` und alle Abrufe; nach der Freigabe folgt der Endzustand mit `finishing = false`.
  - [ ] Pausieren während des Crawls → zu keiner Zeit `finishing = true`.
  - [ ] Anzeige bei `finishing` seit weniger als 1 s „Läuft“, danach „Crawl wird abgeschlossen“; „Pause“ und „Stopp“ gesperrt.
- **Testfixture:** `crawl-site-100` mit `delay_ms=100`.

### CRAWL-131 Einzelne URLs neu crawlen, entfernen, hinzufügen
- **Priorität:** P0
- **Beschreibung:** Führend für die Crawl-Semantik; Bedienung und Anzeige: UI-114 (Layout). P0 nach Architektenentscheidung, weil „Neu crawlen“ und „Entfernen“ zur Kernbedienung gehören; das Nachreichen zusätzlicher URLs ist Teilumfang [P1]. Per Kontextmenü können markierte URLs erneut abgerufen („Neu crawlen“) oder aus dem Crawl entfernt werden; über die Listenfunktion können während/nach einem Spider-Crawl zusätzliche URLs eingereiht werden.
- **Eingaben/Konfiguration:** Kontextmenü „Neu crawlen“, „Entfernen“; Menü „URLs hinzufügen“.
- **Akzeptanzkriterien:**
  - [ ] „Neu crawlen“ ersetzt alle Daten der URL (Status, Inhalte, Outlinks); neue Outlinks werden eingereiht, wenn sie im Bereich liegen; entfallene Outlinks werden entfernt und Inlink-Zähler anderer URLs angepasst.
  - [ ] Mehrfachauswahl von 1 000 URLs wird gebündelt verarbeitet.
  - [ ] [P1] „URLs hinzufügen“ reiht die eingegebenen URLs in den laufenden bzw. abgeschlossenen Spider-Crawl ein (ein abgeschlossener Crawl wird dafür fortgesetzt); bereits bekannte URLs werden nicht doppelt angelegt. Gilt nicht für den Endgrund `stopped` (CRAWL-128, Entscheidung Fable, B4-RESUME): Der Aufruf wird abgewiesen, ohne etwas zu schreiben.
  - [ ] „Entfernen“ löscht die URL und ihre ausgehenden Links; Inlinks auf sie bleiben als Links ohne Statuscode bestehen.
  - [ ] Nach diesen Aktionen wird ein Hinweis angezeigt, dass die Crawl-Analyse veraltet ist (UI-082); ist „Automatisch am Crawl-Ende analysieren“ (CRAWL-141) an, wird sie bei „Neu crawlen“ nicht automatisch erneut gestartet (OS-Festlegung, Nutzer startet manuell).
- **Testfixture:** `crawl-site-100` mit umschaltbarer Seite `/wechsel` (liefert beim 2. Abruf andere Links und 404).
- **Nachtrag 27.12.2026 (Version 1.2; Ja des Nutzers) – Fehler erneut prüfen:** Eine Aktion ruft in einem abgeschlossenen oder pausierten Crawl alle Fehlerseiten und auf Wunsch die Seiten, die auf sie verlinken, noch einmal ab. Grund für die verlinkenden Seiten: Oft wird der Link berichtigt, und die alte Adresse bleibt zu Recht ein 404. Bedienung: UI-114, Nachtrag 27.12.2026.
  1. **Fehlerseiten** sind bekannte interne und externe URLs mit Statuscode 4xx, mit 5xx oder ohne Antwort. „Ohne Antwort“ ist alles, was im Crawl ohne HTTP-Status endet: Verbindungsfehler, Zeitüberschreitung, TLS-Fehler, DNS-Fehler, ungültige Antwort. Nicht dazu gehören URLs, die aus einem anderen Grund keinen Statuscode haben: durch robots.txt gesperrt, vom Zielschutz abgelehnt, an einer Grenze übersprungen oder noch nicht abgerufen, außerdem „zu viele Weiterleitungen“, weil jede Seite der Kette einen Status hat.
  2. **Verlinkende Seiten** sind die internen Seiten mit einem gespeicherten Link auf eine der gewählten Fehlerseiten, je Fehlerseite höchstens so viele wie eingestellt (Standard 10, wählbar auch „alle“ und „keine“). Ausgewählt wird in der Reihenfolge der gespeicherten Seiten, damit das Ergebnis wiederholbar ist. Jede Seite wird nur einmal abgerufen, auch wenn sie auf mehrere Fehlerseiten verlinkt oder selbst eine ist. „Verlinkt“ heißt hier und unter Nr. 4 ein direkter Link in der Datei; eine Weiterleitung allein zählt nicht.
  3. **Abruf** nach den Regeln von „Neu crawlen“ oben, mit der Konfiguration des Crawls (Tempo, Threads, robots.txt, Zielschutz). Neue Links auf den abgerufenen Seiten werden wie dort eingereiht. **Klarstellung 27.12.2026 (Festlegung des Orchestrators):** „Eingereiht“ heißt bei beiden Aktionen, dass die neuen URLs in der Warteschlange stehen und erst „Fortsetzen“ sie abruft. So ruft die Aktion genau die URLs ab, die der Dialog nennt. Über mehrere Durchläufe gehen sie nicht verloren.
  4. **Ergebnis** je geprüfter Fehlerseite, genau eines davon: *behoben* (Statuscode jetzt 2xx oder 3xx); *nicht mehr verlinkt* (weiterhin Fehler, aber keine gespeicherte Seite verlinkt mehr auf sie, und vorher tat es mindestens eine); *weiterhin Fehler* (alle übrigen, auch solche, die schon vorher niemand verlinkte). Wurden wegen der Höchstzahl nicht alle verlinkenden Seiten abgerufen, zählen die Links der übrigen weiter; die Zusammenfassung nennt dann, bei wie vielen Fehlerseiten das so war. Bei „keine“ entfällt diese Zahl; stattdessen sagt ein Satz, dass verlinkende Seiten nicht geprüft wurden und „nicht mehr verlinkt“ deshalb nicht feststeht. Es gilt dann der Stand der Links in der Datei nach der Prüfung; Links aus mitgeprüften Fehlerseiten sind damit schon aktuell.
  5. **Abbruch:** Es beginnt kein neuer Abruf, nur laufende enden. Bereits ersetzte Daten bleiben gültig, nicht abgerufene URLs behalten ihre alten Daten. Die Zusammenfassung zählt nur die abgerufenen Fehlerseiten und nennt die Zahl der nicht geprüften.
  - [ ] Crawl mit je einer internen Seite 404, 500 und ohne Antwort, einer externen 404 und einer durch robots.txt gesperrten URL: Geprüft werden genau die vier Fehlerseiten; die gesperrte wird nicht angefragt.
  - [ ] Seite A verlinkt auf `/weg` (404). Vor der Prüfung wird der Link auf A entfernt: Mit verlinkenden Seiten lautet das Ergebnis „nicht mehr verlinkt“, mit „keine“ lautet es „weiterhin Fehler“.
  - [ ] `/wechsel` liefert beim zweiten Abruf 200: Ergebnis „behoben“.
  - [ ] Eine Fehlerseite mit 25 verlinkenden Seiten: Standard ruft 10 davon ab, „alle“ ruft 25 ab; die Zusammenfassung nennt bei 10 eine Fehlerseite mit unvollständig geprüften Links.
  - [ ] Eine Seite, die auf drei Fehlerseiten verlinkt, wird genau einmal angefragt.

### CRAWL-132 Konfigurationsprofile
- **Priorität:** P0
- **Beschreibung:** Die gesamte Crawl-Konfiguration kann als Profil gespeichert, geladen und als Standard festgelegt werden. Systemweite Einstellungen (Sprache, Speicherort, Proxy, Aufbewahrung, Design) gehören nicht zum Profil.
- **Eingaben/Konfiguration:** Konfiguration › Profile: Speichern unter, Laden, Zuletzt geladen, „Aktuelle Konfiguration als Standard speichern“, „Standard zurücksetzen“; ein einheitlicher Konfigurationsdialog mit Navigationsleiste und Schaltflächen OK/Abbrechen (Abbrechen verwirft alle Änderungen seit dem Öffnen).
- **Ausgabe:** Datei `*.ospiderconfig` (JSON, versioniert, menschenlesbar).
- **Akzeptanzkriterien:**
  - [ ] Speichern → Laden ergibt eine identische Konfiguration (Round-Trip-Test über alle Optionen).
  - [ ] Ein Profil ohne einzelne Schlüssel lädt fehlende Werte mit Standardwerten (Vorwärtskompatibilität); unbekannte Schlüssel werden ignoriert und gemeldet.
  - [ ] Passwörter sind nicht im Profil enthalten (nur Verweis auf Schlüsselbund bzw. Auth-Profil, OUT-223).
  - [ ] „Standard zurücksetzen“ stellt die Werkseinstellungen wieder her.
  - [ ] Das Profil kann von CLI (`--config`) und geplanten Crawls verwendet werden.
  - [ ] Segmente, eigene robots.txt, Include/Exclude, Umschreibungen, CDNs, Header werden im Profil gespeichert.
- **Testfixture:** Unit-Test in `os-model` (Round-Trip), Profil-Datei `tests/fixtures/crawl-config/minimal.ospiderconfig`.

### CRAWL-133 Konfigurations-Diff zum Standard
- **Priorität:** P2
- **Verweis:** siehe OUT-224 (führend). Optionen des Konfigurationsprofils (CRAWL-132) erscheinen dort mit ihrem stabilen Schlüssel `bereich.option`.

### CRAWL-134 Segmente
- **Priorität:** P1
- **Beschreibung:** Benannte, farbige Gruppen von URLs anhand von Regeln (z. B. „Produktseiten“, „Blog“, „Wichtige Seiten“). Jede URL erhält höchstens ein Segment: Segmente werden in der Reihenfolge der Liste geprüft, das erste passende gewinnt. Segmente können sich auf andere Segmente beziehen; Abhängigkeiten müssen weiter oben stehen. Sie können vor, während oder nach dem Crawl angelegt werden. Dieser Eintrag ist führend für Definition, Regelmodell und Zuordnungssemantik. Darstellung: UI-020 (Spalte und Segmentfilter), UI-067 (Segments-Tab), UI-068 (Konfigurationsdialog); Export auf ein Segment: OUT-011; Sitemap je Segment: OUT-130.
- **Eingaben/Konfiguration:** Konfiguration › Segmente: Liste (Name – eindeutig ohne Beachtung der Groß-/Kleinschreibung, 1–64 Zeichen –, Farbe, Reihenfolge); Import/Export der Segmentliste als JSON; je Segment Regelgruppen: Bedingungen innerhalb einer Gruppe UND-verknüpft, Gruppen untereinander ODER-verknüpft. Bedingung = Feld (beliebige Spalte des Crawls, inkl. Adresse, Statuscode, Indexierbarkeit, Crawl-Tiefe, Inhaltstyp, Wortanzahl, API-Daten, Nachlauf-Analysewerte, Issues, anderes Segment) + Operator (enthält, enthält nicht, ist gleich, ist nicht gleich, beginnt mit, endet mit, Regex passt, Regex passt nicht, größer als, kleiner als, größer gleich, kleiner gleich, ist leer, ist nicht leer, hat Issue, hat Issue nicht, ist in Segment, ist in keinem Segment) + Wert. „ist in Segment“ und „ist in keinem Segment“ beziehen sich nur auf weiter oben stehende Segmente.
- **Ausgabe:** Feld `Segment` `segment` je URL (Name und Farbe) als einzige Zuordnung, die alle Ansichten, Filter, Visualisierungen, Exporte, Berichte und Sitemaps verwenden (keine eigene Neuberechnung in Folgefunktionen). Darstellung siehe UI-020/UI-067/UI-068, Export siehe OUT-011/OUT-130.
- **Operator-Semantik:** Textoperatoren (enthält, ist gleich, beginnt/endet mit) vergleichen case-sensitiv (OS-Festlegung; `(?i)` über den Regex-Operator für case-insensitiv); numerische Operatoren nur auf numerischen Feldern, Leerwerte erfüllen keinen numerischen Vergleich; „Regex passt“ = Suche (Treffer irgendwo, siehe Konventionen); „ist leer“ trifft auf fehlende und leere Werte zu; Felder mit mehreren Werten (z. B. `Titel 1`, `Titel 2`) erfüllen eine Bedingung, wenn mindestens ein Wert sie erfüllt.
- **Akzeptanzkriterien:**
  - [ ] Regel „Adresse enthält `/produkt/`“ auf `crawl-shop`: genau die 40 Produkt-URLs tragen das Segment (Zähler im Segment-Bereich = 40).
  - [ ] Zwei überlappende Segmente („Shop“: Adresse enthält `/produkt/`; „Alle Seiten“: Inhaltstyp enthält `html`): Produkt-URLs erhalten „Shop“, wenn „Shop“ oben steht; nach Tausch der Reihenfolge erhalten sie „Alle Seiten“.
  - [ ] UND/ODER: Gruppe 1 = {Adresse enthält `/produkt/` UND Statuscode = 404}, Gruppe 2 = {Adresse enthält `/blog/`}: Segment enthält genau die 404-Produktseiten plus alle Blogseiten.
  - [ ] Regel „Statuscode größer als 399“ funktioniert numerisch (404 und 500 ja, 200 und 301 nein; nicht lexikalisch; Referenz-Fix); Zeilen ohne Statuscode erfüllen sie nicht.
  - [ ] Regex-Operator verwendet den gemeinsamen Dialekt; eine ungültige Regex wird beim Speichern mit Zeile und Position gemeldet und das Segment nicht gespeichert (Referenz-Fix).
  - [ ] Bedingung „ist in Segment Shop“ in Segment „Shop-Fehler“ (unterhalb von „Shop“) funktioniert; dieselbe Bedingung in einem Segment **oberhalb** von „Shop“ wird beim Speichern als ungültig markiert.
  - [ ] Änderung der Segmente nach dem Crawl aktualisiert alle Ansichten ohne Neucrawl (Request-Zähler unverändert) in < 5 s bei 100 000 URLs. OS-Festlegung: Dieses Budget gilt verbindlich (auch für UI-020); das frühere UI-Budget „1 Mio. URLs in 5 s“ entfällt, weil Segmentregeln den gemeinsamen Backtracking-Regex-Dialekt nutzen (Konventionen) und dafür keine lineare Laufzeit garantiert ist. Für 1 Mio. URLs gilt < 60 s.
  - [ ] Segmente, die vor dem Crawl angelegt wurden, werden neuen URLs während des Crawls sofort zugeordnet (≤ 1 s nach dem Speichern der URL).
  - [ ] Zwei Segmente mit Namen „Blog“ und „blog“ werden beim Speichern abgewiesen; ein leerer Name oder mehr als 64 Zeichen ebenso.
  - [ ] Segment „Rest“ mit Bedingung „ist in keinem Segment“ (unterhalb aller anderen) enthält genau die URLs ohne anderes Segment.
  - [ ] Export → Import der Segmentliste als JSON ergibt eine identische Zuordnung.
  - [ ] Segmente werden im Profil und in der Crawl-Datei gespeichert; Öffnen eines Crawls zeigt die damals gespeicherten Segmente, „Konfiguration übernehmen“ (CRAWL-127) übernimmt sie ins aktuelle Profil.
  - [ ] URLs ohne passendes Segment haben ein leeres Segment und sind über den Filter „Kein Segment“ erreichbar; Summe aller Segmentzähler + „Kein Segment“ = Anzahl interner URLs.
  - [ ] Bedingungen auf Werte der Crawl-Analyse (z. B. Link Score) oder auf API-Daten sind vor Abschluss der Analyse (CRAWL-141) bzw. des API-Abrufs als „ausstehend“ gekennzeichnet und weisen der URL kein Segment zu; danach werden sie automatisch neu ausgewertet (ohne Neucrawl).
- **Testfixture:** `crawl-shop` (40 Produktseiten, davon 3 mit 404, 10 Kategorieseiten, 10 Blogseiten, 1 Seite mit 500) mit vordefiniertem Segment-Profil `segments.ospiderconfig`.
- **Nachtrag 29.11.2026 (Festlegung des Orchestrators nach dem Fix `fix-segment-busy`) – gültige Regel und Schreibsperre:** (1) Jede Stelle, die Segmente zuordnet oder ihre Statistik zeigt (Zuordnung während und nach dem Crawl, „Segmente neu zuordnen“, Segment-Bereich der Seitenleiste, Kostenvoranschlag und KI-Lauf nach 08 AI-020), verwendet die zum Aufruf in der Crawl-Datei gespeicherten Segmentregeln; eine ältere Regel wird nie in die Konfiguration zurückgeschrieben. (2) Hält ein anderer Schreiber die Crawl-Datei gesperrt (z. B. die Crawl-Analyse), wartet die Zuordnung auf die Sperre, statt sofort zu scheitern; erst nach Ablauf der Wartezeit der Verbindung meldet sie einen Fehler. (3) Eine nur lesend geöffnete Crawl-Datei zeigt die gespeicherte Zuordnung.
  - [ ] Regel in der Konfiguration der Crawl-Datei von „/produkt/“ auf „/blog/“ geändert, danach sofort „Segmente neu zuordnen“ → Zuordnung nach „/blog/“, die Konfiguration enthält weiter „/blog/“.
  - [ ] Dieselbe Änderung, danach sofort der Segment-Bereich der Seitenleiste → Zähler der Regel „/blog/“.
  - [ ] Zuordnung, während eine zweite Verbindung die Schreibsperre hält und sie innerhalb der Wartezeit freigibt → Zuordnung gelingt ohne Fehlermeldung.

### CRAWL-135 Kommandozeile / Headless-Betrieb
- **Priorität:** P0
- **Verweis:** siehe OUT-180 (führend). Crawl-seitige Schalter des CLI-Blocks OUT-180 bis OUT-209 sind in ihren Einträgen definiert, nämlich `--resolve` (CRAWL-123), `--auth-config` (OUT-223), `--load-crawl <ID> --resume` samt SIGINT-Verhalten (CRAWL-126) und die Felder von `--json-progress` (CRAWL-130).

### CRAWL-136 Geplante Crawls
- **Priorität:** P1
- **Verweis:** siehe OUT-160 (führend). Crawl-seitig gilt nur, dass ein geplanter Lauf aus dem Block OUT-160 bis OUT-171 ein CLI-Prozess ohne Oberfläche ist und daher nicht pausiert, sondern nur abgebrochen werden kann (OUT-171), während Pausieren und Fortsetzen nach CRAWL-126 nur interaktiv bzw. per `--resume` möglich sind.
- **Nachtrag 09.11.2026 (1.x):** Ab OUT-286 lassen sich laufende geplante und per CLI gestartete Läufe über die Crawl-Verwaltung pausieren und fortsetzen, sofern der Besitzerprozess erreichbar ist. Der Satz oben gilt bis zur Umsetzung von OUT-286 und danach nur noch für Besitzerprozesse ohne Steuerkanal.

### CRAWL-137 Oberflächensprache
- **Priorität:** P0
- **Verweis:** siehe UI-121 (führend). Crawl-seitig gilt nur, dass der SERP-Upload Kopfzeilen in Deutsch und Englisch akzeptiert (CRAWL-031).

---

## O. Ergänzungen (Revision 2)

Die folgenden Einträge wurden nach dem Review angehängt. Sie gehören thematisch zu den Abschnitten H (Erweitert), E/N (Konfiguration, Persistenz) und B (Vergleich); die Nummern folgen dem Schema „neue IDs anhängen“. Seit Revision 3 sind CRAWL-138, CRAWL-139, CRAWL-142 und CRAWL-144 Verweis-Stubs.

### CRAWL-138 HTML-Validierung durchführen
- **Priorität:** P1
- **Verweis:** siehe TECH-008 (führend). Crawl-seitig gilt, dass die Engine ohne den Schalter keine Validierungs-Rohdaten (Positionen und Anzahl von `<html>`, `<head>`, `<body>`, Head-beendende Elemente) erhebt und ein während einer Pause eingeschalteter Schalter nur für danach gecrawlte Seiten wirkt.

### CRAWL-139 Green Hosting für die CO2-Berechnung
- **Priorität:** P2
- **Verweis:** siehe TECH-292 (führend). Die Engine speichert dafür die übertragenen Bytes getrennt nach internen und externen Ressourcen (CRAWL-022).

### CRAWL-140 Voreinstellungen (crawl-relevante Grenzwerte)
- **Priorität:** P0
- **Beschreibung:** Die Referenz bündelt Grenzwerte, die Filter steuern, unter Spider › Voreinstellungen. OpenSpider übernimmt diese Seite im Konfigurationsdialog. Die fachliche Wirkung jedes Grenzwerts ist im Zielbereich spezifiziert; dieser Eintrag legt fest, welche Grenzwerte die Seite enthält, wo sie verbindlich definiert sind und welche davon die **Crawl-Engine** betreffen (weil Rohdaten erhoben werden müssen). Grundregel: Filter werden aus gespeicherten Rohwerten berechnet, Grenzwertänderungen wirken daher ohne Neucrawl (ONPAGE-002). Kern (P0) sind Seite und Mechanik; die Größengrenzwerte für den Suchmaschinen-Abruf sind Teilumfang `[P1]`.
- **Eingaben/Konfiguration:** Spider › Voreinstellungen, gruppiert:
  - **Seitentitel / Meta-Beschreibung / URL / H1 / H2 / Bilder (Größe, Alt-Text) / Inhalt (geringe Wortzahl)**: Schlüssel und Defaults verbindlich in ONPAGE 0.3 (u. a. `image.max_kb` = 100, `content.low_word_count` = 200).
  - **Soft-404-Text** (Referenzstand): Liste von Phrasen, `content.soft404_phrases`, verbindlich in ONPAGE-147.
  - **Links**: `high_internal_outlinks` (1 000, TECH-138), `high_external_outlinks` (100, TECH-137), `high_crawl_depth` (4, TECH-132), nicht beschreibende Ankertexte (TECH-Links).
  - **Größengrenzen für Suchmaschinen-Abruf** (Referenz: konfigurierbar, siehe Q34): `validation.html_doc_max_bytes` (Standard 2 097 152 = 2 MiB, TECH-289) und `validation.resource_max_bytes` (Standard 2 097 152, TECH-290).
- **Ausgabe (Spalten/Filter/Export):** Filterbezeichnungen enthalten den aktuellen Wert (z. B. „HTML-Dokument über 2 MB“, „Bilder über 100 KB“).
- **Akzeptanzkriterien:**
  - [ ] Die Seite „Voreinstellungen“ zeigt alle oben genannten Gruppen; jeder Wert ist mit seinem Schlüssel im Profil gespeichert (Round-Trip CRAWL-132).
  - [ ] [P1] Crawl-seitige Pflicht: Für jede HTML-Seite und jede Ressource wird `Größe` (dekomprimiert, CRAWL-022) auch dann bestimmt, wenn sie den Grenzwert übersteigt; ist der Body wegen CRAWL-075 abgeschnitten, wird `Content-Length` bzw. bei fehlendem Header die bis zum Abbruch gelesene Größe mit Vermerk `Abgeschnitten` verwendet.
  - [ ] [P1] Ein HTML-Dokument mit 2 097 153 Bytes erscheint bei Standard im Filter TECH-289; nach Änderung von `validation.html_doc_max_bytes` auf 3 MiB nicht mehr – ohne neuen Request (Request-Zähler unverändert).
  - [ ] [P1] `validation.html_doc_max_bytes` größer als „Max. Seitengröße“ (CRAWL-075) wird beim Speichern mit Warnung „Grenzwert kann nicht erkannt werden, wenn Seiten vorher abgeschnitten werden“ angenommen, nicht abgelehnt.
  - [ ] Soft-404-Text: Eine leere Phrasenliste deaktiviert den Filter (Hinweis statt 0), die Engine erhebt aber weiterhin Titel/H1/Inhaltsbereich.
  - [ ] Ungültige Werte (negativ, min > max, nicht numerisch) werden beim Speichern abgewiesen, das Feld wird markiert.
  - [ ] „Standard zurücksetzen“ auf der Seite setzt nur die Voreinstellungen zurück, nicht die übrige Konfiguration.
- **Testfixture:** `crawl-validation/big-2mb-plus.html` (2 097 153 Bytes, gzip), `/big-2mb.html` (2 097 152 Bytes), `/big.js` (2,5 MiB); `onpage-content/soft404-*.html`.

### CRAWL-141 Automatische Crawl-Analyse am Crawl-Ende
- **Priorität:** P0
- **Beschreibung:** Einige Kennzahlen und Filter (u. a. Link Score, verwaiste URLs, Sitemap-Filter, Kanonisierungsketten, Near-Duplicates) benötigen den vollständigen Linkgraphen und werden in einem Nachlauf berechnet. Dieser Eintrag ist **führend für den Ablauf** der Crawl-Analyse: Auslösung, Teilschritte, Abbruch, Veraltung, Persistenz. Welche Filter und Spalten ein Teilschritt befüllt, legen die Fachspecs fest (TECH-005, ONPAGE-007, INTEG; Link Score TECH-145); Fortschrittsanzeige und Kennzeichnung „Crawl-Analyse erforderlich“ in der Oberfläche: UI-080. Mehrere Kriterien dieses Dokuments (CRAWL-027, CRAWL-059, CRAWL-131, CRAWL-134) setzen die Analyse voraus.
- **Eingaben/Konfiguration:** Konfiguration › Crawl-Analyse: „Automatisch am Crawl-Ende analysieren“ (Schlüssel `analysis.auto_at_end`; OS-Default: an – die Referenz beschreibt den Schalter, nennt aber keinen Standard, Q35) und je Teilschritt ein Schalter (Standard: alle an): **Link Score**, **Kanonisierungen**, **Paginierung**, **Hreflang**, **Links**, **Sitemaps**, **Inhalt** (Near-Duplicates, semantisch ähnlich, geringe Relevanz), **Bilder** (nur mit JS-Rendering wählbar), **Analytics**, **Search Console**, **Linkmetriken**, **AMP**. Kanonisierungen und Links sind OS-Ergänzungen (TECH-005). Gehört zum Konfigurationsprofil. Manueller Start über das Menü „Crawl-Analyse › Starten“.
- **Ablauf (verbindlich):**
  1. Automatische Auslösung (Schalter an) bei regulärem Ende (Warteschlange leer), bei Ende durch ein Limit (CRAWL-066 ff.) und bei „Stopp“. Keine automatische Auslösung bei Pause, Ressourcenschutz-Pause (CRAWL-129) und Unterbrechung (CRAWL-125).
  2. Manueller Start ist nach Crawl-Ende und während einer Pause möglich; während einer Pause mit dem Hinweis, dass die Ergebnisse unvollständig sein können.
  3. Abgewählte Teilschritte werden übersprungen; Teilschritte ohne Datengrundlage (z. B. Bilder ohne JS-Rendering, Analytics ohne verbundene API) gelten als „nicht anwendbar“. Voneinander unabhängige Teilschritte laufen parallel.
  4. Abbruch: Bereits fertige Teilschritte bleiben gültig, abgebrochene bleiben „ausstehend“.
  5. Ergebnisse werden in der Crawl-Datei gespeichert; erneutes Öffnen zeigt sie ohne Neuberechnung.
  6. Veraltung: Nach „Neu crawlen“, „Entfernen“, „URLs hinzufügen“ (CRAWL-131) oder einer Konfigurationsänderung, die einen Teilschritt betrifft, gilt die Analyse als veraltet; sie wird nicht automatisch neu gestartet.
  7. Der abschließende Checkpoint der Crawl-Analyse wartet höchstens 100 ms auf laufende Lesezugriffe; verbleibende WAL-Frames werden wie nach einer Pause im Hintergrund zurückgeführt (CRAWL-126). Die Analyse gilt als abgeschlossen, sobald ihr letzter Commit dauerhaft ist, nicht erst nach der Rückführung (OS-Festlegung vom 01.11.2026).
- **Ausgabe:** Zustand der Analyse je Crawl (nicht gestartet / läuft / abgeschlossen / unvollständig / veraltet) und je Teilschritt (ausstehend / fertig / übersprungen / nicht anwendbar); Crawl-Übersicht vermerkt Zeitpunkt der letzten Analyse.
- **Akzeptanzkriterien:**
  - [ ] Schalter an: Endet ein Crawl regulär (Warteschlange leer) oder durch ein Limit (CRAWL-066 ff.), startet die Analyse innerhalb von 1 s automatisch; Filter „Verwaiste URLs“ der Fixture ist danach befüllt.
  - [ ] Schalter an: Wird der Crawl pausiert, startet **keine** Analyse; erst nach Fortsetzen und regulärem Ende. Ein manueller Start während der Pause ist möglich und setzt den Analysezustand auf „unvollständig“.
  - [ ] Schalter an, Abbruch durch Absturz: beim Wiederöffnen wird die Analyse nicht automatisch gestartet; die Filter zeigen „Crawl-Analyse erforderlich“.
  - [ ] Schalter aus: Nach Crawl-Ende läuft keine Analyse; analyseabhängige Filter zeigen „Crawl-Analyse erforderlich (Jetzt starten)“, nicht 0; „Crawl-Analyse › Starten“ führt sie manuell aus.
  - [ ] Abbruch nach dem ersten Teilschritt: dessen Ergebnisse bleiben sichtbar, alle übrigen Teilschritte stehen auf „ausstehend“.
  - [ ] Abgewählter Teilschritt: seine Filter bleiben „–“; die übrigen werden befüllt.
  - [ ] Teilschritt „Bilder“ ist ohne JS-Rendering nicht wählbar und steht auf „nicht anwendbar“.
  - [ ] CLI/geplante Crawls: Der Schalter gilt auch headless; ist er aus und ein angeforderter Export enthält analyseabhängige Filter, wird die Analyse vor dem Export trotzdem ausgeführt und eine Hinweiszeile auf stderr ausgegeben (OS-Festlegung: Exporte sollen nie stillschweigend leer sein).
  - [ ] Listen-Crawl aus einer Sitemap (CRAWL-027): Sitemap-Filter sind erst nach der Analyse befüllt; mit Schalter an ist das ohne Nutzeraktion der Fall. Im Listenmodus liefern nur Teilschritte mit Datengrundlage Werte.
  - [ ] Wird während einer laufenden Analyse ein neuer Crawl gestartet, wird die Analyse sauber abgebrochen und der alte Crawl als „Analyse unvollständig“ markiert.
  - [ ] Erneutes Öffnen eines analysierten Crawls zeigt die Ergebnisse ohne Neuberechnung (keine Analyseabfrage im Log).
  - [ ] Laufzeitbudget: siehe UI-080 bzw. PERF (1 Mio. URLs / 20 Mio. Links ohne semantische Schritte ≤ 3 min auf Referenzhardware).
- **Testfixture:** `crawl-sitemaps` (verwaiste URL `/nur-in-sitemap`), Sitemap-Listen-Crawl, `crawl-site-100` mit Pause; `crawl-js` für den Teilschritt Bilder.

### CRAWL-142 Update-Prüfung und Fokus-Modus (Abgrenzung)
- **Priorität:** P1
- **Verweis:** siehe OUT-250 (führend). Crawl-seitig gilt nur, dass Update-Prüfung, Update-Download und der in UI-005 beschriebene Fokus-Modus weder einen laufenden Crawl noch die erhobenen Daten beeinflussen und ein Update nie installiert wird, solange ein Crawl läuft.

### CRAWL-143 Kontextmenü der Crawl-Verwaltung: Wirkung auf den Crawl-Zustand
- **Priorität:** P1
- **Beschreibung:** Dieser Eintrag ist führend nur dafür, wie die Aktionen der Verwaltung mit dem Crawl-Zustand (CRAWL-128) und dem Fortsetzen (CRAWL-126) zusammenwirken; führend für Aktionen und Kontextmenü der Verwaltung ist OUT-228, die Darstellung beschreibt UI-124. Die Datenbank-ID ist die Brücke zur Kommandozeile (`--load-crawl <ID>`, `--load-crawl <ID> --resume`, `--crawl-comparison <ID> <ID>`) und muss direkt kopierbar sein. Aktionen auf laufenden Crawls sind eingeschränkt; Aktionen auf pausierten Crawls dürfen die Fortsetzbarkeit nicht zerstören.
- **Eingaben/Konfiguration:** Aktionen „Datenbank-ID kopieren“ und „Fortsetzen“ zusätzlich zu den Aktionen aus OUT-228.
- **Akzeptanzkriterien:**
  - [ ] „Datenbank-ID kopieren“ legt genau die ID (ohne Leerzeichen, ohne Zeilenumbruch) in die Zwischenablage; bei Mehrfachauswahl eine ID je Zeile in Tabellenreihenfolge.
  - [ ] `openspider --load-crawl <eingefügte ID> --export-tabs "Intern:Alle"` exportiert genau diesen Crawl (End-to-End-Test).
  - [ ] „Fortsetzen“ ist nur bei Zustand „Pausiert“ oder „Unterbrochen“ aktiv (CRAWL-128).
  - [ ] Export eines laufenden Crawls ist deaktiviert (Tooltip „Crawl läuft – erst pausieren“); Export eines pausierten Crawls ist möglich, der Crawl bleibt fortsetzbar, und die exportierte Kopie lässt sich auf einem anderen Rechner öffnen und fortsetzen (CRAWL-126).
  - [ ] Löschen, Umbenennen und Verschieben eines laufenden Crawls sind deaktiviert; ein pausierter Crawl kann umbenannt und verschoben werden und bleibt mit unveränderter ID fortsetzbar.
  - [ ] Duplizieren eines pausierten Crawls ergibt eine eigenständig fortsetzbare Kopie mit neuer ID; Fortsetzen der Kopie verändert das Original nicht (Request-Log und Zeilenzahl des Originals unverändert).
- **Testfixture:** Integrationstest in `os-store` + UI-Test: 3 Crawls (einer im Projekt „Kunde A“, einer gesperrt, einer pausiert).

### CRAWL-144 Vergleichsmodus: Detailansichten (Links, Issues, gerenderte Seite)
- **Priorität:** P1
- **Verweis:** siehe OUT-149 (führend). Issues im Vergleich regelt OUT-143, die Gegenüberstellung der Screenshots beider Crawls OUT-153.

---

## Q. Offene Punkte / zu verifizieren

Diese Punkte sind in der öffentlichen Doku nicht eindeutig. Sie werden per Black-Box-Vergleich gegen die Referenz (normale Bedienung, eigene Fixture, ≤ 500 URLs) geprüft; Ergebnis wird hier nachgetragen.

| # | Funktion | Frage | Vorläufige OS-Festlegung |
|---|---|---|---|
| Q1 | CRAWL-003 | Werden `/x?` und `/x` als eine URL behandelt? | getrennt |
| Q2 | CRAWL-006 | Werden externe HTML-Seiten geparst (Titel etc. erfasst)? | nein |
| Q3 | CRAWL-006 | Gilt ein anderer Port auf demselben Host als intern? | intern |
| Q4 | CRAWL-009 | Unterordner + Alle Subdomains: Ordnergrenze je Subdomain? | ja |
| Q5 | CRAWL-014 | Wird der Body einer 3xx-Antwort nach Links durchsucht? | nein |
| Q6 | CRAWL-028 | Werden im Listenmodus (Tiefe 0) Ressourcen der Seiten geprüft? | nein |
| Q7 | CRAWL-039 | Werden `data-src`/Lazy-Attribute im Textmodus als Bilder erkannt? | nein |
| Q8 | CRAWL-042 | Standardwerte für Medien speichern/crawlen? | an/an |
| Q9 | CRAWL-052 | Wird `<noscript>` im Textmodus nach Links geparst? | ja |
| Q10 | CRAWL-055 | Standard für „Bilder aus srcset extrahieren“? | aus |
| Q11 | CRAWL-060 | Akzeptiert der Sitemap-Crawl Text-Sitemaps und RSS/Atom? | ja |
| Q12 | CRAWL-061 | Standardwerte der Seitendetail-Schalter? | alle an außer Barrierefreiheit |
| Q13 | CRAWL-067 | Werden Ressourcen der Seiten auf maximaler Tiefe geprüft? | ja |
| Q14 | CRAWL-072 | Standardwert „Max. Weiterleitungen“? | 10 |
| Q15 | CRAWL-074 | Zählen Ressourcen-Links zum Limit „Max. Links pro URL“? | ja |
| Q16 | CRAWL-089 | Standard „Nicht indexierbare URLs ignorieren“? | an (Revision 3 verbindlich, Black-Box-Bestätigung offen) |
| Q17 | CRAWL-090 | Standard „Paginierte URLs ignorieren“? | an |
| Q18 | CRAWL-094 → TECH-068 | Gilt ein Refresh ohne URL als selbstreferenzierend? | ja (festgelegt in TECH-068, führend) |
| Q19 | CRAWL-096 | Standardanzahl der 5xx-Wiederholungen? | 0 |
| Q20 | CRAWL-115 | Werden eigene Header auch an externe Hosts gesendet? | nein (Sicherheitsentscheidung, bewusste Abweichung möglich) |
| Q21 | CRAWL-127 | Import von Referenz-Crawldateien? | nicht vorgesehen (proprietär, Clean-Room) |
| Q22 | CRAWL-137 → UI-121 | Dezimaltrenner in CSV-Exporten bei deutscher UI? | immer `.` (an UI-121/Export-Bereich übergeben) |
| Q23 | Allgemein | Regex-Dialekt erfordert `fancy-regex` statt `regex` in `os-url`. | entschieden (Architekt): ein Dialekt `fancy-regex` mit Schrittlimit für alle Regex-Stellen inkl. URL-Mapping (OUT-146), siehe Konventionen |
| Q24 | CRAWL-119 | NTLM/Kerberos: in Referenz-Doku nicht erwähnt – Bedarf bestätigen. | P2 |
| Q25 | CRAWL-109/110/076 | Abgleichsemantik Include/Exclude: Doku verlangt für Include ausdrücklich Vollübereinstimmung; Exclude-Beispiele sind in verkürzter Wiedergabe als Teiltreffer lesbar. Black-Box: Exclude `\.pdf` (ohne `.*`) gegen `/x.pdf` – wird ausgeschlossen? | Vollübereinstimmung für beide; Schalter für Teiltreffer |
| Q26 | CRAWL-018 | Standardwert „HSTS respektieren“ (Doku nennt nur Abschaltbarkeit) | an (abgeleitet) |
| Q27 | CRAWL-027 | Erkennt der Listen-Upload URLs ohne Schema (`www.site.test/a`)? | nein, als ignorierte Zeile gezählt |
| Q28 | CRAWL-047 | Standard „Paginierung speichern“ (Doku: nur „nicht gecrawlt, nicht zur Entdeckung genutzt“) | Speichern an, Crawlen aus |
| Q29 | CRAWL-062/065 | Standardwerte der URL-Details (Antwortzeit, Last-Modified, HTTP-Header, Cookies) und Direktiven-Schalter | an/an/aus/aus; Meta Robots + X-Robots-Tag an |
| Q30 | CRAWL-100 | Verhalten der Referenz bei robots.txt 5xx/429/Timeout/DNS-Fehler (Doku schweigt; Risiko: Referenz crawlt weiter) | Host gesperrt (konfigurierbar „Alles erlauben“) |
| Q31 | CRAWL-135 → OUT-180 ff. | Exakte Syntax von `--crawl-google-sheet` (nur Release-Notes/Sekundärquellen gefunden: `<Konto> <Tabellen-URL>`) | `--crawl-google-sheet <Konto> <Tabellen-URL>` |
| Q32 | CRAWL-138 → TECH-008 | Standard „HTML-Validierung durchführen“; hängen Größenfilter (2 MB) und CO2 von diesem Schalter ab? | an; Größenfilter/CO2 unabhängig |
| Q33 | CRAWL-139 → TECH-292 | Standard „Green Hosting“; gilt der Faktor auch für externe Ressourcen? | aus; nur interne URLs |
| Q34 | CRAWL-140 | Seit welcher Version sind die 2-MB-Grenzen (Dokument/Ressource) einstellbar, und heißen sie in den Voreinstellungen genau so? (TECH-289 nennt 2 MB als aktuellen Referenzstand, früher galt eine größere Grenze) | einstellbar, Standard 2 MiB |
| Q35 | CRAWL-141 | Standard „Automatisch am Crawl-Ende analysieren“ | an |
| Q36 | CRAWL-089 / ONPAGE 0.3 | Widerspruch Standard `issues.ignore_non_indexable`: 01 = an, 02 (A-51) = aus | entschieden (Architekt): an, CRAWL-089 führend; ONPAGE 0.3/A-51 und TECH-009 nachgezogen |
| Q37 | CRAWL-144 → OUT-149 | Wie identifiziert die Referenz „hinzugefügte/entfernte“ Links (nur Ziel, oder Ziel + Ankertext)? | entschieden (Architekt): Identität (Quelle, Ziel, Linktyp), Ankertextwechsel ist eigene Änderungsart „Ankertext geändert“ – OUT-149 führend |
| Q38 | CRAWL-115 | Welche Header-Namen enthält die Referenz-Voreinstellung für die Shopify-Bot-Authentifizierung (Release-Notes einer früheren Version nennen nur die Funktion)? | `Signature`, `Signature-Input`, `Signature-Agent` (RFC 9421 / Web-Bot-Auth) |
| Q39 | CRAWL-084 | Standard „JavaScript-Fehlerberichte aktivieren“ (Referenz-Doku nennt keinen Wert) | an – vom Architekten bestätigt (nur im JS-Modus wirksam; abgestimmt mit TECH-114) |

---

## R. Quellen

Öffentliche Benutzerdokumentation, Tutorials und Release-Notes des Referenzprodukts (mehrere Hauptversionen). Die vollständige Quellenliste ist als Nachweis der Clean-Room-Erstellung außerhalb des öffentlichen Repositorys archiviert.

## Robots/Tempo

### CRAWL-145  Crawl-delay beachten
- **Priorität:** P1
- **Beschreibung:**  Crawl-delay beachten – `robots.respect_crawl_delay` (OS-Default aus, Paritätsprofil aus; **Nutzerentscheidung 28.10.2026, K2-76:** bis dahin OS-Default an); nennt die robots.txt des Hosts für den wirksamen robots-UA `Crawl-delay: n` (Dezimal, gekappt auf 0 … 60 s, Kappung als Ereignis), liegen zwischen zwei Anfragebeginnen an denselben Host:Port ≥ n s; gilt zusätzlich zu `max_urls_per_sec`/`max_per_host` (das strengere gewinnt); Hinweis „Crawl-delay: n s (angewandt)“ bzw. „(nicht angewandt)“; Akzeptanz mit simulierter Uhr. **(OS-Festlegung K2-76)** Nennt die robots.txt eines gecrawlten Hosts einen Crawl-delay, zeigt die Desktop-App das während des Crawls zusätzlich in der Statusleiste (UI-013): nicht angewandt als Hinweis „Crawl-delay n s in robots.txt – nicht angewandt“ mit Verweis auf die Option, angewandt als Grund der Begrenzung der Crawl-Rate.
- **Testfixture:** lokale Host-Antworten mit simulierter Uhr.
- **Anzeige (Nachtrag 11.11.2026, Fehlerbehebung rc.1):** Die Statusleiste (UI-013) zeigt jeden Crawl-delay-Hinweis mit gleichem Wortlaut (gleiche Ursache, gleiche Sekundenzahl) genau einmal, auch wenn er für mehrere Hosts gilt; die betroffenen Hosts stehen im Tooltip des Hinweises. `http` und `https` desselben Hosts zählen dabei als ein Host.

### CRAWL-146  adaptive Drosselung je Host
- **Priorität:** P1
- **Beschreibung:**  adaptive Drosselung je Host – `speed.adaptive_throttle` (Default an): 429/503 mit `Retry-After` (Sekunden oder HTTP-Datum, gekappt auf 300 s) → Host pausiert mindestens so lange; ohne `Retry-After` verdoppelt sich der Mindestabstand des Hosts (Start 1 s, höchstens 60 s), nach 20 erfolgreichen Antworten halbiert er sich bis 0; Zustand „Gedrosselt“ als Notice im Tick. Hosts, die gar nicht mehr antworten (nur Verbindungsfehler und Zeitüberschreitungen), behandelt CRAWL-149 (Nachtrag 09.11.2026, 1.x).
- **Nachtrag 11.12.2026 (Fix-Paket 1.1.1, Fehlerbehebung nach Tester-Rückmeldung) – Anzeige der Drosselung:** In 1.1.0 erschien bei einer Drosselung ein Dialog „Crawl-Meldung“ mit einem internen Kürzel als Ursache, und der Hinweis „Gedrosselt“ der Statusleiste (CRAWL-097, UI-013) blieb aus. Festlegung:
  - Die Drosselung eines Hosts (Mindestabstand größer 0, laufende Pause nach `Retry-After` oder die 60-s-Drosselung nach CRAWL-097) öffnet keinen Dialog.
  - Solange mindestens ein Host gedrosselt ist, zeigt die Statusleiste den Hinweis „Gedrosselt“. Sein Tooltip nennt die betroffenen Hosts und erklärt in einem Satz, was geschieht: Der Server hat Anfragen abgewiesen oder um Wartezeit gebeten (Statuscode 429 oder 503); OpenSpider wartet deshalb zwischen den Anfragen an diesen Host und wird von selbst wieder schneller, sobald der Host normal antwortet.
  - Der Kern meldet Beginn und Ende je Host als Notice im Tick: `crawl-throttled` und `crawl-throttle-cleared`, jeweils mit dem Argument `host`. „Ende“ heißt: Mindestabstand 0 und keine laufende Pause oder 60-s-Drosselung mehr.
  - [ ] Ein Host antwortet mit 429 ohne `Retry-After` → die Statusleiste zeigt „Gedrosselt“, der Tooltip nennt den Host und den erklärenden Satz; es öffnet sich kein Dialog.
  - [ ] Sobald der Host nicht mehr gedrosselt ist (simulierte Uhr), meldet der Kern `crawl-throttle-cleared` für diesen Host und der Hinweis verschwindet, wenn kein weiterer Host gedrosselt ist.
  - [ ] Bei zwei gedrosselten Hosts nennt der Tooltip beide; endet die Drosselung des einen, bleibt der Hinweis für den anderen stehen.
  - [ ] Der Hinweis zum begrenzten Crawl-delay (CRAWL-145, Nachtrag 11.11.2026) bleibt unverändert.
- **Testfixture:** lokale Host-Antworten mit simulierter Uhr.

### CRAWL-147  Auto-Tempo
- **Priorität:** P1
- **Beschreibung:**  Auto-Tempo – `speed.auto` (Default aus): AIMD je Host über die Parallelität, Start 1, +1 je 10 erfolgreiche Antworten mit Antwortzeit < 1,5 × gleitender Median (höchstens `min(threads, max_per_host)`), Halbierung bei 429/503/Timeout oder Antwortzeit > 3 × Median; wirkt nicht, wenn `max_urls_per_sec` gesetzt ist. Vorrang des Abstands: max(Crawl-delay, Retry-After, adaptiver Abstand, 1/`max_urls_per_sec`).
- **Testfixture:** lokale Host-Antworten mit simulierter Uhr.

---

## Nachtrag 09.11.2026: Funktionen für 1.x (nach 1.0)

Die folgenden Einträge sind **OpenSpider-Festlegungen (OS-Festlegung, Nutzerentscheidung 09.11.2026)** ohne Paritätsbezug. Sie gehören unabhängig von ihrer Priorität zum Meilenstein **1.x (nach 1.0)** (Zuordnung `README.md`, Meilensteinzuordnung). Bestehende Einträge bleiben gültig; wo sie berührt werden, steht dort ein Verweis.

### CRAWL-148 Relative Sitemap-Angaben bei manueller Eingabe
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0)
- **Beschreibung:** In „Diese Sitemaps crawlen“ (CRAWL-059, Schlüssel `sitemaps.urls`) dürfen Einträge relativ angegeben werden, z. B. `/sitemap.xml` oder `sitemaps/news.xml`. Sie werden beim Crawl-Start gegen die Start-URL aufgelöst (WHATWG-URL-Auflösung wie bei Links, CRAWL-002). So lässt sich ein Profil für mehrere Websites oder für Staging und Produktion verwenden, ohne die Sitemap-Liste anzupassen. Bisher wurden solche Einträge stillschweigend verworfen.
- **Eingaben/Konfiguration:** Textfeld wie CRAWL-059, eine Angabe pro Zeile. Absolute Angaben (`http`/`https` mit Host) bleiben unverändert; alle anderen nicht leeren Zeilen gelten als relativ. Basis ist die Start-URL nach Ergänzung des Schemas (OUT-182) und vor Weiterleitungen (die Sitemap gehört zur eingegebenen Website, nicht zu einem Weiterleitungsziel).
- **Ausgabe:** Wie CRAWL-058/059. Die aufgelöste URL steht im Sitemaps-Bereich mit Herkunft `config`; der Konfigurationsdialog zeigt unter dem Feld je relativer Zeile die aufgelöste Adresse als Vorschau, sobald eine Start-URL eingegeben ist.
- **Akzeptanzkriterien:**
  - [ ] Start-URL `https://site.test/shop/`, Einträge `/sitemap.xml` und `extra.xml` → abgerufen werden `https://site.test/sitemap.xml` und `https://site.test/shop/extra.xml` (Request-Log).
  - [ ] Ein relativer und ein absoluter Eintrag, die auf dieselbe URL zeigen, führen zu genau einem Abruf (Regel aus CRAWL-059).
  - [ ] Listenmodus (keine Start-URL): Relative Einträge werden nicht abgerufen; der Crawl startet trotzdem, und das Crawl-Log sowie die Statusleiste nennen je verworfenem Eintrag „relative Sitemap-Angabe ohne Start-URL: <Eintrag>“. Ein CLI-Lauf schreibt dieselbe Warnung auf stderr (Exit-Code unverändert).
  - [ ] Einträge mit anderem Schema (`ftp:`, `file:`) und unparsebare Zeilen werden weiterhin verworfen, jetzt aber mit derselben Warnung statt stillschweigend.
  - [ ] Die gespeicherte Konfiguration (OUT-221) enthält den relativen Eintrag unverändert; aufgelöst wird nur zur Laufzeit. Ein mit demselben Profil gestarteter Crawl auf `https://andere.test/` ruft `https://andere.test/sitemap.xml` ab.
  - [ ] Die per relativer Angabe gefundenen Sitemaps verhalten sich wie absolut eingetragene: Einreihung nach CRAWL-059, Include/Exclude, robots.txt und Limits gelten.
- **Testfixture:** `crawl-sitemaps` (CRAWL-058) mit zusätzlicher Startseite `/shop/` und Sitemap `/shop/extra.xml`; Listenmodus-Fall mit `out-list-order` (06).

### CRAWL-149 Host-Pause bei Nichtantwort
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0)
- **Beschreibung:** Antwortet ein Host über eine einstellbare Zeit überhaupt nicht mehr, pausiert OpenSpider die Abrufe an diesen Host, statt dessen gesamte Warteschlange in kurzer Zeit als „keine Antwort“ abzuarbeiten. Typische Ursachen sind eine Firewall, die den Crawler nach einigen Anfragen sperrt, ein überlasteter Server oder ein Ausfall der eigenen Internetverbindung. „Nichtantwort“ heißt: Jeder Abruf endet ohne HTTP-Antwort mit `Connection Timeout`, `Connection Refused`, `Connection Error` oder `DNS Lookup Failed` (Statustexte nach ONPAGE-065). Jede HTTP-Antwort, auch 4xx/5xx, zählt als Antwort; auf solche Antworten reagieren CRAWL-096/097 (Wiederholung) und CRAWL-146/147 (Drosselung). `TLS Error`, `Malformed` und robots-bedingte Sperren lösen keine Host-Pause aus, weil sie sich durch Warten nicht ändern.
- **Eingaben/Konfiguration:** Konfiguration → Geschwindigkeit, Gruppe „Nicht antwortende Hosts“ (Schlüssel `speed.unresponsive.*`):
  - `enabled` – Host-Pause aktiv (Standard an).
  - `after_s` – Zeitfenster ohne jede Antwort, nach dem der Host als nicht antwortend gilt (Standard 60 s, Bereich 10–3.600).
  - `min_failures` – Mindestzahl aufeinanderfolgender Fehlschläge des Hosts im Fenster (Standard 5, Bereich 1–100). Beide Bedingungen müssen erfüllt sein; ein Fehlschlag zählt erst nach Ausschöpfen der Wiederholungen aus CRAWL-097.
  - `auto_resume` – automatische Wiederaufnahme (Standard an).
  - `probe_interval_s` – Abstand der Prüfabrufe während der Pause: Start 30 s, nach jedem erfolglosen Prüfabruf verdoppelt, höchstens 600 s.
  - `max_pause_min` – Höchstdauer einer Host-Pause (Standard 30 min, 0 = unbegrenzt). Danach gibt der Crawl den Host auf (siehe unten).
  - Die Gruppe gehört zu den Einstellungen, die während einer Pause änderbar sind (CRAWL-126).
- **Verhalten (OS-Festlegung):**
  - **Erkennung:** Sobald für einen Host beide Schwellen erreicht sind, startet keine neue Anfrage an diesen Host mehr; laufende Anfragen werden zu Ende geführt. Die Abrufe, die im Erkennungsfenster ohne Antwort endeten (höchstens `min_failures` + Threads), werden nicht als `No Response` gespeichert, sondern wieder vorne in die Warteschlange des Hosts gestellt, damit ein kurzer Ausfall keine Fehlerzeilen hinterlässt. Abrufe vor dem Fenster bleiben gespeichert.
  - **Andere Hosts** laufen weiter (Threads und Tempo-Regeln unverändert).
  - **Crawl-Pause:** Sind alle Hosts mit offener Warteschlange gleichzeitig pausiert (typisch: eigene Verbindung weg), wechselt der gesamte Crawl in den Zustand „Pausiert – keine Antwort“. Die Warteschlange wird dabei wie bei CRAWL-126 dauerhaft gespeichert; der Prozess bleibt aktiv und führt die Prüfabrufe aus.
  - **Prüfabruf:** ein einzelner Abruf der nächsten wartenden URL des Hosts. Liefert er irgendeine HTTP-Antwort, endet die Pause: Die Antwort wird regulär gespeichert, der Host startet mit Parallelität 1 und Mindestabstand 1 s neu (Auto-Tempo und adaptive Drosselung nach CRAWL-146/147 übernehmen ab dort). Prüfabrufe zählen zu den Grenzen aus CRAWL-113/145.
  - **Ohne automatische Wiederaufnahme** gibt es keine Prüfabrufe; die Pause endet nur per Klick.
  - **Aufgeben:** Ist `max_pause_min` erreicht oder klickt der Nutzer „Host aufgeben“, werden alle wartenden URLs des Hosts mit ihrem letzten Fehlerstatus (ersatzweise `Connection Error`) als `No Response` gespeichert, ohne erneuten Abruf; der Crawl läuft mit den übrigen Hosts weiter bzw. endet regulär. Dasselbe gilt im CLI-Betrieb, damit ein unbeaufsichtigter Lauf nicht unbegrenzt wartet; ist `max_pause_min = 0`, gilt im CLI-Betrieb trotzdem 60 min.
  - **Klarstellung 29.12.2026 (Festlegung des Orchestrators) – einzelne Fehlschläge:** Erreicht ein Host innerhalb von `after_s` nach dem ersten Fehlschlag `min_failures` nicht, werden seine zurückgehaltenen Fehlschläge gespeichert, auch während der Crawl weiterläuft (typisch: tote externe Links). Ausnahme: Hat gerade ein anderer Host `min_failures` erreicht oder ist er pausiert, warten sie auf dessen Ausgang, höchstens 1.000 über alle Hosts; darüber werden die ältesten gespeichert. Die Zählung der Fehlschläge in Folge und der Beginn der Zeit ohne Antwort laufen nach dem Speichern weiter, bis der Host antwortet; so wird auch ein Host erkannt, dessen Fehlschläge wegen langer Timeouts weiter auseinanderliegen. Der Aufwand je Durchlauf der Steuerschleife hängt nicht von der Zahl der Hosts ab, bei denen nichts fällig ist.
  - **Klarstellung 29.12.2026 (Festlegung des Orchestrators) – tote externe Hosts:** Hat ein externer Host in diesem Lauf noch nie geantwortet und hat seit Beginn seiner Nichtantwort mindestens ein anderer Host geantwortet, wird er bei der Erkennung nicht pausiert, sondern sofort aufgegeben (Ereignis `host_abandoned`, wartende URLs mit ihrem letzten Fehlerstatus, ersatzweise `Connection Error`). So verlängern Links auf eine abgeschaltete fremde Domain den Crawl nicht um `max_pause_min`. Interne Hosts, externe Hosts mit früherer Antwort und ein Ausfall aller Hosts werden wie oben pausiert. `hosts_given_up` (CRAWL-154) zählt weiter nur interne Hosts.
  - **Klarstellung 29.12.2026 (Festlegung des Orchestrators) – Einzelheiten:**
    1. `max_pause_min` gilt auch bei `auto_resume = false`; „nur per Klick“ heißt: ohne Prüfabrufe.
    2. Zurückgehaltene Fehlschläge anderer Hosts werden erneut abgerufen, wenn die Pause durch eine Antwort oder „Fortsetzen“ endet, und gespeichert, wenn der Host aufgegeben wird und sonst keiner mehr pausiert.
    3. Antwortet ein Host vor Ablauf von `after_s`, werden seine Fehlschläge gespeichert, nicht wiederholt.
    4. Für „hat geantwortet“ zählen nur Abrufe von URLs des Crawls, nicht die robots.txt; ist sie nicht erreichbar, gilt CRAWL-100.
    5. „Letzter Fehlerstatus“ ist der der URL; hat sie keinen, gilt `Connection Error`.
    6. „Zurückgestellte URLs“ im Ereignis und in der Anzeige sind die bis dahin zurückgestellten URLs des Hosts; die Zahl kann während der Pause wachsen. Beim Aufgeben betrifft es alle wartenden URLs des Hosts.
    7. Beim Aufgeben gespeicherte URLs zählen zum URL-Limit wie abgerufene.
    8. Der langsame Wiederanlauf gilt nach einem Prüfabruf und nach „Fortsetzen“.
    9. Bereiche: `probe_interval_s` 1–600; `max_pause_min` ab 0 ohne Obergrenze.
    10. Solange ein Host unter Verdacht steht (`min_failures` erreicht, `after_s` noch nicht), fragt der Crawl in wachsenden Abständen (1, 2, 4 … s) mit je einer URL weiter nach. Diese Versuche zählen nicht zur Obergrenze „`min_failures` + Threads“, damit ein Ausfall unter `after_s` erkannt wird und keine Pause auslöst.
    11. Ein Host, der `min_failures` erreicht hat, aber noch nicht pausiert ist, wird beim Ende der Pause eines anderen Hosts nicht verändert; für ihn gilt Punkt 3.
  - **Klarstellung 29.12.2026 (Festlegung des Orchestrators) – einzelne tote URLs auf einem gesunden Host:** Einige dauerhaft tote URLs, etwa die letzten der Warteschlange, dürfen den Crawl nicht bis `max_pause_min` aufhalten.
    1. Ein Prüfabruf nimmt eine wartende URL des Hosts, die in diesem Lauf noch nicht versucht wurde. Gibt es keine, ruft er die URL ab, die der Host in diesem Lauf zuletzt beantwortet hat; diese Antwort wird nicht gespeichert und nicht gezählt. Hat der Host nie geantwortet, nimmt er reihum eine der gescheiterten.
    2. Endet die Pause durch eine Antwort, werden die zurückgestellten URLs je einmal erneut abgerufen. Scheitert eine dabei wieder ohne Antwort und hat der Host seit dem Ende der Pause geantwortet oder war die Antwort die eines Prüfabrufs nach Punkt 1 Satz 2, wird sie als `No Response` gespeichert und zählt nicht zur Erkennung.
    3. Folge: Antwortet ein Host und bleiben nur fünf tote URLs übrig, endet der Crawl nach dem ersten Prüfabruf (Standard 30 s) und einem weiteren Versuch je URL.
    4. (ergänzt 29.12.2026) Scheitert ein Prüfabruf an einer noch nicht versuchten URL, nimmt der nächste die zuletzt beantwortete URL, danach wechseln beide ab. So wird ein gesunder Host mit vielen toten URLs beim zweiten Prüfabruf erkannt und nie aufgegeben.
    5. (ergänzt 29.12.2026) „Zuletzt beantwortet“ umfasst je Host bis zu drei verschiedene URLs; scheitert der Prüfabruf an einer, ist beim nächsten Mal die nächste an der Reihe. Hat der Host in diesem Lauf noch nichts beantwortet, gelten die in der Crawl-Datei gespeicherten Seiten des Hosts mit Statuscode größer 0 (Fortsetzen in einem neuen Prozess); die Datei wird dafür höchstens einmal je Pause gelesen. Die robots.txt zählt nicht: Sie kann antworten, während die Seiten hängen.
    6. (ergänzt 29.12.2026) Mit `auto_resume = false` gibt es keine Prüfabrufe; tote URLs lösen dann nach „Fortsetzen“ erneut eine Pause aus. „Jetzt prüfen“ folgt den Punkten 1 bis 5.
    7. (ergänzt 29.12.2026) Hat eine schon beantwortete URL (Punkte 1, 4, 5) eine Pause des Hosts beendet, gilt der Host für den Rest des Laufs als „antwortet, hat aber tote URLs“. Erreicht er danach wieder `min_failures`, macht der Crawl sofort, ohne `after_s` abzuwarten, eine Gegenprobe: einen Abruf einer zuletzt beantworteten URL (reihum wie in Punkt 5; die Antwort wird nicht gespeichert und nicht gezählt, sie zählt aber zu den Grenzen aus CRAWL-113/145). Antwortet der Host, werden die zurückgehaltenen Fehlschläge als `No Response` gespeichert und die Zählung beginnt neu, ohne Pause und ohne langsamen Wiederanlauf. Antwortet er nicht, gilt die gewöhnliche Erkennung mit `after_s`; bis dahin folgt keine weitere Gegenprobe. So hält ein Host mit Tausenden toten URLs den Crawl nur einmal mit einer Pause auf. Das gilt auch mit `auto_resume = false`, sobald „Jetzt prüfen“ eine Pause so beendet hat.
    8. (ergänzt 29.12.2026) Jede neue Pause beginnt das Abwechseln von vorn: zuerst eine noch nicht versuchte URL, dann die jüngste beantwortete. Aus der Crawl-Datei gelten nach Punkt 5 beliebige, höchstens drei gespeicherte Seiten des Hosts; die Auswahl ist bei gleicher Datei immer dieselbe.
    9. (ergänzt 29.12.2026) Beantwortet der Host eine Gegenprobe nach Punkt 7, endet sein langsamer Wiederanlauf sofort: Der Mindestabstand von 1 s aus dem Neustart entfällt, und es gilt wieder die eingestellte Parallelität bzw. das Auto-Tempo. Sonst bliebe er bestehen, weil er erst nach 20 erfolgreichen Antworten fällt und von einem Host mit lauter toten URLs keine mehr kommen. Ein größerer Mindestabstand durch 429/503 (CRAWL-146) und `Crawl-delay` bleiben unberührt.
    10. (ergänzt 29.12.2026) Punkt 2 gilt unverändert, auch wenn der Host unmittelbar nach dem Ende einer Pause erneut ausfällt: Eine zurückgestellte URL, die dabei zum zweiten Mal scheitert, wird als `No Response` gespeichert. „Fehler erneut prüfen“ (Nachtrag 27.12.2026 zu CRAWL-131) holt sie nach.
    11. (ergänzt 29.12.2026) Zu Punkt 7: Ist `after_s` beim Erreichen von `min_failures` schon vorbei (lange Timeouts), kommt trotzdem zuerst die Gegenprobe. Läuft die Gegenprobe über `after_s` hinaus, wartet die Erkennung auf ihr Ergebnis. „Reihum“ gilt über mehrere Gegenproben hinweg: Nach einer gescheiterten ist die nächste URL an der Reihe, nach einer beantworteten beginnt die Reihe vorn. Beendet eine noch nicht versuchte URL die Pause, gilt Punkt 7 noch nicht.
  - **Klarstellung 29.12.2026 (Festlegung des Orchestrators) – Crawl-Pause von außen:** Wartet ein Crawl nur auf Hosts, zeigt die Crawl-Verwaltung „Pausiert – keine Antwort“ statt „wartet auf Fortsetzen“. „Pausieren“ aus einem anderen Prozess (OUT-286) wird angenommen und macht daraus eine gewöhnliche angeforderte Pause ohne Prüfabrufe; „Fortsetzen“ hebt alle Host-Pausen auf.
- **Ausgabe:**
  - Statusleiste (UI-013): Hinweis „Host pausiert: <host> antwortet nicht (seit <mm:ss>, nächste Prüfung in <s> s)“, bei mehreren Hosts „<n> Hosts pausiert“ mit Liste im Tooltip; bei Crawl-Pause Zustand „Pausiert – keine Antwort“.
  - Banner über der Tabelle mit den Schaltflächen „Jetzt prüfen“ (sofortiger Prüfabruf), „Fortsetzen“ (Pause sofort aufheben, ohne Prüfabruf), „Host aufgeben“; bei mehreren Hosts je Host über das Menü des Banners.
  - Crawl-Ereignisse (`crawl_events`) `host_paused`, `host_resumed`, `host_abandoned` mit Host, Zeitpunkt, Dauer und Anzahl der zurückgestellten URLs; sichtbar im Crawl-Log und auswertbar für AGENT-022.
  - CLI: Zeile auf stderr bei jedem Ereignis; `--progress json` (OUT-205) erhält das Feld `paused_hosts` (Anzahl) und während einer Crawl-Pause die Phase `paused`.
- **Akzeptanzkriterien:**
  - [ ] Fixture-Host, der nach 10 erfolgreichen Antworten alle Verbindungen ablehnt: Mit Standardwerten startet nach Erkennung (≥ 60 s und ≥ 5 Fehlschläge, simulierte Uhr) keine reguläre Anfrage mehr an diesen Host; die Zahl der als `Connection Refused` gespeicherten URLs ist 0; ein zweiter Host im selben Crawl wird weiter abgerufen.
  - [ ] Nimmt der Host nach 3 min wieder an, endet die Pause mit dem nächsten Prüfabruf (Prüfabrufe nach 30, 60, 120 s; simulierte Uhr), und die zurückgestellten URLs werden gecrawlt; das Ergebnis entspricht dem eines Crawls ohne Ausfall (URL-Menge, Statuscodes, Tiefen).
  - [ ] Ein Host, der durchgehend 503 liefert, wird nicht pausiert (er antwortet); es gelten CRAWL-096/146.
  - [ ] Alle Hosts antworten nicht (Netz der Testumgebung getrennt): Zustand „Pausiert – keine Antwort“; die Crawl-Datei hat den Stand eines pausierten Crawls (Warteschlange gespeichert); nach Wiederherstellen des Netzes läuft der Crawl ohne Nutzeraktion weiter.
  - [ ] `auto_resume = false`: keine Prüfabrufe (Request-Log); „Fortsetzen“ hebt die Pause auf.
  - [ ] Nach `max_pause_min` (Testwert 5 min) bzw. nach „Host aufgeben“ sind alle wartenden URLs des Hosts als `No Response` mit Statustext gespeichert, ohne Abruf; der Crawl endet regulär.
  - [ ] `enabled = false`: Verhalten wie vor diesem Eintrag (alle Abrufe enden als `No Response`).
  - [ ] Die Ereignisse `host_paused`/`host_resumed`/`host_abandoned` stehen mit Host und Dauer in `crawl_events`; der CLI-Fortschritt enthält `paused_hosts`.
- **Testfixture:** `crawl-retries` (CRAWL-097) erweitert um den Steuerendpunkt eines zweiten Hosts `down.site.test` (Modi: annehmen, ablehnen, Verbindung hängen lassen; umschaltbar per Test); simulierte Uhr wie CRAWL-146.

### CRAWL-150 Rendering: Warten auf Netzwerkruhe
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0)
- **Beschreibung:** Zusätzliche Warte-Strategie für das JavaScript-Rendering (CRAWL-078) neben der festen AJAX-Wartezeit (CRAWL-080). Statt nach `load` immer gleich lang zu warten, übernimmt OpenSpider das DOM, sobald die Seite eine Zeit lang ruhig ist: keine offenen Netzwerkanfragen und keine Arbeit im Event-Loop. Schnelle Seiten werden dadurch früher fertig, langsam nachladende Seiten bekommen bis zu einer Obergrenze mehr Zeit.
- **Eingaben/Konfiguration:** Spider › Rendering:
  - `rendering.wait_strategy` ∈ {`fixed` (Standard, Verhalten CRAWL-080), `network_idle`}.
  - `rendering.idle_window_ms` – Ruhefenster (Standard 500 ms, Bereich 100–5.000).
  - `rendering.idle_max_s` – Obergrenze ab `load` (Standard 10 s, Bereich 1–60).
  - `rendering.idle_ignore_open_s` – Anfragen, die länger als diese Zeit offen sind, zählen nicht mehr als offen (Standard 2 s), damit Dauerverbindungen (Long-Polling, Streaming) die Ruhe nicht verhindern.
  - Bei `network_idle` ist das Feld „AJAX-Timeout“ ausgegraut (Tooltip nennt die Strategie). Der Wechsel der Strategie ist während der Pause erlaubt (keine Änderung des Rendering-Modus im Sinn von CRAWL-077).
- **Definition „ruhig“ (OS-Festlegung):** Gemessen ab dem `load`-Ereignis gilt die Seite als ruhig, wenn während des gesamten Ruhefensters gleichzeitig gilt:
  1. **Netzwerk:** keine offene Anfrage des Dokuments und seiner Frames, ausgenommen WebSocket- und EventSource-Verbindungen sowie Anfragen, die länger als `idle_ignore_open_s` offen sind;
  2. **Event-Loop:** keine DOM-Änderung (Beobachtung aller Mutationen im Dokument) und keine Hauptthread-Aufgabe über 50 ms.
  Wird die Ruhe nicht bis `idle_max_s` erreicht, wird das DOM zu diesem Zeitpunkt übernommen. Feuert `load` nie, gilt wie in CRAWL-080 Antwort-Timeout + `idle_max_s`.
- **Ausgabe:** Gerenderte Felder wie CRAWL-078. Zusätzlich im JavaScript-Tab (TECH-101) die Spalten `Render Wait (ms)` (tatsächliche Wartezeit ab `load`) und `Render Wait Result` ∈ {`Idle`, `Max Reached`, `Fixed`}; Filter „Render Wait Limit Reached“ im JavaScript-Tab (kein Befund, nicht im Issues-Tab).
- **Klarstellung 29.12.2026 (Festlegung des Orchestrators):**
  - Das Kriterium mit der Uhr-Animation gilt für ein Ruhefenster, das länger ist als die Zeit bis zum Beginn der Animation (Test: 5.000 ms). Mit dem Standardfenster ist dieselbe Seite vorher ruhig, `Idle` ist dann richtig.
  - Feuert `load` nie, steht in `Render Wait Result` `Max Reached`. Lädt sich die Seite neu, zählt die Obergrenze ab dem ersten `load`. Blockiert ein Skript die Seite endlos, gilt das Verhalten aus CRAWL-078 (Rendering fehlgeschlagen, Rohdaten bleiben).
  - Wertebereich von `rendering.idle_ignore_open_s`: 1–60. Die Schlüssel sind über MCP nicht setzbar.
  - Anfragen aus fremden iframes sowie DOM-Änderungen im Shadow DOM und innerhalb von iframes werden nach Möglichkeit erkannt, aber nicht zugesichert; die Obergrenze gilt immer.
  - Die Toleranz von 300 ms gilt auch für die Obergrenze und für die feste Wartezeit.
  - Navigiert ein Skript während des Wartens weiter, beginnt das Ruhefenster im neuen Dokument neu; die Obergrenze zählt weiter ab dem ersten `load`. Inhalt, den das Ziel erst danach nachlädt, ist enthalten, solange das Fenster ihn erfasst.
  - Vor der ersten Seite mit `network_idle` nach einem Browserstart zeichnet OpenSpider einmal eine leere Seite ohne Netzwerkanfrage. Das erste Zeichnen des Browsers (Schriften, Grafik) ist keine Arbeit der Website und verlängert ihre Wartezeit nicht. Bei `fixed` entfällt das.
- **Akzeptanzkriterien:**
  - [ ] `crawl-js/delayed.html?ms=2000` (Inhalt per Anfrage 2 s nach `load`) → Inhalt vorhanden; `Render Wait (ms)` liegt zwischen 2.000 und 2.000 + Ruhefenster + 300.
  - [ ] Seite mit drei nacheinander ausgelösten Anfragen à 400 ms → Inhalt aller drei vorhanden.
  - [ ] Statische Seite ohne Nachladen → `Render Wait (ms)` ≤ Ruhefenster + 300 ms und `Result = Idle`; Durchschnitt über `crawl-js` deutlich unter der festen Wartezeit (Messung im Test: Summe der Wartezeiten < 50 % der Summe mit `fixed`, 5 s).
  - [ ] Seite mit Abfrage alle 200 ms (endlos) → DOM nach `idle_max_s` übernommen, `Result = Max Reached`, im Filter „Render Wait Limit Reached“.
  - [ ] Seite mit offener WebSocket-Verbindung und sonst ohne Aktivität → `Result = Idle`.
  - [ ] Seite, deren Skript 3 s nach `load` alle 100 ms das DOM ändert (Uhr-Animation) → `Max Reached`; mit `idle_max_s = 4` wird das DOM nach 4 s übernommen.
  - [ ] `wait_strategy = fixed` verhält sich byte-gleich wie vor diesem Eintrag (Regressionstest CRAWL-080); die neuen Spalten zeigen dann `Fixed` und die feste Wartezeit.
- **Testfixture:** `crawl-js` (CRAWL-077) mit neuen Seiten `chain3.html`, `polling.html`, `websocket.html`, `clock.html`, `static.html`.
- **Entscheidung (Nutzer 09.11.2026):** `network_idle` bleibt vorerst Option, Standard bleibt `fixed` bis ein Paritäts- und Laufzeitvergleich auf realen Websites vorliegt (gerenderte Inhalte gleich oder besser, Gesamtdauer kürzer).

### CRAWL-151 Getrennte Verbindungen pro Host
- **Priorität:** P1
- **Meilenstein:** 1.0 (rc.1; Nutzerentscheidung 11.11.2026)
- **Beschreibung:** Bisher teilen sich bei HTTP/2 alle Threads eine einzige TCP-Verbindung je Host. Geht auf der Strecke ein Paket verloren, stehen bis zur Neuübertragung alle Anfragen dieser Verbindung, und das Sendefenster des Servers schrumpft für alle gemeinsam. Gemessen am 11.11.2026 (rund 3 % Paketverlust, 29 ms Laufzeit): eine geteilte Verbindung rund 0,8 URLs/s bei 300-KB-Dateien, getrennte Verbindungen rund fünfmal so schnell. OpenSpider öffnet deshalb je Host mehrere Verbindungen und verteilt die Anfragen darauf. Die Zahl der gleichzeitigen Anfragen (CRAWL-112), die URL-Rate (CRAWL-113) und alle Tempo-Regeln (CRAWL-145 bis CRAWL-147, CRAWL-149) bleiben unverändert; der Server erhält nicht mehr Anfragen als bisher.
- **Eingaben/Konfiguration:** Konfiguration › Geschwindigkeit › „Verbindungen pro Host“ – `speed.connections_per_host` ∈ {`auto` (Standard), 1–6}.
  - `auto`: so viele Verbindungen wie Threads, höchstens 6 (die Zahl, die Browser unter HTTP/1.1 je Host öffnen).
  - Fester Wert n: höchstens n Verbindungen je Host. Bei 1 gilt das bisherige Verhalten unter HTTP/2.
  - Die Grenze gilt je Host (Schema, Host, Port) und für HTTP/1.1 und HTTP/2 gleich. Unter HTTP/1.1 trägt eine Verbindung eine Anfrage zur Zeit; sind alle Verbindungen belegt, wartet die Anfrage, statt eine weitere zu öffnen.
  - Folge unter HTTP/1.1 (Nutzerentscheidung 11.11.2026): Bei mehr Threads als Verbindungen laufen an einem Host höchstens so viele Anfragen gleichzeitig wie Verbindungen, bei `auto` also höchstens 6. Das ist die einzige Ausnahme vom Satz, dass die Zahl der gleichzeitigen Anfragen (CRAWL-112) unverändert bleibt; über mehrere Hosts hinweg gilt die Thread-Zahl weiter.
  - Der Abruf der `robots.txt` läuft über dieselben Verbindungen und zählt zur Grenze.
  - Änderbar während der Pause; wirkt auf danach gestartete Anfragen.
- **Verhalten:**
  1. Verbindungen entstehen nach Bedarf: Eine weitere wird erst geöffnet, wenn auf allen bestehenden Verbindungen des Hosts mindestens eine Anfrage läuft und die Grenze nicht erreicht ist.
  2. Unter HTTP/2 geht eine neue Anfrage an die Verbindung mit den wenigsten laufenden Anfragen.
  3. Lehnt der Server eine zusätzliche Verbindung ab (Verbindungsfehler, TLS-Fehler, HTTP/2 `GOAWAY` oder `REFUSED_STREAM` direkt nach dem Aufbau), während mindestens eine Verbindung zum Host besteht, wird die Anfrage ohne Fehlerzeile über eine bestehende Verbindung gestellt, und der Host bleibt für den Rest des Crawls bei der Zahl der bestehenden Verbindungen. Das zählt nicht als Wiederholung (CRAWL-096) und nicht für die Host-Pause (CRAWL-149).
  4. Leerlauf-Verbindungen werden wie bisher wiederverwendet und nach dem bestehenden Leerlauf-Timeout geschlossen.
  5. Das JavaScript-Rendering (CRAWL-078) ist nicht betroffen; dort verwaltet der Browser seine Verbindungen selbst.
- **Ausgabe:** Keine neuen Spalten. Die Debug-Info nennt je Crawl den eingestellten Wert.
- **Akzeptanzkriterien:**
  - [x] HTTP/2, Threads 5, `auto`, 100 Seiten mit `delay_ms=200`: der Fixture-Server sieht 5 TCP-Verbindungen und nie mehr als 5 gleichzeitige Anfragen.
  - [x] HTTP/2, Threads 20, `auto`: höchstens 6 TCP-Verbindungen; die gleichzeitigen Anfragen verteilen sich so, dass keine Verbindung mehr als 4 trägt.
  - [x] `speed.connections_per_host = 1`, HTTP/2, Threads 5: genau 1 TCP-Verbindung.
  - [x] HTTP/1.1, Threads 10, Wert 2: nie mehr als 2 TCP-Verbindungen und nie mehr als 2 gleichzeitige Anfragen an den Host.
  - [x] Threads 1: höchstens 2 TCP-Verbindungen für 20 Seiten (Kriterium aus CRAWL-011 gilt weiter).
  - [x] Zwei Hosts im selben Crawl: die Grenze gilt je Host getrennt.
  - [x] Server, der nur eine Verbindung je Client-Adresse annimmt (`max_connections_per_client = 1`): der Crawl läuft vollständig durch, keine URL erhält dadurch Statuscode 0, und nach der ersten Ablehnung folgt kein weiterer Verbindungsversuch über die eine Verbindung hinaus.
  - [x] Ergebnisgleichheit: Derselbe Crawl mit Wert 1 und mit `auto` liefert dieselben URLs mit denselben Statuscodes und Inhalten.
  - [x] CRAWL-113: Bei 2 URLs/s und `auto` bleibt die Rate am Fixture-Server bei höchstens 2 Anfragen je Sekunde.
- **Testfixture:** `crawl-http2` (h2 + http/1.1) und `crawl-site-100` mit `delay_ms=200`; der Fixture-Server zählt TCP-Verbindungen und gleichzeitige Anfragen je Verbindung und kennt `max_connections_per_client`.

## Nachtrag 14.12.2026: Musterbremse, Fallenwächter, Abweisungszähler und getrennte Grenzen

**Status:** Nachtrag vom 14.12.2026, Rev. 2 nach unabhängiger Prüfung am selben Tag; **vom Nutzer am 14.12.2026 freigegeben** (Pakete S3 bis S6, `docs/plan/serverbetrieb.md`; die offenen Punkte am Ende bleiben offen und sind dort einzeln gekennzeichnet). Anlass ist der Serverbetrieb als Crawl-Arbeiter der Cloud-Variante (`docs/plan/autonomo-abgleich.md`, Zeile A5 und Roadmap R9): Der dortige Crawler hat einen Schutz gegen Crawler-Fallen, eine ehrliche Aussage, ob ein Crawl vollständig ist, und eine Seitengrenze, die nur eigene Seiten zählt; nichts davon darf beim Wechsel der Engine verloren gehen. Alle sechs Einträge sind **OS-Erweiterungen und OS-Festlegungen** ohne Paritätsbezug. Sie gehören zum Meilenstein „1.x (nach 1.0)“ und zu keinem der Meilensteine M1 – M3 (README, Nachtrag 14.12.2026), sind noch keinem Release zugeordnet und erscheinen zuerst im Beta-Kanal (OUT-254).

Grundsätze:
- **Gebremst wird das Muster, nie der Lauf.** Kein Signal beendet einen Crawl.
- **Alles ist standardmäßig aus.** Ohne die Schalter unten crawlen App und CLI wie bisher: dieselben Anfragen, dieselben Zeilen. Einzige Ausnahme ist das Manifest: Die neuen Schlüssel aus CRAWL-154 bis 157 erscheinen in jeder neuen Datei; bestehende Golden-Dateien behalten alle bisherigen Zeilen und werden um die neuen ergänzt.
- **Belege werden beim Crawl geschrieben und danach nicht mehr verändert.** Auswertungen lesen nur die gespeicherten Belege und lassen die Regeln nicht erneut laufen.
- **Schwellen sind Konfigurationswerte,** damit ein Betreiber sie für einen Vergleichsbetrieb auf die Werte eines anderen Crawlers stellen kann. Sie stehen im Profilschema (neuer Bereich `trap_guard`, neue Schlüssel unter `limits` und `speed`). Über MCP-Overrides (AGENT-020) sind sie nicht setzbar, solange die dortige Liste sie nicht nennt.
- **Mehrere Threads:** Welche URLs eines Musters aufgenommen werden, hängt mit mehreren Threads von der Reihenfolge ab. Kriterien, die eine genaue Zahl oder ein Golden prüfen, laufen deshalb mit einem Thread; mit mehreren Threads gelten die Obergrenzen.
- **Änderungen in der Pause** (CRAWL-126): Geänderte Deckel, Regeln und Schwellen gelten ab dem Fortsetzen für neu gefundene URLs. Bereits abgewiesene URLs werden nicht nachgeholt, bereits geschriebene Belege bleiben.

### CRAWL-152 Musterschlüssel und Musterdeckel
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0), noch keinem Release zugeordnet
- **Beschreibung:** Jede interne URL bekommt einen **Musterschlüssel**, der URLs derselben Bauart zusammenfasst. Der **Musterdeckel** nimmt je Schlüssel höchstens eine einstellbare Zahl von URLs in die Warteschlange auf. So bleibt ein Crawl in endlosen Listen, Kalendern und Filterkombinationen nicht stecken, ohne dass der Nutzer jedes Muster vorher kennen muss.
  - **Musterschlüssel:** Ausgangspunkt ist die normalisierte, kodierte URL (CRAWL-003). Geprüft wird in dieser Reihenfolge:
    1. **Vorrangregeln** (`limits.pattern_rules`): eine Liste von Regex-Mustern nach den Konventionen dieses Kapitels (Vollübereinstimmung auf der kodierten URL, wie Include/Exclude). Trifft ein Muster, ist dieses Muster der Schlüssel; das erste treffende gewinnt. So erklärt ein Betreiber eine Familie von URLs von außen zu einem Muster. Der Eintrag „Limit nach URL-Pfad“ (CRAWL-076, P2, nicht umgesetzt) bleibt davon unberührt; er hat je Muster eine eigene Höchstzahl.
    2. Sonst besteht der Schlüssel aus **Host, Pfad und den Namen der Query-Parameter**. Der Host steht kleingeschrieben und ohne Schema voran, mit Port nur, wenn er vom Standardport abweicht (`http` und `https` desselben Hosts teilen sich ein Muster). Der Host gehört dazu, weil ein Crawl mehrere Subdomains umfassen kann (CRAWL-008).
    3. **Pfad:** ohne führenden und ohne abschließenden Schrägstrich in Segmente zerlegt (`/seite/17` und `/seite/17/` sind zwei URLs, aber ein Muster; die Wurzel `/` hat den Schlüssel `host/`). Ein Segment nur aus Ziffern wird zu `{n}`, gleich wie lang. Ein anderes Segment, das nur aus Hexadezimalzeichen und Bindestrichen besteht, mindestens ein Hexadezimalzeichen enthält und mindestens `limits.pattern_id_min_length` Zeichen lang ist, wird zu `{id}`; Groß-/Kleinschreibung spielt dabei keine Rolle, eine UUID trifft als Ganzes. Jedes andere Segment bleibt unverändert, auch in der Schreibweise: `seite-12` und `12.html` bleiben, `/Seite/` und `/seite/` sind zwei Muster.
    4. **Parameter:** nur die Namen in ihrer kodierten Schreibweise, sortiert und ohne Doppelte; Werte bleiben außen vor. Ein Parameter ohne Wert und ohne Gleichheitszeichen (`?druck`) zählt mit.

    Beispiel: `https://site.test/produkte/4711/bilder/?groesse=l&farbe=rot` → `site.test/produkte/{n}/bilder?farbe&groesse`.
  - **Welche Muster verfolgt werden:** Ein Schlüssel ohne Platzhalter, ohne Parameter und ohne Vorrangregel steht für höchstens eine Handvoll URLs (Schema, abschließender Schrägstrich) und wird weder gezählt noch gedeckelt. Verfolgt werden nur Schlüssel mit `{n}`, `{id}`, Parametern oder Vorrangregel. Der Speicherbedarf wächst damit mit der Zahl der Muster, nicht mit der Zahl der URLs, und bleibt in den Grenzen aus CRAWL-124.
  - **Reihenfolge der Prüfungen bei der Aufnahme einer URL:** zuerst alle bestehenden Prüfungen in ihrer heutigen Reihenfolge (Crawl-Bereich, Include/Exclude, Session-Schutz, Ordnertiefe, Parameterzahl, URL-Länge, Schalter „Speichern/Crawlen“, Crawl-Tiefe), dann der Fallenwächter (CRAWL-153), zuletzt der Musterdeckel. Eine URL wird unter dem ersten Grund abgewiesen, der zutrifft. **Einen Platz im Deckel belegt nur, wer alle Prüfungen bestanden hat.**
  - **Ausnahmen:** Nie abgewiesen werden die Start-URL, die URLs einer Liste im Listenmodus, Ressourcen einer Seite (Bilder, CSS, JavaScript, Medien, Schriften) und das Ziel einer HTTP-Weiterleitung (3xx) einer bereits aufgenommenen URL – sonst bliebe eine Kette ohne Ende, es gilt allein CRAWL-072. Start-URL, Listen-URLs und Weiterleitungsziele zählen für ihr Muster mit, Ressourcen nicht. Alle anderen Fundwege werden gedeckelt: Links, Meta-Refresh, HTTP-`Refresh`, JavaScript-Weiterleitungen, Canonical- und hreflang-Ziele (auch mit „Canonicals immer folgen“, CRAWL-030), Paginierungsangaben und – außer mit `limits.pattern_exempt_sitemap_urls` – URLs aus XML-Sitemaps.
  - **Wirkung:** Eine abgewiesene URL kommt nicht in die Warteschlange und wird nicht abgerufen. Sie bleibt als nicht gecrawlte URL mit ihrem Grund in der Datei, der Link bleibt in den Outlinks der Quellseite erhalten. Wird sie später über einen ausgenommenen Weg gefunden (Liste, Weiterleitungsziel), wird sie abgerufen und gilt nicht mehr als abgewiesen. Das Muster bleibt für den Rest des Crawls gedeckelt, auch nach Pausieren und Fortsetzen; der Zählerstand wird beim Fortsetzen aus der Crawl-Datei wiederhergestellt. Nachträglich von Hand hinzugefügte oder neu gecrawlte URLs (CRAWL-131) unterliegen dem Deckel nicht.
  - **Beleg:** Sobald der Deckel für ein Muster die erste URL abweist, entsteht ein Beleg mit dem Signal `cap` (Form und Sicht in CRAWL-153) – auch wenn der Fallenwächter aus ist. Trägt das Muster einen Parameter aus `limits.pattern_counter_names` oder im Pfad zwei `{n}`-Segmente hintereinander, vermerkt der Beleg das im `detail` (`counter_name` bzw. `numeric_pair`); daran erkennt ein Leser Paginierung und Kalender.
  - **Mit JavaScript-Rendering** gilt dasselbe: Maßgeblich ist die URL, gleich ob sie im rohen oder im gerenderten HTML gefunden wurde.
- **Eingaben/Konfiguration:** `limits.max_urls_per_pattern` (Ganzzahl ≥ 0; `0` = aus, Standard `0`); `limits.pattern_rules` (Liste von Regex-Mustern, Standard leer); `limits.pattern_id_min_length` (8 – 64, Standard `20`); `limits.pattern_exempt_sitemap_urls` (Standard `false`: Sitemap-URLs werden mitgedeckelt); `limits.pattern_counter_names` (Liste, Vergleich ohne Groß-/Kleinschreibung; Standard `page`, `seite`, `offset`, `start`, `date`, `datum`, `day`, `month`, `monat`, `year`, `jahr`, `week`, `woche`, `calendar`, `kalender`). Werte außerhalb der Bereiche und ungültige Regex → Exit-Code 2 vor dem Crawl (OUT-186).
- **Ausgabe:** Belege nach CRAWL-153, Zähler nach CRAWL-154.
- **Akzeptanzkriterien:**
  - [ ] Tabellentest für den Musterschlüssel (reine Funktion): Ziffernsegment beliebiger Länge → `{n}`; UUID mit Bindestrichen → `{id}`; Hexfolge mit 19 Zeichen bleibt, mit 20 Zeichen → `{id}`; ein Segment nur aus Bindestrichen bleibt; `seite-12`, `12.html` bleiben; `/Seite/` ≠ `/seite/`; mit und ohne abschließenden Schrägstrich derselbe Schlüssel; Wurzel → `host/`; `http` und `https` derselbe Schlüssel, abweichender Port ein anderer; Parameter in verschiedener Reihenfolge und mit verschiedenen Werten derselbe Schlüssel; unterschiedliche Parameternamen und `?druck` gegen keinen Parameter verschiedene Schlüssel; zwei Hosts verschiedene Schlüssel.
  - [ ] Vorrangregel `https?://site\.test/filter/.*`: `/filter/rot/` und `/filter/blau/gross?x=1` haben denselben Schlüssel und teilen sich einen Deckel; ohne die Regel sind es zwei Muster. Von zwei treffenden Mustern gewinnt das erste. Das Muster `/filter/` ohne `.*` trifft keine URL (Vollübereinstimmung).
  - [ ] `limits.pattern_id_min_length = 16` → eine Hexfolge mit 16 Zeichen wird zu `{id}`; Wert `4` → Exit-Code 2.
  - [ ] Fixture mit 500 Seiten `/liste/<n>` und Deckel 50, ein Thread: Der Fixture-Server zählt für das Muster genau 50 Requests; alle übrigen Seiten der Website werden vollständig gecrawlt; es gibt genau einen Beleg `cap` für das Muster. Mit 10 Threads: höchstens 50 Requests.
  - [ ] Deckel `0` → alle 500 Seiten werden abgerufen, kein Beleg; Request-Log gleich dem eines Crawls ohne den Schlüssel in der Konfiguration.
  - [ ] 300 statische Seiten ohne Ziffern und Parameter (`/a/alpha`, `/a/beta` …) werden mit Deckel 50 alle abgerufen; für sie entsteht kein Zählerstand (Zahl der verfolgten Muster im Test über eine Diagnosezahl geprüft).
  - [ ] Eine Liste mit 200 URLs desselben Musters im Listenmodus wird trotz Deckel 50 vollständig abgerufen.
  - [ ] XML-Sitemap mit 200 URLs desselben Musters und Deckel 50: mit der Vorgabe werden 50 abgerufen; mit `limits.pattern_exempt_sitemap_urls = true` alle 200. Die abgewiesenen Sitemap-URLs bleiben als Sitemap-Einträge erhalten (`q_sitemap_urls`).
  - [ ] Weiterleitungen: Deckel 3, `max_redirects` 10, Kette aus 8 HTTP-Weiterleitungen innerhalb eines Musters → alle 8 Schritte werden abgerufen. Eine gleich lange Kette aus Meta-Refresh-Seiten endet nach 3 aufgenommenen URLs.
  - [ ] Eine URL, die die Ordnertiefe (CRAWL-069) überschreitet und zugleich zu einem vollen Muster gehört, wird unter „Ordnertiefe“ gezählt und belegt keinen Platz im Deckel.
  - [ ] Ressourcen `/img/<n>.jpg` einer Seite werden nicht gedeckelt.
  - [ ] Pausieren nach 30 aufgenommenen URLs eines Musters und Fortsetzen: insgesamt werden 50 aufgenommen, nicht 80. Wird der Deckel in der Pause auf 80 erhöht, werden danach bis zu 30 weitere neu gefundene URLs aufgenommen; vorher abgewiesene werden nicht nachgeholt.
  - [ ] Muster `/kalender?monat=<n>` mit Deckel 50 → Beleg `cap` mit `counter_name = "monat"`; `/archiv/<jahr>/<monat>/` → `numeric_pair = true`; derselbe Aufbau mit einem Parameternamen außerhalb der Liste → Beleg `cap` ohne `counter_name`.
- **Testfixture:** `crawl-trap`: Bereich `/liste/` mit 500 durchnummerierten Seiten, die aufeinander verlinken, Bereiche `calendar`, `filter`, `static`, Weiterleitungs- und Meta-Refresh-Kette, daneben 20 gewöhnliche Seiten.
- **Nachtrag 22.12.2026 (Lücken aus dem Bau von S4a, vom Orchestrator bestätigt):**
  1. Mit `pattern_exempt_sitemap_urls` werden Sitemap-URLs nie abgewiesen, zählen aber für ihr Muster mit.
  2. Von Hand hinzugefügte URLs belegen keinen Platz. Eine am Deckel abgewiesene URL gilt beim Hinzufügen nicht als Duplikat und wird abgerufen.
  3. Ressourcen und die Ziele ihrer HTTP-Weiterleitungen belegen keinen Platz, auch nicht nach dem Fortsetzen.
  4. Früher abgewiesene URLs bleiben abgewiesen, auch wenn der Deckel in einer Pause erhöht oder ausgeschaltet wird; „Neu crawlen“ und das Hinzufügen von Hand holen sie nach.
  5. Trifft eine Vorrangregel, bleibt `detail` im Beleg leer; `counter_name` steht in der Schreibweise der URL.
  6. URLs des eigenen Hosts außerhalb des Startordners sind externe Prüfungen (CRAWL-156) und haben kein Muster.
  7. Ein neuer Beleg schreibt eine `warn`-Zeile ins Log, kein Ereignis in die Crawl-Datei.
  8. **Fragmente:** `/a`, `/a#x` und `/a#y` belegen zusammen einen Platz und zählen in Beleg und Manifest einmal, auch wenn sie mit „Fragmente crawlen“ mehrere Zeilen haben.
  9. **Deckel in der Pause gesenkt:** URLs, die schon warten, werden noch abgerufen; abgewiesen werden nur neue Funde.
  10. **Schlüsselregeln in der Pause geändert:** Beim Fortsetzen wird der Zählerstand nach den neuen Regeln aus der Datei neu gebildet.
  11. **Vorrangregeln** treffen immer auf die ganze Adresse; `scope.regex_partial_match` gilt für sie nicht.
  12. **Erst als Ressource, dann als Link gefunden:** Der Platz wird belegt, sobald die URL als Seite eingereiht wird.
  13. **Mehrere Zählparameter:** `counter_name` nennt den ersten in der Reihenfolge der URL.
  14. **robots.txt (Nachtrag 23.12.2026):** Ist die robots.txt des Hosts bei der Aufnahme schon bekannt und sperrt sie die URL, belegt die URL keinen Platz und wird weder vom Deckel noch vom Fallenwächter abgewiesen; sie bekommt wie sonst „Blocked by Robots.txt“ und zählt in `blocked_robots`. Ist die robots.txt noch nicht bekannt, belegt die URL einen Platz. Im Modus „robots.txt ignorieren“ ändert sich nichts. Grund: Sonst meldete das Manifest eine Einschränkung, obwohl nur fehlt, was die Website ohnehin sperrt.
    - [ ] Startseite mit 500 Links auf `/suche?q=<n>`, `Disallow: /suche`, Deckel 50 → 500 Zeilen „Blocked by Robots.txt“, `blocked_robots` = 500, `discarded_pattern_cap` = 0, `restricted` = 0. Dasselbe nach Pause und Fortsetzen.

### CRAWL-153 Fallenwächter
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0), noch keinem Release zugeordnet
- **Beschreibung:** Der Fallenwächter erkennt typische Crawler-Fallen an fünf Signalen, bremst das betroffene Muster und hält je Muster einen **Beleg** fest. Zähl- und Kalenderfallen, in denen nur Werte hochlaufen, fängt nicht der Wächter, sondern der Musterdeckel (CRAWL-152, Beleg `cap`); ist der Wächter an und der Deckel aus, steht dazu beim Start ein Hinweis im Log.

  | Signal | Wann eine URL das Signal trägt | Muster des Belegs | Folge |
  |---|---|---|---|
  | `repeat` | Im Pfad wiederholt sich ein Block aus 1 bis 3 Segmenten unmittelbar hintereinander: bei Blocklänge 1 ab dem dritten Vorkommen in Folge, bei Blocklänge 2 oder 3 ab dem zweiten. Blöcke nur aus Ziffernsegmenten zählen nicht. Gerechnet wird auf den unveränderten, kleingeschriebenen Segmenten, nicht auf dem Musterschlüssel. | Host und Pfad vom Anfang bis einschließlich des ersten Vorkommens des Blocks, mit abschließendem Schrägstrich (`site.test/a/b/` für `/a/b/a/b/a/b/`, `site.test/x/y/a/b/` für `/x/y/a/b/a/b/`); frühester Beginn im Pfad, bei gleichem Beginn die kürzeste Blocklänge. | Je Muster werden die ersten `evidence_pages` URLs aufgenommen, die das Signal tragen, alle weiteren abgewiesen. |
  | `depth` | Der Pfad hat mehr als `max_path_segments` Segmente. | Host und die ersten `max_path_segments` Segmente des Pfads (unverändert, kleingeschrieben). Alle tieferen URLs unter demselben Anfang fallen so auf ein Muster, auch wenn jedes weitere Segment anders heißt. | wie `repeat` |
  | `params` | Die URL gehört zu einem Pfadstamm (Musterschlüssel ohne Parameter), unter dem `param_sets` verschiedene, nicht leere Mengen von Parameternamen gesehen wurden. | der Pfadstamm | Ab der URL, mit der die Schwelle erreicht ist (sie eingeschlossen), werden für den Pfadstamm noch `param_extra_urls` URLs aufgenommen, alle weiteren abgewiesen. |
  | `content` | Von mindestens `content_min_pages` abgerufenen Seiten eines verfolgten Musters (CRAWL-152) haben mindestens `content_share` Prozent denselben Inhalts-Hash. Gezählt werden nur interne Antworten mit Statuscode 2xx und HTML-Inhalt; ein Body der Länge 0 zählt nicht. Maßgeblich ist der Hash des rohen Quelltexts (Spalte `hash`), auch mit JavaScript-Rendering. | der Musterschlüssel | Das Muster wird ganz gesperrt: Keine weitere URL des Musters wird aufgenommen. URLs, die schon in der Warteschlange stehen, werden noch abgerufen. |
  | `level` | Am Ende des Crawls: Eine Crawl-Tiefe hat mehr als `level_factor`-mal so viele abgerufene interne HTML-Seiten wie die vorige, mindestens `level_min_urls`, und mindestens `level_share` Prozent davon gehören zu einem Muster. | der Musterschlüssel | Nur Beleg, keine Bremse. Berechnet wird einmal am Ende aus den gespeicherten Daten; die Mindesttiefe einer URL kann sich während des Crawls noch ändern. |

  Reihenfolge, Ausnahmen und Zählregel wie in CRAWL-152: Der Wächter prüft nach den bestehenden Grenzen und vor dem Musterdeckel; Start-URL, Listen-URLs, Ressourcen und Ziele von HTTP-Weiterleitungen weist er nie ab; für Sitemap-URLs gilt derselbe Schalter. Trägt eine URL mehrere Signale, gilt das erste der Reihenfolge `repeat`, `depth`, `params`, `content`. Sitzungskennungen in URLs erkennt der Wächter nicht eigens; sie fallen über Musterschlüssel, Musterdeckel und `params` auf.
- **Eingaben/Konfiguration:** `trap_guard.enabled` (Standard `false`); `trap_guard.signals` (Liste aus `repeat`, `depth`, `params`, `content`, `level`; Standard alle; ein unbekannter Name → Exit-Code 2); `trap_guard.evidence_pages` (0 – 1 000, Standard 3; `0` = ab der ersten URL abweisen); `trap_guard.max_path_segments` (2 – 100, Standard 10); `trap_guard.param_sets` (2 – 1 000, Standard 30); `trap_guard.param_extra_urls` (0 – 100 000, Standard 50); `trap_guard.content_min_pages` (2 – 100 000, Standard 20); `trap_guard.content_share` (1 – 100, Standard 80); `trap_guard.level_factor` (Dezimalzahl > 1, Standard 8); `trap_guard.level_min_urls` (≥ 1, Standard 1 000); `trap_guard.level_share` (1 – 100, Standard 80).
- **Ausgabe:**
  - Je Muster und Signal ein Beleg in der Crawl-Datei. Ein Muster kann Belege mehrerer Signale haben.
  - Neue Lesesicht `q_trap_evidence` (additiv nach OUT-234, in `q_columns` beschrieben), eine Zeile je Beleg:

    | Spalte | Inhalt |
    |---|---|
    | `signal` | `cap`, `repeat`, `depth`, `params`, `content` oder `level` |
    | `pattern` | das Muster des Belegs laut Tabelle oben; es beginnt immer mit dem Host (bei einer Vorrangregel ist es deren Regex) |
    | `braked` | `1`, wenn das Signal URLs abweist (`cap`, `repeat`, `depth`, `params`, `content`), `0` für `level` |
    | `admitted` | Zahl der aufgenommenen URLs des Musters beim Ende des Crawls |
    | `rejected` | Zahl der verschiedenen URLs, die unter diesem Beleg abgewiesen wurden und am Ende nicht abgerufen sind |
    | `detail` | JSON-Objekt mit den Messwerten des Signals (z. B. Blocklänge, gemessene Tiefe, Zahl der Namensmengen, Anteil und Hash, `counter_name`) |
    | `examples` | JSON-Liste mit bis zu 5 Adressen, die ersten abgewiesenen bzw. bei `level` die ersten des Musters |
    | `first_seen_at` | Zeitpunkt des Belegs |

  - Im Log je neuem Beleg eine Zeile auf Stufe `warn`; in der Fortschrittsausgabe (OUT-205) keine Änderung.
  - Eine Anzeige in der App (Hinweis, Issue, Einstellungsseite) ist nicht Teil dieses Eintrags [P2].
- **Akzeptanzkriterien** (genaue Zahlen und Goldens mit einem Thread):
  - [ ] `repeat`: Die Fixture verlinkt von `/a/b/` auf `/a/b/a/b/`, von dort auf `/a/b/a/b/a/b/` usw. ohne Ende, ebenso `/x/` → `/x/x/` → `/x/x/x/` …. Der Crawl endet von selbst. Für beide Ketten gibt es je einen Beleg `repeat` mit den Mustern `site.test/a/b/` und `site.test/x/`; je Kette wurden genau 3 URLs abgerufen, die das Signal tragen. `/x/x/` (zweites Vorkommen bei Blocklänge 1) trägt es nicht. Eine Kette unter `/vor/a/b/a/b/` ergibt das Muster `site.test/vor/a/b/`; dieselbe Kette auf einem zweiten Host ergibt einen eigenen Beleg.
  - [ ] `/2025/2025/2025/`, `/archiv/2024/12/` und `/liste/3/7/` (Ziffernsegmente) lösen `repeat` nicht aus.
  - [ ] `depth`: Kette, die bei jedem Schritt ein **anderes** Segment anhängt (`/t/a1/`, `/t/a1/b2/` …) ohne Ende, `max_path_segments = 10`. Der Crawl endet von selbst; genau 3 URLs mit mehr als 10 Segmenten wurden abgerufen; ein Beleg `depth`, dessen Muster die ersten 10 Segmente nennt, mit der größten gemessenen Tiefe im `detail`.
  - [ ] `params`: Seite `/suche` mit Links auf alle Kombinationen aus 6 Parameternamen. `/suche` ohne Parameter zählt nicht als Namensmenge. Ab der URL mit der zehnten verschiedenen Namensmenge werden noch genau 50 URLs des Pfadstamms aufgenommen (sie eingeschlossen); der Beleg nennt die Zahl der gesehenen Namensmengen.
  - [ ] `content`: Muster `/gleich/<n>` mit 200 Adressen, die alle dieselbe Seite liefern → nachdem 20 Seiten abgerufen sind, wird keine neue URL des Musters mehr aufgenommen; zuvor eingereihte werden noch abgerufen. Ein Muster mit 200 verschiedenen Seiten wird nicht gesperrt. 200 Adressen, die alle dieselbe Fehlerseite mit Statuscode 404 liefern, lösen `content` nicht aus. Antworten mit leerem Body zählen nicht mit. Mit Rendering und nachgeladenem, je Seite verschiedenem Inhalt, aber gleichem Quelltext, greift das Signal ebenfalls.
  - [ ] `level`: Tiefe 3 mit 100 abgerufenen Seiten, Tiefe 4 mit 1 000, davon 900 eines Musters → ein Beleg `level` mit `braked = 0`; alle 1 000 wurden abgerufen.
  - [ ] Kein Signal beendet den Crawl: In jeder Fixture werden die 20 gewöhnlichen Seiten außerhalb der Fallen vollständig abgerufen. Mit Wächter und Deckel 50 enden alle Bereiche der Fixture mit `end_reason = queue_empty`.
  - [ ] Bereich `calendar` (`?monat=<n>` ohne Ende) mit Wächter an und Deckel `0`: Hinweis im Log beim Start; der Crawl endet in diesem Test nur über `--max-urls`. Das Kriterium hält fest, dass der Wächter allein Zählfallen nicht bremst.
  - [ ] `trap_guard.enabled = false` und Deckel `0` → keine Belege, Request-Log wie ohne die Abschnitte in der Konfiguration.
  - [ ] Jede Schwelle wirkt: Derselbe Crawl mit `evidence_pages = 1` ruft je Kette genau 1 URL ab, die das Signal trägt; mit `0` keine. Werte außerhalb der Bereiche → Exit-Code 2 vor dem Crawl (OUT-186).
  - [ ] Eine URL, die `repeat` und `depth` zugleich trägt, wird unter `repeat` abgewiesen und gezählt.
  - [ ] Pausieren und Fortsetzen mitten in einer Falle: Zählerstände und Sperren werden aus der Datei wiederhergestellt; es entsteht kein zweiter Beleg für dasselbe Muster und Signal, und insgesamt werden nicht mehr URLs aufgenommen als ohne Pause.
  - [ ] `q_trap_evidence` liefert für die Fixture die erwarteten Zeilen (Golden nach Normalisierung der Zeiten). Je Beleg entspricht `rejected` der Zahl der verschiedenen Link-Ziele des Musters in den ausgelieferten Seiten abzüglich der abgerufenen; die Sicht ist ohne OpenSpider-Code lesbar (Beispielleser).
  - [ ] Start-URL, Listen-URLs, Ressourcen und Ziele von HTTP-Weiterleitungen werden von keinem Signal abgewiesen; Sitemap-URLs nur mit `limits.pattern_exempt_sitemap_urls = true` nicht.
- **Testfixture:** `crawl-trap` mit den Bereichen `repeat`, `depth`, `params`, `calendar`, `same-content`, `same-404`, `level` und 20 gewöhnlichen Seiten, auf zwei Hosts; alle Bereiche werden vom Fixture-Server erzeugt und sind ohne Ende verlinkt.
- **Nachtrag 22.12.2026 (Entscheidungen des Orchestrators nach dem Bau von S4b) – keine echten Seiten verlieren:** Der Bau zeigte zwei Fälle, in denen gewöhnliche Websites Seiten verlieren. Es gilt deshalb abweichend von der Tabelle:
  1. **`params` zählt nur Kombinationen:** Vor dem Zählen fallen Namen der Blätterung weg (`page`, `p`, `paged`, `seite`, `pg`, `offset`, `start`, ohne Rücksicht auf Groß- und Kleinschreibung). Eine Namensmenge zählt nur, wenn danach mindestens **zwei** Namen übrig sind. URLs mit keinem oder einem übrigen Namen zählen nicht und werden von `params` nie abgewiesen.
  Die Schwelle `param_sets` steigt von 10 auf **30**, weil manche Systeme alle Seiten über ein einziges Skript ausliefern (`/index.php?…`) und dabei leicht mehr als zehn Kombinationen benutzen. Das Kriterium oben mit sechs Parameternamen gilt mit 30 statt zehn.
  2. **`content` zählt nur Seiten mit Inhalt:** Seiten mit weniger als 10 Wörtern sichtbarem Text im Quelltext zählen nicht (leere Gerüste, deren Inhalt erst im Browser entsteht). Mit JavaScript-Rendering ist der Hash des sichtbaren Texts nach dem Rendern maßgeblich, nicht der des Quelltexts; der letzte Satz des Kriteriums „Mit Rendering und nachgeladenem … greift das Signal ebenfalls“ entfällt.
  3. Bestätigte Festlegungen aus dem Bau: Von `repeat`, `depth`, `params` entscheidet das erste Signal; `content` merkt sich höchstens 128 Hashes je Muster und sperrt nie zu früh; Fragment-URLs und „Neu crawlen“ zählen für `content` nicht; `level` zählt HTML-Antworten ohne 3xx; die Schlüssel in `detail` stehen im Handbuch.
  - [ ] Kategorie mit elf einzelnen Filtern und 100 Blätterseiten, dazu jeder Filter mit Blätterung → keine Abweisung. Alle Kombinationen aus sechs Namen → `params` greift ab der dreißigsten Kombination mit mindestens zwei Namen (57 sind möglich).
  - [ ] Shop, dessen Seiten alle unter `/index.php` liegen, mit 15 verschiedenen Kombinationen aus zwei bis vier Namen und 300 Produkten → keine Abweisung.
  - [ ] 60 Produkte mit gleichem, fast leerem Quelltext und verschiedenem Inhalt nach dem Rendern → alle abgerufen, mit und ohne Rendering. 60 Seiten mit gleichem sichtbarem Text → `content` greift.
- **Klarstellungen 23.12.2026 (nach der unabhängigen Abnahme):**
  1. **Sichtbarer Text** für `content` ist der Text des Inhaltsbereichs (`content.area`): ohne `script`, `style`, `noscript`, `template` und `svg`, nach der Vorgabe auch ohne `nav`, `footer`, `header` und `aside`.
  2. Das Muster von `depth` endet ohne Schrägstrich, das von `repeat` mit einem.
  3. `admitted` zählt bei `repeat`, `depth` und `params` nur aufgenommene URLs, die das Signal tragen, bei `params` auch die vor der Schwelle; eine URL mit `repeat` und `depth` zählt nur bei `repeat`.
  4. **Geänderte Schwellen** gelten beim Fortsetzen sofort, gemessen an den gespeicherten Zählständen. Wird der Wächter erst in der Pause eingeschaltet, zählen frühere Seiten für `content` nicht, frühere URLs für `repeat`, `depth` und `params` schon.
  5. **Später (eigenes Paket, nicht 1.2):** Bei gesperrtem `content`-Muster jede n-te neue Adresse als Stichprobe abrufen und die Sperre aufheben, wenn der Inhalt abweicht. Bis dahin gilt: Zwanzig gleiche Platzhalterseiten am Anfang eines Musters sperren auch die echten Seiten dahinter; die Datei weist das aus (`restricted`, `q_trap_evidence`).

### CRAWL-154 Abweisungszähler und Einschränkungen im Manifest
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0), noch keinem Release zugeordnet
- **Beschreibung:** Ein Crawl kann die Warteschlange leeren und trotzdem nicht alles gesehen haben, weil eine Grenze URLs gar nicht erst aufgenommen hat. Heute sagt das Manifest (OUT-233) nur, ob der Crawl an der URL-Grenze endete. Dieser Eintrag hält fest, **wie viele interne URLs aus welchem Grund nicht abgerufen wurden**, und macht daraus eine maschinenlesbare Aussage. Die Werte von `state`, `end_reason` und `completeness` bleiben unverändert, ebenso `manifest_version` (die Schlüssel sind additiv).
  - **Quelle:** Jede abgewiesene URL steht schon heute mit ihrem Grund als nicht gecrawlte URL in der Crawl-Datei. Die Zähler werden daraus gebildet: gezählt werden **verschiedene interne URLs, die beim Ende des Crawls nicht abgerufen sind**, jede unter dem Grund, unter dem sie abgewiesen wurde. Eine URL, die erst abgewiesen und später doch abgerufen wurde (etwa über einen kürzeren Weg), zählt nicht. Ein eigenes Gedächtnis braucht es dafür nicht.
  - **Verhältnis zur Crawl-Übersicht:** Die Zeilen „Durch Limits übersprungen“ der Übersicht zählen Ereignisse, intern und extern zusammen, und bleiben unverändert. Die Manifest-Schlüssel zählen verschiedene interne URLs; die Zahlen können sich deshalb unterscheiden.
  - **Zwei Arten von Lücken:** „Linkgraph unvollständig“ heißt, eine Grenze oder ein technischer Umstand hat URLs ausgelassen, die sonst gecrawlt worden wären; nur das setzt `restricted`. „Bewusst nicht gelesen“ – robots.txt-Regeln des Betreibers, Ausschlussmuster, Crawl-Bereich, Schalter „Crawlen aus“, `nofollow`, Zielschutz – setzt `restricted` nicht.
- **Ausgabe:** neue Manifest-Schlüssel (additiv nach OUT-233):

  | Schlüssel | Wert | setzt `restricted` |
  |---|---|---|
  | `queue_remaining` | interne URLs, die beim Ende oder bei der Pause noch auf ihren Abruf warteten (Seiten und Ressourcen, auch zurückgestellte) | ja |
  | `discarded_depth_limit` | nicht abgerufen wegen der Crawl-Tiefe (CRAWL-067); die Tiefe 0 des Listenmodus (CRAWL-028) zählt hier **nicht** | ja |
  | `discarded_folder_depth` | … wegen der Ordnertiefe (CRAWL-069) | ja |
  | `discarded_query_params` | … wegen der Zahl der Query-Parameter (CRAWL-070) | ja |
  | `discarded_url_length` | … wegen der URL-Länge (CRAWL-073) | ja |
  | `discarded_redirect_limit` | … weil die Höchstzahl der Weiterleitungen erreicht war (CRAWL-072) | ja |
  | `discarded_pattern_cap` | … wegen des Musterdeckels (CRAWL-152) | ja |
  | `discarded_trap_guard` | … wegen einer Bremse des Fallenwächters (CRAWL-153) | ja |
  | `discarded_session_guard` | … wegen des Session-Schutzes bei Formular-Anmeldung | ja |
  | `blocked_robots_unreachable` | interne URLs, die gesperrt sind, weil die robots.txt ihres Hosts nicht erreichbar war (CRAWL-100) – eine technische Lücke | ja |
  | `pages_truncated` | abgerufene interne Seiten, deren Body an „Max. Seitengröße“ abgeschnitten wurde (CRAWL-075); Links hinter der Schnittstelle fehlen | ja |
  | `pages_links_capped` | abgerufene interne Seiten, bei denen „Max. Links pro URL“ Links verworfen hat (CRAWL-074) | ja |
  | `hosts_given_up` | interne Hosts, die nach CRAWL-149 aufgegeben wurden (`NULL`, solange CRAWL-149 nicht umgesetzt ist) | ja |
  | `blocked_robots` | von einer Regel der robots.txt gesperrte interne URLs, unabhängig davon, ob sie als Zeilen angezeigt werden (CRAWL-101). Im Modus „Ignorieren, aber melden“ werden sie abgerufen und zählen hier nicht. Gezählt wird, was der Crawl bis zu seinem Ende geprüft hat; wartende URLs sind noch nicht geprüft. | nein |
  | `blocked_private_target` | vom Zielschutz abgelehnte interne URLs (`NULL`, solange OUT-275 nicht umgesetzt ist) | nein |
  | `trap_patterns` | Zahl der verschiedenen Muster in `q_trap_evidence` mit `braked = 1` | – |
  | `restricted` | `1`, wenn einer der mit „ja“ markierten Werte größer als 0 ist, sonst `0` | – |

  Für „URLs pro Crawl-Tiefe“ (CRAWL-068) und „URLs je Subdomain“ (CRAWL-071) gibt es keine Schlüssel: Beide Grenzen wertet der Kern heute nicht aus. Werden sie umgesetzt, bekommen sie eigene Zähler.

  **Wann die Werte gelten:** Sie werden gebildet, wenn der Crawl endet oder pausiert, und sind während `Running` `NULL`. Für eine Datei, die mit einer älteren Version geschrieben und migriert wurde, sind sie `NULL` (gleich aus welchem Schema); wird ein solcher Crawl fortgesetzt, gelten sie ab dem nächsten Ende, weil sie aus der Datei gebildet werden. Das Kriterium aus OUT-234 „neue und migrierte Datei liefern dasselbe Golden“ gilt für diese Schlüssel nicht; das Golden normalisiert sie.

  Ein Leser liest `completeness = complete` mit `restricted = 1` als „vollständig mit Einschränkung“ und entnimmt den Zählern den Grund.
- **Akzeptanzkriterien:**
  - [ ] Crawl ohne jede Grenze, Warteschlange leer → alle Zähler `0`, `restricted = 0`.
  - [ ] Je Zeile der Tabelle mit „ja“ ein Test mit einer Fixture, in der eine bekannte Zahl interner URLs bzw. Seiten an genau diesem Grund scheitert: Der Zähler nennt diese Zahl, alle anderen sind `0`, `restricted = 1`, `completeness` bleibt nach der Regel aus OUT-233.
  - [ ] Dieselbe abgewiesene URL, von 100 Seiten verlinkt, zählt einmal. Eine URL, die zuerst jenseits der Tiefengrenze und später über einen kürzeren Weg gefunden und abgerufen wird, zählt nicht.
  - [ ] Externe URLs, die an einer Grenze scheitern, verändern keinen Zähler.
  - [ ] Listenmodus mit Standardtiefe 0 und einer Liste, deren Seiten weiterverlinken: `discarded_depth_limit = 0`, `restricted = 0`.
  - [ ] Ende an der URL-Grenze (`--max-urls`): `end_reason = limit_reached`, `completeness = limited`, `queue_remaining` gleich der Zahl der wartenden internen URLs, `restricted = 1`.
  - [ ] Pausierter Crawl: Die Zähler tragen den Stand der Pause, `queue_remaining > 0`. Pausieren und Fortsetzen ändert die Endwerte nicht gegenüber einem Lauf ohne Pause (gleiche Fixture, ein Thread). Während des laufenden Crawls liest ein zweiter Prozess `NULL`.
  - [ ] `blocked_robots` stimmt mit der Zahl der internen Zeilen „Blocked by Robots.txt“ überein, wenn die Anzeige an ist, und hat denselben Wert, wenn sie aus ist. Crawl, bei dem nur eine robots.txt-Regel und ein Ausschlussmuster URLs fernhalten: `blocked_robots > 0`, `restricted = 0`. robots.txt mit Statuscode 503: `blocked_robots_unreachable > 0`, `restricted = 1`.
  - [ ] `trap_patterns` entspricht `SELECT count(DISTINCT pattern) FROM q_trap_evidence WHERE braked = 1`.
  - [ ] Eine aus einer älteren Version migrierte, abgeschlossene Datei hat alle Schlüssel mit `NULL`. Ein pausierter Crawl einer älteren Version, migriert und zu Ende gecrawlt, hat gesetzte Werte, die zur Datei passen.
  - [ ] Die Zeilen „Durch Limits übersprungen“ der Crawl-Übersicht sind für die Fixtures unverändert (Golden).
- **Testfixture:** `crawl-trap` und je Grund eine kleine Fixture aus `crawl-limits`.
- **Klarstellungen (16.12.2026, nach Umsetzung und unabhängiger Abnahme):**
  1. **`pages_truncated`** (Stand der Umsetzung): Gezählt werden nur interne HTML-Seiten. Eine abgeschnittene Ressource (etwa ein Bild) zählt nicht, weil hinter ihr keine Links fehlen. `pages_links_capped` ist nicht so eingeschränkt.
  2. **Listenmodus mit eingestellter Tiefe** (Stand der Umsetzung): Ausgenommen ist nur die Tiefe 0. Ist im Listenmodus eine Tiefe ≥ 1 eingestellt, zählt eine URL jenseits dieser Tiefe unter `discarded_depth_limit` wie im Spider-Modus.
  3. **Konfiguration in der Pause geändert** (vorläufig, Entscheidung steht aus): Die Werte werden nur beim Wechsel nach „Pausiert“, „Abgeschlossen“ oder „Fehlgeschlagen“ gebildet. Nimmt eine in der Pause geänderte Konfiguration URLs aus der Warteschlange (CRAWL-126), passen die Pausenwerte bis zum nächsten Ende oder zur nächsten Pause nicht mehr zur Datei. Offen ist, ob sie in diesem Fall sofort neu gebildet werden sollen.
  4. **„Über einen kürzeren Weg“** (Stand der Umsetzung): Mit einem Thread arbeitet der Crawl in Breitensuche; über reine Links wird eine URL dann nicht erst auf einem längeren und danach auf einem kürzeren Weg gefunden. Die Tests stellen den Fall „erst abgewiesen, später abgerufen“ deshalb über eine Weiterleitung mit „Weiterleitungen immer folgen“ (CRAWL-030) her bzw. mit zwei Threads und einer verzögert antwortenden Seite.
  5. **robots.txt und URL-Grenze** (Stand der Umsetzung): Nach CRAWL-066 zählen robots.txt-Abrufe nicht in die URL-Grenze; `queue_remaining` am Ende an der URL-Grenze ergibt sich entsprechend.
  6. **Session-Schutz** (Stand der Umsetzung): Gemeint ist der Sitzungsschutz aus CRAWL-120 (Sitzungsschutz-Muster, wirksam solange eine Formular-Anmeldung aktiv ist). `discarded_session_guard` zählt die internen URLs, die diese Muster fernhalten.
  7. **„Werte, die zur Datei passen“** (Stand der Umsetzung): Gemeint ist: Die Werte im Manifest sind gleich den Werten, die nach dem Absatz „Quelle“ beim Ende aus der Datei gebildet werden – dieselbe Regel wie für einen neuen Crawl.

### CRAWL-155 Seitengrenze für interne HTML-Seiten
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0), noch keinem Release zugeordnet
- **Voraussetzung im Kern (Umbau, gilt für CRAWL-155 bis 157):** Heute gibt es eine einzige Warteschlange, aus der immer nur der vorderste Eintrag genommen wird, und der Zweck eines Eintrags (Seite, Ressource, externe Prüfung) ist in der Crawl-Datei nicht gespeichert, sondern wird beim Fortsetzen aus den Links abgeleitet. Die drei Einträge verlangen, dass der Kern **Einträge einer Klasse übergehen kann**, während andere Klassen weiterlaufen. Dafür braucht es getrennte Warteschlangen je Klasse (Seitenkandidaten, interne Ressourcen, externe Prüfungen), auch für ausgelagerte Einträge, und den Zweck als gespeichertes Feld der Warteschlange (Migration). Dieser Umbau ist Teil des Pakets und sein größter Posten. Ohne ihn bleibt nur eine schwächere Fassung (offener Punkt 7).
- **Beschreibung:** Die Gesamtgrenze (CRAWL-066) zählt jeden Abruf: Seiten, Ressourcen, Weiterleitungsziele und geprüfte externe Ziele. Für ein Kontingent „N Seiten der eigenen Website“ ist das die falsche Zahl – auf linkstarken Websites bleiben deutlich weniger eigene Seiten übrig. Dieser Eintrag ergänzt eine zweite Grenze, die **nur interne HTML-Seiten** zählt. Die Gesamtgrenze bleibt unverändert und dient daneben als Notbremse.
  - **Seitenkandidat** ist eine interne URL, die als mögliche Seite in die Warteschlange kam: Start-URL, Listen-URL, Link, Canonical-, hreflang- oder Paginierungsziel, Sitemap-URL, Weiterleitungsziel eines Seitenkandidaten. Eine URL, die nur als Ressource oder eingebetteter Rahmen gefunden wurde, ist keiner.
  - **Gezählt wird** ein Seitenkandidat, sobald seine HTTP-Antwort vorliegt, zur Kategorie HTML gehört (CRAWL-019; mit „Seiten als HTML annehmen“, CRAWL-020, auch Antworten ohne `Content-Type`) und keinen Statuscode 3xx hat. Fehlerseiten (4xx, 5xx) mit HTML-Antwort zählen – sonst begrenzte nur die Notbremse eine Website, die endlos Fehleradressen erzeugt. Eine Seite mit Meta-Refresh zählt (sie ist eine Antwort mit Inhalt). **Nicht gezählt** werden Weiterleitungen (3xx), andere Dokumente (z. B. PDF), ein per Link gefundenes Bild, URLs ohne HTTP-Antwort (Statuscode 0, auch robots-Sperren und Zielschutz), Ressourcen und alle externen URLs.
  - **Genau, nicht ungefähr:** Jeder Abruf eines Seitenkandidaten reserviert vor dem Start einen Platz. Zählt die Antwort nicht, wird der Platz zurückgegeben. Die Zahl der gezählten Seiten überschreitet die Grenze deshalb nie, auch nicht mit vielen Threads. Gegen Ende laufen nur noch so viele Seitenabrufe gleichzeitig, wie Plätze frei sind. (Die Gesamtgrenze gibt heute nur bei einer robots-Sperre zurück; für diese Grenze ist die Rückgabe bei Statuscode 0 neu.)
  - **Ende:** Ist die Grenze erreicht, werden keine weiteren Seitenkandidaten gestartet. Ressourcen und externe Prüfungen der bereits abgerufenen Seiten werden noch abgearbeitet (im Rahmen von CRAWL-066, CRAWL-156 und CRAWL-157). Danach endet der Crawl mit `end_reason = limit_reached` und `completeness = limited`, **wenn mindestens ein Seitenkandidat wegen der Grenze nicht gestartet wurde**; hatte die Website genau so viele Seiten wie die Grenze, endet er mit `queue_empty`.
  - **Mit JavaScript-Rendering** zählt dieselbe Antwort des Crawlers; was der Browser beim Rendern nachlädt, zählt nicht.
- **Eingaben/Konfiguration:** `limits.max_internal_pages` (Ganzzahl ≥ 0; `0` = aus, Standard `0`). Im CLI über `--set limits.max_internal_pages=<n>` bzw. die Konfigurationsdatei (OUT-186); ein eigener Kurzschalter ist nicht Teil dieses Eintrags. In der Pause änderbar wie CRAWL-066.
- **Ausgabe:** neue Manifest-Schlüssel (additiv nach OUT-233): `internal_pages_crawled` – ein beim Crawl geführter Zähler der gezählten Seiten, auch ohne gesetzte Grenze; er ist nicht aus `q_urls` ableitbar, weil dort ausgeblendete Zeilen fehlen. `limit_kind` – `urls`, wenn die Gesamtgrenze den Crawl beendet hat, `internal_pages`, wenn diese Grenze es war, sonst `NULL`. `queue_remaining` (CRAWL-154) nennt die wartenden internen URLs.
- **Akzeptanzkriterien:**
  - [ ] Website mit 100 HTML-Seiten, je Seite 5 Bilder und 3 externe Links, Grenze 20, 10 Threads: Der Fixture-Server zählt genau 20 Antworten mit HTML-Inhalt an Seitenkandidaten; `internal_pages_crawled = 20`, `end_reason = limit_reached`, `limit_kind = internal_pages`, `completeness = limited`.
  - [ ] Im selben Lauf sind die Bilder und die externen Ziele der 20 Seiten abgerufen; keine Ressource und kein externes Ziel einer 21. Seite.
  - [ ] Website mit genau 20 Seiten und Grenze 20 → `end_reason = queue_empty`, `limit_kind` ist `NULL`.
  - [ ] Eine Kette aus 5 internen Weiterleitungen vor einer Seite verbraucht 1 Platz, nicht 6. Ein verlinktes PDF, ein per `<a>` verlinktes Bild, eine robots-gesperrte URL und eine URL mit Verbindungsfehler verbrauchen keinen. Eine 404-Seite mit HTML-Body und eine Seite mit Meta-Refresh verbrauchen je einen.
  - [ ] Eine interne HTML-Datei, die nur als eingebetteter Rahmen gefunden wird, zählt nicht und wird auch nach Erreichen der Grenze noch abgerufen, wenn sie zu einer gezählten Seite gehört.
  - [ ] Antwort ohne `Content-Type`: zählt mit „Seiten als HTML annehmen“, sonst nicht.
  - [ ] Seite mit `noindex` bei „noindex respektieren“ (in den Tabellen ausgeblendet): zählt in `internal_pages_crawled`.
  - [ ] Grenze `0` → Request-Log wie bisher; `internal_pages_crawled` ist trotzdem gesetzt; bei Ende an der Gesamtgrenze ist `limit_kind = urls`.
  - [ ] Beide Grenzen gesetzt: Es endet die, die zuerst erreicht ist; `limit_kind` nennt sie.
  - [ ] Pausieren und Fortsetzen (auch über einen Neustart des Prozesses): Die Zählung läuft weiter, insgesamt werden genau 20 Seiten gezählt, und Ressourcen wartender Seiten gehen nicht verloren. Wird die Grenze nach einer Pause erhöht, setzt „Fortsetzen“ den Crawl fort (wie CRAWL-066).
  - [ ] Listenmodus: Die Grenze gilt für die Listen-URLs ebenso.
- **Testfixture:** `crawl-limits` um eine Website mit Seiten, Bildern, externen Links, Weiterleitungskette, PDF, eingebettetem Rahmen und Fehlerseiten erweitert.

### CRAWL-156 Budget und Tempo für externe Prüfungen
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0), noch keinem Release zugeordnet
- **Voraussetzung im Kern:** Budget und Body-Grenze brauchen keinen Umbau. `speed.external_threads` braucht die getrennten Warteschlangen aus CRAWL-155.
- **Beschreibung:** Externe Ziele werden einmal abgerufen, um ihren Status zu bestimmen (CRAWL-045). Heute gelten dafür dieselben Grenzen und dasselbe Tempo wie für die gecrawlte Website: Ein schnelles Profil für die eigene Website geht mit demselben Tempo auf fremde Server, und auf einer linkstarken Website fressen die externen Prüfungen das Kontingent. Dieser Eintrag gibt den externen Prüfungen ein **eigenes Budget**, eine **eigene Body-Grenze** und ein **eigenes Tempo je fremdem Host**.
  - **Budget:** eine Obergrenze für die Zahl der geprüften externen URLs je Crawl und eine je Host. Ist ein Budget erschöpft, werden weitere externe URLs nicht in die Warteschlange aufgenommen. Sie bleiben als nicht gecrawlte Zeilen ohne Statuscode erhalten, mit eigenem Grund (unterscheidbar von „Externe Links › Crawlen: aus“); die Links bleiben gespeichert. Das Budget gilt für alle externen URLs, auch für externe Ressourcen und für URLs auf dem eigenen Host außerhalb des Crawl-Bereichs.
  - **Body-Grenze:** Von externen Zielen wird nur der Status gebraucht. Heute lädt jeder Abruf bis zu „Max. Seitengröße“ (CRAWL-075, Vorgabe 50 MB), auch ein externer Link auf einen großen Download. `limits.external_body_kb` begrenzt den gelesenen Body externer Ziele; danach wird die Verbindung beendet.
  - **Tempo:** Ein **fremder Host** ist ein Host, auf dem keine interne URL des Crawls liegt – nicht jede externe URL liegt auf einem fremden Host (im Unterordner-Modus ist der eigene Host außerhalb des Ordners extern, aber nicht fremd). Für fremde Hosts gibt es eine Obergrenze gleichzeitiger Anfragen je Host und einen Mindestabstand je Host; für externe Prüfungen insgesamt eine Obergrenze gleichzeitig arbeitender Threads. Diese Werte gelten zusätzlich zu den allgemeinen Grenzen (CRAWL-112, CRAWL-113); es gilt jeweils die strengere. Wartet eine externe Prüfung auf ihren Abstand, belegt sie einen der Threads für externe Prüfungen; **die übrigen Threads arbeiten währenddessen an der eigenen Website weiter.** Die adaptive Drosselung (CRAWL-146) wirkt für fremde Hosts unverändert.
  - **Was heute schon gilt und hier nur festgeschrieben wird:** Externe Ziele werden per `GET` abgerufen (CRAWL-011), nie per `HEAD`. Die robots.txt des fremden Hosts wird im Modus „Respektieren“ abgerufen und beachtet; ist sie nicht erreichbar, gilt CRAWL-100 (Vorgabe: Host gesperrt, kein Abruf). Mit `robots.show_blocked_external` erscheinen gesperrte externe URLs als Zeilen. Antwort-Header externer Ziele werden mit „HTTP-Header“ gespeichert, sodass ein Leser eine Drosselung an Statuscode 429 bzw. 503 und dem Header `retry-after` erkennt. Eine abgewiesene URL wird heute nicht erneut abgerufen; Wiederholungen regelt der Entwurf „Erholung nach Überlast“ (CRAWL-146).
  - Externe Prüfungen verbrauchen nie die Seitengrenze aus CRAWL-155. Für die Gesamtgrenze (CRAWL-066) ändert sich nichts.
  - Ein erschöpftes Budget macht den Crawl der eigenen Website nicht unvollständig: `restricted` (CRAWL-154) bleibt davon unberührt.
- **Eingaben/Konfiguration:** `limits.max_external_urls` und `limits.max_external_urls_per_host` (Ganzzahl ≥ 0; `0` = unbegrenzt, Standard `0`); `limits.external_body_kb` (Ganzzahl ≥ 0; `0` = wie „Max. Seitengröße“, Standard `0`); `speed.external_threads` (0 – Zahl der Threads; `0` = keine eigene Grenze, Standard `0`); `speed.external_max_per_host` (Ganzzahl ≥ 0; `0` = keine eigene Grenze, Standard `0`); `speed.external_delay_ms` (Mindestabstand je fremdem Host in Millisekunden, 0 – 600 000, Standard `0`).
- **Ausgabe:** Manifest-Schlüssel `external_urls_checked` und `external_urls_skipped` (wegen eines Budgets nicht geprüft); sie stimmen auch, wenn der Crawl während laufender externer Prüfungen pausiert oder gestoppt wird.
- **Akzeptanzkriterien:**
  - [ ] Website mit Links auf 300 verschiedene externe URLs, verteilt auf 3 fremde Hosts, `max_external_urls = 100`: Die Request-Logs der fremden Hosts enthalten zusammen genau 100 Anfragen (robots.txt-Abrufe nicht mitgezählt); `external_urls_checked = 100`, `external_urls_skipped = 200`; die 200 übrigen stehen ohne Statuscode und mit dem Grund „Budget“ in der Datei, unterscheidbar von einem Lauf mit „Crawlen: aus“.
  - [ ] `max_external_urls_per_host = 20` → je Host höchstens 20 Anfragen.
  - [ ] `limits.external_body_kb = 64`: Ein externes Ziel mit 10 MB Body wird mit seinem Statuscode erfasst; der Fixture-Server hat höchstens 64 KB plus einen Puffer von einem Sendefenster ausgeliefert, bevor die Verbindung endete. Interne Seiten bleiben davon unberührt.
  - [ ] Alle Anfragen an externe Ziele im Request-Log tragen die Methode `GET`.
  - [ ] Fremder Host mit `Disallow` für das Ziel: kein Abruf; mit `robots.show_blocked_external = true` steht die Zeile mit Statuscode 0 und „Blocked by Robots.txt“ da. Fremder Host, dessen robots.txt mit 503 antwortet: kein Abruf des Ziels, Zeile mit dem Zusatz „robots.txt unreachable“.
  - [ ] Externes Ziel antwortet 429 mit `Retry-After: 120`: Die Zeile hat Statuscode 429, und `q_response_headers` (OUT-276) enthält `retry-after` mit dem Wert `120`.
  - [ ] `speed.external_max_per_host = 1` bei 10 Threads: Der Fixture-Server eines fremden Hosts sieht nie zwei gleichzeitige Anfragen (Zähler des Fixture-Servers).
  - [ ] `speed.external_threads = 4` bei 20 Threads und 10 fremden Hosts: über alle externen Ziele zusammen nie mehr als 4 gleichzeitige Anfragen (Zähler, keine Wanduhr-Grenze).
  - [ ] `speed.external_delay_ms = 1000`: Zwischen zwei Anfragen an denselben fremden Host liegen laut simulierter Uhr mindestens 1 000 ms.
  - [ ] Die eigene Website wird nicht ausgebremst: Seite 1 verlinkt auf 300 externe Ziele eines fremden Hosts, `external_delay_ms = 1000`, `external_threads = 2`, 10 Threads. In simulierter Zeit sind alle 50 internen Seiten abgerufen, bevor die zehnte externe Prüfung beginnt.
  - [ ] Unterordner-Modus: URLs des eigenen Hosts außerhalb des Ordners zählen ins Budget, werden aber nicht nach `external_delay_ms` und `external_max_per_host` gebremst.
  - [ ] Alle Schlüssel auf Standard → Request-Log und Ergebnis wie ohne diesen Eintrag (Golden unverändert bis auf die neuen Manifest-Schlüssel).
  - [ ] Die Seitengrenze aus CRAWL-155 wird durch externe Prüfungen nicht verbraucht; nach Erreichen der Seitengrenze werden die externen Ziele der bereits abgerufenen Seiten noch im Rahmen des Budgets geprüft.
  - [ ] Pause per Signal während laufender externer Prüfungen: Der Crawl endet sauber (OUT-206), `external_urls_checked` und `external_urls_skipped` nennen den Stand. Ein erschöpftes Budget setzt `restricted` nicht.
- **Testfixture:** `crawl-scope-basic` um zwei weitere fremde Hosts, eine Seite mit 300 externen Links, ein großes externes Ziel und fremde Hosts mit sperrender bzw. nicht erreichbarer robots.txt erweitert.
- **Nachtrag 22.12.2026 (Lücken aus dem Bau von S5a, vom Orchestrator bestätigt):**
  1. Am Budget übersprungene URLs bleiben übersprungen, auch wenn es in einer Pause erhöht wird; „Neu crawlen“ holt sie nach (wie CRAWL-152).
  2. Abgeschnittene Antworten externer Prüfungen auf dem eigenen Host zählen nicht in `pages_truncated`.
  3. Eine externe Prüfung bleibt eine: Pausieren, Fortsetzen, Absturz, Auslagern der Warteschlange und „Neu crawlen“ machen aus ihr keine ausgewertete Seite. Dateien älterer Versionen leiten das aus Startordner und erstem Fundweg ab.
  4. **Rahmen (`iframe`, `frame`) sind Seiten, keine Ressourcen:** Liegt ihre Adresse auf dem eigenen Host außerhalb des Startordners, sind sie externe Prüfungen: abgerufen, aber nicht ausgewertet, und ihre Links werden nicht verfolgt. Innerhalb des Startordners werden sie wie bisher als Seiten ausgewertet. Klärung 2 („Ressourcen“) meint Bilder, CSS, JavaScript, Medien und Schriften. Das ändert ab 1.2 das Ergebnis von Unterordner-Crawls mit solchen Rahmen.
  5. **Wiederholungen:** Für externe Prüfungen gelten die Wiederholungsregeln aus CRAWL-097 unverändert, auch bei 429 mit `Retry-After`. Der Satz, eine abgewiesene URL werde nicht erneut abgerufen, meint die Abweisung am Budget. Eine Wiederholung belegt keinen weiteren Platz und zählt die URL nur einmal.
  6. **Zähler nach „Neu crawlen“:** `external_urls_checked` und `external_urls_skipped` beschreiben immer den heutigen Stand der Datei: Eine übersprungene URL, die „Neu crawlen“ prüft, wechselt vom zweiten in den ersten Zähler.
  7. **Statustext:** Für am Budget übersprungene URLs „Not Checked (Budget)“, in beiden Sprachen und allen Tabs gleich.

### CRAWL-157 Grenzen für Ressourcen
- **Priorität:** P1
- **Meilenstein:** 1.x (nach 1.0), noch keinem Release zugeordnet
- **Voraussetzung im Kern:** keine; die Grenze greift bei der Aufnahme in die Warteschlange.
- **Beschreibung:** Ressourcen einer Seite werden abgerufen, um ihren Status und ihre Größe zu kennen. Auf bildreichen Websites sind das ein Vielfaches der Seiten. Dieser Eintrag erlaubt je Ressourcentyp eine Obergrenze für die Zahl der abgerufenen **internen** Ressourcen-URLs je Crawl. Ist sie erreicht, werden weitere Ressourcen dieses Typs nicht aufgenommen; sie bleiben als nicht gecrawlte Zeilen ohne Statuscode und mit eigenem Grund erhalten, die Verweise bleiben gespeichert.
  - **Typen** folgen den Schaltern aus CRAWL-038 bis CRAWL-042: Bilder, CSS, JavaScript, Medien. **Schriften gehören zum Schalter CSS** und zählen damit gegen die CSS-Grenze.
  - **Externe Ressourcen** zählen nicht hier, sondern ins Budget der externen Prüfungen (CRAWL-156).
  - **Klasse:** Maßgeblich ist, wie die URL zuerst gefunden wurde. Wird eine als Ressource übersprungene URL später über einen Link gefunden, ist sie Seitenkandidat und wird abgerufen. Weiterleitungsziele einer Ressource zählen als Ressource desselben Typs.
  - Ressourcen verbrauchen nie die Seitengrenze aus CRAWL-155. Eine erschöpfte Ressourcengrenze setzt `restricted` (CRAWL-154) nicht und beendet den Crawl nicht.
  - **Mit JavaScript-Rendering** gilt die Grenze für die Abrufe des Crawlers. Was der Browser beim Rendern selbst nachlädt, bleibt unberührt und erscheint wie bisher (CRAWL-041).
- **Eingaben/Konfiguration:** `limits.max_image_urls`, `limits.max_css_urls`, `limits.max_javascript_urls`, `limits.max_media_urls` (Ganzzahl ≥ 0; `0` = unbegrenzt, Standard `0`).
- **Ausgabe:** Manifest-Schlüssel `skipped_images`, `skipped_css`, `skipped_javascript`, `skipped_media`.
- **Akzeptanzkriterien:**
  - [ ] Website mit 50 Seiten und 500 verschiedenen Bildern, `max_image_urls = 100`, ein Thread: genau 100 Bild-Anfragen im Request-Log, `skipped_images = 400`; alle 50 Seiten, alle CSS- und JavaScript-Dateien werden abgerufen. Mit 10 Threads: höchstens 100.
  - [ ] Dasselbe je Typ für CSS, JavaScript und Medien; eine Schriftdatei zählt gegen `max_css_urls`.
  - [ ] Ein Bild, das von 100 Seiten eingebunden wird, zählt einmal. Ein Bild mit zwei Weiterleitungen davor zählt dreimal.
  - [ ] Externe Bilder verändern `skipped_images` nicht.
  - [ ] Ein Bild, das wegen der Grenze übersprungen und später per `<a>` verlinkt gefunden wird, wird abgerufen.
  - [ ] Grenzen auf Standard → Request-Log wie bisher.
  - [ ] Eine erschöpfte Ressourcengrenze setzt `restricted` nicht und beendet den Crawl nicht.
  - [ ] Mit JavaScript-Rendering und `max_javascript_urls = 1`: Der Crawler ruft höchstens 1 Skript selbst ab; die Zeilen der vom Browser geladenen Skripte sind dieselben wie ohne Grenze.
- **Testfixture:** `crawl-limits` (Website mit vielen Bildern, mehreren CSS-, JavaScript-, Schrift- und Mediendateien).

**Klärungen vor dem Bau von S4 und S5** (Orchestrator, 22.12.2026, aus dem Umsetzungsplan; der Nutzer kann jede davon ändern):
1. **URLs des eigenen Hosts außerhalb des Startordners** (CRAWL-010, CRAWL-156) sind externe Prüfungen, und zwar vom Fund bis zum Ende des Crawls: Der Zweck „extern“ bleibt beim Pausieren, Fortsetzen und beim Auslagern der Warteschlange erhalten. Bis hierher ging er dabei verloren, und die URL wurde wie eine Seite des Crawls ausgewertet; das ist ein Fehler und wird mit S5a behoben. Die Anzeige im Tab „Intern“ und der Zähler `queue_remaining` (CRAWL-154) ändern sich nicht.
2. **Ressourcen des eigenen Hosts außerhalb des Startordners** sind gewöhnliche interne Ressourcen (CRAWL-010) und zählen gegen die Grenzen aus CRAWL-157, nicht ins Budget aus CRAWL-156.
3. **Was als geprüft zählt:** `external_urls_checked` zählt externe URLs mit versuchtem Abruf. Eine per robots.txt gesperrte externe URL belegt einen Platz im Budget, zählt aber nicht als geprüft. Dasselbe gilt für eine vom Zielschutz abgelehnte externe URL (OUT-275): Sie belegt einen Platz, zählt aber nicht als geprüft, weil keine Verbindung entstand. Abrufe von robots.txt und Sitemaps zählen nie.
4. **Budget und Weiterleitungen:** Das Budget gilt auch für externe Weiterleitungsziele, auch mit „Weiterleitungen immer folgen“ (CRAWL-030). Ist es erschöpft, endet die Kette dort, und das Ziel zählt als übersprungen. Dasselbe gilt für die Grenzen aus CRAWL-157.
5. **Budget je Host:** Maßgeblich ist der Hostname ohne Schema und Port.
6. **Body-Grenze:** `limits.external_body_kb` gilt für Abrufe, von denen nur der Status gebraucht wird. Werden externe Seiten wegen „immer folgen“ ausgewertet, gilt für sie „Max. Seitengröße“. Es gilt immer der kleinere der beiden Werte. Die Grenze gilt auch für komprimierte Antworten: Der Body wird im Strom gelesen und nach der Grenze abgebrochen, gleich welche Länge der Server ankündigt.
7. **Grund einer Abweisung:** Wird eine URL, die schon mit einem anderen Grund in der Datei steht, später am Musterdeckel oder vom Fallenwächter abgewiesen, gilt der neue Grund. `rejected` und die Zähler aus CRAWL-154 stimmen so überein.
8. **Eingebettete Rahmen** (`iframe`, `frame`) werden vom Musterdeckel und vom Fallenwächter wie Links behandelt; in CRAWL-157 zählen sie zu keinem Typ. `object`, `embed` und `preload` ohne erkennbaren Typ hängen am Schalter CSS und zählen gegen die CSS-Grenze. **URLs aus API-Quellen und hreflang-Ziele aus Sitemaps** werden gedeckelt; `limits.pattern_exempt_sitemap_urls` nimmt nur die Einträge `<loc>` aus.
9. **Eine URL mit Fragment** belegt höchstens einen Platz im Deckel, auch wenn sie mit und ohne Fragment geprüft wird. Die Umleitung auf `https` nach HSTS gilt wie eine HTTP-Weiterleitung und ist vom Deckel ausgenommen.
10. **Zeitpunkt der Belege:** `repeat`, `depth` und `params` entstehen mit der ersten Abweisung, `content` mit der Sperre des Musters. `level` entsteht bei jedem Ende des Crawls durch die Engine, nicht bei einer Pause; endet ein fortgesetzter Crawl erneut, ersetzt der neue Beleg den alten. Wird ein pausierter Crawl gestoppt, ohne dass die Engine läuft, entsteht kein Beleg `level`.
11. **`params`:** Das Signal tragen nur URLs mit Parametern. Trifft eine Vorrangregel, ist der Pfadstamm trotzdem der des normalen Musterschlüssels. Das `detail` nennt die Zahl der Namensmengen beim Erreichen der Schwelle.
12. **`content` ohne Hash:** Ist das Speichern des Hash abgeschaltet (`extraction.hash = false`), wirkt das Signal nicht; beim Start steht dazu ein Hinweis im Log. Je Muster merkt sich der Wächter nur eine begrenzte Zahl von Hashes; ob ein Anteil von `content_share` erreicht ist, muss er trotzdem richtig erkennen.
13. **Anzeige:** Am Musterdeckel und vom Fallenwächter abgewiesene URLs erscheinen wie die an anderen Limits abgewiesenen nicht in den Tabellen. Wegen eines Budgets oder einer Ressourcengrenze übersprungene URLs erscheinen dort als Zeilen ohne Statuscode, mit einem eigenen Statustext.
14. **`q_trap_evidence`** enthält Adressen fremder Websites und steht deshalb wie `q_page_html` nicht auf der Positivliste der KI-Abfrage; das MCP-Werkzeug `sql_query` (AGENT-014) kann sie wie jede andere Sicht lesen.
15. **Oberfläche:** Die neuen Einstellungen sind nur über Konfigurationsdatei und `--set` erreichbar.

**Offene Punkte dieses Nachtrags:**
1. Geklärt (Abgleich mit der Cloud-Seite, 14.12.2026): Die Regel des Musterschlüssels entspricht der des bisherigen Crawlers bis auf drei gewollte Unterschiede – der Host gehört zum Schlüssel, Vorrangregeln sind Regex nach den Konventionen dieses Kapitels statt Teilzeichenketten, und abgewiesene URLs werden als verschiedene URLs gezählt, nicht je Abweisung.
2. Geklärt (unabhängige Prüfung, 14.12.2026): Die Zähler brauchen kein eigenes Gedächtnis und keine Untergrenzen; abgewiesene URLs stehen schon in der Datei, und es sind nur so viele, wie die abgerufenen Seiten verlinken.
3. Offen: Standard „aus“ für Musterdeckel und Fallenwächter (so festgelegt, bis anders entschieden) – oder soll der Fallenwächter in der App später standardmäßig an sein?
4. Offen: Sitemap-URLs mitdeckeln (so festgelegt, bis anders entschieden; wie beim bisherigen Crawler der Cloud-Seite): Sitemaps werden früh gelesen und belegen dann die Plätze eines Musters vor den verlinkten Seiten. Auskunft der Cloud-Seite (14.12.2026): Das trifft nur Muster mit Ziffern- oder Kennungssegment; dort bestimmt die Sitemap die Stichprobe, und eine veraltete Sitemap verdrängt die aktuell verlinkten Seiten. Zu entscheiden: ein Anteil je Herkunft (z. B. höchstens die Hälfte der Plätze eines Musters aus Sitemaps) als weiterer Schalter. Folgen für die Sitemap-Filter („nicht gecrawlt“, „verwaist“) sind zu prüfen, bevor die Vorgabe feststeht.
5. Das dynamische Seitenlimit des bisherigen Crawlers ist nicht Teil dieses Nachtrags: Die Cloud-Seite rechnet die Zahl selbst und gibt sie als feste Grenze mit.
6. Offen: Soll `q_urls` eine Spalte mit dem Grund einer nicht gecrawlten URL bekommen? Die Zähler genügen für die Aussage „eingeschränkt“; der Grund je URL wäre für Leser bequemer, erscheint aber nur für Zeilen, die in den Tabellen geführt werden. Die Cloud-Seite braucht die Trennung „am Musterdeckel“ gegen „am Fallenwächter“ auch für Sitemap-URLs; ohne Grund je URL wären dafür zwei weitere Zähler nötig.
7. Entschieden (Nutzer 14.12.2026): Der Umbau der Warteschlange (CRAWL-155/156) ist gewollt und wird als letztes Paket gebaut (S6: getrennte Warteschlangen, Seitengrenze, eigenes Tempo für externe Prüfungen). Budget und Body-Grenze für externe Prüfungen und die Grenzen je Ressourcentyp kommen davor (S5) und brauchen den Umbau nicht.
8. Offen: `urls_crawled` im Manifest zählt bearbeitete Zeilen einschließlich solcher ohne HTTP-Antwort (beobachtet am 14.12.2026); an der Gesamtgrenze gibt nur eine robots-Sperre ihren Platz zurück, andere Zeilen ohne Antwort verbrauchen ihn. Ob das so bleiben soll, ist nicht entschieden.
9. Interne Nicht-HTML-Ziele (PDF, Archive) werden bis „Max. Seitengröße“ geladen. Eine eigene Body-Grenze dafür ist nicht vorgesehen, weil Größe und Hash den vollen Body brauchen.
10. robots.txt mit mehr als 5 Weiterleitungen gilt nach CRAWL-100 wie 404 (alles erlaubt). Für fremde Hosts im Serverbetrieb wäre die strengere Lesart „nicht erreichbar“ denkbar, als weiterer Wert von `robots.unreachable_policy` oder als eigener Fall. Wunsch der Cloud-Seite, kein Muss; nicht Teil dieses Nachtrags.
- **Klarstellung 23.12.2026:** Eine Ressource über ihrer Grenze trägt den Statustext „Not Crawled (Resource Limit)“. Sperrt eine schon bekannte robots.txt die Ressource, belegt sie keinen Platz (wie CRAWL-152, Punkt 14).
