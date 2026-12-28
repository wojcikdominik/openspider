# 12 – OpenSpider mit evnxt-Konto: Upload, Teams, Cloud-Crawls (ENTWURF)

**Status:** Entwurf Rev. 2 vom 22.12.2026 (Rev. 1 vom 14.12.2026, danach unabhängig geprüft; Befunde eingearbeitet). Noch nicht insgesamt freigegeben: Was der Nutzer entschieden hat, steht unter „Entschieden“; alles, was mit **[Empfehlung, Entscheidung offen]** markiert ist, steht noch aus (Liste am Ende). **Meilenstein:** Der erste Schnitt (Abschnitte A und B ohne CLOUD-016) kommt mit Release **1.2, vor den Embeddings** (Nutzerentscheidung 22.12.2026) und erscheint zuerst im Beta-Kanal (OUT-254). C und D sind keinem Release zugeordnet (Roadmap R4b und R10 Stufe 2, `docs/plan/ROADMAP-nach-1.0.md`). Auf evnxt-Seite ist die Schnittstelle aus Abschnitt F noch nicht gebaut.

Ziel: Wer ein evnxt-Konto hat, verbindet OpenSpider damit und kann (1) lokal gecrawlte Crawls an evnxt senden, (2) sie dort mit dem Team des Kontos nutzen und (3) Crawls in der Cloud laufen lassen, auch regelmäßig und bei ausgeschaltetem Rechner. Dieses Kapitel beschreibt nur die **App-Seite** (Desktop-App, CLI, MCP). Was evnxt daraus macht (Import, Audit, Berichte, Abrechnung), ist nicht Teil dieser Spec.

Grundsätze (Entscheidungen des Nutzers, Datum in Klammern):
- **Autark bleibt autark** (16.10., bestätigt 14.12.). Ohne evnxt-Konto ändert sich an OpenSpider nichts: Alle heutigen Funktionen bleiben frei und ohne Anmeldung nutzbar, und ohne Verbindung sendet die App keine Anfrage an evnxt (CLOUD-002).
- **evnxt führt Konto, Team, Rechte, Pakete und Abrechnung** (28.11., 14.12.). Die App hat keine eigene Rechteverwaltung und keine eigene Kontingentlogik; sie zeigt an, was evnxt meldet, und setzt nichts davon selbst durch.
- **Ein Team ist das evnxt-Konto mit seinen Mitgliedern und Rollen** (14.12.). Team-Accounts und Cloud-Crawling gehören zu einem Angebot.
- **Upload** (14.12.): Ein lokal gecrawlter Crawl wird beim Senden **nie wegen seiner Größe gegenüber dem Paket abgelehnt**; er wird in evnxt vollständig angezeigt. Ein Upload **zählt aufs Paketkontingent**. Ein Upload braucht **keine** Domain-Bestätigung.
- **Server-Crawl** (28.11., 14.12.; Crawl auf der Infrastruktur von evnxt): nur auf **bestätigte Domains** und nur **innerhalb der Paketgrößen**. Die Domain-Bestätigung wird in evnxt eingerichtet und geprüft; die App zeigt nur den Stand. Für das Rendering gilt vorerst keine Grenze je Paket.
- **Keine Geheimnisse verlassen den Rechner.** Gesendet wird nie die Original-Crawl-Datei, sondern eine lokale Kopie, die nur enthält, was CLOUD-011 ausdrücklich zulässt (Positivliste).
- **Vier Stufen**, gebaut in dieser Reihenfolge: A Verbindung, B Upload („An die Cloud senden“), C Teams, D Cloud-Crawls. **Erster Schnitt sind A und B** (08.12.: „Upload zuerst“; 22.12.: beides wird für 1.2 gebaut). C und D sind hier als Rahmen beschrieben und werden vor ihrem Bau verfeinert.

Verhältnis zu anderen Kapiteln:
- `11-teams.md`, Abschnitt A (Team-Ordner, frei) gilt unverändert. Abschnitt B (Stufe 2) wird durch dieses Kapitel fortgeführt; der dortige Grundsatz „OpenSpider crawlt nie selbst für Kunden“ gilt seit dem 14.12.2026 nur noch für den Team-Ordner (Nachtrag dort).
- TEAM-002 und TEAM-003 bleiben führend für den Team-Ordner. Für das Senden an evnxt ist **CLOUD-011 führend**: Der Umfang ist ein anderer, und statt einer Ausschlussliste gilt eine Positivliste. Aus TEAM-002 gelten der konsistente Schnappschuss und die Regel zur Kollision mit schreibenden Vorgängen, aus TEAM-003 die Grundsätze „nur die Kopie wird bereinigt“ und „bei einem Fund wird nicht gesendet, die Meldung nennt nie den Wert“.
- AI-200 (KI über evnxt) und D4S-200 (DataForSEO über evnxt) nutzen dieselbe Verbindung wie dieses Kapitel (CLOUD-001, offener Punkt E1).
- OUT-233/OUT-234 (Manifest, `q_`-Sichten) und OUT-276 (`q_page_html`, `q_response_headers`) sind die Schnittstelle, über die evnxt eine gesendete Datei liest.
- Bestehende Einträge, die mit der Umsetzung ergänzt werden, tragen dort einen Verweis: INTEG-001, OUT-160, OUT-204, OUT-205, OUT-228 (Abschnitt G).

## Gemeinsame Begriffe

- **Konto:** das evnxt-Konto (dort „Workspace“), mit dem die App verbunden ist; es hat ein **Paket** mit Grenzen und einem **Kontingent**. Das Paket mit den Funktionen dieses Kapitels heißt „Enterprise“ (Nutzer 22.12.2026); die App zeigt immer den Namen, den evnxt meldet, und baut keinen Paketnamen fest ein.
- **Website:** ein Eintrag des Kontos in evnxt, zu dem Crawls gehören (eine Domain bzw. ein Projekt). Jeder Upload und jeder Server-Crawl gehört zu genau einer Website.
- **Upload:** ein lokal gecrawlter Crawl, der als bereinigte Kopie an evnxt gesendet wurde.
- **Cloud-Crawl:** der Begriff der Oberfläche für einen Crawl, der zur Auswertung in der Cloud gedacht ist. Im ersten Schnitt läuft er auf dem eigenen Rechner (CLOUD-018); mit Abschnitt D wählt der Nutzer den Ort.
- **Server-Crawl:** nur in dieser Spec verwendet, nie in der Oberfläche: ein Cloud-Crawl am Ort „In der Cloud“, den evnxt auf eigener Infrastruktur ausführt. Bestätigte Domain und Paketgrößen gelten nur für ihn.
- **Umfang:** was eine gesendete Datei enthält (CLOUD-011). Im ersten Schnitt gibt es genau einen: **Standardumfang** (Kennung `evnxt`).
- **Quelltext, Antwort-Header:** die gespeicherten Inhalte nach CRAWL-063 bzw. CRAWL-062, lesbar über `q_page_html` und `q_response_headers`.
- **evnxt-Mock:** Testserver in `os-testsite`, der den Vertrag aus Abschnitt F nachbildet (Konten mit und ohne Scope, volles Kontingent, Abbruch mitten in der Übertragung, verlorene Antworten, Verarbeitungszustände). Alle Akzeptanzkriterien dieses Kapitels laufen gegen den Mock; kein Test spricht mit dem echten Dienst.

---

## A. Verbindung

### CLOUD-001 evnxt-Konto verbinden
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Im Bereich „API-Zugriff“ (INTEG-001) gibt es den Eintrag „evnxt“. Im ersten Schnitt verbindet der Nutzer das Konto mit einem **API-Schlüssel**, den er in evnxt erzeugt hat. Der Schlüssel gehört dem Workspace, nicht einer Person; der Eintrag sagt das („Uploads erscheinen in evnxt unter dem Workspace, nicht unter deinem Namen“). Die Anmeldung je Person kommt mit der Teams-Stufe (CLOUD-030; Nutzerentscheidung 22.12.2026). Der Schlüssel liegt nach INTEG-002 im Schlüsselbund (Dienst `OpenSpider`, Konto `evnxt`) und erscheint in keiner Datei, keinem Log, keinem Diagnosepaket und keiner Crawl-Datei. Statusautomat und Zeitlimit folgen INTEG-001. Der Test-Request ist **genau eine** Anfrage, `GET /api/v1/account` (F1); sie liefert Kontoname, Rechte (Scopes), Websites mit ihrem Kontingent und die Upload-Grenzen. Fehlt das Recht `crawl:write`, bleibt das Senden sichtbar, ist aber deaktiviert und nennt den Grund („Der Schlüssel erlaubt kein Senden“).
- **Dienstadresse:** Sie ist fest eingebaut. Überschreiben lässt sie sich nur nach INTEG-019 (`OPENSPIDER_API_BASE_EVNXT`, wirksam in Debug- und Testbuilds oder mit `--allow-api-override`); im normalen Betrieb wird ein abweichender Wert ignoriert. Erlaubt ist nur `https`, außer für Loopback-Adressen im Test. Weiterleitungen werden bei keiner Anfrage mit Schlüssel befolgt. Proxy und eigene Zertifikate gelten wie für die übrigen Integrationen (CRAWL-122).
- **Anderes Konto:** Eine Verbindung gehört zu genau einem Konto (Konto-ID aus F1). Verbindet der Nutzer ein anderes Konto, wird keine angefangene Übertragung des alten Kontos fortgesetzt (CLOUD-012).
- **Eingaben/Konfiguration:** Schlüsselfeld, „Verbinden“/„Trennen“, Option „Schlüssel merken“ (INTEG-002). CLI: Schlüsselbund oder Umgebungsvariable `OPENSPIDER_EVNXT_KEY` (Vorrang wie OUT-201).
- **Ausgabe:** Status nach INTEG-001; Kontoname, Rechte.
- **Akzeptanzkriterien:**
  - [ ] Gültiger Schlüssel → genau eine Anfrage laut Mock-Log, Status `Verbunden (<Kontoname>)`, die Rechte werden angezeigt.
  - [ ] Ungültiger Schlüssel (401) → `Fehler: <Code> <Meldung>`; keine Antwort in 30 s → `Fehler: Zeitüberschreitung nach 30 s`.
  - [ ] Der Testschlüssel steht nach Verbinden, Upload und Trennen in keiner Datei unter Daten-, Log- und Temp-Verzeichnis und in keinem Diagnosepaket (Volltextsuche, 0 Treffer); gibt der Dienst den Schlüssel in einer Fehlermeldung zurück, erscheint er weder in der Anzeige noch im Log.
  - [ ] Schlüssel ohne `crawl:write` → „An die Cloud senden…“ ist deaktiviert und nennt den Grund; ein direkter Aufruf über CLI endet mit derselben Meldung, ohne eine Datei zu erzeugen.
  - [ ] „Trennen“ entfernt den Schlüssel aus dem Schlüsselbund; laufende Übertragungen werden abgebrochen und räumen ihre Zwischendateien auf (CLOUD-012).
  - [ ] Eine Adresse mit `http://` für einen Nicht-Loopback-Host wird abgelehnt, ohne eine Anfrage zu senden; ohne Freigabe nach INTEG-019 bleibt eine überschriebene Adresse wirkungslos.
  - [ ] Antwortet der Dienst mit einer Weiterleitung auf einen anderen Host, erhält dieser Host 0 Anfragen.
- **Testfixture:** evnxt-Mock mit den Konten `good` (alle Rechte), `readonly` (nur `crawl:read`), `bad` (401), einem zweiten Konto `other` und den Szenarien `hang` und `redirect`.

### CLOUD-002 Ohne Konto bleibt alles wie bisher
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Ohne verbundenes Konto sendet OpenSpider keine Anfrage an evnxt, zeigt keine Hinweise, Banner oder Abzeichen dazu und sperrt keine Funktion. Sichtbar ist genau ein Einstieg: der Eintrag „evnxt“ unter „API-Zugriff“. Der Menüpunkt „An die Cloud senden…“ (CLOUD-010), die Auswahl „Cloud-Crawl“ beim Start (CLOUD-018) und die Sendeoption der Aufgaben (CLOUD-015) erscheinen erst mit einer Verbindung (Nutzerentscheidung 22.12.2026). Die CLI-Schalter sind immer dokumentiert.
- **Akzeptanzkriterien:**
  - [ ] Ohne Verbindung: App-Start, Crawl, Analyse, Export, geplanter Lauf, Update-Prüfung und MCP-Sitzung erzeugen 0 Anfragen an den evnxt-Mock.
  - [ ] Ist der Dienst nicht erreichbar, startet die App ohne Verzögerung und ohne Meldung; nur der Eintrag „evnxt“ zeigt einen Fehlerstatus, und zwar erst nach einer Aktion des Nutzers.
  - [ ] Crawl, Analyse und Exporte von `out-basic-site` liefern mit und ohne verbundenes Konto dieselben Ergebnisse (Vergleich der CSV-Exporte). Die Abnahmetests der Kapitel 01–10 laufen ohne Verbindung unverändert; ausgenommen sind nur die in Abschnitt G genannten Ergänzungen.
  - [ ] Ohne Verbindung gibt es weder den Menüpunkt noch die Aufgabenoption noch „Cloud-Crawl“; nach dem Verbinden erscheinen sie ohne Neustart.
- **Testfixture:** evnxt-Mock mit Anfragezähler; Lauf ohne Netzwerkzugang zum Mock.

### CLOUD-003 Paket und Kontingent anzeigen
- **Priorität:** P1
- **Beschreibung:** Paket und Kontingent hängen in evnxt an der **Website**, nicht am Konto (evnxt, 22.12.2026). Der Eintrag „evnxt“ (je Website) und der Sendedialog (CLOUD-010, für die gewählte Website) zeigen, was evnxt meldet: verbrauchtes und verfügbares Kontingent mit Einheit und Zeitpunkt der nächsten Erneuerung. Einen Paketnamen zeigt die App nicht, weil der Dienst keinen meldet. Die App rechnet nichts davon selbst aus und speichert die Werte nicht über die Sitzung hinaus. Die Einheit `uploads_per_month` zeigt die App als „Uploads pro Monat“ / „uploads per month“, eine unbekannte Einheit unverändert. Meldet der Dienst für eine Website `uploads_allowed = false`, ist sie im Sendedialog sichtbar, aber nicht wählbar, mit dem Grund „Für diese Website in evnxt nicht freigeschaltet“.
- **Akzeptanzkriterien:**
  - [ ] Die angezeigten Werte entsprechen der letzten Antwort des Mocks; beim Öffnen des Sendedialogs und nach einem Upload werden sie neu geholt.
  - [ ] Liefert der Dienst keine Kontingentangaben, zeigt die App „Kontingent: keine Angabe“ statt 0; fehlt nur der Erneuerungszeitpunkt, entfällt diese Angabe.
- **Testfixture:** evnxt-Mock mit den Konten `klein` (Kontingent der Website fast verbraucht), `ohne-angabe` und `ohne-erneuerung`.

---

## B. Upload: „An die Cloud senden“ (erster Schnitt)

### CLOUD-010 Crawl an die Cloud senden
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Aus der Crawl-Verwaltung (OUT-228) und für den geöffneten Crawl gibt es bei verbundenem Konto die Aktion „An die Cloud senden…“. Der Dialog nennt den Empfänger **evnxt** ausdrücklich, damit klar ist, wohin die Daten gehen, und zeigt vor dem Senden: Crawl (Name, Start-URL, Zeitraum, URL-Anzahl), **Website** in evnxt, was gesendet wird (CLOUD-011), die **geschätzte** Größe der Übertragung („ca.“) und das Kontingent (CLOUD-003) mit dem Satz, dass dieser Upload darauf zählt. Gesendet wird erst nach „Senden“.
- **Zulässige Crawls:** nur abgeschlossene, also Zustand `Completed` (Nutzerentscheidung 22.12.2026). Bei `Running`, `Paused`, `Incomplete` und `Failed` ist die Aktion deaktiviert und nennt den Grund. Listen-Crawls haben keine Start-URL, lassen sich also keiner Website zuordnen, und sind im ersten Schnitt nicht möglich. Endete der Crawl an einer Grenze oder durch „Stopp“ oder meldet das Manifest Einschränkungen (`completeness` ungleich `complete` oder `restricted = 1`, CRAWL-154), ist Senden möglich; der Dialog sagt, dass der Crawl unvollständig ist und das Audit nur den erfassten Teil sieht.
- **Quelltext nötig:** Ohne gespeicherten Quelltext ist Senden nicht möglich, siehe CLOUD-018.
- **Website zuordnen:** Gesendet wird nur an die passende Website (Nutzerentscheidung 22.12.2026). Der Host der Start-URL muss zu ihrer Domain passen; die Regel im Einzelnen ist eine Festlegung des Orchestrators:
  - *Vergleich:* Beide Hosts in Kleinbuchstaben und als Punycode, ohne Port und ohne ein führendes `www.`. Es passt, wenn sie gleich sind oder der Host der Start-URL eine Subdomain der Website-Domain ist (Vergleich an der Punktgrenze: `notexample.org` passt nicht zu `example.org`).
  - *Weiterleitung:* Leitet die Start-URL weiter, genügt es, wenn der Host der Start-URL **oder** der Host am Ende der Weiterleitungskette passt (`redirect_url` in `q_urls`).
  - *Auswahl:* Angeboten werden nur passende Websites. Bei mehreren ist die mit der längsten Domain vorausgewählt.
  - *Keine passt:* Der Dialog sagt das, verweist zum Anlegen der Website auf evnxt (im Browser) und bietet „Erneut prüfen“. Die App legt keine Website an (Nutzerentscheidung 22.12.2026).
- **Größe und Paket:** Die App vergleicht die Größe des Crawls **nicht** mit den Seitengrenzen des Pakets und zeigt dazu weder Warnung noch Sperre (Nutzerentscheidung 14.12.2026). Davon unabhängig ist die technische Obergrenze der Dateigröße `max_bytes`, die der Dienst meldet. Liegt schon die Schätzung darüber, warnt der Dialog; maßgeblich ist die genaue Größe der fertigen Kopie. Liegt sie darüber, endet der Vorgang vor der Anmeldung mit einer Meldung, die Größe und Grenze nennt. Die Grenze soll übliche Crawls bis 100 000 Seiten mit Quelltext zulassen und wird nach einer Messung festgelegt **[Empfehlung, Entscheidung offen]**.
- **Kontingent:** Geprüft wird zweimal: beim Öffnen des Dialogs (F1), damit niemand umsonst auf den Bau der Kopie wartet, und verbindlich bei der Anmeldung (F2). Kennt der Verlauf der App den Crawl schon als gezählten Upload, sperrt die Vorprüfung nicht; es entscheidet allein die Anmeldung. Ist das Kontingent verbraucht, zeigt die App in beiden Fällen „Kontingent verbraucht“ mit dem Zeitpunkt der Erneuerung, soweit gemeldet, und einen Verweis auf das Konto in evnxt. Unveränderter Inhalt verbraucht kein weiteres Kontingent (Nutzerentscheidung 22.12.2026, CLOUD-014). **Gezählt wird ein Upload erst mit dem bestätigten Abschluss**; abgebrochene, verfallene und fehlgeschlagene Uploads zählen nicht (Nutzerentscheidung 22.12.2026).
- **Hinweise vor dem Senden:** Je einer erscheint, wenn der Crawl (a) mit Anmeldung lief (Basic, Formular-Login oder Auth-Profil in der Konfiguration), weil der Quelltext dann nicht öffentliche Inhalte enthalten kann, (b) eine Start-URL mit privater oder lokaler Adresse hat (Loopback, private Netze, Hostname ohne Punkt, `.local`, `.internal`, `.test`), oder (c) Adressen mit sensiblen Query-Parametern enthält (Namensliste OUT-243), mit deren Anzahl. (a) und (b) verlangen bei jedem Senden eine eigene Bestätigung; (c) ist nur ein Hinweis, weil solche Adressen meist öffentliche Verweise sind (z. B. Kartendienste).
- **Domain-Bestätigung:** Für den Upload nicht nötig; der Dialog zeigt ihren Stand nicht und fragt nicht danach.
- **Akzeptanzkriterien:**
  - [ ] Senden eines abgeschlossenen Crawls von `out-basic-site` mit Quelltext → der Mock hat genau eine Datei mit der Größe und SHA-256 der bereinigten Kopie, zugeordnet zur gewählten Website.
  - [ ] Crawl mit 10 000 URLs gegen ein Paket mit Seitengrenze 500 → kein Hinweis, keine Sperre, Upload gelingt vollständig.
  - [ ] Website ohne bestätigte Domain → Upload gelingt; der Dialog erwähnt die Bestätigung nicht.
  - [ ] Kopie größer als `max_bytes` → Meldung mit Größe und Grenze, keine Anmeldung, 0 Bytes Crawl-Daten übertragen, keine Zwischendatei.
  - [ ] Kontingent beim Öffnen verbraucht → Meldung, es wird keine Kopie gebaut. Kontingent erst bei der Anmeldung verbraucht → dieselbe Meldung, 0 Bytes Crawl-Daten übertragen, keine Zwischendatei.
  - [ ] Je ein Crawl im Zustand `Running`, `Paused`, `Incomplete`, `Failed` und ein Listen-Crawl → Aktion deaktiviert mit Grund. Ein Crawl mit `limit_reached` → sendbar mit Hinweis „unvollständig“.
  - [ ] Tabellentest der Zuordnung: `example.org` und `www.example.org`, `shop.example.org` → passen zu `example.org`; `notexample.org` → passt nicht; Umlautdomain in Unicode und Punycode → passt; Start-URL `alt.test` mit Weiterleitung auf `example.org` → passt; Websites `example.org` und `shop.example.org` für `shop.example.org` → letztere vorausgewählt.
  - [ ] Keine passende Website → Verweis auf evnxt, 0 schreibende Anfragen; nach dem Anlegen im Mock erscheint sie über „Erneut prüfen“.
  - [ ] Crawl mit Anmeldung bzw. mit Start-URL auf `127.0.0.1` → ohne eigene Bestätigung 0 Bytes übertragen.
  - [ ] Die Original-Crawl-Datei ist nach dem Senden byte-gleich (Prüfsumme vor/nach); ein parallel laufender anderer Crawl wird nicht gestört (URL-Zähler steigt weiter).
- **Testfixture:** `out-basic-site` mit gespeichertem Quelltext und Antwort-Headern; synthetische Crawl-Datei mit 10 000 URLs; evnxt-Mock mit Paket `klein`, Website ohne Bestätigung, `max_bytes` 1 MB, Szenario `quota-exhausted`.

### CLOUD-011 Standardumfang und Bereinigung
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Umfang:** Im ersten Schnitt gibt es genau einen, den Standardumfang: **Ergebnisse, Quelltext und Antwort-Header**. Cookies und Zugangsdaten gehen nie mit (Nutzerentscheidung 22.12.2026). Grund: evnxt berechnet das Audit aus Quelltext und Antwort-Headern; ohne sie entsteht keines. „Nur Ergebnisse“ und „vollständig“ (TEAM-002) werden hier nicht angeboten. Nicht enthalten sind auch Screenshots, gerenderte DOMs und Anfrage-Header sowie im ersten Schnitt KI-Daten und Daten aus Search Console, Analytics, PageSpeed und Linkmetriken (Nutzerentscheidung 22.12.2026).
- **Positivliste:** Die Kopie enthält Daten nur in den folgenden Tabellen, weil nur sie die `q_`-Sichten speisen. **Jede andere Tabelle ist in der Kopie leer**, auch jede künftige, bis dieser Eintrag sie nennt. Das Schema bleibt vollständig. **Dasselbe gilt für Spalten:** Freitext-Spalten der genannten Tabellen, die keine `q_`-Sicht liest (z. B. `urls.robots_matched_line`), sind in der Kopie leer; ein Test zählt alle Spalten auf und verlangt für jede neue eine Einstufung. Zahlen, Schlüssel und Kennzeichen dürfen bleiben.

  | Tabelle | Was in der Kopie steht |
  |---|---|
  | `url_counters`, `sitemaps`, `sitemap_entries` | unverändert |
  | `canonicals` | nur Zeilen, deren Quelle eine Seite eines internen Hosts ist (Regel „Fremde Hosts“ unten) |
  | `urls` | unverändert; bei URLs fremder Hosts sind die Inhaltsfelder leer (Regel „Fremde Hosts“ unten) |
  | `page_html` | nur Zeilen interner Hosts (Regel „Fremde Hosts“), darin unverändert (Quelltext, zstd) |
  | `robots_files` | nur Zeilen interner Hosts (Regel „Fremde Hosts“ unten), darin unverändert bis auf `note` (geleert); bei eigener robots.txt des Nutzers (`fetch_status = custom`) ist auch `body` leer, weil der Text nicht von der Website stammt |
  | `http_headers` | nur Antwort-Header der Liste unten, nur zu URLs interner Hosts; zu fremden Hosts allein `Content-Length`, und nur mit einer reinen Zahl als Wert (Regel „Fremde Hosts“) |
  | `crawl_config` | Konfiguration nach der Regel unten |
  | `trap_evidence` | unverändert (Belege des Fallenwächters, CRAWL-153: Muster, Zähler, Prüfsumme, bis zu fünf Adressen interner Hosts); Zugangsdaten in Adressen werden durch `<entfernt>` ersetzt (Nachtrag 23.12.2026) |
  | `url_flags` | nur Zeilen mit `flag = 'trap_evidence'`, weil `q_trap_evidence` daraus die Zahl der abgewiesenen Adressen bildet (Nachtrag 23.12.2026) |
  | `crawl_meta` | nur Schlüssel, die `q_manifest` liest; `name`, `project` und `list_source` geleert, dazu `heartbeat_at` und Prozessangaben außer `owner_kind` |

- **Linktabelle (Nachtrag 28.12.2026, Nutzerentscheidung):** `links` ist in der Kopie **leer**, `q_links` liefert dort keine Zeilen. Grund: Bei Seiten mit vielen Links macht die Tabelle den größten Teil der Datei aus (gemessen: 23,8 Millionen Links bei 41 923 abgerufenen URLs, 12,9 von 17,8 GB) und sprengt die Größengrenze des Dienstes; evnxt liest `q_links` nicht, sondern gewinnt die Links aus dem Quelltext. Die Zähler in `url_counters` (ein- und ausgehende Links) bleiben, ebenso die Zeilen der Linkziele in `urls`. Zugangsdaten in Linkzielen verweigern das Senden weiterhin: Diese Prüfung läuft vor dem Leeren auf dem Schnappschuss (siehe „Nachweis vor dem Senden“). Bekannte Geheimnisse sucht der Nachweis nur in der fertigen Kopie: Steht eines allein in `links`, wird es nicht gesendet und verweigert nichts; im Quelltext verweigert es wie bisher. Die Version der Bereinigungsregeln steigt auf 5. Frühere Aussagen dieses Kapitels über Zeilen von `links` und `q_links` in der Kopie gelten nicht mehr.
- **Einstufung neuer Tabellen (Nachtrag 22.12.2026, Paket M4-R0a, `docs/plan/M4.md` 4.7.1; Festlegung des Planers):** Alle folgenden sind in der Kopie **leer**, weil keine `q_`-Sicht sie liest: `dfs_cache`, `dfs_tasks`, `dfs_ranked_keywords`, `dfs_serp_results`, `dfs_backlinks`, `dfs_llm`, `dfs_cost_log` (Daten bezahlter Dienste und Inhalte Dritter), `social_tags`, `social_images`, `semantic_runs`, `semantic_results`, `semantic_pairs`. Die neuen Spalten in `image_instances`, `ai_answers`, `ai_suggestions`, `ai_requests` und `ai_embeddings` liegen in Tabellen, die schon leer sind. Der `crawl_meta`-Schlüssel `social_captured` entfällt in der Kopie. Aus der Konfiguration gehen `extraction.social` und `extraction.social_images` mit dem Abschnitt `extraction` mit; `social`, `dataforseo`, `link_metrics` und `ai` stehen auf dem Standardwert. Braucht evnxt die Social-Angaben, ist das eine eigene Sicht und eine Änderung dieses Eintrags.
- **Antwort-Header:** die Liste aus TEAM-003, zusätzlich `Strict-Transport-Security`, `Content-Security-Policy`, `Content-Security-Policy-Report-Only`, `X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `Permissions-Policy`, `Cross-Origin-Opener-Policy`, `Cross-Origin-Embedder-Policy`, `Cross-Origin-Resource-Policy`, `Access-Control-Allow-Origin`, `Content-Disposition`, `X-Powered-By`, `Alt-Svc`, `Refresh`. Alle anderen Zeilen entfallen, insbesondere jede mit Richtung `request`, `Set-Cookie` und `Set-Cookie2`. Braucht evnxt weitere Namen, werden sie hier ergänzt (evnxt hat die Liste am 22.12.2026 bestätigt).
- **Fremde Hosts (Nachtrag 22.12.2026, Entscheidung des Orchestrators nach einem Hinweis von evnxt):** Prüft ein Crawl externe Links, stehen auch robots.txt und Antwort-Header fremder Hosts in der Datei. Darunter können Rechner im eigenen Netz des Nutzers sein (`localhost`, private Adressen), wenn eine Seite dorthin verlinkt. Die Kopie enthält Zeilen von `robots_files` und `http_headers` deshalb nur für **interne Hosts**: Hosts, zu denen der Crawl mindestens eine interne URL enthält, bei `robots_files` mit Schema und Port. **Inhalte (Nachtrag 22.12.2026, Befund aus EV-01):** Mit „HTML speichern“ liegt auch der Quelltext geprüfter externer Seiten in der Datei. `page_html` enthält in der Kopie deshalb ebenfalls nur Zeilen interner Hosts, und bei URLs fremder Hosts sind in `urls` alle Felder leer, deren Wert aus dem Inhalt der Antwort stammt (Titel, Beschreibung, Überschriften, Sprache, Text- und Wortzahlen, Hashwerte des Inhalts und Ähnliches). Es bleiben Adresse, Statuscode und Statustext, Inhaltstyp, Weiterleitungsziel, Antwortzeit und die Zuordnung zu Links, weil evnxt daraus kaputte Ziele eigener Weiterleitungen meldet (defekte externe Links prüft der Dienst selbst nach) und die Adressen ohnehin im Quelltext der Website stehen. `Content-Length` bleibt als einziger Header fremder Hosts, damit `q_urls.size_bytes` stimmt: evnxt bewertet damit die Größe von Bildern auf eigenen, nicht mitgecrawlten Subdomains (evnxt, 22.12.2026). Folgt der Crawl Weiterleitungen immer (`advanced.always_follow_redirects`), wertet er auch fremde Zielseiten aus; deren ausgehende Links und Canonicals entfallen in der Kopie ebenfalls. Jede Spalte von `urls` wird im Code als „Abruf“ oder „Inhalt“ eingestuft; ein Test verlangt die Einstufung auch für jede neue Spalte. **Klarstellung 23.12.2026:** Intern oder fremd richtet sich überall nach Schema, Host und Port, wie sie der Crawl eingestuft hat. Das Weiterleitungsziel einer fremden Adresse bleibt bei jeder Art der Weiterleitung, auch bei Meta-Refresh und JavaScript; Statuscode und Statustext bleiben auch, wenn die robots.txt des fremden Hosts den Abruf gesperrt hat. `indexability`, `indexability_status` und `meta_refresh_delay` fremder Seiten sind immer leer.
- **Konfiguration:** Übernommen werden nur `schema_version`, `generator`, `mode`, `scope`, `spider`, `limits`, `speed`, `user_agent`, `robots` ohne `custom_files`, `extraction` sowie aus `rendering` nur `mode` und `viewport`. Alles andere steht auf dem Standardwert. Damit entfallen unter anderem eigene Request-Header, Anmeldungen und Profilnamen, Host-Auflösungen, lokale Pfade (Chromium, Lighthouse, Ausgabeordner), API-Konten und Properties, KI-Einstellungen, eigene Skripte, Extraktionen und Segmente.
- **Leseschnittstelle der Kopie:** `q_urls`, `q_sitemap_urls`, `q_sitemaps`, `q_robots_files`, `q_page_html` und `q_columns` liefern dieselben Werte wie das auf das aktuelle Schema gebrachte Original. Davon weichen genau diese Stellen ab: `q_links` (leer, Nachtrag 28.12.2026), Inhaltsfelder und Quelltext fremder Hosts (`q_urls`, `q_page_html`, Regel „Fremde Hosts“), `q_robots_files` (nur interne Hosts; `body` bei `custom` `NULL`), `q_response_headers` (nur Namen der Liste und nur interne Hosts), `q_config` (Regel oben), im Manifest `config_sha256` (neu berechnet, passend zur Konfiguration der Kopie), `name`, `project` und `list_source` (`NULL`) sowie `last_writer_version`. Neue Manifest-Schlüssel oder eine Migration sind nicht nötig; der Umfang steht in der Anmeldung (F2).
- **Ältere Crawl-Dateien:** Die Kopie wird auf das aktuelle Schema gebracht (wie OUT-184), das Original bleibt unverändert. `html_stored` und `response_headers_stored` bleiben dabei `NULL` (OUT-276).
- **Reihenfolge des Baus:** (1) konsistenter Schnappschuss, (2) Migration, falls nötig, (3) Bereinigung, (4) **Neuaufbau der Datei**, damit keine gelöschten Inhalte in freien Seiten zurückbleiben (SQLite überschreibt gelöschte Zeilen nicht), (5) Nachweis an der fertigen Datei, (6) Inhaltskennung (CLOUD-014), (7) **Packen** mit zstd (ein abgeschlossener Standard-Frame ohne Wörterbuch), (8) Größe und SHA-256 der gepackten Datei. Die Datei hat keine Begleitdateien und wird danach nicht mehr geändert.
- **Nachweis vor dem Senden:**
  - *Struktur:* Jede Tabelle außerhalb der Positivliste hat 0 Zeilen; `http_headers` enthält nur Antwort-Header der Liste; `PRAGMA freelist_count` ist 0.
  - *Zugangsdaten in Adressen:* Userinfo (`user@` oder `user:pass@`) in `urls`, `links.target_raw`, `canonicals`, `sitemaps`, `sitemap_entries`, der Start-URL oder der Konfiguration → Senden verweigert mit Tabelle und Anzahl. Im Quelltext wird danach nicht gesucht. `links.target_raw` wird auf dem Schnappschuss geprüft, bevor die Tabelle geleert wird (Nachtrag 28.12.2026); die Meldung nennt weiter `links` und die Anzahl. Geprüft werden dieselben Zeilen wie bisher, also Links mit interner Quelle. Nachtrag 23.12.2026: Das gilt auch für eine zweite Adresse mit Zugangsdaten in Pfad oder Abfrage (`?weiter=https://user:pass@…`), erkannt wie bei den Antwort-Headern unten; führt eine Weiterleitung oder ein Link dorthin, nennt die Meldung die Seite, von der sie ausgeht, nie die Zugangsdaten.
  - *Zugangsdaten in Antwort-Headern und robots.txt (Nachtrag 22.12.2026, Entscheidung des Orchestrators, Befund der Abnahme):* Steht in einem übernommenen Antwort-Header (etwa `Location`, `Link`, `Refresh`, `Content-Security-Policy`) oder in `robots_files.body` eine Adresse mit Userinfo (`schema://user@…`, `schema://user:pass@…` oder schemalos `//user:pass@…`, auch prozentkodiert; `:`, `/` und `@` je einzeln im Klartext, einfach oder doppelt kodiert, Klarstellung 23.12.2026), ersetzt die Bereinigung nur diese Angabe durch `<entfernt>` (`https://<entfernt>@host/…`); der Rest bleibt unverändert. Das Senden wird dadurch nicht verweigert, weil die Website diese Angaben selbst ausliefert und der Nutzer sie oft nicht ändern kann. Der Nachweis an der fertigen Datei verweigert, wenn dort noch eine steht. In `urls`, `links`, `canonicals`, `sitemaps`, `sitemap_entries`, Start-URL und Konfiguration gilt weiter die Verweigerung oben. Folgt der Crawl einer solchen `Location`, steht die Adresse auch in `urls`; dann wird das Senden verweigert, und die Meldung nennt die Seite, die dorthin weiterleitet, damit der Nutzer den Fehler an der Website findet.
  - *Bekannte Geheimnisse:* gesucht im Klartext, in Base64 (auch als Basic-Paar `user:pass`) und prozentkodiert, über alle Textspalten und den dekomprimierten Quelltext. Gesucht werden: Kennwörter der Basic-Einträge des Crawls, Werte seiner eigenen Request-Header, Cookie- und Speicherwerte seiner Auth-Profile, das Proxy-Kennwort, die Schlüssel und Tokens der eingerichteten Integrationen und KI-Anbieter, Kennwörter der Mailkonten und der evnxt-Schlüssel. Die Kennungen dafür stellt der Aufrufer zusammen, weil der Schlüsselbund nicht aufzählbar ist. Ist ein Eintrag nicht lesbar, wird nicht gesendet und die Meldung nennt die Integration. Ein Fund verweigert das Senden.
  - *Eigene Request-Header (Nachtrag 22.12.2026, Entscheidung des Orchestrators):* Ein Fund verweigert das Senden, wenn der Header nach seinem Namen Zugangsdaten trägt (`Authorization`, `Proxy-Authorization`, `Cookie` oder ein Name mit `key`, `token`, `secret`, `auth`, `pass`, `session`, `signature`, ohne Rücksicht auf Groß- und Kleinschreibung) oder sein Wert mindestens 16 Zeichen mit Buchstaben und Ziffern hat. Bei anderen eigenen Headern, etwa `X-Env: staging1`, ist ein Fund ein Hinweis mit eigener Bestätigung wie bei Cookies ohne Anmeldung; ohne Bedienung gilt er als Nein. Die Header selbst gehen nie mit.
  - *Eigener `Cookie`-Header (Nachtrag 22.12.2026):* Neben dem ganzen Wert wird jeder einzelne Cookie-Wert gesucht. Ein Einzelwert ab 16 Zeichen mit Buchstaben und Ziffern verweigert das Senden, ein anderer ab 8 Zeichen ist ein Hinweis mit Bestätigung (wie „Eigene Request-Header“).
  - *Mindestlänge:* Werte unter 8 Zeichen werden nicht gesucht, weil sie zufällig vorkommen; sie sind durch die Positivliste aus ihren Fundorten entfernt. Basic-Benutzernamen werden aus demselben Grund nur strukturell entfernt.
  - *Cookies der Website* (Tabelle `cookies` des Originals; sie ist nur gefüllt, wenn der Crawl Cookies speichert, `extraction.cookies`, Standard aus): gesucht werden nur Werte ab 16 Zeichen mit Buchstaben und Ziffern. Lief der Crawl mit Anmeldung, verweigert ein Fund das Senden; ohne Anmeldung ist es ein Hinweis mit eigener Bestätigung, weil Websites anonyme Kennungen oft selbst in den Quelltext schreiben (Nutzerentscheidung 22.12.2026).
  - Jede Meldung nennt Tabelle, Spalte und Anzahl, nie den Wert.
- **Was der Nachweis nicht leistet:** Unbekannte Tokens und personenbezogene Daten im Quelltext erkennt er nicht. Das sagt die Datenflussübersicht (CLOUD-017).
- **Akzeptanzkriterien:**
  - [ ] Ein Test zählt alle Tabellen des aktuellen Schemas auf: Jede steht auf der Positivliste oder ist in der Kopie leer. Eine Testmigration mit einer neuen, gefüllten Tabelle → in der Kopie leer.
  - [ ] Ein Crawl, in dem jede Tabelle und jedes Konfigurationsfeld mit Text eine eigene Markierung trägt → in der empfangenen Datei stehen nur Markierungen der Positivliste. Geprüft über alle Spalten und als Bytesuche über die rohe Datei (nichts in freien Seiten).
  - [ ] Suche nach jedem Testgeheimnis im Klartext, Base64 und prozentkodiert über alle Textspalten und den dekomprimierten Quelltext der empfangenen Datei → 0 Treffer.
  - [ ] `q_sitemap_urls` und `q_columns` sind zeilenweise gleich mit dem Original, ebenso `q_urls` und `q_page_html` für interne Hosts; `q_links` hat 0 Zeilen, die Linkzähler in `q_urls` stimmen trotzdem mit dem Original überein; `q_response_headers` und das Manifest weichen genau an den genannten Stellen ab; `config_sha256` ist die SHA-256 von `q_config.osconfig` der Kopie.
  - [ ] Crawl, dessen Linktabelle den größten Teil der Datei ausmacht → Kopie ohne Zeilen in `links`, auch als Bytesuche nach einem Ankertext, der nur in `links` steht, 0 Treffer; die Kopie ist um mindestens die Größe der Tabelle kleiner. Linkziel mit `https://nutzer:kennwort@…`, das nur in `links` steht → Senden verweigert, Meldung nennt `links`, nicht den Wert.
  - [ ] Antwort mit `Set-Cookie`, `X-Internal-Token: <Testwert>` und `Content-Security-Policy` → nur die letzte Zeile ist in der Kopie; kein Anfrage-Header ist enthalten.
  - [ ] Seite verlinkt auf einen zweiten Testserver (fremder Host, `localhost` mit anderem Port), dessen robots.txt, Antwort-Header, Titel, Überschriften und Seitentext Markierungen tragen, dazu ein Bild mit `Content-Length` und eine Antwort mit `Content-Length: <Markierung>` → im Original vorhanden, in der Kopie 0 Zeilen und 0 Treffer der Markierungen über alle Spalten und als Bytesuche; URL, Status, Inhaltstyp und `size_bytes` stehen weiter darin. Interne Subdomain → ihre robots.txt und Header sind enthalten.
  - [ ] Testkennwort im Quelltext → Senden verweigert, Meldung nennt `page_html`, nicht den Wert, 0 Bytes übertragen. Ein sechsstelliges Kennwort, das zufällig als Zahl im Quelltext steht → Senden möglich.
  - [ ] `Location`, `Link`, `Refresh` und `Content-Security-Policy` mit `https://nutzer:kennwort@host/…` sowie `Sitemap: https://nutzer:kennwort@host/…` in der robots.txt → Senden möglich; in der empfangenen Datei steht `<entfernt>@host`, Benutzername und Kennwort kommen als Bytesuche 0-mal vor, der übrige Text ist unverändert. Eine E-Mail-Adresse in der robots.txt (`# kontakt@example.org`) bleibt stehen.
  - [ ] Eigener Header `Cookie: lang=de; sid=<20 Zeichen>`, nur der `sid`-Wert steht im Quelltext → verweigert; `Cookie: consent=accepted`, `accepted` steht im Quelltext → Bestätigung.
  - [ ] Eigener Header `X-Env: staging1`, Wert steht im Quelltext → Bestätigung nötig, danach Senden möglich; `X-Api-Key: staging1` → verweigert; `X-Env: ` mit 20 Zeichen aus Buchstaben und Ziffern → verweigert.
  - [ ] Cookie `lang=de` → keine Meldung. Cookie mit 32 Zeichen aus Buchstaben und Ziffern, das im Quelltext vorkommt: mit Anmeldung verweigert, ohne Anmeldung Bestätigung nötig.
  - [ ] Adresse mit `user:pass@host` in jeder der genannten Tabellen (je ein Fall) → Senden verweigert mit Tabelle und Anzahl, 0 Bytes übertragen.
  - [ ] Gesperrter Schlüsselbund → nicht gesendet, verständliche Meldung.
  - [ ] Datei mit Schema 6 und gespeichertem Quelltext → Kopie im aktuellen Schema wird gesendet, das Original ist byte-gleich.
  - [ ] Die empfangene Datei besteht `PRAGMA integrity_check`, hat ein vollständiges Manifest (OUT-233) und ist mit dem Beispielleser `scripts/ci/read_api_smoke.py` lesbar.
- **Testfixture:** Crawl-Fixture mit Testzugangsdaten wie in TEAM-003; Crawl mit Quelltext, gerendertem DOM, Screenshots, KI-Eingaben und -Antworten (`ai-mock`) und API-Daten; Crawl-Dateien älterer Schemata aus `tests/fixtures/crawl-files`.

### CLOUD-012 Übertragung: Fortschritt, Abbruch, Fortsetzen
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Das Senden läuft im Hintergrund und blockiert die Bedienung nicht. Ablauf:
  1. **Vorprüfung:** Konto (F1), Rechte, Kontingent, freier Speicherplatz.
  2. **Kopie** bauen, bereinigen und nachweisen (CLOUD-011), im Temp-Bereich des Datenverzeichnisses, nie in einem synchronisierten Ordner.
  3. **Prüfsumme:** Größe, SHA-256 und Inhaltskennung bilden.
  4. **Anmelden** (F2). Erst die Antwort entscheidet, ob Daten fließen.
  5. **Übertragen** in Teilen der Größe, die der Dienst nennt (F3).
  6. **Abschluss** (F5): evnxt bestätigt Größe und SHA-256. Erst dann gilt der Upload als übertragen.
  7. Lokale Kopie und Zwischendateien löschen.
- **Anzeige:** Dialog bzw. Statusleiste zeigen die Phase (Prüfen, Kopieren, Prüfsumme, Anmelden, Übertragen, Abschließen; Wortlaut berichtigt am 23.12.2026) und den Fortschritt der Übertragung in Bytes.
- **Journal:** Vor der Anmeldung schreibt die App dauerhaft auf: Crawl-ID, Konto-ID, Website, Wiederholungsschlüssel, Größe, SHA-256 und Inhaltskennung, danach `upload_id`, `expires_at` und bestätigte Teile. Der evnxt-Schlüssel steht nicht darin. Es ist Grundlage für jedes Fortsetzen.
- **Zeitlimits:** Die 30 s aus INTEG-001 gelten für Anfragen ohne Crawl-Daten. Für einen Teil gilt keine Gesamtdauer; abgebrochen wird er, wenn 60 s lang kein Byte fließt. **Bekannte Grenze (Entscheidung des Nutzers vom 25.12.2026, gilt für die Beta):** Gemessen wird, wann die Verbindung Daten von der App annimmt, nicht wann sie beim Dienst ankommen. Auf einer sehr langsamen Leitung kann der Sendepuffer länger als 60 s zum Leeren brauchen; der Teil gilt dann als stehend, obwohl noch Daten fließen, und wird wie ein Verbindungsfehler wiederholt. Bleibt beim Abschluss die Antwort aus, fragt die App den Zustand ab (F4), statt neu zu beginnen.
- **Fehlerfälle:**

  | Fall | Verhalten |
  |---|---|
  | Speicherplatz reicht nicht | Vorprüfung verlangt freien Platz von mindestens dem Doppelten der Originalgröße plus der Startwarngrenze aus CRAWL-124 (Schnappschuss und Neuaufbau liegen kurz nebeneinander) → Meldung mit benötigtem und freiem Platz, nichts gebaut. Schreibfehler trotz Prüfung → Meldung, Zwischendateien entfernt. |
  | Crawl-Datei wird gerade geschrieben (z. B. Re-Analyse) | Warten mit Abbruchmöglichkeit oder „Crawl-Datei ist belegt“ (TEAM-002). |
  | Original wird nach dem Schnappschuss geändert oder gelöscht | Ohne Einfluss; gesendet wird der Schnappschuss. |
  | Verbindung weg, 429 (Drosselung), 5xx | Wiederholung nach INTEG-005 (`Retry-After` hat Vorrang), für Verbindungsfehler ebenso. Danach nicht „fehlgeschlagen“, sondern **`angehalten`**: Die App versucht es alle 60 s erneut, solange sie läuft; „Jetzt fortsetzen“ und „Verwerfen“ sind möglich. |
  | Prüfsumme eines Teils falsch | Teil wird erneut gesendet, höchstens fünfmal, dann fehlgeschlagen. |
  | Schlüssel ungültig oder widerrufen (401), Recht entzogen (403) | `angehalten` mit Grund, keine weiteren Versuche; nach neuem Verbinden **mit demselben Konto** fortsetzbar. |
  | Anderes Konto verbunden | Nicht fortsetzbar, nur „Verwerfen“; 0 Anfragen zu diesem Upload an das neue Konto. Wechselt das Konto während des Sendens, bricht die App den Upload ab und entfernt die Kopie; zu verwerfen ist dann nichts mehr (Klarstellung 23.12.2026). |
  | Antwort auf Anmeldung verloren | Anmeldung mit demselben Wiederholungsschlüssel wiederholen → derselbe Upload. |
  | Upload beim Dienst verfallen (`expired`) oder unbekannt (404) | Lokale Kopie noch vorhanden → neu anmelden mit neuem Wiederholungsschlüssel und von vorn übertragen; sonst neu bauen. Zählt nicht doppelt. |
  | SHA-256 beim Abschluss falsch | Fehlgeschlagen mit verständlicher Meldung, erneutes Senden möglich. |
  | Abbruch durch den Nutzer | In jeder Phase bis zum Abschluss möglich; entfernt alle Zwischendateien und meldet den Abbruch (F6). Ohne Netz wird die Meldung beim nächsten Kontakt nachgeholt, spätestens verfällt der Upload beim Dienst. Hat der Dienst den Abschluss schon bestätigt, ist der Upload übertragen; die App zeigt das statt „abgebrochen“. |

- **Fortsetzen nach Neustart:** Wird die App während der Übertragung beendet, bietet die Crawl-Verwaltung danach „Senden fortsetzen“ und „Verwerfen“ an. Vor dem Fortsetzen fragt die App F4 und prüft die SHA-256 der lokalen Kopie. Nicht fortgesetzte Zwischendateien werden 24 Stunden nach dem Beginn entfernt, passend zum Verfall beim Dienst.
- **Eine Übertragung je Crawl**, auch über Prozesse hinweg (App, CLI, geplanter Lauf): Eine Sperre im Datenverzeichnis hält sie fest; die Sperre eines beendeten Prozesses gilt nicht mehr. Je Konto läuft gleichzeitig nur eine Übertragung, weitere warten.
- **Akzeptanzkriterien:**
  - [ ] Verbindungsabbruch nach der Hälfte der Teile → `angehalten`, nach Wiederkehr wird fortgesetzt; laut Mock-Log wurde kein bestätigter Teil ein zweites Mal gesendet; die empfangene Datei hat die angemeldete SHA-256. Ausfall von 30 min (simulierte Zeit) → ebenso.
  - [ ] Abbruch durch den Nutzer in jeder der sechs Phasen → im Temp-Bereich liegt danach keine Datei dieses Uploads, der Mock führt keinen abgeschlossenen Upload. Abbruch nach bestätigtem Abschluss → Anzeige „übertragen“.
  - [ ] Beenden der App während der Übertragung → nach dem Neustart „Senden fortsetzen“; Fortsetzen überträgt nur die fehlenden Teile. Veränderte lokale Kopie → kein Fortsetzen, neuer Bau.
  - [ ] Antwort auf die Anmeldung geht verloren → am Ende genau ein Upload im Mock, einmal gezählt. Antwort auf den Abschluss geht verloren → Zustand wird abgefragt, kein zweiter Upload.
  - [ ] Schlüssel wird während der Übertragung widerrufen → `angehalten` mit Grund; neuer Schlüssel desselben Kontos setzt fort; Schlüssel eines anderen Kontos → 0 Anfragen zu diesem Upload.
  - [ ] Freier Platz unter der Mindestmenge (simuliert) → Meldung, keine Datei angelegt; Schreibfehler während des Baus → Zwischendateien entfernt, Original unverändert.
  - [ ] Verfallener Upload → neue Anmeldung, Upload gelingt, einmal gezählt.
  - [ ] Abweichende SHA-256 beim Abschluss → fehlgeschlagen, verständliche Meldung, erneutes Senden möglich.
  - [ ] Drosselung mit `Retry-After: 2` → die nächste Anfrage folgt frühestens nach 2 s (simulierte Zeit). `quota_exhausted` (402) → keine Wiederholung.
  - [ ] Zweites Senden desselben Crawls aus App und CLI gleichzeitig → genau eine Übertragung; die andere meldet „wird bereits gesendet“. Nach hartem Beenden des ersten Prozesses blockiert seine Sperre nicht.
  - [ ] Ein Teil, der langsam, aber stetig fließt und länger als 30 s dauert, gelingt; 60 s ohne ein Byte → Wiederholung (simulierte Zeit).
  - [ ] Während Bau und Übertragung bleiben Tabellen, Filter und ein laufender Crawl bedienbar (Reaktionszeiten nach UI-143).
  - [ ] Benchmark (kein Hauptlauf): Datei von mindestens 2 GB → Bau, Nachweis und Übertragung laufen, ohne die Datei in den Arbeitsspeicher zu laden; Dauer, Speicherspitze und Größe je 1 000 Seiten stehen im Bericht. Grundlage für `max_bytes`.
- **Testfixture:** evnxt-Mock mit den Szenarien `drop-after-half`, `lost-create-response`, `lost-complete-response`, `hash-mismatch`, `throttle`, `slow-part`, `stalled-part`, `revoked-midway`, `expired`; synthetische Crawl-Datei von 50 MB, für den Benchmark 2 GB zur Laufzeit erzeugt.
- **Nachtrag 22.12.2026 (Klarstellung des Orchestrators, Abnahme EV-02) – verlorene Antwort auf den Abschluss:** Bleibt die Antwort auf F5 aus, fragt die App den Zustand ab (F4). Liegt die letzte Abfrage desselben Uploads keine 30 s zurück, wiederholt sie stattdessen F5; das ist erlaubt, weil F5 wiederholbar ist und nie doppelt zählt. Sie überträgt in keinem der beiden Fälle einen Teil erneut.

### CLOUD-013 Stand eines Uploads
- **Priorität:** P1
- **Beschreibung:** Die Crawl-Verwaltung zeigt je Crawl, ob und wann er gesendet wurde: Konto, Website, Zeitpunkt und Zustand. Bei `ready` öffnet „In evnxt öffnen“ die Auswertung im Browser.

  | Zustand (F4) | Anzeige |
  |---|---|
  | `announced` | „wird übertragen“ bzw. „angehalten“ |
  | `received` | „übertragen“ |
  | `processing` | „wird verarbeitet“ |
  | `ready` | „bereit“ |
  | `failed` | „fehlgeschlagen“ mit Grund |
  | `aborted`, `expired` | „abgebrochen“, „verfallen“ |
  | unbekannter Upload (404) | „nicht mehr in evnxt“ |

  Ein unbekannter Zustand wird als „wird verarbeitet“ gezeigt und weiter abgefragt. Solange kein Endzustand erreicht ist, fragt die App höchstens alle 30 s und nur, während sie geöffnet ist. Bei 401/403 endet die Abfrage bis zum nächsten Verbinden; Uploads eines anderen Kontos fragt sie nicht ab.
- **Ablage:** Der Verlauf liegt in den dauerhaften Verwaltungsdaten der Crawl-Verwaltung, nicht im verwerfbaren Metadaten-Index und nicht in der Crawl-Datei. Wird der Crawl gelöscht, verschwindet auch sein Verlauf; der Löschdialog sagt, dass der Upload in evnxt bestehen bleibt.
- **Adressen:** Geöffnet wird nur eine `https`-Adresse, deren Host der Diensthost oder eine Subdomain davon ist, ohne Userinfo.
- **Aufbewahrung:** evnxt behält die letzten zwei Dateien je Website (Nutzerentscheidung 22.12.2026). Der Sendedialog sagt das; die App löscht nichts in evnxt.
- **Akzeptanzkriterien:**
  - [ ] Zustandswechsel im Mock (`processing` → `ready`) erscheint ohne Neustart; zwischen zwei Abfragen desselben Uploads liegen mindestens 30 s (simulierte Zeit).
  - [ ] Bei geschlossener App und nach Erreichen eines Endzustands gehen 0 Abfragen an den Mock; ebenso nach 401 bis zum nächsten Verbinden.
  - [ ] Adresse mit fremdem Host, mit `http`, mit Userinfo oder mit dem Diensthost nur als Namensanfang (`evnxt.example.test`) → nicht geöffnet, Meldung.
  - [ ] Das Senden ändert die Crawl-Datei nicht (Prüfsumme); der Verlauf übersteht einen Neustart und das Löschen des Metadaten-Index.
  - [ ] Vom Dienst entfernter Upload → „nicht mehr in evnxt“, keine Fehlermeldung.
- **Testfixture:** evnxt-Mock mit steuerbarem Verarbeitungszustand und präparierten fremden Adressen.
- **Nachtrag 22.12.2026 (Entscheidung des Orchestrators, Befunde aus EV-03):** `received` zeigt die App als „Übertragen, wartet auf Auswertung“ (en „Uploaded, waiting for processing“); „übertragen“ und „Wartet auf Auswertung“ sind derselbe Zustand.
- **Nachtrag 22.12.2026 (Entscheidung des Orchestrators, Lücke aus der Abnahme von EV-02):** Verlauf und Journal führen einen Eintrag je Crawl **und Website**. Derselbe Crawl an zwei Websites steht zweimal im Verlauf, mit eigenem Stand, eigenem Verweis und eigener Zählung; ein Upload verdeckt den der anderen Website nicht. Scheitern alle Fassungen, gilt der Crawl für diese Website nicht mehr als gezählt.
  - [ ] Crawl an Website A und B gesendet → zwei Einträge, beide Auswertungen erreichbar. Neue Fassung an A → nur der Eintrag von A ändert sich. Fassung an A scheitert als einzige → A ungezählt, B unverändert.
- **Nachtrag 22.12.2026 (Messung von evnxt) – lange Auswertungen:** Bei 10.000 Seiten wurden 22 Minuten Rechenzeit gemessen; große Crawls stehen Stunden in `processing`, und in `received`, solange beim Dienst ein anderer Auftrag läuft. Die App kennt dafür keine Frist: Kein Zustand wird allein wegen seiner Dauer zum Fehler, und die Abfrage endet nur wie oben beschrieben. In den Einzelheiten steht ab dem ersten Warten der Satz „Die Auswertung läuft bei evnxt. Bei großen Crawls kann sie mehrere Stunden dauern; du kannst OpenSpider in der Zwischenzeit schließen.“ (en „evnxt is processing the crawl. Large crawls can take several hours; you can close OpenSpider in the meantime.“).
  - [ ] Upload 24 Stunden in `processing` (simulierte Zeit) → Zustand bleibt „wird verarbeitet“, keine Fehlermeldung, weiter höchstens eine Abfrage je 30 s.

### CLOUD-014 Erneut senden
- **Priorität:** P1
- **Beschreibung:** Derselbe Crawl lässt sich erneut senden, etwa nach einer Änderung. Ob sich der Inhalt geändert hat, entscheidet die **Inhaltskennung** `content_sha256`, nicht die SHA-256 der Datei: Zwei Kopien desselben Crawls können sich in Bytes unterscheiden, ohne dass sich der Inhalt ändert (andere App-Version, Ansichts-Caches). In die Kennung fließen auch `q_robots_files`, `q_sitemaps` und `q_trap_evidence` ein; eine Sicht ohne Zeilen zählt wie eine fehlende, ein Manifest-Schlüssel ohne Wert wie ein fehlender Schlüssel (Klarstellung 23.12.2026).
- **Inhaltskennung:** SHA-256 über Umfang, Version der Bereinigungsregeln und die Zeilen von `q_urls`, `q_links`, `q_sitemap_urls`, `q_page_html`, `q_response_headers`, `q_config` und `q_manifest` der Kopie in fester Reihenfolge und eindeutiger Kodierung; ausgenommen sind die Manifest-Schlüssel `schema_version` und `last_writer_version` sowie `q_config.updated_at`. Der Quelltext geht dekomprimiert ein.
- **Ablauf:** Liegt für Konto und Website laut Verlauf schon ein Upload mit dieser Kennung vor, verweist die App darauf; verbindlich entscheidet der Dienst bei der Anmeldung (`already_exists`). In beiden Fällen fließen keine Crawl-Daten, und es wird nichts gezählt (Nutzerentscheidung 22.12.2026). **Derselbe Crawl zählt nie doppelt:** Hat sich sein Inhalt geändert (gleiche `crawl_id`, andere Kennung, z. B. nach einer neuen Analyse oder nach dem Fortsetzen), wird die neue Fassung übertragen, ersetzt in evnxt die vorige und zählt nicht erneut. Die `crawl_id` entsteht beim Anlegen des Crawls und ändert sich danach nicht. Der Dienst prüft zusätzlich Start-URL und Startzeitpunkt; passen sie nicht zum vorhandenen Crawl, behandelt er die Datei als neuen Upload. Ein neuer Crawl derselben Website ist immer ein neuer Upload und zählt.
- **Akzeptanzkriterien:**
  - [ ] Unveränderter Crawl → 0 Bytes Crawl-Daten übertragen, Verweis auf den vorhandenen Upload, Kontingent unverändert.
  - [ ] Zweimal gebaute Kopie, dazwischen der Crawl geöffnet, sortiert und gefiltert → gleiche Inhaltskennung; ebenso bei anders gesetzter Programmversion.
  - [ ] Eine geänderte Zeile in `q_urls`, ein geändertes Byte im Quelltext, ein geänderter Header-Wert → je eine andere Kennung.
  - [ ] Derselbe Crawl nach einer Änderung → neue Fassung wird übertragen, Kontingent unverändert, im Verlauf steht ein Eintrag je Crawl mit dem neuen Stand. Ein zweiter Crawl derselben Website → zählt.
  - [ ] Neue Fassung eines gezählten Crawls bei verbrauchtem Kontingent → wird angenommen. Scheitert ihre Verarbeitung → die vorige Auswertung bleibt im Verlauf erreichbar; wird sie `ready` → der alte Upload steht als „nicht mehr in evnxt“ da.
  - [ ] Verweis des Dienstes auf einen Upload, den der lokale Verlauf nicht kennt (anderer Rechner) → wird übernommen und angezeigt.
- **Testfixture:** `out-basic-site`, zweimal gesendet; evnxt-Mock mit vorhandenem Upload.

### CLOUD-015 CLI und geplante Crawls
- **Priorität:** P1
- **Beschreibung:** `--send-evnxt <website>` sendet nach einem Crawl oder, zusammen mit `--load-crawl` und ohne neuen Crawl, einen gespeicherten Crawl. `<website>` ist die ID der Website oder ihre Domain; passt eine Domain auf keine oder mehrere Websites, endet der Aufruf mit einer Meldung, die die Kandidaten nennt. Den Schlüssel nimmt die CLI aus `OPENSPIDER_EVNXT_KEY` oder dem Schlüsselbund. Geplante Crawls können nach Abschluss automatisch senden (Reiter „Exporte“ › „Lokale Dateien“ der Aufgabe, Abschnitt G).
- **Speichern von Quelltext und Headern:** Bei einem neuen Crawl schaltet `--send-evnxt` beides für diesen Crawl ein und meldet es auf stderr. Schaltet derselbe Aufruf eines davon ausdrücklich aus (`--set`), ist das ein Aufruffehler.
- **Bestätigungen:** Die Einwilligung (CLOUD-017) kommt aus der App oder, für Rechner ohne App, aus dem Schalter `--evnxt-consent` **[Empfehlung, Entscheidung offen]**. Hinweise, die in der App eine eigene Bestätigung verlangen (Crawl mit Anmeldung, private Adresse, Cookie-Fund ohne Anmeldung), verlangen `--accept-publish-warning`. Eine geplante Aufgabe speichert beide Angaben sichtbar in der Aufgabe.
- **Fehler und Exit-Codes (OUT-204):**

  | Fall | Exit-Code |
  |---|---|
  | kein Schlüssel, ungültiger Schlüssel, Recht fehlt, Website unbekannt oder passt nicht, Einwilligung fehlt; geprüft in `validate`, vor dem Crawl | `2` |
  | Dienst beim Prüfen nicht erreichbar, neuer Crawl | Crawl läuft; das Senden wird danach versucht |
  | Senden nach einem neuen Crawl gescheitert | wie ohne Senden (mit `--strict`: `4`) |
  | Senden eines gespeicherten Crawls gescheitert (kein neuer Crawl) | `4` |

  Ein gescheiterter Upload ist ein **eigener Fehler**: Aufgabenprotokoll, JSON-Feld `evnxt.error` mit Fehlercode aus F7, Hinweis „Senden ausstehend“ in der Crawl-Verwaltung mit „Erneut senden“. Bleibt die Verbindung weg, wartet die CLI nach den Wiederholungen höchstens 10 min und endet dann so.
- **Fortschritt:** OUT-205 bekommt zwischen `export` und `notify` die Phase `send`, nur wenn gesendet wird. Die CLI wartet auf den bestätigten Abschluss, nicht auf die Verarbeitung in evnxt.
- **Akzeptanzkriterien:**
  - [ ] Geplanter Crawl mit „An die Cloud senden“ → nach Abschluss liegt der Upload im Mock, auch ohne geöffnete App; Quelltext und Antwort-Header sind enthalten, obwohl das Profil beide Schalter aus hat.
  - [ ] Dienst nach dem Crawl nicht erreichbar oder Kontingent verbraucht → Crawl lokal vollständig, Exit-Code wie ohne Senden, `evnxt.error` gesetzt, „Senden ausstehend“ sichtbar; „Erneut senden“ gelingt nach Wiederkehr.
  - [ ] Je ein Test für jede Zeile der Tabelle; die Fälle mit `2` erzeugen 0 Anfragen an die gecrawlte Website.
  - [ ] `--send-evnxt` mit `--set extraction.store_html=false` → Exit-Code 2 mit Hinweis.
  - [ ] Frisches Datenverzeichnis ohne App: mit `OPENSPIDER_EVNXT_KEY` und `--evnxt-consent` gelingt das Senden; ohne den Schalter Exit-Code 2. Der Schlüssel erscheint in keiner Ausgabe.
  - [ ] Crawl mit Basic-Anmeldung ohne `--accept-publish-warning` → nichts gesendet, Meldung mit Hinweis.
- **Testfixture:** geplanter Fixture-Crawl gegen den evnxt-Mock (erreichbar, nicht erreichbar, `quota-exhausted`).
- **Nachtrag 22.12.2026 (Entscheidung des Orchestrators, Befund aus EV-03):** „Senden ausstehend“ gilt auch, wenn schon die Vorprüfung scheiterte und deshalb noch keine Kopie und kein Journaleintrag entstand. Der Wunsch zu senden wird dafür je Crawl in den Verwaltungsdaten vermerkt (Crawl-ID, Website, Zeitpunkt, letzter Fehlercode, kein Schlüssel) und entfällt, sobald gesendet, verworfen oder der Crawl gelöscht wurde.
- **Nachtrag 22.12.2026 (Lücken aus dem Bau von EV-05, vom Orchestrator entschieden):**
  1. Vor einem neuen Crawl zählt nur der Host der Start-URL. Passt er nicht zur Website, endet der Aufruf mit 2, auch wenn die Start-URL dorthin weiterleiten würde.
  2. Fehlt eine nötige Bestätigung (`--accept-publish-warning`): Ein neuer Crawl läuft durch und wird nicht gesendet, mit Hinweis; beim Senden eines gespeicherten Crawls ist der Exit-Code 4.
  3. `--no-store` und Vergleiche zusammen mit `--send-evnxt` sind ein Aufruffehler (2).
  4. Crawls, die nie sendbar werden (etwa ohne Quelltext), bekommen kein „Senden ausstehend“.
  5. Strg+C beim Senden verwirft den Upload (130); die Höchstlaufzeit einer Aufgabe lässt ihn ausstehend.
  6. **Belegtes Konto:** Sendet die App oder ein anderer Aufruf gerade für dasselbe Konto, wartet die Kommandozeile höchstens 10 Minuten und nennt den Grund einmal auf stderr. Danach endet sie wie bei einem nicht erreichbaren Dienst: „Senden ausstehend“, `evnxt.error` = `account_busy`.
  7. Die Einwilligung in einer Aufgabe ist für Rechner ohne App gedacht; das Zurücknehmen in der App wirkt nicht darauf. Die App sagt das beim Zurücknehmen, wenn es solche Aufgaben gibt.

### CLOUD-016 MCP (nicht im ersten Schnitt)
- **Priorität:** P2
- **Beschreibung:** Der Stand der Uploads ist lesend abfragbar (Klasse `read`). Senden braucht die Klasse `write` und verbraucht Kontingent; das Werkzeug meldet deshalb zuerst Website, Größe, Kontingent und Hinweise zurück und sendet erst mit `confirm: true` (wie die Klasse `cost` in AGENT-003). Die Einwilligung (CLOUD-017) lässt sich über MCP nicht erteilen. Crawls, die eine eigene Bestätigung verlangen (CLOUD-010, CLOUD-011), lassen sich über MCP nicht senden.
- **Akzeptanzkriterien:**
  - [ ] Ohne `write` ist das Sende-Werkzeug nicht gelistet; erster Aufruf ohne `confirm` → 0 Anfragen mit Crawl-Daten an den Mock.
  - [ ] Ohne Einwilligung oder bei einem Crawl mit Anmeldung → MCP-Fehler mit Hinweis auf die App, 0 Anfragen mit Crawl-Daten.
- **Testfixture:** MCP-Client-Test gegen den evnxt-Mock.

### CLOUD-017 Datenfluss und Einwilligung
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Vor dem ersten Upload zeigt die App eine Datenflussübersicht. Sie nennt den Empfänger evnxt ausdrücklich, auch wenn die Aktion „An die Cloud senden…“ heißt. Inhalt: was gesendet wird (Seitendaten, **Quelltext der Seiten samt der Links darin**, ausgewählte Antwort-Header, Teile der Konfiguration), was nicht (CLOUD-011), an wen (evnxt, Betreiber und Verarbeitungsort laut dessen Angaben, **einschließlich der KI-Anbieter, an die evnxt Teile weitergibt**), dass der Quelltext personenbezogene oder urheberrechtlich geschützte Inhalte enthalten kann, dass der Upload aufs Kontingent zählt, wie lange evnxt Dateien behält und dass sich ein Upload in evnxt löschen lässt.
- **Geltung:** Die Einwilligung gilt je Installation, **Konto** und **Version der Inhaltsliste**. Ein anderes Konto oder eine Erweiterung der Positivliste (CLOUD-011) fragt erneut. Klarstellung 28.12.2026: Die Version der Inhaltsliste ist die Version der Bereinigungsregeln (CLOUD-011); auch eine Kürzung fragt deshalb einmal erneut. Sie lässt sich in den Einstellungen zurücknehmen; eine laufende Übertragung wird dann abgebrochen. CLI und geplante Läufe lesen dieselbe Einwilligung oder verlangen `--evnxt-consent` (CLOUD-015), das nur für den einen Aufruf gilt.
- **Akzeptanzkriterien:**
  - [ ] Erster Upload ohne Einwilligung → Übersicht erscheint; ohne Zustimmung 0 Anfragen mit Crawl-Daten und keine Anmeldung.
  - [ ] Zurückgenommene Einwilligung → nächster Upload fragt erneut; geplanter Lauf ohne Einwilligung meldet „Einwilligung fehlt“ (CLOUD-015).
  - [ ] Wechsel des Kontos bzw. erhöhte Version der Inhaltsliste (Test) → Übersicht erscheint erneut.
  - [ ] Die Übersicht nennt jede Datenart der Positivliste (Test vergleicht Anzeige und Liste).
- **Testfixture:** frisches App-Verzeichnis; evnxt-Mock mit Anfragezähler.

### CLOUD-018 Cloud-Crawl starten (erster Schnitt: auf diesem Rechner)
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Quelltext und Antwort-Header stehen nur in der Crawl-Datei, wenn „HTML speichern“ (CRAWL-063) und „HTTP-Header“ (CRAWL-062) **vor** dem Crawl an waren; beide sind standardmäßig aus und lassen sich nicht nachholen. Der einfache Weg, einen Crawl gleich passend zu starten, heißt in der Oberfläche **„Cloud-Crawl“**, nicht „evnxt“ (Nutzerentscheidung 22.12.2026).
- **Schreibweise (Nutzer, 22.12.2026):** Der Name in der App ist **„Cloud Crawl“**, ohne Bindestrich, in beiden Sprachen und in allen Beschriftungen („Als Cloud Crawl neu starten…“). Wo dieses Kapitel „Cloud-Crawl“ schreibt, ist derselbe Begriff gemeint.
- **Ein Begriff, zwei Orte (Festlegung des Orchestrators, 22.12.2026):** „Cloud-Crawl“ ist der eine Begriff für den Nutzer. Im ersten Schnitt läuft er auf dem eigenen Rechner, speichert Quelltext und Antwort-Header und wird nach dem Ende auf Wunsch gesendet. Mit Abschnitt D kommt die Wahl des Orts hinzu: „Auf diesem Rechner“ oder „In der Cloud“ (CLOUD-052).
- **Start:** Bei verbundenem Konto bietet der Start eines Crawls im Spider-Modus die Auswahl „Cloud-Crawl“ (Standard: aus). Dann steht im Startdialog der Satz „Der Crawl läuft auf diesem Rechner; er muss bis zum Ende eingeschaltet bleiben.“ und die Folge „Die Crawl-Datei wird größer“. Eine Ortswahl erscheint erst mit Abschnitt D, auch nicht als deaktivierte Option.
- **Weitere Einstellungen (Festlegung des Orchestrators, 22.12.2026, nach dem Vergleichslauf der Cloud-Seite):** Damit das Audit vollständig ist, setzt „Cloud-Crawl“ zusätzlich `sitemaps.crawl_linked` und `sitemaps.auto_discover_robots` auf an, `robots.show_blocked_internal` auf an, `advanced.always_follow_redirects` auf an und `http.retries_5xx` auf mindestens `2`. Der Startdialog nennt jede Einstellung, die dadurch von der gewählten Konfiguration abweicht. `robots.mode` wird **nicht** geändert; steht es nicht auf „Respektieren“, sagt der Dialog, dass Befunde zu robots.txt im Audit fehlen können. Diese Einstellungen sind keine Voraussetzung für das Senden.
- **Wirkung:** „Cloud-Crawl“ ändert die genannten Einstellungen **nur für diesen Crawl**. Die gespeicherte Konfiguration (Profil, Standardprofil) ändert sich nicht; die in der Crawl-Datei eingebettete Konfiguration zeigt die tatsächlich wirksamen Werte. Es gibt kein eigenes Feld in der Konfiguration.
- **Nach dem Ende:** Ist der Crawl abgeschlossen, bietet die App „An die Cloud senden…“ an. Sie sendet nie von selbst; automatisches Senden gibt es nur für ausdrücklich so eingerichtete Aufgaben und CLI-Aufrufe (CLOUD-015).
- **Vor dem Senden erkennen:** Das gilt für jeden Crawl, gleich wie er gestartet wurde. Maßgeblich sind die gespeicherten Daten, nicht nur der Schalter, weil die Manifest-Schlüssel in migrierten Dateien `NULL` sind:

  | Quelltext | Antwort-Header | Ergebnis |
  |---|---|---|
  | mindestens eine Zeile in `q_page_html` | mindestens eine Zeile in `q_response_headers` | sendbar |
  | mindestens eine Zeile | keine | nicht sendbar: Ein `noindex` im Header bliebe unbemerkt, und die Seite stünde im Audit als indexierbar |
  | keine | beliebig | nicht sendbar |

- **Meldung bei „nicht sendbar“:** Fehlen nur die Antwort-Header, nennt die Meldung sie statt des Quelltexts. Sonst: „Dieser Crawl enthält keinen Quelltext der Seiten. Für die Auswertung in der Cloud wird er gebraucht und lässt sich nur beim Crawlen speichern.“ War `html_stored = 1`, aber es gibt keine Zeile, heißt es stattdessen, dass der Crawl keine HTML-Seite gefunden hat. Dazu die Schaltfläche **„Als Cloud-Crawl neu starten…“**: Sie öffnet den Startdialog mit Start-URL und Konfiguration des alten Crawls und gewähltem „Cloud-Crawl“; gestartet wird erst auf Klick. Der alte Crawl bleibt unverändert.
- **Texte (de/en):**

  | Stelle | Deutsch | Englisch |
  |---|---|---|
  | Auswahl beim Start | Cloud-Crawl | Cloud crawl |
  | Satz im Startdialog | Der Crawl läuft auf diesem Rechner; er muss bis zum Ende eingeschaltet bleiben. | The crawl runs on this computer; keep it switched on until the crawl is finished. |
  | Folge im Startdialog | Die Crawl-Datei wird größer. | The crawl file will be larger. |
  | Aktion | An die Cloud senden… | Send to the cloud… |
  | Empfänger im Sendedialog | Empfänger: evnxt, Konto <Kontoname> | Recipient: evnxt, account <account name> |
  | Neustart | Als Cloud-Crawl neu starten… | Restart as cloud crawl… |
  | Ort (erst mit Abschnitt D) | Auf diesem Rechner / In der Cloud | On this computer / In the cloud |

- **Akzeptanzkriterien:**
  - [ ] Je ein Crawl für jede Zeile der Erkennungstabelle, dazu eine migrierte Datei (Schema 6) mit und ohne Quelltext → erwartetes Ergebnis; ohne Quelltext wird keine Kopie gebaut und keine Anmeldung gesendet.
  - [ ] „Cloud-Crawl“ gewählt → `html_stored = 1` und `response_headers_stored = 1` in der Crawl-Datei; Profil und Standardprofil sind byte-gleich; der nächste Crawl ohne die Auswahl hat wieder die Werte des Profils. (Klarstellung 23.12.2026: Öffnet der Nutzer einen gespeicherten Crawl, gilt wie bei jedem Crawl dessen Konfiguration, auch wenn er als Cloud Crawl entstand; ein danach gestarteter Crawl übernimmt sie, bis der Nutzer ein Profil lädt oder sie zurücksetzt.)
  - [ ] „Cloud-Crawl“ gewählt → der Satz zum eigenen Rechner ist sichtbar, eine Ortswahl gibt es nicht; nach dem Ende wird das Senden angeboten, ohne Klick 0 schreibende Anfragen an den Mock.
  - [ ] „Als Cloud-Crawl neu starten…“ → der neue Crawl hat bis auf die Einstellungen aus diesem Eintrag dieselbe Konfiguration und lässt sich danach senden; vor dem Klick auf Start 0 Anfragen an die Website.
  - [ ] Crawl nur aus Nicht-HTML-Antworten mit Schalter an → Meldung „keine HTML-Seite“, kein Angebot zum Neustart.
  - [ ] Oberfläche auf Deutsch und Englisch → Texte der Tabelle; Sendedialog und Datenflussübersicht nennen in beiden Sprachen „evnxt“.
- **Testfixture:** `out-basic-site` mit allen vier Kombinationen der Schalter; Crawl-Dateien mit Schema 6 aus `tests/fixtures/crawl-files`; Fixture nur mit PDF.

---

## C. Teams (Rahmen, nach dem ersten Schnitt)

Ein Team ist das evnxt-Konto mit seinen Mitgliedern. Rollen, Einladungen und Abrechnung liegen in evnxt. Die Einträge TEAM-050 bis TEAM-055 bleiben als Beschreibung dessen, was die gehostete Stufe leisten soll; für die App gilt zusätzlich, was unten steht.

**Ausgangslage (Bericht der evnxt-Sitzung, 22.12.2026):** Ein Konto ist ein Workspace mit den Rollen owner > admin > editor > viewer und Einladung per E-Mail. API-Schlüssel gehören dem Workspace, nicht einer Person. Rechte je Website gibt es nicht, eine Grenze der Sitzplätze wurde nicht gefunden.

**Vor dem Bau von C zu klären:**
- *Anmeldung je Person:* Ablauf, Erneuerung und Widerruf des Tokens; ein entferntes Mitglied verliert den Zugriff sofort. Workspace-Schlüssel, die es kannte, bleiben sonst gültig; evnxt braucht dafür eine Regel (z. B. Schlüssel beim Entfernen anzeigen und tauschen).
- *Urheber:* Wer einen Upload gesendet hat, ist erst mit persönlicher Anmeldung bekannt; ältere Uploads zeigen den Workspace.
- *Tabelle Rolle × Aktion* (sehen, laden, senden, löschen, Server-Crawl starten, Schlüssel erzeugen). TEAM-050 nennt drei Rollen, evnxt hat vier; führend ist evnxt.
- *Mehrere Workspaces* einer Person und das Wechseln dazwischen.
- *Entzogene Rechte:* was mit schon geladenen Dateien im lokalen Zwischenspeicher geschieht.
- *Löschen, Aufbewahrung und Protokoll* (TEAM-055).
- *Inhalt der Dateien:* Uploads aus dem ersten Schnitt enthalten nur den Standardumfang (CLOUD-011); Tabs, die andere Daten brauchen, bleiben beim Öffnen leer und müssen das sagen.

### CLOUD-030 Anmeldung im Browser
- **Priorität:** P2
- **Beschreibung:** Statt eines API-Schlüssels meldet sich ein Teammitglied im Browser an (derselbe Weg wie AI-200); das Token liegt im Schlüsselbund. Der API-Schlüssel aus CLOUD-001 bleibt für CLI, geplante Läufe und Server gültig. Die App zeigt, als wer und in welchem Team sie angemeldet ist.

### CLOUD-031 Team-Bibliothek aus evnxt
- **Priorität:** P2
- **Beschreibung:** Die Crawl-Verwaltung zeigt je Website die Uploads und Server-Crawls des Kontos, die das Mitglied sehen darf, mit denselben Spalten wie die Team-Bibliothek des Team-Ordners (TEAM-004). Öffnen lädt die Datei in den lokalen Zwischenspeicher, prüft die SHA-256 und öffnet sie nur lesend; TEAM-004 und TEAM-006 gelten entsprechend. Geladen wird, was gesendet wurde (CLOUD-011); mehr Inhalt entsteht dabei nicht. Bis CLOUD-033 umgesetzt ist, sieht jedes Mitglied alle Websites des Workspaces.

### CLOUD-032 Rollen wirken in der App
- **Priorität:** P2
- **Beschreibung:** Was ein Mitglied nicht darf, ist in der App deaktiviert und nennt den Grund. Die App setzt keine Rechte selbst durch; maßgeblich ist die Antwort des Dienstes.

### CLOUD-033 Mitglieder auf Websites beschränken
- **Priorität:** P2
- **Beschreibung:** Mitglieder können auf bestimmte Kunden bzw. Websites beschränkt werden (Nutzerentscheidung 22.12.2026; nicht im ersten Schnitt). Eingerichtet und durchgesetzt wird das in evnxt, das diese Rechte noch nicht kennt. Die App zeigt nur Websites, die der Dienst dem angemeldeten Mitglied liefert, und nennt nicht, dass es weitere gibt. Voraussetzung ist CLOUD-030: Ein Workspace-Schlüssel kann eine Person nicht beschränken. Zu klären: Gilt die Beschränkung je Website oder je Kunde mit mehreren Websites, und gilt dieselbe Rolle für alle?

### CLOUD-034 Agency Solution (Idee)
- **Priorität:** P2 (Idee des Nutzers vom 22.12.2026, nicht ausgearbeitet)
- **Beschreibung:** Neben „Enterprise“ ein Angebot für Agenturen: Die Agentur erstellt Audits und Empfehlungen und lädt ihre Kunden in das jeweilige Audit ein. Verwandt mit der Kundenansicht (TEAM-054), setzt Rechte je Website (CLOUD-033) voraus.

---

## D. Cloud-Crawls „In der Cloud“ (Rahmen, nach dem ersten Schnitt)

Dieser Abschnitt beschreibt Cloud-Crawls, die auf der Infrastruktur von evnxt laufen (in dieser Spec „Server-Crawls“). In der Oberfläche heißen auch sie „Cloud-Crawl“, mit dem Ort „In der Cloud“.

### CLOUD-050 Liste und Stand der Server-Crawls
- **Priorität:** P2
- **Beschreibung:** Je Website zeigt die App die Server-Crawls (neueste zuerst) mit Auslöser (geplant, von Hand, Wiederholung), Zustand (`geplant`, `wartet`, `läuft`, `fertig`, `abgebrochen`, `fehlgeschlagen` mit Grund), Beginn, Ende, Fortschritt (Seiten abgerufen, in der Warteschlange, erwartet) sowie nächsten geplanten Lauf und Intervall. Statt einer Restzeit zeigt sie den Vergleich mit dem letzten Lauf („letzter Lauf: 42 min, 18 300 Seiten“). Einen laufenden Crawl fragt die App höchstens alle 30 s ab und nur, während sie geöffnet ist.

### CLOUD-051 Domain-Bestätigung anzeigen
- **Priorität:** P2
- **Beschreibung:** Je Website zeigt die App den Stand der Domain-Bestätigung, wie evnxt ihn meldet (`bestätigt`, `nicht bestätigt`, `abgelaufen`), und führt mit „In evnxt bestätigen“ in den Browser. Die App prüft die Bestätigung nicht selbst, erzeugt keine Tokens und bietet keinen Weg an ihr vorbei.

### CLOUD-052 Server-Crawl starten
- **Priorität:** P2
- **Beschreibung:** Der Startdialog des Cloud-Crawls (CLOUD-018) bekommt die Wahl des Orts: „Auf diesem Rechner“ oder „In der Cloud“. „In der Cloud“ ist nur für Websites mit bestätigter Domain möglich; sonst ist die Wahl deaktiviert und verweist auf CLOUD-051. Der Dialog zeigt die Grenzen des Pakets, wie evnxt sie meldet (Seiten je Crawl, kleinstes Intervall), und lässt keine Werte darüber zu. Für das Rendering gibt es vorerst keine Grenze je Paket (Nutzerentscheidung 14.12.2026); meldet der Dienst später eine, hält die App sie ein. Der Server-Crawler beachtet die robots.txt immer. Die Grenzen setzt evnxt durch; die App zeigt eine Ablehnung des Dienstes verständlich an.

### CLOUD-053 Server-Crawl öffnen
- **Priorität:** P2
- **Beschreibung:** Liegt zu einem Server-Crawl eine Crawl-Datei vor, lädt „Öffnen“ sie in den lokalen Zwischenspeicher (CLOUD-031) und öffnet sie nur lesend; „Als eigene Kopie öffnen“ wie TEAM-004. Voraussetzung auf evnxt-Seite ist, dass die Cloud mit der OpenSpider-Engine crawlt (Etappe E2, `docs/plan/autonomo-abgleich.md`).

### CLOUD-054 Regelmäßige Server-Crawls
- **Priorität:** P2
- **Beschreibung:** Das Intervall einer Website lässt sich in der App ansehen und innerhalb des kleinsten Intervalls des Pakets ändern. Vor jedem geplanten Lauf prüft evnxt die Domain-Bestätigung erneut; ist sie abgelaufen, zeigt die App den ausgefallenen Lauf mit diesem Grund.

---

## E. Paketschnitt erster Schnitt (Vorschlag)

Reihenfolge nach Abhängigkeit; jedes Paket bekommt einen unabhängigen Testagenten, der nur aus dieser Spec testet (`docs/plan/unabhaengige-tests.md`). Neue Crates und neue Abhängigkeiten nur nach Absprache mit dem Orchestrator (`CLAUDE.md`). Der Ablauf liegt in `os-integrations`, nicht in `os-app`: `os-cli` und `os-mcp` dürfen nicht an `os-app` hängen (`docs/ARCHITECTURE.md`), brauchen ihn aber.

| Paket | Inhalt | Eigene Dateien |
|---|---|---|
| EV-00 Grundlage | Typen und Fehlercodes nach Abschnitt F, leere Module mit ihren Modulzeilen, Tabelle für Verlauf und Journal in den dauerhaften Verwaltungsdaten, nötige Abhängigkeiten, Verweise aus Abschnitt G | `os-model` (neues Modul `evnxt`), `os-store` (`lib.rs`, `registry/`), gemeinsame Dateien von `os-integrations` und `os-testsite` (`lib.rs`, `mocks/mod.rs`), `Cargo.toml`, `Cargo.lock` |
| EV-01 Kopie für evnxt | CLOUD-011, Inhaltskennung aus CLOUD-014, Erkennung aus CLOUD-018 | neues Modul `os-store/src/share/` |
| EV-02 Client und Mock | CLOUD-001 und CLOUD-003 (Kern), Vertrag F | `os-integrations/src/evnxt/client.rs`, `os-testsite/src/mocks/evnxt.rs` |
| EV-03 Ablauf | CLOUD-010 (Regeln), CLOUD-012, CLOUD-013 (Abfrage, Verlauf), CLOUD-014, CLOUD-017 (Kern) | `os-integrations/src/evnxt/` außer `client.rs` |
| EV-04 App-Kern | Befehle, DTOs, erzeugte Typen und IPC-Hüllen zu CLOUD-001 … 003, 010 … 014, 017, 018; CLOUD-002 (Anfragezähler) | `os-app`, `apps/desktop/src-tauri`, `apps/desktop/src/ipc` |
| EV-05 CLI und Aufgaben | CLOUD-015, Aufgabenfelder | `os-cli`, `os-sched` |
| EV-06 Oberfläche | Eintrag „evnxt“, Sendedialog, Fortschritt, Stand in der Crawl-Verwaltung, Einwilligung, Startauswahl „Cloud-Crawl“, Aufgabendialog | `apps/desktop/src` außer `ipc` |

**Reihenfolge:** EV-00 → EV-01 ∥ EV-02 → EV-03 → EV-04 ∥ EV-05 → EV-06. Jedes Paket ist für sich grün: EV-00 bringt übersetzbare, noch nicht angebotene Module; EV-01 prüft gegen Crawl-Dateien, EV-02 gegen den Mock, EV-03 gegen beide; bis EV-06 ist in der App nichts sichtbar. Aufgabenfelder, die EV-04 und EV-05 beide lesen, legt EV-00 in `os-sched` an.

**Verhältnis zu TM-01** (`11-teams.md`): EV-01 baut den Standardumfang aus CLOUD-011 und Bausteine, die TM-01 später nutzt (Schnappschuss, Neuaufbau, Suche nach bekannten Geheimnissen). TEAM-002/TEAM-003 sind damit nicht abgenommen.

**Gestaltung:** `evnxt` wird keine weitere `ApiKind`. Die Schleifen über alle API-Quellen (Crawl-Abfragen, Profilexport, Ablage `api/<art>`) gelten für evnxt nicht, und INTEG-002 verlangt das Konto `evnxt`.

Nicht im ersten Schnitt: CLOUD-016, laufende und unvollständig beendete Crawls, Listen-Crawls, weitere Umfänge, die Abschnitte C und D.

---

## F. Vertrag mit evnxt (Version 1, Vorschlag)

Vorschlag der evnxt-Sitzung vom 22.12.2026, ergänzt um Forderungen aus der Prüfung (**[Forderung]**); von beiden Seiten am 22.12.2026 bestätigt. **In evnxt ist davon noch nichts gebaut**; vorhanden sind nur API-Schlüssel mit Scopes und der Scope `crawl:read`. Ändert er sich danach, sind Mock **und** betroffene Kriterien zu prüfen.

**Gemeinsam:** JSON in UTF-8, Zeitpunkte ISO 8601 mit Offset, Größen in Bytes, Prüfsummen SHA-256 hex in Kleinbuchstaben. Der Schlüssel steht im Header `Authorization: Bearer`. Unbekannte Felder ignoriert die App. Unter `/api/v1` sind nur additive Änderungen erlaubt.

**Form nach den Regeln, die `/api/v1` schon hat (evnxt, 22.12.2026):** Erfolgsantworten stehen in `{"data": …}`, optional mit `meta`. Fehler haben die Form `{"error": {"code", "message", "fields"}}`; Zusatzwerte stehen in `error.fields`. Dienstadresse ist `https://evnxt.de`. Ist die Schnittstelle abgeschaltet, antwortet jede Adresse mit 404 `not_found`; ein 404 auf F1 heißt deshalb „Dienst nicht verfügbar“, nicht „Upload unbekannt“. Je Funktion gibt es einen eigenen Scope am selben Schlüssel.

**F1 `GET /api/v1/account`** – für jeden gültigen Schlüssel erlaubt.
- `account`: `id`, `name`; `scopes`: Rechte des Schlüssels.
- `websites`: Liste aus `id`, `name`, `domain`, `uploads_allowed` und `quota` mit `used`, `limit`, `unit` (`uploads_per_month`), `renews_at`; `quota` und jedes Feld darin dürfen fehlen. Trägt eine einzelne Website eine unzulässige `id`, lässt die App nur diese Website aus und nennt im Fehlerprotokoll ihre Zahl, nicht ihren Wert; das Konto bleibt nutzbar (Festlegung des Orchestrators, 22.12.2026). Ein Kontingent oder Paket auf oberster Ebene gibt es nicht.
- `uploads`: `max_bytes` (gepackt), `max_unpacked_bytes`, `part_bytes`.

**Tolerantes Lesen (Festlegung des Orchestrators, 22.12.2026):** Ein einzelnes fehlendes oder unlesbares Feld in F1 macht das Konto nicht unbrauchbar. Ungültig ist die Antwort nur ohne zulässige `account.id` oder wenn `websites` fehlt bzw. keine Liste ist. Pflichtfelder einer Website sind `id` und `domain`; ein vorhandenes `uploads_allowed` muss ein Wahrheitswert sein, fehlt es oder ist es `null`, entscheidet die Anmeldung. Der Abbruch (F6) gilt auch mit 204 ohne Rumpf als bestätigt, ein Teil (F3) nicht. Eine leere `domain` zählt als fehlerhaftes Pflichtfeld. Enthält `scopes` einzelne unlesbare Einträge, gelten die lesbaren weiter.
  - [ ] Kontingent ohne lesbares `used` oder `limit` → „Kontingent: keine Angabe“, die Website bleibt wählbar; nur `unit` oder `renews_at` unlesbar → nur diese Angabe entfällt.
  - [ ] Website mit fehlerhaftem Pflichtfeld → nur sie entfällt und zählt zu den ausgelassenen Websites.
  - [ ] `account.name` fehlt, ist `null` oder leer → die App zeigt die Konto-ID.
  - [ ] `scopes` fehlt oder ist `null` → „Der Schlüssel erlaubt kein Senden“, kein Fehler beim Verbinden.
  - [ ] Upload-Grenze fehlt oder ist unlesbar → gilt als nicht gemeldet und begrenzt nichts; verbindlich bleiben `part_bytes` und die Prüfung aus F2.
  - [ ] `account.id` fehlt oder ist unzulässig, `websites` ist keine Liste → „Unerwartete Antwort von evnxt“.
  - [ ] 204 ohne Rumpf auf F6 → abgebrochen; auf F3 → keine Bestätigung des Teils.

**F2 `POST /api/v1/websites/{website}/crawl-uploads`** – anmelden, Scope `crawl:write` (neu).
- Header `Idempotency-Key`: UUID **[Forderung]**. Gleicher Schlüssel und gleicher Inhalt → dieselbe Antwort und derselbe `upload_id`, auch parallel; gleicher Schlüssel und anderer Inhalt → 409 `idempotency_mismatch`. Gültig mindestens bis zum Verfall des Uploads.
- Übertragen wird die gepackte Datei: `encoding` = `zstd`, `size_bytes` und `sha256` gelten für die gepackte, `unpacked_bytes` für die entpackte Datei. Der Dienst deckelt beide getrennt und bricht das Entpacken an der angemeldeten Größe ab.
- Felder: `encoding`, `unpacked_bytes`, `size_bytes`, `sha256`, `content_sha256` **[Forderung]** (CLOUD-014), `scope` (`evnxt`), `manifest` mit `format`, `read_api_version`, `schema_version`, `app_version`, `crawl_id`, `start_url`, `started_at`, `finished_at`, `url_count`, `state`. Zusätzlich `final_url` **[Forderung]**: Adresse am Ende der Weiterleitung der Start-URL oder `null`, damit evnxt die Zuordnung gleich prüft wie CLOUD-010.
- Zuordnung zum Manifest der Datei: `app_version` = Version der sendenden App, `finished_at` = `ended_at`, `url_count` = `urls_total`. **Anzeige (Klarstellung 23.12.2026, Befund der Generalprobe):** Der Sendedialog nennt die gecrawlten URLs (`urls_crawled`), weil evnxt nur diese auswertet; weicht `urls_total` ab, steht es daneben („10 gecrawlt, 30 gefunden“ / „10 crawled, 30 found“). Der Vertrag mit dem Dienst ändert sich nicht.
- **Neue Fassung eines vorhandenen Crawls** (gleiche `crawl_id`, CLOUD-014): Sie wird auch bei verbrauchtem Kontingent angenommen, sofern der Crawl für diese Website schon gezählt ist; ob sie zählt, regelt allein „Zählung im Einzelnen“ (unten). Sie ersetzt die vorige erst, wenn sie selbst `ready` ist. Scheitert sie, bleibt die alte Auswertung stehen. Nach dem Ersetzen meldet F4 für den alten Upload 404.
- Antwort 201: `upload_id`, `part_bytes`, `expires_at`, `next_part`. Teile zählen ab 1 **[Forderung]**.

**Zählung im Einzelnen (Festlegung des Orchestrators, 22.12.2026):** Gezählt wird je Website und `crawl_id` höchstens einmal, solange mindestens eine Fassung abgeschlossen und nicht gescheitert ist; das gilt auch, wenn die vorige Fassung noch verarbeitet wird. Scheitern alle Fassungen, kommt das Kontingent zurück. Derselbe Crawl an zwei Websites zählt an jeder. Als derselbe Crawl gilt für den Dienst: gleiche `crawl_id`, gleiche `start_url` und gleicher `started_at` (auf die Sekunde). `started_at` ist der Beginn des ersten Laufs und bleibt bei jeder Fassung gleich, auch nach Pause, Fortsetzen und neuer Analyse. Wurde die Auswertung in evnxt gelöscht, wird derselbe Crawl neu angenommen und nicht noch einmal gezählt.

**Zustandsantwort**, gleich für F2 bis F6: `upload_id`, `website_id`, `state`, `part_bytes`, `parts` (Anzahl), `confirmed_parts`, `next_part`, `expires_at`, `reason`, `message`, `report_url`. `final_url` darf im `manifest` oder eine Ebene höher stehen; die App sendet es im `manifest`.

**F3 `PUT /api/v1/crawl-uploads/{id}/parts/{n}`** – Rohdaten des Teils (`application/octet-stream`), SHA-256 des Teils im Header `X-Part-SHA256`. Teilgröße vom Dienst, Vorschlag 8 MB; nur der letzte Teil darf kleiner sein. Wiederholbar: derselbe Teil mit gleicher Prüfsumme → Erfolg ohne Wirkung. Falsche Prüfsumme → 422 `part_checksum_mismatch` **[Forderung]**.

**F4 `GET /api/v1/crawl-uploads/{id}`** – `state`, bestätigte Teile `confirmed_parts`, `next_part`, `expires_at`; bei `failed` ein `reason`, bei `ready` die Adresse `report_url`. Abfrage höchstens alle 30 s, beim Fortsetzen einmal sofort. Unbekannt oder gelöscht → 404.

**F5 `POST /api/v1/crawl-uploads/{id}/complete`** – prüft Größe und SHA-256; Erfolg → `received`. Wiederholbar: Nach erfolgreichem Abschluss liefert der Aufruf wieder den Zustand **[Forderung]**. Fehlt ein Teil → 409 `parts_missing`, Abweichung → 422 `checksum_mismatch` **[Forderung]**. Erst hier wird aufs Kontingent gezählt; die Anmeldung reserviert höchstens **[Forderung]**. **Bestätigt (evnxt, Generalprobe 23.12.2026):** `quota.used` enthält offene Anmeldungen als Reservierung, damit zwei gleichzeitige Anmeldungen das Kontingent nicht überziehen; ausgenommen sind weitere Fassungen eines schon gezählten Crawls. Nach F6 oder nach `expires_at` ist der Platz sofort wieder frei. Die App zeigt den gemeldeten Wert unverändert.

**F6 `DELETE /api/v1/crawl-uploads/{id}`** – Abbruch vor dem Abschluss, gibt eine Reservierung frei. Wiederholbar. Nach dem Abschluss → 409 `already_completed` **[Forderung]**.

**Zustände:** `announced` → `received` → `processing` → `ready` oder `failed`; vor dem Abschluss auch `aborted` oder `expired`. Ein nicht abgeschlossener Upload verfällt nach 24 h.

**F7 Fehler** – Form siehe oben. Die App entscheidet nach `code`. Bestehende Codes von `/api/v1` bleiben, neu sind nur die Upload-Codes.

| `code` | Status | `fields` | Verhalten der App |
|---|---|---|---|
| `unauthenticated`, `key_revoked` | 401 | – | CLOUD-012, `angehalten` |
| `insufficient_scope` | 403 | `required_scope` | „Der Schlüssel erlaubt kein Senden“ |
| `quota_exhausted` | 402 | `renews_at` | Meldung, **keine** Wiederholung |
| `rate_limit_exceeded` | 429 | Header `Retry-After` | warten und wiederholen; liegt die Wartezeit über einer Stunde (Tageslimit), `angehalten` mit Zeitpunkt |
| `validation_failed` | 422 | je Feld; bei falscher Teilgröße `part` = `size` und `expected_bytes`, bei falscher Teilnummer nur `part` = `range` | eigener Text „Die Angaben wurden nicht angenommen“; die Meldung des Dienstes steht in den Einzelheiten |
| `not_available` | 403 | – | „Für diese Website in evnxt nicht freigeschaltet“ |
| `invalid_state` | 409 | `state` | Zustand abfragen (F4) und danach handeln; nach Verfall oder Abbruch neu anmelden |
| `temporarily_unavailable` | 503 | Header `Retry-After` | warten und wiederholen, `angehalten` |
| `not_found` | 404 | – | F1: „Dienst nicht verfügbar“; F2: Website unbekannt, Websites neu laden; F3 bis F6: Upload unbekannt |
| `too_large` | 413 | `max_bytes` | Meldung mit Grenze |
| `already_exists` | 409 | `upload_id`, `state`, `report_url` (`null`, solange der vorhandene Upload nicht `ready` ist) | CLOUD-014 |
| `unsupported_file` | 422 | – | Meldung „evnxt kann diese Datei noch nicht lesen“ |
| `source_not_stored` | 422 | – | CLOUD-018 |
| `crawl_not_finished` | 422 | – | CLOUD-010 |
| `domain_mismatch` | 422 | – | CLOUD-010, Websites neu laden |

Fehlt `code` ganz (z. B. Antwort eines Zwischenservers), gilt CLOUD-012 nach dem Status. Einen unbekannten `code` behandelt die App nach seinem Status: 5xx wiederholen, alles andere als endgültige Ablehnung mit der Meldung des Dienstes (als reiner Text, gekürzt, ohne Schlüssel).

**Typ der Kennungen (evnxt, 22.12.2026):** `account.id`, `websites[].id` und `website_id` sind beim Dienst **JSON-Zahlen** (z. B. `35`), `upload_id` ist eine UUID als Zeichenkette. Die App nimmt bei jeder Kennung eine Zeichenkette oder eine nicht negative ganze Zahl an, führt sie intern als Text und setzt sie in Adressen dezimal ein; Dezimalbrüche, negative Zahlen, `null` und andere Typen gelten als unzulässige Kennung. Der Mock liefert die Typen des Dienstes. `report_url` ist `null`, solange der Upload nicht `ready` ist. `account.name` und `websites[].name` sind freie Texte mit beliebigen Zeichen; ist der Name einer Website leer, zeigt die App ihre `domain` (bei Umlautdomains in ASCII-Form gemeldet, angezeigt nach den Regeln der App für Hostnamen).
  - [ ] Konto- und Website-Kennung als Zahl → Konto, Anmeldung, Übertragung, Abfrage und Verlauf arbeiten wie mit Text; `35` und `"35"` sind dieselbe Website. `3.5`, `-1`, `null` → unzulässig. Leerer Websitename → Domain in allen Anzeigen.

**Echte Antworten als Vorlage (evnxt, 22.12.2026):** `tests/fixtures/evnxt/antworten.json` enthält unveränderte Antworten des Dienstes zu allen Aufrufen und Fehlern; Client und Mock werden dagegen geprüft. Daraus folgt: `fields` im Fehler darf beliebige JSON-Werte enthalten (Listen von Texten bei F2, einzelne Texte oder Zahlen bei F3). Nach dem Abschluss ist `confirmed_parts` leer und `next_part` `null`, obwohl alle Teile da sind; ab `received` zählt nur `state`, die App überträgt dann keinen Teil erneut. `website_id` steht bei F2 nur in der Adresse. Meldungen des Dienstes kommen derzeit nur auf Englisch: Zu jedem bekannten `code` und `reason` zeigt die App einen eigenen Text (de/en), die Meldung des Dienstes nur bei unbekannten Werten.

**Kennungen und Längen (Festlegung des Orchestrators, 22.12.2026, von evnxt am selben Tag bestätigt):** Zulässig sind Kennungen aus sichtbaren ASCII-Zeichen ohne `/`, `\`, `?`, `#` und `%`, höchstens 200 Zeichen und nicht `.` oder `..`. Meldungen des Dienstes zeigt die App bis 300 Zeichen; `report_url` darf höchstens 2048 Bytes lang sein, sonst entfällt der Verweis.

**Weitere Regeln des Dienstes (evnxt, 22.12.2026):** Teile dürfen in beliebiger Reihenfolge kommen, zählen nicht gegen das Tageslimit und haben ein eigenes Fenster von 600 je Minute. Höchstens drei offene Anmeldungen je Website, sonst `rate_limit_exceeded`. Läuft für die Website gerade ein eigener Crawl in evnxt, bleibt der Upload `received`, bis dieser fertig ist; das kann Stunden dauern. Die App zeigt dafür „Wartet auf Auswertung“ und meldet keinen Fehler. Gescheiterte Uploads geben das Kontingent zurück.

**Gründe bei `failed`** (`reason`): `source_not_stored`, `domain_mismatch`, `crawl_not_finished`, `unsupported_file`, `too_large`, `checksum_mismatch`, `no_pages`, `website_not_public`, `processing_failed`. Einen unbekannten Grund zeigt die App mit `message` an.

**Lesen der Datei:** evnxt liest nur `q_manifest` und die `q_`-Sichten, prüft `format` und `read_api_version` (1) und wertet `schema_version` nicht aus (OUT-233). Unterstützt werden Dateien mit den Lesesichten aus OUT-276, erkennbar am Schlüssel `html_stored`; das ist ab 1.2.0-beta.1 der Fall. Die App sendet immer das eigene, aktuelle Schema (derzeit 9). evnxt behandelt jede Datei als nicht vertrauenswürdige Eingabe **[Forderung]**.

**Abschnitte C und D:** Als Rahmen gilt weiter der am 08.12.2026 besprochene Lesesatz (`GET /api/v1/websites/{website}/crawls`, Felder `state`, `trigger`, `progress`, `engine`, `ospider_available`, an der Website `next_crawl_at`, `crawl_interval_days`, `crawl_page_limit`), ergänzt um den Stand der Domain-Bestätigung. Auch er ist noch nicht gebaut.

---

## G. Ergänzungen an bestehenden Einträgen

Sie gelten erst mit der Umsetzung des ersten Schnitts; die Einträge verweisen hierher.

| Eintrag | Ergänzung |
|---|---|
| INTEG-001 | Zusätzlicher Eintrag „evnxt“ in eigener Gruppe „Konto“; die dort genannten Anzahlen erhöhen sich um eins. Statusautomat unverändert. |
| OUT-160 | Reiter und Unterreiter bleiben, wie sie sind. Der Unterreiter „Lokale Dateien“ bekommt bei verbundenem Konto den Abschnitt „An die Cloud senden“ (Website, Bestätigungen). |
| OUT-204 | `4` auch, wenn ein gespeicherter Crawl ohne neuen Crawl gesendet werden soll und das scheitert; `2` für die Vorprüfungen aus CLOUD-015. |
| OUT-205 | Phase `send` zwischen `export` und `notify`, nur wenn gesendet wird. |
| OUT-228 | Bei verbundenem Konto die Aktion „An die Cloud senden…“ und die Spalte `Cloud` (Stand nach CLOUD-013). |

---

## Entschieden

1. Cloud-Crawls nur auf bestätigte Domains; der Weg läuft über evnxt, kein eigener OpenSpider-Dienst (Nutzer 28.11.2026).
2. Erster Schnitt ist der Upload, Liste und Stand der Cloud-Crawls danach (Nutzer 08.12.2026).
3. Team-Accounts und Cloud-Crawling gehören zu einem gemeinsamen Angebot mit evnxt; ein Team ist das evnxt-Konto (Nutzer 14.12.2026).
4. Ein Upload zählt aufs Paketkontingent, braucht keine Domain-Bestätigung und wird nie wegen der Größe des Crawls gegenüber dem Paket abgelehnt; die Paketgrößen begrenzen nur Cloud-Crawls (Nutzer 14.12.2026).
5. Die Domain-Bestätigung wird in evnxt eingerichtet und geprüft (Nutzer 14.12.2026).
6. Rendering in Cloud-Crawls vorerst ohne Grenze je Paket; bei Bedarf eigene Crawl-Maschine (Nutzer 14.12.2026).
7. Anmeldung für den Upload per API-Schlüssel, im Browser erst mit den Teams; Cookies und Header-Werte der Anfragen nie (vom Nutzer am 14.12.2026 übernommen). Der damals mit übernommene Standardumfang „nur Ergebnisse“ ist durch Entscheidung 11 ersetzt.
8. evnxt kommt in 1.2 vor den Embeddings; „Konto verbinden“ und „Crawl senden“ werden gebaut (Nutzer 22.12.2026).
9. Das Paket heißt „Enterprise“ (Nutzer 22.12.2026). „Agency Solution“ ist als Idee aufgenommen (CLOUD-034).
10. Mitglieder können auf bestimmte Kunden/Websites beschränkt werden; das gehört zu Abschnitt C, nicht in den ersten Schnitt (Nutzer 22.12.2026, CLOUD-033).
11. Quelltext und Antwort-Header gehen standardmäßig mit; Cookies und Zugangsdaten nie (Nutzer 22.12.2026, CLOUD-011).
12. Der Weg, einen Crawl gleich passend zu starten, heißt in der Oberfläche „Cloud-Crawl“, nicht „evnxt“ (Nutzer 22.12.2026, CLOUD-018). Dazu als **Festlegung des Orchestrators**: ein Begriff mit zwei Orten, die Aktion heißt „An die Cloud senden…“, Sendedialog und Einwilligung nennen evnxt.
13. Nur abgeschlossene Crawls, nur an die passende Website (Nutzer 22.12.2026, CLOUD-010).
14. Unveränderter Inhalt verbraucht kein weiteres Kontingent (Nutzer 22.12.2026, CLOUD-014).
15. evnxt behält die letzten zwei Dateien je Website (Nutzer 22.12.2026, CLOUD-013).
16. Anmeldung zuerst mit dem Schlüssel des Kontos, mit der Teams-Stufe je Person (Nutzer 22.12.2026, CLOUD-001, CLOUD-030).
17. Nicht mitgesendet werden im ersten Schnitt KI-Antworten sowie Daten aus Search Console, Analytics und Linktools; Websites legt man nur in evnxt an; gezählt wird erst der bestätigte Abschluss; ohne Konto gibt es nur den Eintrag unter „API-Zugriff“ (Nutzer 22.12.2026).
18. Steht ein Cookie-Wert der Website im Quelltext: ohne Anmeldung Hinweis und Bestätigung, mit Anmeldung wird das Senden immer verweigert (Nutzer 22.12.2026, CLOUD-011).
19. Rechtliche Prüfung (früherer offener Punkt 1; `11-teams.md`, Frage d): laut Auftraggeber geklärt, 22.12.2026.

In den Punkten 1 bis 4 und 6 meint „Cloud-Crawl“ den Crawl auf der Infrastruktur von evnxt (Server-Crawl).

## Offene Punkte

**Für den Nutzer** – im Text als „Empfehlung, Entscheidung offen“ markiert:

| Nr. | Frage | Empfehlung | Eintrag |
|---|---|---|---|
| N4 | Größengrenze | so wählen, dass Crawls bis 100 000 Seiten passen; nach Messung | CLOUD-010, CLOUD-012 |
| N5 | Einwilligung ohne App | per ausdrücklichem CLI-Schalter | CLOUD-015 |
| N8 | Abrechnung der Teams (Plätze, Speicher oder beides) und Mischbetrieb mit dem Team-Ordner (aus `11-teams.md`, Frage c) | erst vor Abschnitt C | C |

**Für evnxt** (über den Nutzer bzw. die Abstimmung beider Seiten):

- **E1 Eine Verbindung für alles:** Gilt derselbe Zugang für Upload, KI (AI-200) und DataForSEO (D4S-200), und welcher Scope deckt was?
- **E2 Vertrag bestätigen:** Abschnitt F mit allen Punkten **[Forderung]**, vor allem Wiederholungsschlüssel, `content_sha256`, Konto-ID und Scopes in F1; dazu Dienstadresse und Einheit des Kontingents.
- **E5 Aufbewahrung im Einzelnen:** Bleibt die Auswertung bestehen, wenn die Datei entfernt wird? Was gilt für `already_exists`, wenn der frühere Upload schon entfernt ist (Vorschlag: neu annehmen, nicht zählen)? Wie löscht der Nutzer einen Upload?
- **E6 Betreiber und Verarbeitungsort:** Text von evnxt liegt vor (22.12.2026): Betreiber, Serverstandort Nürnberg und Object Storage der Hetzner Online GmbH in Deutschland, Weitergabe von Seitentexten, Titeln und Befunden an die KI-Anbieter Anthropic und OpenAI (USA), Verweis auf `evnxt.de/datenschutz`. Offen ist nur der Absatz zu Uploads auf der Datenschutzseite; er muss vor dem ersten Upload mit einem echten Konto stehen.
