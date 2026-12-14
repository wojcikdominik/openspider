# 12 – OpenSpider mit evnxt-Konto: Upload, Teams, Cloud-Crawls (ENTWURF)

**Status:** Entwurf Rev. 1 vom 14.12.2026 (Nutzerentscheidungen vom 28.11., 08.12. und 14.12.2026, Ausarbeitung Orchestrator). Noch nicht vom Nutzer freigegeben und noch nicht geprüft. Keinem Meilenstein zugeordnet (Roadmap R4b und R10 Stufe 2, `docs/plan/ROADMAP-nach-1.0.md`); neue Funktionen daraus erscheinen zuerst im Beta-Kanal (OUT-254). Die evnxt-Seite baut erst nach der Freigabe dieses Entwurfs. Vor der Planung klären Nutzer und evnxt die offenen Punkte am Ende.

Ziel: Wer ein evnxt-Konto hat, verbindet OpenSpider damit und kann (1) lokal gecrawlte Crawls an evnxt senden, (2) sie dort mit dem Team des Kontos nutzen und (3) Crawls in der Cloud laufen lassen, auch regelmäßig und bei ausgeschaltetem Rechner. Dieses Kapitel beschreibt nur die **App-Seite** (Desktop-App, CLI, MCP). Was evnxt daraus macht (Import, Audit, Berichte, Abrechnung), ist nicht Teil dieser Spec.

Grundsätze (Entscheidungen des Nutzers, Datum in Klammern):
- **Autark bleibt autark** (16.10., bestätigt 14.12.). Ohne evnxt-Konto ändert sich an OpenSpider nichts: Alle heutigen Funktionen bleiben frei und ohne Anmeldung nutzbar, und ohne Verbindung sendet die App keine Anfrage an evnxt (CLOUD-002).
- **evnxt führt Konto, Team, Rechte, Pakete und Abrechnung** (28.11., 14.12.). Die App hat keine eigene Rechteverwaltung und keine eigene Kontingentlogik; sie zeigt an, was evnxt meldet, und setzt nichts davon selbst durch.
- **Ein Team ist das evnxt-Konto mit seinen Mitgliedern und Rollen** (14.12.). Team-Accounts und Cloud-Crawling gehören zu einem Angebot.
- **Upload** (14.12.): Ein lokal gecrawlter Crawl wird beim Senden **nie wegen seiner Größe gegenüber dem Paket abgelehnt**; er wird in evnxt vollständig angezeigt. Ein Upload **zählt aufs Paketkontingent**. Ein Upload braucht **keine** Domain-Bestätigung.
- **Cloud-Crawl** (28.11., 14.12.): nur auf **bestätigte Domains** und nur **innerhalb der Paketgrößen**. Die Domain-Bestätigung wird in evnxt eingerichtet und geprüft; die App zeigt nur den Stand. Für das Rendering gilt vorerst keine Grenze je Paket.
- **Keine Geheimnisse verlassen den Rechner.** Gesendet wird nie die Original-Crawl-Datei, sondern eine bereinigte lokale Kopie nach TEAM-003.
- **Vier Stufen**, gebaut in dieser Reihenfolge: A Verbindung, B Upload („Crawl an evnxt senden“), C Teams, D Cloud-Crawls. **Erster Schnitt sind A und B** (08.12.: „Upload zuerst“). C und D sind hier als Rahmen beschrieben und werden vor ihrem Bau verfeinert.

Verhältnis zu anderen Kapiteln:
- `11-teams.md`, Abschnitt A (Team-Ordner, frei) gilt unverändert. Abschnitt B (Stufe 2) wird durch dieses Kapitel fortgeführt; der dortige Grundsatz „OpenSpider crawlt nie selbst für Kunden“ gilt seit dem 14.12.2026 nur noch für den Team-Ordner (Nachtrag dort).
- TEAM-002 (Umfänge, Schnappschuss) und TEAM-003 (Bereinigung, Nachweis) sind führend für das, was eine geteilte Kopie enthalten darf; dieses Kapitel verweist darauf, statt die Regeln zu wiederholen.
- AI-200 (KI über evnxt) und D4S-200 (DataForSEO über evnxt) nutzen dieselbe Verbindung wie dieses Kapitel (CLOUD-001, offener Punkt 4).
- OUT-233/OUT-234 (Manifest, `q_`-Sichten) sind die Schnittstelle, über die evnxt eine gesendete Datei liest.

## Gemeinsame Begriffe

- **Konto:** das evnxt-Konto, mit dem die App verbunden ist; es hat ein **Paket** mit Grenzen und einem **Kontingent**.
- **Website:** ein Eintrag des Kontos in evnxt, zu dem Crawls gehören (eine Domain bzw. ein Projekt). Jeder Upload und jeder Cloud-Crawl gehört zu genau einer Website.
- **Upload:** ein lokal gecrawlter Crawl, der als bereinigte Kopie an evnxt gesendet wurde.
- **Cloud-Crawl:** ein Crawl, den evnxt auf eigener Infrastruktur ausführt.
- **Umfang:** „nur Ergebnisse“ oder „vollständig“ nach TEAM-002.
- **evnxt-Mock:** Testserver in `os-testsite`, der die Schnittstellenannahmen aus Abschnitt F nachbildet (Konten mit und ohne Scope, volles Kontingent, Abbruch mitten in der Übertragung, Verarbeitungszustände). Alle Akzeptanzkriterien dieses Kapitels laufen gegen den Mock; kein Test spricht mit dem echten Dienst.

---

## A. Verbindung

### CLOUD-001 evnxt-Konto verbinden
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Im Bereich „API-Zugriff“ (INTEG-001) gibt es den Eintrag „evnxt“. Im ersten Schnitt verbindet der Nutzer das Konto mit einem **API-Schlüssel**, den er in evnxt erzeugt hat. Der Schlüssel liegt nach INTEG-002 im Schlüsselbund (Konto `evnxt`) und erscheint in keiner Datei, keinem Log, keinem Diagnosepaket und keiner Crawl-Datei. Statusautomat, Test-Request und Zeitlimit folgen INTEG-001. Nach dem Verbinden zeigt der Eintrag den Kontonamen, das Paket und die Rechte des Schlüssels (Scopes). Fehlt ein Recht, bleibt die zugehörige Aktion sichtbar, ist aber deaktiviert und nennt den Grund („Der Schlüssel erlaubt kein Senden“).
- **Eingaben/Konfiguration:** Schlüsselfeld, „Verbinden“/„Trennen“, Option „Schlüssel merken“ (INTEG-002). Die Adresse des Dienstes ist fest eingebaut; für Tests lässt sie sich über die Konfigurationsdatei überschreiben, nicht über die Oberfläche. Erlaubt ist nur `https`, außer für Loopback-Adressen im Test.
- **Ausgabe:** Status nach INTEG-001; Kontoname, Paket, Rechte.
- **Akzeptanzkriterien:**
  - [ ] Gültiger Schlüssel → genau ein Test-Request, Status `Verbunden (<Kontoname>)`, Paket und Rechte werden angezeigt.
  - [ ] Ungültiger Schlüssel (401/403) → `Fehler: <Code> <Meldung>`; keine Antwort in 30 s → `Fehler: Zeitüberschreitung nach 30 s`.
  - [ ] Der Testschlüssel steht nach Verbinden, Upload und Trennen in keiner Datei unter Daten-, Log- und Temp-Verzeichnis und in keinem Diagnosepaket (Volltextsuche, 0 Treffer); gibt der Dienst den Schlüssel in einer Fehlermeldung zurück, erscheint er weder in der Anzeige noch im Log.
  - [ ] Schlüssel ohne Schreibrecht → „Crawl an evnxt senden…“ ist deaktiviert und nennt den Grund; ein direkter Aufruf über CLI oder MCP endet mit derselben Meldung, ohne eine Datei zu erzeugen.
  - [ ] „Trennen“ entfernt den Schlüssel aus dem Schlüsselbund; laufende Übertragungen werden abgebrochen und räumen ihre Zwischendateien auf (CLOUD-012).
  - [ ] Eine Adresse mit `http://` für einen Nicht-Loopback-Host wird abgelehnt, ohne eine Anfrage zu senden.
- **Testfixture:** evnxt-Mock mit den Konten `good` (alle Rechte), `readonly`, `bad` (401) und dem Szenario `hang`.

### CLOUD-002 Ohne Konto bleibt alles wie bisher
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Ohne verbundenes Konto sendet OpenSpider keine Anfrage an evnxt, zeigt keine Hinweise, Banner oder Abzeichen dazu und sperrt keine Funktion. Sichtbar sind genau zwei Einstiege: der Eintrag „evnxt“ unter „API-Zugriff“ und der Menüpunkt „Crawl an evnxt senden…“ (CLOUD-010), der ohne Verbindung zum Verbinden führt. Ob der Menüpunkt ohne Konto sichtbar sein soll, ist offener Punkt 3.
- **Akzeptanzkriterien:**
  - [ ] Ohne Verbindung: App-Start, Crawl, Analyse, Export, geplanter Lauf, Update-Prüfung und MCP-Sitzung erzeugen 0 Anfragen an den evnxt-Mock.
  - [ ] Ist der Dienst nicht erreichbar, startet die App ohne Verzögerung und ohne Meldung; nur der Eintrag „evnxt“ zeigt einen Fehlerstatus, und zwar erst nach einer Aktion des Nutzers.
  - [ ] Alle Abnahmetests der Kapitel 01–10 laufen unverändert mit und ohne verbundenes Konto.
- **Testfixture:** evnxt-Mock mit Anfragezähler; Lauf ohne Netzwerkzugang zum Mock.

### CLOUD-003 Paket und Kontingent anzeigen
- **Priorität:** P1
- **Beschreibung:** Der Eintrag „evnxt“ und der Sendedialog (CLOUD-010) zeigen, was evnxt zum Paket meldet: Name des Pakets, verbrauchtes und verfügbares Kontingent mit Einheit und Zeitpunkt der nächsten Erneuerung. Die App rechnet nichts davon selbst aus und speichert die Werte nicht über die Sitzung hinaus. Welche Einheit das Kontingent hat, legt evnxt fest (Annahme F-3).
- **Akzeptanzkriterien:**
  - [ ] Die angezeigten Werte entsprechen der letzten Antwort des Mocks; nach einem Upload werden sie neu geholt.
  - [ ] Liefert der Dienst keine Kontingentangaben, zeigt die App „Kontingent: keine Angabe“ statt 0.
- **Testfixture:** evnxt-Mock mit den Paketen `klein` (Kontingent fast verbraucht) und `ohne-angabe`.

---

## B. Upload: „Crawl an evnxt senden“ (erster Schnitt)

### CLOUD-010 Crawl an evnxt senden
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Aus der Crawl-Verwaltung (OUT-228) und für den geöffneten Crawl gibt es die Aktion „Crawl an evnxt senden…“. Der Dialog zeigt vor dem Senden: Crawl (Name, Start-URL, Zeitraum, URL-Anzahl), **Website** in evnxt, **Umfang** (CLOUD-011), geschätzte Größe der Übertragung und das Kontingent (CLOUD-003) mit dem Satz, dass dieser Upload darauf zählt. Als Website schlägt die App die Website des Kontos vor, deren Domain zur Start-URL passt; der Nutzer kann eine andere wählen. Passt keine, bietet der Dialog an, die Website in evnxt anzulegen (Annahme F-4). Gesendet wird erst nach „Senden“.
- **Größe und Paket:** Die App vergleicht die Größe des Crawls **nicht** mit den Grenzen des Pakets und zeigt dazu weder Warnung noch Sperre. Ein Crawl mit mehr URLs, als das Paket für Cloud-Crawls vorsieht, wird wie jeder andere gesendet und in evnxt vollständig angezeigt (Nutzerentscheidung 14.12.2026). Eine technische Obergrenze der Dateigröße, die der Dienst meldet (Annahme F-5), ist davon unabhängig: Liegt die Übertragung darüber, sagt der Dialog das vor dem Senden und nennt die Grenze.
- **Domain-Bestätigung:** Für den Upload nicht nötig; der Dialog zeigt ihren Stand nicht und fragt nicht danach.
- **Zulässige Crawl-Zustände:** `Completed`, `Paused`, `Incomplete`, `Failed` (soweit die Datei lesbar ist). Bei `Running` ist die Aktion deaktiviert und nennt den Grund; der Schnappschuss eines laufenden Crawls (TEAM-002) ist [P2].
- **Kontingent verbraucht:** Lehnt evnxt die Anmeldung des Uploads ab, weil das Kontingent verbraucht ist, zeigt die App „Kontingent verbraucht“ mit dem Zeitpunkt der Erneuerung und einem Verweis auf das Konto in evnxt. Es wurden keine Crawl-Daten übertragen.
- **Akzeptanzkriterien:**
  - [ ] Senden eines abgeschlossenen Crawls von `out-basic-site` → der Mock hat genau eine Datei mit der Größe und SHA-256 der bereinigten Kopie, zugeordnet zur gewählten Website.
  - [ ] Crawl mit 10 000 URLs gegen ein Paket mit Seitengrenze 500 → kein Hinweis, keine Sperre, Upload gelingt vollständig.
  - [ ] Website ohne bestätigte Domain → Upload gelingt; der Dialog erwähnt die Bestätigung nicht.
  - [ ] Übertragung größer als die vom Dienst gemeldete Dateigrenze → Meldung mit Grenze vor dem Senden, 0 Bytes Crawl-Daten übertragen.
  - [ ] Kontingent verbraucht → Meldung mit Erneuerungszeitpunkt, 0 Bytes Crawl-Daten übertragen, keine Zwischendatei bleibt zurück.
  - [ ] Laufender Crawl → Aktion deaktiviert mit Grund.
  - [ ] Die Original-Crawl-Datei ist nach dem Senden byte-gleich (Prüfsumme vor/nach); ein parallel laufender anderer Crawl wird nicht gestört (URL-Zähler steigt weiter).
- **Testfixture:** `out-basic-site`; synthetische Crawl-Datei mit 10 000 URLs; evnxt-Mock mit Paket `klein`, Website ohne Bestätigung, Dateigrenze 1 MB, Szenario `quota-exhausted`.

### CLOUD-011 Umfang und Bereinigung
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Gesendet wird ausschließlich eine **lokale Kopie**, die nach TEAM-003 bereinigt und geprüft wurde. Der Umfang ist wählbar wie in TEAM-002:
  - **Nur Ergebnisse** (Standard): alle Tabellen, Befunde und `q_`-Sichten, aber ohne gespeichertes HTML, Quelltexte, Screenshots, gerenderte DOMs und ohne gespeicherte KI-Eingaben (Seiteninhalte aus der Option „KI-Eingaben speichern“). KI-Antworten und KI-Vorschläge sind Ergebnisse und bleiben enthalten; das KI-Protokoll (AI-014) enthält nur Metadaten und geht mit.
  - **Vollständig:** die ganze Datei nach Bereinigung. Nur nach ausdrücklicher Bestätigung der Warnung aus TEAM-003, bei jedem Senden neu.
  Cookies, Header-Werte, Basic-Benutzernamen und alle bekannten Geheimniswerte gehen in keinem Umfang mit (TEAM-003, Nachweis vor dem Senden). Schlägt der Nachweis fehl, wird nicht gesendet; die Meldung nennt Tabelle und Spalte, nicht den Wert.
- **Akzeptanzkriterien:**
  - [ ] Die Kriterien aus TEAM-003 gelten für die gesendete Kopie (Suche nach jedem Testgeheimnis im Klartext, Base64 und prozentkodiert über alle Textspalten und dekomprimierten Inhalte der vom Mock empfangenen Datei → 0 Treffer).
  - [ ] „Nur Ergebnisse“: In der empfangenen Datei sind die Inhaltstabellen aus TEAM-002 und die gespeicherten KI-Eingaben leer; alle `q_`-Sichten liefern dieselben Werte wie das Original (zeilenweiser Vergleich).
  - [ ] „Vollständig“ ohne Bestätigung der Warnung → nichts gesendet; die Bestätigung gilt nur für diesen einen Upload.
  - [ ] URL mit `user:pass@host` in der Datei → Senden verweigert mit Hinweis auf Tabelle und Anzahl (TEAM-003), 0 Bytes übertragen.
  - [ ] Die empfangene Datei besteht `PRAGMA integrity_check` und hat ein vollständiges Manifest (OUT-233).
- **Testfixture:** Crawl-Fixture mit Testzugangsdaten wie in TEAM-003; Crawl mit gespeichertem HTML und gespeicherten KI-Eingaben (`ai-mock`).

### CLOUD-012 Übertragung: Fortschritt, Abbruch, Fortsetzen
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Das Senden läuft im Hintergrund und blockiert die Bedienung nicht. Ablauf:
  1. Lokale Kopie bauen und bereinigen (im Temp-Bereich des Datenverzeichnisses, nie in einem synchronisierten Ordner).
  2. Größe und SHA-256 der fertigen Kopie bilden.
  3. Upload bei evnxt **anmelden** (Website, Umfang, Größe, SHA-256, Manifest-Werte). Erst die Antwort darauf entscheidet, ob Daten fließen; Ablehnungen (Recht fehlt, Kontingent verbraucht, Datei zu groß) kommen hier.
  4. Daten in Teilen übertragen. Bricht die Verbindung ab, setzt die App nach Wiederkehr dort fort, wo der Dienst den letzten Teil bestätigt hat; bestätigte Teile werden nicht erneut gesendet. Wiederholungen und Wartezeiten folgen INTEG-005 (`Retry-After` wird beachtet).
  5. Abschluss: evnxt bestätigt Größe und SHA-256. Erst dann gilt der Upload als übertragen.
  6. Lokale Kopie und Zwischendateien löschen.
  Der Dialog bzw. die Statusleiste zeigt die Phase (Kopie, Bereinigung, Prüfsumme, Übertragung, Abschluss) und den Fortschritt der Übertragung in Bytes. „Abbrechen“ ist in jeder Phase möglich, meldet den Abbruch dem Dienst und entfernt alle Zwischendateien. Wird die App während der Übertragung beendet, bietet die Crawl-Verwaltung nach dem Neustart „Senden fortsetzen“ und „Verwerfen“ an; nicht fortgesetzte Zwischendateien werden nach 24 Stunden entfernt. Je Crawl läuft höchstens eine Übertragung.
- **Akzeptanzkriterien:**
  - [ ] Verbindungsabbruch nach der Hälfte der Teile → nach Wiederkehr wird fortgesetzt; laut Mock-Log wurde kein bestätigter Teil ein zweites Mal gesendet; die empfangene Datei hat die angemeldete SHA-256.
  - [ ] Abbruch durch den Nutzer in jeder der fünf Phasen → im Temp-Bereich liegt danach keine Datei dieses Uploads, der Mock führt keinen abgeschlossenen Upload.
  - [ ] Beenden der App während der Übertragung → nach dem Neustart „Senden fortsetzen“; Fortsetzen überträgt nur die fehlenden Teile.
  - [ ] Abweichende SHA-256 beim Abschluss (Mock-Szenario) → Upload gilt als fehlgeschlagen, verständliche Meldung, erneutes Senden möglich.
  - [ ] Antwort 429 mit `Retry-After: 2` → die nächste Anfrage folgt frühestens nach 2 s (simulierte Zeit).
  - [ ] Zweites „Senden“ desselben Crawls während einer laufenden Übertragung → nicht angeboten.
  - [ ] Während der Übertragung bleiben Tabellen, Filter und ein laufender Crawl bedienbar (Reaktionszeiten nach UI-143).
- **Testfixture:** evnxt-Mock mit den Szenarien `drop-after-half`, `hash-mismatch`, `throttle`; synthetische Crawl-Datei von 50 MB.

### CLOUD-013 Stand eines Uploads
- **Priorität:** P1
- **Beschreibung:** Die Crawl-Verwaltung zeigt je Crawl, ob und wann er gesendet wurde: Website, Umfang, Zeitpunkt und Zustand in evnxt (`übertragen`, `wird verarbeitet`, `bereit`, `fehlgeschlagen` mit Grund). Bei `bereit` öffnet „In evnxt öffnen“ die Auswertung im Browser. Solange ein Upload nicht `bereit` oder `fehlgeschlagen` ist, fragt die App den Zustand ab, höchstens alle 30 s und nur, während sie geöffnet ist. Der Verlauf der Uploads liegt im Index der Crawl-Verwaltung, nicht in der Crawl-Datei. Die App öffnet nur Adressen, deren Host der Dienstadresse aus CLOUD-001 entspricht.
- **Akzeptanzkriterien:**
  - [ ] Zustandswechsel im Mock (`wird verarbeitet` → `bereit`) erscheint ohne Neustart; zwischen zwei Abfragen desselben Uploads liegen mindestens 30 s (simulierte Zeit).
  - [ ] Bei geschlossener App und nach Erreichen eines Endzustands gehen 0 Abfragen an den Mock.
  - [ ] Liefert der Dienst für „In evnxt öffnen“ eine Adresse mit fremdem Host, wird sie nicht geöffnet; die App zeigt stattdessen eine Meldung.
  - [ ] Das Senden ändert die Crawl-Datei nicht (Prüfsumme); der Verlauf übersteht einen Neustart.
- **Testfixture:** evnxt-Mock mit steuerbarem Verarbeitungszustand und präparierter fremder Adresse.

### CLOUD-014 Erneut senden
- **Priorität:** P1
- **Beschreibung:** Derselbe Crawl lässt sich erneut senden, etwa nach einer Re-Analyse oder mit anderem Umfang. Meldet evnxt bei der Anmeldung, dass eine Datei mit derselben SHA-256 für diese Website schon vorliegt, überträgt die App nichts und verweist auf den vorhandenen Upload. Ob ein erneutes Senden mit geändertem Inhalt erneut aufs Kontingent zählt, entscheidet evnxt (offener Punkt 6); die App zeigt vor dem Senden, was der Dienst dazu meldet.
- **Akzeptanzkriterien:**
  - [ ] Unveränderter Crawl, gleicher Umfang → 0 Bytes Crawl-Daten übertragen, Verweis auf den vorhandenen Upload.
  - [ ] Geänderter Umfang → neuer Upload; der Verlauf (CLOUD-013) zeigt beide.
- **Testfixture:** `out-basic-site`, zweimal gesendet.

### CLOUD-015 CLI und geplante Crawls
- **Priorität:** P1
- **Beschreibung:** CLI: `--send-evnxt <website>` nach einem Crawl oder für einen gespeicherten Crawl, mit `--send-scope results|full` (Standard `results`). `full` mit gespeichertem HTML verlangt `--accept-publish-warning` (wie TEAM-010). Geplante Crawls können nach Abschluss automatisch senden. Den Schlüssel nimmt die CLI aus dem Schlüsselbund bzw. aus den Wegen, die INTEG-002 für CLI und Zeitplanung vorsieht. Ein gescheiterter Upload ist ein **eigener Fehler**: Aufgabenprotokoll, JSON-Feld `evnxt.error`, Hinweis „Senden ausstehend“ in der Crawl-Verwaltung mit „Erneut senden“. Der **Exit-Code des Crawls bleibt unverändert**. Die Fortschrittsausgabe (OUT-205) bekommt zwischen `export` und `notify` die zusätzliche Phase `send` (Ergänzung zu OUT-205, nur wenn gesendet wird).
- **Akzeptanzkriterien:**
  - [ ] Geplanter Crawl mit „an evnxt senden“ → nach Abschluss liegt der Upload im Mock, auch ohne geöffnete App.
  - [ ] Dienst nicht erreichbar oder Kontingent verbraucht → Crawl lokal vollständig, Exit-Code wie ohne Senden, Fehler separat protokolliert, „Senden ausstehend“ sichtbar; „Erneut senden“ gelingt nach Wiederkehr.
  - [ ] `--send-scope full` mit gespeichertem HTML ohne `--accept-publish-warning` → nichts gesendet, Fehlermeldung mit Hinweis.
  - [ ] Ohne verbundenes Konto → `--send-evnxt` endet mit einer klaren Meldung vor dem Crawl-Start (Prüfung in der Phase `validate`).
- **Testfixture:** geplanter Fixture-Crawl gegen den evnxt-Mock (erreichbar, nicht erreichbar, `quota-exhausted`).

### CLOUD-016 MCP
- **Priorität:** P2
- **Beschreibung:** Der Stand der Uploads ist lesend abfragbar (Klasse `read`). Senden braucht die Klasse `write` und verbraucht Kontingent; das Werkzeug meldet deshalb zuerst Website, Umfang, Größe und Kontingent zurück und sendet erst mit `confirm: true` (wie die Klasse `cost` in AGENT-003). Der Umfang „vollständig“ ist über MCP nicht möglich.
- **Akzeptanzkriterien:**
  - [ ] Ohne `write` ist das Sende-Werkzeug nicht gelistet; erster Aufruf ohne `confirm` → 0 Anfragen mit Crawl-Daten an den Mock.

### CLOUD-017 Datenfluss und Einwilligung
- **Priorität:** P0 (innerhalb dieses Kapitels)
- **Beschreibung:** Vor dem ersten Upload einer Installation zeigt die App eine Datenflussübersicht: was gesendet wird (je Umfang), an wen (evnxt, Betreiber und Verarbeitungsort laut dessen Angaben), dass der Upload aufs Kontingent zählt und dass sich ein Upload in evnxt löschen lässt. Die Einwilligung gilt je Installation (wie AI-018) und lässt sich in den Einstellungen zurücknehmen. Die Bestätigung für den Umfang „vollständig“ kommt bei jedem Senden zusätzlich (CLOUD-011). CLI und geplante Läufe senden nur, wenn die Einwilligung in der App erteilt wurde.
- **Akzeptanzkriterien:**
  - [ ] Erster Upload ohne Einwilligung → Übersicht erscheint; ohne Zustimmung 0 Anfragen mit Crawl-Daten.
  - [ ] Zurückgenommene Einwilligung → nächster Upload fragt erneut; geplanter Lauf mit „an evnxt senden“ meldet „Einwilligung fehlt“ als Sendefehler (CLOUD-015).
- **Testfixture:** frisches App-Verzeichnis; evnxt-Mock mit Anfragezähler.

---

## C. Teams (Rahmen, nach dem ersten Schnitt)

Ein Team ist das evnxt-Konto mit seinen Mitgliedern. Rollen, Einladungen und Abrechnung liegen in evnxt. Die Einträge TEAM-050 bis TEAM-055 bleiben als Beschreibung dessen, was die gehostete Stufe leisten soll; für die App gilt zusätzlich:

### CLOUD-030 Anmeldung im Browser
- **Priorität:** P2
- **Beschreibung:** Statt eines API-Schlüssels meldet sich ein Teammitglied im Browser an (derselbe Weg wie AI-200); das Token liegt im Schlüsselbund. Der API-Schlüssel aus CLOUD-001 bleibt für CLI, geplante Läufe und Server gültig. Die App zeigt, als wer und in welchem Team sie angemeldet ist.

### CLOUD-031 Team-Bibliothek aus evnxt
- **Priorität:** P2
- **Beschreibung:** Die Crawl-Verwaltung zeigt je Website die Uploads und Cloud-Crawls des Kontos, die das Mitglied sehen darf, mit denselben Spalten wie die Team-Bibliothek des Team-Ordners (TEAM-004). Öffnen lädt die Datei in den lokalen Zwischenspeicher, prüft die SHA-256 und öffnet sie nur lesend; TEAM-004 und TEAM-006 gelten entsprechend. Von einem Upload im Umfang „nur Ergebnisse“ lässt sich nur dieser Umfang laden.

### CLOUD-032 Rollen wirken in der App
- **Priorität:** P2
- **Beschreibung:** Was ein Mitglied nicht darf, ist in der App deaktiviert und nennt den Grund. Die App setzt keine Rechte selbst durch; maßgeblich ist die Antwort des Dienstes.

---

## D. Cloud-Crawls (Rahmen, nach dem ersten Schnitt)

### CLOUD-050 Liste und Stand der Cloud-Crawls
- **Priorität:** P2
- **Beschreibung:** Je Website zeigt die App die Cloud-Crawls (neueste zuerst) mit Auslöser (geplant, von Hand, Wiederholung), Zustand (`geplant`, `wartet`, `läuft`, `fertig`, `abgebrochen`, `fehlgeschlagen` mit Grund), Beginn, Ende, Fortschritt (Seiten abgerufen, in der Warteschlange, erwartet) sowie nächsten geplanten Lauf und Intervall. Statt einer Restzeit zeigt sie den Vergleich mit dem letzten Lauf („letzter Lauf: 42 min, 18 300 Seiten“). Einen laufenden Crawl fragt die App höchstens alle 30 s ab und nur, während sie geöffnet ist.

### CLOUD-051 Domain-Bestätigung anzeigen
- **Priorität:** P2
- **Beschreibung:** Je Website zeigt die App den Stand der Domain-Bestätigung, wie evnxt ihn meldet (`bestätigt`, `nicht bestätigt`, `abgelaufen`), und führt mit „In evnxt bestätigen“ in den Browser. Die App prüft die Bestätigung nicht selbst, erzeugt keine Tokens und bietet keinen Weg an ihr vorbei.

### CLOUD-052 Cloud-Crawl starten
- **Priorität:** P2
- **Beschreibung:** „Crawl in der Cloud starten…“ ist nur für Websites mit bestätigter Domain möglich; sonst ist die Aktion deaktiviert und verweist auf CLOUD-051. Der Dialog zeigt die Grenzen des Pakets, wie evnxt sie meldet (Seiten je Crawl, kleinstes Intervall), und lässt keine Werte darüber zu. Für das Rendering gibt es vorerst keine Grenze je Paket (Nutzerentscheidung 14.12.2026); meldet der Dienst später eine, hält die App sie ein. Der Cloud-Crawler beachtet die robots.txt immer. Die Grenzen setzt evnxt durch; die App zeigt eine Ablehnung des Dienstes verständlich an.

### CLOUD-053 Cloud-Crawl öffnen
- **Priorität:** P2
- **Beschreibung:** Liegt zu einem Cloud-Crawl eine Crawl-Datei vor, lädt „Öffnen“ sie in den lokalen Zwischenspeicher (CLOUD-031) und öffnet sie nur lesend; „Als eigene Kopie öffnen“ wie TEAM-004. Voraussetzung auf evnxt-Seite ist, dass die Cloud mit der OpenSpider-Engine crawlt (Etappe E2, `docs/plan/autonomo-abgleich.md`).

### CLOUD-054 Regelmäßige Cloud-Crawls
- **Priorität:** P2
- **Beschreibung:** Das Intervall einer Website lässt sich in der App ansehen und innerhalb des kleinsten Intervalls des Pakets ändern. Vor jedem geplanten Lauf prüft evnxt die Domain-Bestätigung erneut; ist sie abgelaufen, zeigt die App den ausgefallenen Lauf mit diesem Grund.

---

## E. Paketschnitt erster Schnitt (Vorschlag)

Reihenfolge nach Abhängigkeit; jedes Paket bekommt einen unabhängigen Testagenten, der nur aus dieser Spec testet. Neue Crates und neue Abhängigkeiten nur nach Absprache mit dem Orchestrator (`CLAUDE.md`).

| Paket | Inhalt | Zuständigkeit |
|---|---|---|
| EV-01 Bereinigte Kopie | TEAM-002 (Umfänge) und TEAM-003 (Bereinigung, Nachweis), soweit für CLOUD-011 nötig; identisch mit TM-01 aus `11-teams.md` und nur einmal zu bauen | `os-store`, Manifest-Typen in `os-model` |
| EV-02 evnxt-Client und Mock | CLOUD-001, CLOUD-003, evnxt-Mock in `os-testsite` nach Abschnitt F | `os-integrations`, `os-testsite` |
| EV-03 Upload-Ablauf | CLOUD-010, CLOUD-012, CLOUD-014, CLOUD-017 (Kern), CLOUD-002 (Anfragezähler) | `os-app` |
| EV-04 App | Eintrag „evnxt“ unter „API-Zugriff“, Sendedialog, Fortschritt, Stand in der Crawl-Verwaltung (CLOUD-013), Einwilligung | `apps/desktop` |
| EV-05 CLI und Aufgaben | CLOUD-015 | CLI- und Aufgaben-Crates |

Abhängigkeiten: EV-01 und EV-02 parallel; EV-03 setzt beide voraus; EV-04 und EV-05 setzen EV-03 voraus. Nicht im ersten Schnitt: CLOUD-016, Schnappschuss eines laufenden Crawls, die Abschnitte C und D.

---

## F. Annahmen über die evnxt-Schnittstelle

Diese Punkte gehören evnxt und sind hier nur als Annahme notiert, damit der Mock gebaut werden kann. Sie sind **vor dem Bau von evnxt zu bestätigen oder zu ändern**; ändern sie sich, ändert sich der Mock, nicht die Kriterien oben.

| Nr. | Annahme |
|---|---|
| F-1 | Anmeldung mit API-Schlüssel im Header; Rechte als Scopes `crawl:read` und `crawl:write` (Stand evnxt 08.12.2026: Schlüssel mit Scopes vorhanden). |
| F-2 | Ein Endpunkt liefert Kontoname, Paket und die Websites des Kontos mit Domain. |
| F-3 | Derselbe oder ein zweiter Endpunkt liefert das Kontingent: verbraucht, Grenze, Einheit, Zeitpunkt der Erneuerung. |
| F-4 | Eine Website lässt sich über die Schnittstelle anlegen, auch ohne bestätigte Domain; sonst verweist die App auf evnxt. |
| F-5 | Der Dienst meldet eine technische Obergrenze der Dateigröße; Uploads werden unabhängig von der Seitengrenze des Pakets angenommen. |
| F-6 | Upload in drei Schritten: anmelden (mit Größe, SHA-256, Umfang, Manifest-Werten), Teile übertragen (fortsetzbar, der Dienst nennt den letzten bestätigten Teil), abschließen (der Dienst prüft Größe und SHA-256). Abbruch ist ein eigener Aufruf. |
| F-7 | Ablehnungen sind unterscheidbar: Recht fehlt, Kontingent verbraucht (mit Erneuerungszeitpunkt), Datei zu groß, Datei schon vorhanden (mit Verweis). |
| F-8 | Je Upload gibt es einen Zustand (`received`, `processing`, `ready`, `failed` mit Grund) und bei `ready` eine Adresse der Auswertung auf dem Host des Dienstes; Abfrage höchstens alle 30 s. |
| F-9 | evnxt liest die Datei nur über `q_manifest` und die `q_`-Sichten (OUT-233/OUT-234) und prüft `format` und `read_api_version`. Dateien aus 1.0.x haben Schema 5, aus 1.1.x Schema 6; die Leseschnittstelle ist dieselbe. |
| F-10 | Für die Abschnitte C und D gilt der am 08.12.2026 abgestimmte Lesesatz (`GET /api/v1/websites/{website}/crawls`, Felder `state`, `trigger`, `progress`, `engine`, `ospider_available`, an der Website `next_crawl_at`, `crawl_interval_days`, `crawl_page_limit`), ergänzt um den Stand der Domain-Bestätigung. |

---

## Entschieden

1. Cloud-Crawls nur auf bestätigte Domains; der Weg läuft über evnxt, kein eigener OpenSpider-Dienst (Nutzer 28.11.2026).
2. Erster Schnitt ist der Upload, Liste und Stand der Cloud-Crawls danach (Nutzer 08.12.2026).
3. Team-Accounts und Cloud-Crawling gehören zu einem gemeinsamen Angebot mit evnxt; ein Team ist das evnxt-Konto (Nutzer 14.12.2026).
4. Ein Upload zählt aufs Paketkontingent, braucht keine Domain-Bestätigung und wird nie wegen der Größe des Crawls gegenüber dem Paket abgelehnt; die Paketgrößen begrenzen nur Cloud-Crawls (Nutzer 14.12.2026).
5. Die Domain-Bestätigung wird in evnxt eingerichtet und geprüft (Nutzer 14.12.2026).
6. Rendering in Cloud-Crawls vorerst ohne Grenze je Paket; bei Bedarf eigene Crawl-Maschine (Nutzer 14.12.2026).
7. Anmeldung für den Upload per API-Schlüssel, im Browser erst mit den Teams; Standardumfang „nur Ergebnisse“, „vollständig“ nur als bewusste Wahl, Cookies und Header-Werte nie (Empfehlung, vom Nutzer am 14.12.2026 übernommen).

## Offene Punkte

Für den Nutzer:
1. **Rechtliche Prüfung**, ob das Senden von Crawl-Inhalten fremder Websites an einen gehosteten Dienst zusätzliche Regeln braucht (übernommen aus `11-teams.md`, Frage d). Betrifft vor allem den Umfang „vollständig“.
2. **Abrechnung der Teams** (Nutzerplätze, Speicher oder beides) und Mischbetrieb mit dem freien Team-Ordner (aus `11-teams.md`, Frage c). Erst für Abschnitt C nötig.
3. **Sichtbarkeit ohne Konto:** Soll „Crawl an evnxt senden…“ auch ohne verbundenes Konto im Menü stehen (so im Entwurf, CLOUD-002) oder erst nach dem Verbinden erscheinen?

Für evnxt (über den Nutzer bzw. die Abstimmung beider Seiten):
4. **Eine Verbindung für alles:** Gilt derselbe Zugang für Upload, KI (AI-200) und DataForSEO (D4S-200), und welcher Scope deckt was?
5. **Einheit des Kontingents** (Uploads je Zeitraum, Seiten, Speicher) und was der Nutzer vor dem Senden dazu sehen soll.
6. **Erneutes Senden:** Zählt ein geänderter Upload desselben Crawls erneut? Ersetzt er den vorigen oder steht er daneben?
7. **Aufbewahrung** der Uploads in evnxt und Löschen durch den Nutzer.
8. **Dienstadresse** und die genaue Form der Annahmen F-1 bis F-10.
