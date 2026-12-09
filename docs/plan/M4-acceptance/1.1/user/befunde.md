# Nutzer-Abnahme 1.1 (M4-A11): Befundliste

Stand 07.12.2026, 11:10 MEZ (Abnahme läuft; ab A4-06 vom Orchestrator per Bildschirmsteuerung am installierten Build geprüft, auf Vorschlag des Nutzers). Build: 1.1.0, Build-Nummer 4226, Commit `fd4a040f` (`build.md`). Rückmeldung des Nutzers, übertragen vom
Orchestrator; keine Fixes in diesem Paket. Ablauf nach `durchklickplan.md`.

**Plattform:** macOS (Haupt-Mac des Nutzers), Hauptfenster 2 558 × 1 406, Einstellungsfenster 880 × 620, Sprache de, Theme dunkel.
Ausgangsstand: Installation aus dem DMG über eine vorhandene 1.0.x. Crawl: eigene Site des Nutzers, auf 150 URLs begrenzt (91 HTML-Seiten).
KI-Anbieter: Anthropic, OpenAI und OpenRouter verbunden (Schlüssel vom Nutzer eingetragen), Aufgaben mit dem Standardmodell (OpenAI); Ollama nicht geprüft.

**Schwere:** Blocker = Hauptpfad unbenutzbar oder Daten gehen ohne Einwilligung hinaus; Hoch = Kriterium oder Hauptfunktion
von 1.1 scheitert; Mittel = Funktion verfälscht oder unzuverlässig, Umgehung möglich; Niedrig = Darstellung, Hinweis, Komfort.

**Auswertung** (M4-A11): Blocker → N-Paket nach Zuschnitt vor M4-G11; übrige Befunde nach Entscheidung des Orchestrators in
1.1.x oder 1.2, jeweils mit Verweis auf die A4-Kennung.

**Screenshots:** _(nur Bilder der eigenen App; Bilder mit Inhalten der Site des Nutzers bleiben lokal beim Orchestrator und
werden unten beschrieben)_.

## Übersicht

| ID | Titel | Schwere | Schritt | Ort | Spec |
|---|---|---|---|---|---|
| A4-01 | Schaltfläche „Übernehmen“ sitzt neben dem Hinweistext statt neben dem Eingabefeld | Niedrig | 3–5 | Einstellungen, Seite „KI“, Reiter „Kosten und Datenschutz“ und „Erweitert“ | 08 AI-011, 06 UI-004 |
| A4-02 | Schaltfläche „Schlüssel speichern“ bricht um, Text ragt über den Rahmen | Niedrig | 4 | Einstellungen, Seite „KI“, Reiter „Konten“ | 08 AI-005 |
| A4-03 | Status „Nicht verbunden“ klebt in der Anbieterliste am Anbieternamen | Niedrig | 4 | Einstellungen, Seite „KI“, Reiter „Konten“ | 08 AI-005, 04 INTEG-001 |
| A4-04 | Reiter der KI-Einstellungen stehen untereinander in einem dunklen Kasten statt als Reiterzeile | Niedrig | 3–5 | Einstellungen, Seite „KI“ | 06 UI-004 |
| A4-05 | Tabelle „Modellwahl je Aufgabe“: Auswahlfelder und Schaltflächen laufen über, Texte überlagern sich | Mittel | 6 | Crawl-Konfiguration, Seite „KI“ | 08 AI-010, 06 UI-004 |
| A4-06 | Hinweis „Nicht zuweisbar“ listet hunderte Modelle als Fließtext; Seite „KI“ wird Dutzende Bildschirme lang | Hoch | 6 | Crawl-Konfiguration, Seite „KI“ | 08 AI-010 |
| A4-07 | „KI-Analyse starten“ sendet nichts: Dialog „Datenfluss bestätigen“ erscheint für Entscheidungsfragen nicht, alle Einträge bleiben `Pending (consent)`, keine Meldung | **Blocker** | 10–12 | Tab „KI-Entscheidungen“ | 08 AI-018, AI-020 |
| A4-08 | „Übernehmen“ gibt keine Rückmeldung | Niedrig | 7 | Einstellungen, Seite „KI“ | 08 AI-011 |
| A4-09 | Dialoge „Kostenvoranschlag“ und „Datenfluss bestätigen“: englische Spaltenköpfe, Tabelle rechts abgeschnitten, 0 Ausgabe-Tokens bei `decision` | Niedrig | 10–11, 18 | Hauptfenster | 08 AI-012, AI-018 |
| A4-10 | Weitere umbrechende bzw. versetzte Schaltflächen („Vorschläge erzeugen…“, „Schlüssel ändern“, Aktionen der Fragenbibliothek, „Filter zurücksetzen“ im KI-Protokoll) | Niedrig | 4, 8, 18, 19 | mehrere | 06 UI-004 |
| A4-11 | „KI-Datenfluss“ im Einstellungsfenster zeigt „Noch keine Daten“ trotz geladenem Crawl mit aktiven Fragen | Mittel | 2, 10 | Einstellungen, Seite „KI“ | 08 AI-018 |
| A4-12 | Kleinigkeiten: Menü „Ansicht“ nennt „Spalten aller Tabellen zurücksetzen“ zweimal; Dateiauswahl „Choose File / no file selected“ englisch | Niedrig | 18, 19 | Menü, Dialog „Vorschläge erzeugen“ | 06 UI-004 |
| A4-13 | Tabelle „Zugriff der KI-Crawler“: elf Spalten im schmalen Bereich, Spaltenköpfe brechen buchstabenweise um | Mittel | 20 | Tab „KI-Suche“ | 08 AI-120, 06 UI-004 |
| A4-14 | KI-Lauf bricht nach wenigen Anfragen mit `Budget exceeded` ab: Reservierung rechnet ohne Cache-Schreibpreis, Ist-Kosten liegen darüber, das Ledger sperrt den Crawl; kein Hinweis | **Blocker** | 12, 16, 17 | Tab „KI-Entscheidungen“ | 08 AI-013 |
| A4-15 | Zahlenfelder formatieren bei jedem Tastendruck um: Schwellwerte und „Budget je Crawl“ lassen sich nicht eintippen | Mittel | 7, 14 | Bereich „KI-Entscheidungen“, Crawl-Konfiguration Seite „KI“ | 08 AI-037, AI-011 |
| A4-16 | Menüs „Bulk-Export“ und „Berichte“ zeigen die KI-Einträge weiter, wenn der Schalter „KI“ aus ist | Mittel | 23 | Menüleiste, Fenster-Menüs | 05 UI-004 |

## Fix-Stand

Stand 09.12.2026, 08:47 MEZ. Die Fixes der ersten Abnahme liegen auf main (Merge `46c3821f` von `int/a11-1207`, Stand `cc133b42`)
und auf `rel/1.1` (`6e36656d`). Geprüft sind sie automatisch (GitHub-CI, UI-Tests, Mini-Gate, Release-Trockenlauf) und am
installierten Build 4237 (Abschnitt „Zweite Abnahme“). Die Fixes der zweiten Abnahme (A4-14 bis A4-16) liegen seit dem
08.12.2026 auf main (Merge `bfe90db0` von `int/a12-1208`) und auf `rel/1.1` (`40a09709`, dritter Kandidat); Stand der Prüfung im
Abschnitt „Dritter Kandidat“. Am installierten Build 4252 sind sie am 09.12.2026 bestätigt (Abschnitt „Dritte Abnahme“).

| ID | Stand | Commit |
|---|---|---|
| A4-01 bis A4-05 | behoben | `d1a6d652` |
| A4-06 | behoben (nicht zuweisbare Modelle eingeklappt) | `095135c7` |
| A4-07 | behoben; Test gegen den Pflicht-Dialog und unabhängige Abnahme | `3164e301`, `63189551`, `d82bc88f` |
| A4-10 | behoben | `21f303df` |
| A4-13 | behoben (Tabellen waagerecht rollbar) | `54493f18` |
| A4-08, A4-09, A4-12 | offen (zweite Abnahme: unverändert), 1.1.x | – |
| A4-11 | am Build 4237 nicht mehr nachvollziehbar (Tabelle erscheint mit geladenem Crawl) | – |
| A4-14 | behoben: Reservierung rechnet mit dem höheren Preis aus Eingabe und Cache-Schreiben, Hinweis bei Sperre in „KI-Entscheidungen“ und „KI-Vorschläge“ (Spec-Nachtrag `2a5188ef`, AI-013); unabhängige Abnahme aus der Spec | `0d7ae15e`, `9ea92fab`, `edc97cec`; Tests `3531b274`, `a759cf95` |
| A4-15 | behoben: Zahlenfelder zeigen beim Tippen den getippten Text, das Schwellwert-Feld ist ein Textfeld mit eigener Formatierung (Spec-Nachtrag `a1dff0e1`, AI-037); unabhängige Abnahme | `704a4eed`, `e2ee7a12`; Test `1392fb55` |
| A4-16 | behoben: Die Menüs „Bulk-Export“ und „Berichte“ folgen dem Schalter „KI“ (Spec-Nachtrag `a1dff0e1`, UI-004); unabhängige Abnahme | `a17070de`; Test `0ac3da23` |

## Dritter Kandidat (`rel/1.1` = `40a09709`)

Stand 09.12.2026, 08:47 MEZ.

- **Nacharbeiten aus der unabhängigen Abnahme:** Der Hinweis bei Sperre liest den Kostenstand selbst (`edc97cec`), weil er sonst
  vom Statusleistenfeld „Kosten“ abhing; das Schwellwert-Feld wurde vom Zahlenfeld zum Textfeld (`e2ee7a12`).
- **Angepasster Test:** Die Abnahme V01c zählte die lokale Leseabfrage `ai.costBudget` als Start eines KI-Laufs. Der Hinweis bei
  Sperre stellt diese Abfrage jetzt selbst; der Test zählt sie nicht mehr mit (`a246c57a`, Ja des Nutzers vom 08.12.2026, K2-63).
- **GitHub-CI** des Integrationsstands: grün (ein macOS-Job brauchte einen Neustart, weil GitHub keinen Runner zuteilte).
- **Release-Trockenlauf** von `rel/1.1`: am 08.12.2026 um 21:26 grün, im vierten Anlauf. Die drei Anläufe davor endeten jeweils
  an einem macOS-Job, dem GitHub keinen Runner zuteilte; ein Testfehler war nicht dabei. Der Build ist signiert und notarisiert.
- **Mini-Gate** (08.12.2026, 15:21 bis 19:42): Format, Clippy, Workspace-Tests, Laufzeitbudgets (Dev und Release), Typecheck,
  Vitest, Bridge und der strenge Lauf der Zeitbudget-Tests grün. Im Playwright-Schritt war ein WebKit-Test rot
  (`e2e/ai-suggestions/suggestions.spec.ts:135`), 1 652 waren grün; die 22 WebKit-Zeitbudget-Tests, die deshalb in diesem
  Schritt nicht liefen, deckt der strenge Lauf ab.
- **Ursache des roten Tests:** Rund 0,6 s nach dem Öffnen eines Crawls trägt der Kopf die Start-URL ins Adressfeld ein. Der
  Hinweis unter dem leeren Feld (06 UI-003) verschwindet dabei, und alles darunter rückt 27 px nach oben. Klickt der Test in
  diesem Moment, trifft er die falsche Tabellenzeile oder ein Klick auf eine Schaltfläche bricht ab. Der Sprung besteht so seit
  1.0; die Fixes haben nur die Zeitlage der Testschritte verschoben. Wiederholungsläufe auf dem Mac mini: 4 von 360 rot mit dem
  Frontend des zweiten Kandidaten, 7 von 390 mit dem des dritten; mit einer zusätzlichen Wartebedingung nach dem Öffnen des
  Crawls 100 von 100 grün. In der GitHub-CI fällt der Test nicht auf, weil sie rote Tests einmal wiederholt, das Mini-Gate nicht.
- **Entscheidung des Nutzers vom 09.12.2026:** Der Wackler hält 1.1 nicht auf und wird danach behoben (Wartebedingung in den
  E2E-Tests, die einen Crawl öffnen; Layoutsprung im Kopf). Bis dahin gilt er als benannter Wackler.
- **Dritte Abnahme:** am 09.12.2026 am installierten Build 4252 ohne neuen Befund (nächster Abschnitt). Offen ist die Freigabe
  des Nutzers.

## Dritte Abnahme (Build 4252)

Stand 09.12.2026, 08:47 MEZ. Build 1.1.0, Build-Nummer 4252, Commit `40a09709` (`build.md`), am 09.12.2026 aus dem DMG nach
„Programme“ installiert (Build 4237 ersetzt und beiseitegelegt). Der Orchestrator hat die Punkte der Befunde A4-14 bis A4-16
zwischen 08:40 und 08:46 per Bildschirmsteuerung am installierten Build durchgeklickt (Freigabe des Nutzers,
Hintergrundsteuerung), mit echtem Anbieter (OpenAI, Standardmodell), einem neuen Crawl der Site des Nutzers (150 URLs,
90 HTML-Seiten, drei Systemfragen, Budget 1 USD) und dem gesperrten Crawl der zweiten Abnahme. Daten der Crawl-Dateien wurden
über den MCP-Server der App gelesen (`sql_query`).

**Ergebnis: A4-14, A4-15 und A4-16 sind am Build behoben; kein neuer Befund.** Die übrigen Schritte des Durchklickplans wurden
nicht wiederholt (Stand der zweiten Abnahme); A4-08, A4-09 und A4-12 bleiben für 1.1.x offen.

**Kosten:** 0,0331 USD (neuer Crawl) + 0,0182 USD (Fortsetzung des gesperrten Crawls) = 0,0513 USD; mit den ersten beiden
Abnahmen unter 0,10 USD von erlaubten 2 USD.

| Befund | Geprüft | Ergebnis |
|---|---|---|
| A4-14 | Neuer Crawl, „KI-Analyse starten“ → „Kostenvoranschlag“ (266 Einträge, erwartet 0,0333 USD) → „Starten“ | in Ordnung: 266 von 266 Anfragen erfolgreich, kein `Budget exceeded`, keine Überschreitung einer Reservierung (0 von 266), obwohl der Anbieter 55 247 Cache-Schreib-Tokens abrechnete; Kosten 0,0331 USD bei 0,0521 USD Reservierung; Feld „Kosten: 0,0331 / 1,0000 USD“ |
| A4-14 | Gesperrter Crawl der zweiten Abnahme geöffnet | in Ordnung: In „KI-Entscheidungen“ und „KI-Vorschläge“ steht bei den Schaltflächen „Eine Antwort hat ihre Reservierung überschritten. Bezahlte Anfragen starten erst wieder, wenn ein Budget erhöht wird.“ |
| A4-14 | Derselbe Crawl: „Budget erhöhen und fortsetzen“ mit unverändertem Budget, danach mit erhöhtem Budget (0,60 → 1,00 USD) | in Ordnung: Ohne Erhöhung geht keine Anfrage hinaus, der Hinweis bleibt. Nach der Erhöhung verschwindet der Hinweis, die 162 Einträge `Budget exceeded` laufen durch (162 von 162 erfolgreich, keine Überschreitung einer Reservierung, 0,0182 USD) |
| A4-15 | „Budget je Crawl“ zeichenweise getippt: leer, „1“, „1,“, „1,0“, „1,00“, Feld verlassen | in Ordnung: Das Feld zeigt jeweils den getippten Text; leer erscheint „Bitte einen Betrag in USD eingeben, z. B. 1,00.“; beim Verlassen steht „1,0000“ |
| A4-15 | Schwellwert „AI Soft 404: true ab“ zeichenweise getippt: leer, „0“, „0,“, „0,2“, Enter, Feld verlassen | in Ordnung: getippter Text bleibt stehen, der Schieberegler folgt, beim Verlassen steht „0,20“; danach auf 0,50 zurückgestellt; keine neue Anfrage |
| A4-15 | „Bestätigung verlangen ab“ (Einstellungen) zeichenweise getippt: „0“, „0,“, „0,2“, „0,25“ | in Ordnung: getippter Text bleibt stehen; nicht übernommen, Wert wieder 0 |
| A4-16 | Schalter „KI“ aus, Menüs gelesen; Schalter an, Menüs gelesen | in Ordnung: Bei ausgeschaltetem Schalter fehlen in „Bulk-Export“ die Gruppen „KI“, „KI-Entscheidungen“, „KI-Vorschläge“ und in „Berichte“ der Eintrag „KI“; KI-Tabs, Feld „Kosten“ und Einstellungsseite „KI“ verschwinden. Nach dem Einschalten ist alles wieder da; keine neue Anfrage (Zahl der Anfragen und Läufe in der Crawl-Datei unverändert) |

### Beobachtungen ohne eigene Kennung (Planrunde nach 1.1)

- Bei der Fortsetzung des gesperrten Crawls lagen die Ist-Kosten (0,0182 USD) über dem oberen Wert des Kostenvoranschlags
  (0,0144 / 0,0160 / 0,0175 USD). Der Voranschlag rechnet weiter mit dem Eingabepreis (Nachtrag AI-013); die Reservierungen
  reichten. Beim neuen Crawl traf der Voranschlag (0,0333 erwartet, 0,0331 Ist).
- „Erhöhen und fortsetzen“ ohne höheren Wert: Der Kostenvoranschlag erscheint mit Sperr-Hinweis, „Starten“ bleibt aktiv und
  endet ohne Anfrage und ohne eigene Meldung (wie in der zweiten Abnahme).
- Im gesperrten Crawl zeigte die Crawl-Konfiguration als „Budget je Crawl“ 0,5000 USD, die Statusleiste 1,0000 USD (Budget war
  in der zweiten Abnahme über den Dialog erhöht worden). Nach „OK“ in der Konfiguration galt der dort stehende Wert.
- Nach dem Neustart der App stand die Crawl-Konfiguration der Sitzung auf Werkseinstellungen (keine Frage aktiv, Budget
  5 USD, URL-Grenze 5 000 000); die Einwilligung in den Datenfluss galt weiter, vor dem Lauf erschien nur der Kostenvoranschlag.
- „Bestätigung verlangen ab“: Nach dem Verlassen des Felds blieb der getippte Text „0“ stehen; ob „Übernehmen“ ihn formatiert,
  wurde nicht geprüft.

## Befunde des Nutzers nach der Freigabe (09.12.2026, Build 4252)

Der Nutzer hat nach dem Go für 1.1.0 am installierten Build weitergearbeitet und drei Punkte gemeldet. Keiner hält 1.1.0
auf (Entscheidung des Nutzers vom 09.12.2026: „Fix in 1.1.1“ für A4-17); alle drei gehen in das Fix-Paket für 1.1.1.

| Befund | Beobachtung | Ursache | Festlegung |
|---|---|---|---|
| A4-17 | Die Startseite der Test-Site erhält `AI Page Type = category` (0,98) statt `homepage`; unter 89 klassifizierten Seiten kein `homepage` | Wortlaut der Bibliotheksfrage `page-type` 1.0.0: „Judge this page on its own … a page that lists several products or posts is a category page“ | 08 AI-050, Nachtrag 09.12.2026: Startseite hat Vorrang, Frage Version 1.1.0 |
| A4-18 | Meldung „Export abgeschlossen.“ unten rechts: „Ordner öffnen“ ist rechts abgeschnitten, die Schaltfläche „Schließen“ liegt außerhalb des Fensters; die Meldung schließt sich nicht von selbst | Der Text der Meldung darf nicht schrumpfen (`.os-banner-text` ohne `min-width: 0`), ein langer Pfad ohne Umbruchstelle schiebt Aktion und „Schließen“ aus der Meldung | 06 OUT-006, Nachtrag 09.12.2026: alles innerhalb der Meldung, Pfad umbricht, Erfolgsmeldung schließt nach 10 s |
| A4-19 | Tab „KI-Vorschläge“: „Einklappen“ blendet nur den Inhalt des Prüfbereichs aus, die Spalte bleibt fast so breit wie vorher; die Breite lässt sich nicht ändern | Eingeklappt bleibt die Kopfzeile mit Überschrift und zwei Schaltflächen stehen (`flex-basis: auto`) | 08 AI-076, Nachtrag 09.12.2026: eingeklappt höchstens 48 px, Zustand gemerkt. Ziehbarer Trenner für die tab-eigenen Bereiche: Planrunde |

**Live-Gegenprobe zu A4-17 (09.12.2026, 10:03–10:10, Ja des Nutzers vom selben Tag):** Der neue Wortlaut lief als
Benutzerfrage `page-type-probe` über die installierte App (Decisions API, `gpt-6-luna`) auf zwei Crawls, neben der
Systemfrage 1.0.0.

| Crawl | Seiten | Startseite alt → neu | übrige Seiten |
|---|---|---|---|
| Test-Site (Crawl vom 08.12.2026) | 89 | `category` 0,98 → `homepage` 0,91 | 88 von 88 unverändert (49 `product`, 38 `category`, 1 `article`) |
| openspider.de (Crawl vom 09.12.2026) | 18 | `homepage` 0,95 → `homepage` 1,00; `/en/`: `product` 0,89 → `homepage` 0,97 | 15 von 16 unverändert; `/en/beta/`: `product` 0,94 → `landing` 0,70 |

Kosten: 0,0137 USD (89 Anfragen) und 0,0067 USD (54 Anfragen, darin auch die drei Systemfragen), zusammen 0,0203 USD. Die
Benutzerfrage steht nur in der Sitzung der App, nicht im Standardprofil. Nebenbeobachtung für die Planrunde: „Neuer Crawl“
setzt die Sitzung auf das Standardprofil zurück; eine in der Sitzung angelegte Benutzerfrage ist danach ohne Hinweis weg.

## Zweite Abnahme (Build 4237)

Stand 08.12.2026, 09:30 MEZ. Build 1.1.0, Build-Nummer 4237, Commit `6e36656d` (`build.md`), aus dem DMG nach „Programme“ installiert
(Build 4226 ersetzt). Der Orchestrator hat die Schritte am 08.12. ab 08:20 per Bildschirmsteuerung am installierten Build
durchgeklickt (Freigabe des Nutzers, Hintergrundsteuerung), mit echtem Anbieter (OpenAI, Standardmodell) und zwei Crawls der Site
des Nutzers (je 150 URLs). Daten der Crawl-Datei wurden über den MCP-Server der App gelesen (`sql_query`, `query_urls`,
`crawl_overview`).

**Ergebnis: ein neuer Blocker (A4-14) und zwei neue Befunde mittlerer Schwere (A4-15, A4-16). Der Build 4237 ist kein
Veröffentlichungskandidat.** Die Befunde der ersten Abnahme sind bis auf A4-08, A4-09 und A4-12 behoben.

**Kosten:** 0,0152 USD (Crawl 1, Entscheidungsfragen) + 0,0097 USD (Crawl 2, Vorschläge) = 0,0249 USD; mit der ersten Abnahme
unter 0,04 USD von erlaubten 2 USD.

### Befunde der ersten Abnahme am Build

| ID | Ergebnis am installierten Build |
|---|---|
| A4-01, A4-03, A4-04, A4-05, A4-06, A4-10, A4-13 | behoben |
| A4-02 | behoben laut Layout-Test; am Build nicht eigens angesehen (Schlüssel waren schon hinterlegt) |
| A4-07 | behoben: Dialog „Datenfluss bestätigen“ erscheint für die Entscheidungsfragen, danach gehen Anfragen an den Anbieter hinaus |
| A4-08 | weiter offen: „Übernehmen“ gibt keine Rückmeldung |
| A4-09 | weiter offen: englische Spaltenköpfe, Tabellen rechts abgeschnitten (auch im Reiter „KI-Datenfluss“) |
| A4-11 | nicht mehr nachvollziehbar: Die Tabelle erscheint mit geladenem Crawl und erteilter Einwilligung |
| A4-12 | weiter offen: „Spalten aller Tabellen zurücksetzen“ zweimal im Menü „Ansicht“; „Choose File / no file selected“ englisch |

### Schritte

| Schritt | Ergebnis |
|---|---|
| 1 | in Ordnung: Start, Schalter „KI“ an, nirgends „Vorschau“ |
| 5–9 | in Ordnung (Einstellungen, Modellwahl, Budget, Fragenbibliothek, Feld „Kosten“); Tippen in „Budget je Crawl“ siehe A4-15 |
| 10–11 | in Ordnung: „Datenfluss bestätigen“ (Aufgabe `decision`), dann „Kostenvoranschlag“ (269 Einträge) |
| 12 | **Blocker A4-14:** 94 von 269 Anfragen gesendet, 175 Einträge `Budget exceeded` bei 0,0136 von 1,00 USD |
| 13 | nicht geprüft (Fenstergröße 1 024 × 640 lässt sich im Hintergrund nicht einstellen) |
| 14 | Schwellwert wirkt sofort auf Spalte und Filter (18 URLs `AI Soft 404: True` bei 0,00, wieder 0 bei 0,50), keine neue Anfrage; Meldung „Wert muss zwischen 0 und 1 liegen.“ erscheint. Tippen ins Feld: **A4-15** |
| 15 | in Ordnung: Detail-Tab „KI-Entscheidungen“ zeigt je Frage Wert, Status, Quelle, Modell, Version und die Verteilung. Menü „Bulk-Export → KI-Entscheidungen: Alle Antworten“ vorhanden; die Datei selbst nicht geprüft (Dateidialog) |
| 16–17 | Budgetwert greift sofort; „Budget erhöhen und fortsetzen“ läuft an, wird aber durch A4-14 nach 13 weiteren Anfragen wieder gesperrt |
| 18 | in Ordnung: Dialog „Vorschläge erzeugen“ (89 URLs), Kostenvoranschlag (0,0232 / 0,0309 / 0,0386 USD), Lauf mit 90 Anfragen, 0,0097 USD, keine Überschreitung der Reservierung; während des Laufs „Ein KI-Lauf läuft gerade.“ und gesperrte Schaltfläche. Der Weg über das Kontextmenü ist nicht geprüft |
| 18a | in Ordnung: „Übernehmen“ → Prüfstatus „Übernommen“ mit übernommenem Wert; „Bearbeiten“ prüft beim Tippen (Zeichen, Pixel, Verstöße, SERP-Vorschau „gekürzt: ja“); „Bearbeitet übernehmen“ mit Verstößen speichert mit Warnung, Prüfstatus „Bearbeitet“; „Ablehnen“ → „Abgelehnt“. In der Crawl-Datei stehen `accepted` (Herkunft `ai`, Kandidat 1, 54 Zeichen, 491 px), `edited` (99 Zeichen, 894 px, Verstöße `length>60`, `pixel_width>561`) und `rejected`. Export „Accepted Suggestions“ als Datei nicht geprüft (Dateidialog) |
| 19 | in Ordnung: KI-Protokoll mit einer Zeile je Anfrage; Summe der Protokollkosten gleich dem Feld „Kosten“ (Crawl 1: 15.227 µUSD, Crawl 2: 9.704 µUSD). Filter und Export des Protokolls nicht geprüft |
| 20–21 | in Ordnung: „Zugriff auswerten“ (lokal), Tabelle lesbar; Bericht „KI: Zugriff der KI-Crawler“; „llms.txt prüfen“ mit zwei Zeilen und Filter „llms.txt fehlt (1)“ |
| 22 | nicht geprüft (Ollama, optional) |
| 23 | Schalter aus → KI-Tabs, Feld „Kosten“, Einstellungsseite „KI“ und „Ansicht → KI-Protokoll“ verschwinden sofort; Tab „Internal“ ohne KI-Spalten. **A4-16:** Die KI-Einträge in „Bulk-Export“ und „Berichte“ bleiben |
| 24 | in Ordnung: Schalter an → alles wieder da, keine neue Anfrage |
| 25 | in Ordnung: `crawl_overview` zeigt die KI-Abschnitte nur bei eingeschaltetem Schalter; MCP und CLI siehe unten |

MCP und CLI (in der Nacht geprüft): `openspider mcp` meldet Version 1.1.0 und mit allen Werkzeugklassen 17 Werkzeuge (mit den
Einstellungen des Nutzers 15, mit `--read-only` 10); keines löst KI-Fragen oder Vorschläge aus. `openspider --help` nennt keine
KI-Optionen.

### Beobachtungen ohne eigene Kennung (Planrunde nach 1.1)

- Im gesperrten Crawl zeigt der Kostenvoranschlag den Sperr-Hinweis, „Starten“ bleibt aber aktiv.
- Vor „Vorschläge erzeugen“ erschien am 08.12. kein „Datenfluss bestätigen“; vermutlich gilt die Einwilligung vom 07.12. weiter.
- Detail-Tab „KI-Entscheidungen“: Wahrscheinlichkeiten mit Punkt („0.02“), sehr hohe Liste; bei einer URL ohne Antworten leere
  Felder statt eines Hinweises.
- Bereich „Vorschläge prüfen“: Die Plakette „gültig“ steht unter dem Auswahlknopf, „Zurücksetzen“ bricht in eine zweite Zeile;
  in der Crawl-Datei steht der Status gemischt als `Valid`, `valid` und `invalid`.
- KI-Protokoll: Zeiten in UTC, Tabelle breiter als der Dialog, „Schließen“ reagierte einmal nicht auf den Klick (Escape ging).
- KI-Suche: Zeitstempel in UTC/ISO; Leerzustand „Noch keine Daten. Starte einen Crawl oder öffne eine Crawl-Datei.“ trotz
  geladenem Crawl.
- Die Sperre nach einer einzigen Überschreitung der Reservierung ist hart (ein Ausreißer stoppt den ganzen Crawl); ob ein
  Korrekturfaktor je Frage sinnvoll ist, klärt die Planrunde.

### Offen für die Hand des Nutzers

Exportdateien (Bulk-Export „KI-Entscheidungen: Alle Antworten“, „Accepted Suggestions“, KI-Protokoll), die Kontextmenü-Einträge,
das Layout bei 1 024 × 640 (Schritt 13) und optional Ollama (Schritt 22).

## Einzelbefunde

### A4-01 Schaltfläche „Übernehmen“ sitzt neben dem Hinweistext statt neben dem Eingabefeld

- **Schritt:** KI-Einstellungen (Schritte 3–5)
- **Beobachtet:** Bei „Bestätigung verlangen ab (USD erwarteter Kosten)“ und bei den vier Feldern „Gleichzeitige Anfragen an …“ steht „Übernehmen“ rechts unten auf Höhe des Hinweistextes, nicht auf Höhe des Eingabefelds. Die Eingabefelder im Reiter „Erweitert“ sind unterschiedlich breit (Breite folgt der Länge der Beschriftung), die Schaltflächen stehen dadurch versetzt. Nutzer: „noch nicht wirklich schön gelöst, gerade der Übernehmen-Button hängt ein wenig in der Luft“.
- **Erwartet:** Schaltfläche in einer Zeile mit dem Eingabefeld, Felder gleich breit, Hinweistext darunter.
- **Umgebung:** macOS, de, dunkel; Einstellungsfenster, Seite „KI“.
- **Screenshot:** zwei Bilder der eigenen App (Reiter „Kosten und Datenschutz“, Reiter „Erweitert“), beim Orchestrator.
- **Ursache (Orchestrator):** `.os-ai-row` in `apps/desktop/src/features/ai/settings/ai.css` richtet Feld und Schaltfläche an der Unterkante aus; das Feld enthält Beschriftung, Eingabe und Hinweis, die Unterkante ist also der Hinweis.

### A4-02 Schaltfläche „Schlüssel speichern“ bricht um, Text ragt über den Rahmen

- **Schritt:** 4 (Konto verbinden)
- **Beobachtet:** Neben dem Feld „API-Schlüssel Anthropic“ steht „Schlüssel speichern“ zweizeilig in einer Schaltfläche mit fester Höhe; der Text ragt oben und unten über den Rahmen. Nutzer: „sieht auch defekt aus“.
- **Erwartet:** Einzeilige Schaltfläche in einer Zeile mit dem Eingabefeld.
- **Umgebung:** macOS, de, dunkel; Einstellungsfenster, Reiter „Konten“, Anbieter Anthropic, kein Schlüssel hinterlegt.
- **Screenshot:** ein Bild der eigenen App, beim Orchestrator.
- **Ursache (Orchestrator):** dieselbe Zeile `.os-ai-row`; die Schaltfläche darf schrumpfen und umbrechen, `.os-btn` hat eine feste Höhe.

### A4-03 Status „Nicht verbunden“ klebt in der Anbieterliste am Anbieternamen

- **Schritt:** 4 (Konto verbinden)
- **Beobachtet:** Die Anbieterliste zeigt „AnthropicNicht verbunden“, „OpenAINicht verbunden“, „OpenRouterNicht verbunden“, „OllamaNicht verbunden“ ohne Abstand oder Zeilenwechsel.
- **Erwartet:** Anbietername, darunter der Status in gedämpfter Schrift, wie im Dialog „API-Zugriff“.
- **Umgebung:** macOS, de, dunkel; Einstellungsfenster, Reiter „Konten“, direkt nach dem Start geöffnet (Dialog „API-Zugriff“ vorher nicht geöffnet).
- **Screenshot:** ein Bild der eigenen App, beim Orchestrator.
- **Ursache (Orchestrator):** Die Liste nutzt die Klassen `os-integ-entry*` und `os-integ-layout`; deren Stylesheet `features/integrations/integrations.css` lädt nur das Hauptfenster (über `features/integrations/index.ts`); das Einstellungsfenster ist ein eigener Einstiegspunkt (`settings.html`), und `AiAccounts.tsx` importiert das Stylesheet nicht. Der vorhandene E2E-Test prüft Texte und axe, keine Anordnung.

### A4-04 Reiter der KI-Einstellungen stehen untereinander in einem dunklen Kasten

- **Schritt:** KI-Einstellungen (Schritte 3–5)
- **Beobachtet:** „Kosten und Datenschutz“, „KI-Datenfluss“, „Erweitert“ und „Konten“ stehen als Spalte in einem dunklen Kasten über dem Inhalt, mit Markierung am linken Rand. Vom Orchestrator in den Bildern zu A4-01 bis A4-03 bemerkt, vom Nutzer nicht eigens genannt.
- **Erwartet:** Eine waagerechte Reiterzeile über dem Inhalt (die Komponente ist als waagerechte Reiterleiste angelegt).
- **Umgebung:** macOS, de, dunkel; Einstellungsfenster, Seite „KI“.
- **Screenshot:** die drei Bilder zu A4-01 bis A4-03.
- **Ursache (Orchestrator):** Die Regeln für die senkrechte Abschnittsliste des Einstellungsfensters (`.os-tabs-vertical .os-tablist` in `ui.css`, `.os-settings-tabs .os-tablist` in `settings.css`) sind Nachfahren-Selektoren und greifen auch für die eingebettete Reiterleiste der Seite „KI“.

### A4-05 Tabelle „Modellwahl je Aufgabe“: Auswahlfelder und Schaltflächen laufen über

- **Schritt:** 6 (Modellwahl)
- **Beobachtet:** In der Spalte „Modell“ steht der gewählte Wert („Standard (openai · gpt-6-luna (decisions))“) dreizeilig in einem Auswahlfeld mit fester Höhe und überlagert die Beschriftung darüber und die Schaltfläche „Modelle für decision durchsuchen“ darunter; diese Schaltfläche bricht ebenfalls um. In der Spalte „Ersatzliste“ sind die Modellnamen auf vier bis fünf Zeilen umbrochen. Die Spalten „Status“ und die Schaltfläche zum Zurücksetzen sind im Bild nicht zu sehen. Die Aufgaben stehen mit ihren technischen Namen da (`decision`, `suggest-title`, `suggest-meta`). Nutzer: „das sieht auch sehr kaputt aus“.
- **Erwartet:** Lesbare Tabelle: Auswahlfelder einzeilig (abgeschnitten mit Auslassungszeichen, voller Text in der Liste), keine Überlagerung, alle Spalten erreichbar.
- **Umgebung:** macOS, de, dunkel; Dialog „Crawl-Konfiguration“, Seite „KI“, Profil „Aktuelle Sitzung“, Fensterbreite ca. 1 030 px.
- **Screenshot:** ein Bild der eigenen App, beim Orchestrator.
- **Ursache (Orchestrator):** Sieben Spalten teilen sich die Breite des Dialogs (`TaskTable.tsx`, `.os-ai-table`); die Auswahlfelder (`.os-select-button`, feste Höhe) und Werkzeug-Schaltflächen dürfen schrumpfen und umbrechen. Die technischen Aufgabennamen kommen direkt aus `row.task`.

### A4-06 Hinweis „Nicht zuweisbar“ listet hunderte Modelle als Fließtext

- **Schritt:** 6 (Modellwahl), mit drei verbundenen Konten (14, 105 und 431 Modelle)
- **Beobachtet:** In der Spalte „Modell“ jeder Aufgabenzeile steht „Nicht zuweisbar: …“ mit allen nicht zuweisbaren Modellen der verbundenen Konten als Fließtext in der schmalen Zelle. Die Seite „KI“ wird Dutzende Bildschirme lang; „Crawl-Budget“, „Optimierungsvorschläge“ und „KI-Fragen“ darunter sind nur durch langes Rollen erreichbar. Der Nutzer hat dieselbe Stelle gesehen und ein Bild geschickt.
- **Erwartet:** Kurzer Hinweis (Anzahl), Liste auf Wunsch aufklappbar oder nur in der Modellsuche.
- **Umgebung:** macOS, de, dunkel; Dialog „Crawl-Konfiguration“, Profil „Aktuelle Sitzung“.
- **Screenshot:** Bilder der eigenen App beim Orchestrator (enthalten Modellnamen aus dem Konto des Nutzers, bleiben lokal).
- **Ursache (Orchestrator):** `TaskTable.tsx` rendert alle `unassignable(row)` in einen Absatz (`ai-task-unassignable`).
- **Nebenbeobachtung, vom Nutzer zu bewerten:** In der Liste stehen auch gängige Modelle des verbundenen Anbieters mit „(text, structured_output)“ als fehlender Fähigkeit. Ob das stimmt (Katalog kennt das Modell nicht) oder ein Fehler ist, ist noch nicht geprüft.

### A4-07 „KI-Analyse starten“ sendet nichts, Einwilligungsdialog fehlt (Blocker)

- **Schritt:** 10 bis 12
- **Beobachtet:** Nach dem Crawl (Schalter „KI-Fragen automatisch während des Crawls ausführen“ an, drei Systemfragen aktiv, Modell der Aufgabe `decision` = Standard) öffnet „KI-Analyse starten“ sofort den „Kostenvoranschlag“ (269 Einträge, ca. 0,03 USD, „Executable: ja“). Der Dialog „Datenfluss bestätigen“ erscheint nicht. Nach „Starten“ schließt der Dialog, sonst passiert nichts: keine Meldung, Feld „Kosten“ bleibt 0,0000, KI-Protokoll leer („Keine Protokollzeilen für diese Auswahl.“), Spalten leer. Zweimal versucht, gleiches Ergebnis. In der Crawl-Datei stehen die Läufe mit Bestätigung und einer Dauer von rund 35 ms, 269 Einträge `Pending (consent)`, 4 `Skipped (scope)`, keine Anfrage.
- **Erwartet:** Dialog „Datenfluss bestätigen“ vor dem Kostenvoranschlag (08 AI-018), danach laufen die Fragen; bleibt ein Lauf ohne Einwilligung stehen, eine Meldung.
- **Gegenprobe:** Für Vorschläge (Tab „KI-Vorschläge“ → „Vorschläge erzeugen…“) erscheint „Datenfluss bestätigen“ (Aufgabe `suggest-title`), danach der Kostenvoranschlag, und der Lauf sendet Anfragen. Der Fehler betrifft also die Entscheidungsfragen.
- **Umgebung:** macOS, de; Crawl mit 91 HTML-Seiten, Bestätigungsschwelle 0, Budget 1 USD.
- **Ursache (Analyse-Agent, nur gelesen, 11:10):** Der Lauf nimmt die Systemfragen aus der mitgelieferten Bibliothek und verlangt die Einwilligung für `(Anbieter, decision, Felder der Frage)` (`crates/os-ai/src/policy/guard.rs`). `ai.consentStatus` kennt diese Felder nicht: `profile_question_fields` (`crates/os-app/src/commands/ai_consent.rs`) liest nur Fragen aus dem Profil, und die Quelle für die Bibliothek (`library_fields` in `ai_run.rs`) liefert seit dem 27.11. immer eine leere Liste. Ohne Zeile gibt es keine Anfrage, die Oberfläche überspringt den Dialog. Zweiter Fehler gleicher Art: `inputs` in Objektform (mit `max_chars` bzw. `required`) werden für eigene Fragen nicht gelesen; eine Kopie einer Systemfrage bekommt eine zu kleine Feldmenge bestätigt und bleibt ebenfalls auf `Pending (consent)`.
- **Warum kein Test es fing:** Die Tests nutzen eigene Profilfragen mit Text-`inputs`, schreiben die Einwilligung direkt ins Gate oder melden eine Feldquelle nur im Test an; zwei Playwright-Specs nehmen einen fehlenden Dialog ausdrücklich hin.
- **Fix:** Paket `fix/a11-consent` (Bauer) und unabhängiger Test `test/a11-consent` aus der Spec, gestartet 11:12.
- **Nebenfrage 0 Ausgabe-Tokens (A4-09):** laut Analyse so gewollt (Aufgabe läuft über die Decisions-Schnittstelle, Voranschlag rechnet dafür fest mit 0 Ausgabe-Tokens).

### A4-08 „Übernehmen“ gibt keine Rückmeldung

- **Schritt:** 7
- **Beobachtet:** Nach „Übernehmen“ bei „Bestätigung verlangen ab“ ändert sich nichts Sichtbares; der eingegebene Wert „0“ bleibt stehen und wird erst nach einem Reiterwechsel als „0,0000“ gezeigt. Der Wert ist gespeichert.
- **Erwartet:** Kurze Bestätigung („Gespeichert“) wie beim Feld „Server-URL“ des Ollama-Kontos, oder sofortige Formatierung.

### A4-09 Dialoge „Kostenvoranschlag“ und „Datenfluss bestätigen“

- **Schritt:** 10, 11, 18
- **Beobachtet:** Die Spaltenköpfe sind englisch („Task“, „Model“, „Items“, „Cached“, „Est. Input Tokens“, „Est. Cost (low/expected/high)“, „Executable“ bzw. „Fields Sent“, „Max Chars“, „Training Use (per provider)“), der übrige Dialog ist deutsch. Im Dialog „Datenfluss bestätigen“ ist die Tabelle rechts abgeschnitten (Spalte „Training Use“ nur teilweise sichtbar). Für `decision` nennt der Voranschlag 0 geschätzte Ausgabe-Tokens.
- **Erwartet:** Vom Nutzer zu bewerten (Frage zu Schritt 10: verständlich?). Falls die englischen Köpfe gewollt sind (gleich dem Export), mindestens die abgeschnittene Tabelle beheben.

### A4-10 Weitere umbrechende bzw. versetzte Schaltflächen

- **Beobachtet:** Gleiches Muster wie A4-01/A4-02 an weiteren Stellen: „Vorschläge erzeugen…“ im Kopf des Bereichs „Vorschläge prüfen“ (zweizeilig, ragt über den Rahmen), „Schlüssel ändern“ im Reiter „Konten“, die vier Aktionen je Zeile der Fragenbibliothek (ungleichmäßig umbrochen), „Filter zurücksetzen“ im KI-Protokoll (hängt unter dem Feld „Bis“ neben dem Hinweistext).
- **Erwartet:** Schaltflächen einzeilig und an ihrem Feld ausgerichtet.

### A4-11 „KI-Datenfluss“ im Einstellungsfenster bleibt leer

- **Beobachtet:** Einstellungen → KI → „KI-Datenfluss“ zeigt „Schwärzung personenbezogener Daten: an“ und darunter „Noch keine Daten. Starte einen Crawl oder öffne eine Crawl-Datei.“ – vor dem Crawl und auch danach, mit drei aktiven Fragen und verbundenen Konten.
- **Erwartet:** Die Übersicht der Aufgaben mit Anbieter, Modell, Host und Feldern (08 AI-018). Hängt vermutlich mit A4-07 zusammen.

### A4-12 Kleinigkeiten

- Menü „Ansicht“: „Spalten aller Tabellen zurücksetzen“ steht zweimal.
- Dialog „Vorschläge erzeugen“: Die Dateiauswahl für Fokus-Begriffe zeigt „Choose File“ und „no file selected“ (Systemsteuerelement, englisch).
- Hinweis zum Plan: Die Seite „KI“ der Crawl-Konfiguration steht als eigener Eintrag unten in der Navigation, nicht unter „Spider“.

### A4-13 Tabelle „Zugriff der KI-Crawler“ unlesbar

- **Schritt:** 20
- **Beobachtet:** Im Bereich „KI-Suche“ rechts neben der Tabelle steht die Tabelle „Zugriff der KI-Crawler“ mit elf Spalten in rund 570 px Breite. Die Spaltenköpfe brechen buchstabenweise um („Hostn/ame“, „Z/u/g/r/i/f/f“, „G/e/s/p/e/r/r/t/%“), die Zellen ebenfalls. Der Zeitpunkt steht als „Ausgewertet: 2026-12-07T10:00:47.440Z“ (UTC, ISO) statt in Ortszeit.
- **Erwartet:** Lesbare Tabelle (Mindestbreiten, waagerechtes Rollen im Bereich), Zeitangabe wie sonst in der Oberfläche.
- **Funktion:** Die Auswertung selbst ist da (Token-Auswahl, „Zugriff auswerten“, Zeilen je Host und Token); es gehen dabei keine KI-Anfragen hinaus.

### A4-14 KI-Lauf bricht mit `Budget exceeded` ab (Blocker)

- **Schritt:** 12, 16, 17 (zweite Abnahme, Build 4237)
- **Beobachtet:** Nach „Datenfluss bestätigen“ und „Starten“ gehen 94 von 269 Anfragen hinaus; die übrigen 175 Einträge stehen auf `Budget exceeded`, obwohl erst 0,0136 von 1,00 USD verbraucht sind. Im Bereich „KI-Entscheidungen“ steht kein Hinweis. Nach „Budget erhöhen und fortsetzen“ läuft der Lauf an und wird nach 13 weiteren Anfragen wieder gesperrt.
- **Erwartet:** Der Lauf arbeitet alle Einträge ab, solange das Budget reicht; ist der Crawl gesperrt, steht das bei den Schaltflächen des Laufs.
- **Umgebung:** macOS, de; Crawl mit 91 HTML-Seiten, drei Systemfragen, OpenAI-Standardmodell, Budget 1 USD.
- **Ursache (Orchestrator, aus der Crawl-Datei und dem Code):** Die Reservierung rechnet die geschätzten Eingabe-Tokens (× 1,25) zum Eingabepreis. Der Anbieter rechnet Tokens, die er in den Prompt-Cache schreibt, zum höheren Cache-Schreibpreis ab (hier 0,125 statt 0,10 USD je 1 Mio. Tokens). Bei Anfragen mit großem Cache-Schreibanteil liegen die Ist-Kosten über der Reservierung (`over_reservation`), und das Ledger sperrt dann den ganzen Crawl (08 AI-013).
- **Warum kein Test es fing:** Die Testpreise und der Mock-Anbieter kennen keinen Cache-Schreibpreis und melden keine Cache-Schreib-Tokens; der Fall tritt nur mit einem echten Anbieter auf. Die erste Abnahme kam wegen A4-07 nicht bis zu diesem Schritt.
- **Fix:** Spec-Nachtrag vom 08.12.2026 unter AI-013 (`2a5188ef`): Die Reservierung nimmt das Maximum aus Eingabe- und Cache-Schreibpreis; Voranschlag und Ist-Kosten bleiben; Hinweis bei Sperre in „KI-Entscheidungen“ und „KI-Vorschläge“. Paket `fix/a12-reserve` (Bauer) und unabhängiger Test `fix/a12-reserve-tests` aus der Spec.

### A4-15 Zahlenfelder formatieren bei jedem Tastendruck um

- **Schritt:** 7, 14 (zweite Abnahme)
- **Beobachtet:** Im Schwellwert-Feld („AI Soft 404: true ab“) wird der Wert nach jedem Tastendruck auf zwei Nachkommastellen gesetzt: „0,2“ endet als 0,00; „1“, „,“, „5“ ergibt 1,00, dann 0,00, dann 0,01. Einstellbar ist der Wert nur über den Schieberegler. Im Feld „Budget je Crawl“ wird aus „1,00“ der Text „1,0000,00“.
- **Erwartet:** Das Feld zeigt beim Tippen den getippten Text; geprüft, übernommen und formatiert wird beim Verlassen oder mit Enter.
- **Ursache (Orchestrator):** `Slider` in `features/ai/decisions/DecisionsPanel.tsx` hält den Entwurf als Zahl und rendert ihn formatiert zurück; `UsdField` in `features/ai/settings/PolicyBudget.tsx` setzt den Text nach jeder gültigen Eingabe aus dem formatierten Wert neu.
- **Warum kein Test es fing:** Die Playwright-Tests setzen den Wert mit `fill()` in einem Zug; zeichenweises Tippen kam nicht vor.
- **Fix:** Spec-Nachtrag vom 08.12.2026 unter AI-037 (`a1dff0e1`). Paket `fix/a12-ui` und unabhängiger Test `fix/a12-ui-tests`.

### A4-16 KI-Einträge in „Bulk-Export“ und „Berichte“ bleiben bei ausgeschaltetem Schalter

- **Schritt:** 23 (zweite Abnahme)
- **Beobachtet:** Nach dem Ausschalten des Schalters „KI“ zeigt „Bulk-Export“ weiter die Gruppen „KI“, „KI-Entscheidungen“ und „KI-Vorschläge“ und „Berichte“ weiter „KI“; „KI-Entscheidungen: Alle Antworten“ öffnet den Dialog „Exportoptionen“ (abgebrochen, keine Datei geschrieben).
- **Erwartet:** Die Menüs folgen dem Schalter sofort, ohne Neustart und ohne Datenänderung (05 UI-004).
- **Ursache (Orchestrator):** Der Kern filtert den Exportkatalog nach dem Schalter. `features/export/ExportHost.tsx` lädt den Katalog aber nur neu, wenn sich die Zählerstände des Crawls ändern; nach einem Schalterwechsel bleibt der alte Katalog im Menü.
- **Fix:** Spec-Nachtrag vom 08.12.2026 unter UI-004 (`a1dff0e1`). Paket `fix/a12-ui` und unabhängiger Test `fix/a12-ui-tests`.

### Geprüft und in Ordnung (erste Abnahme, Orchestrator, Stand 07.12. 11:10)

- Schritt 1: Schalter „KI“ unter Einstellungen → Allgemein, eingeschaltet, mit Hinweistext; nirgends „Vorschau“. (Der Dialog „Neu in OpenSpider 1.1.0“ war bei der Installation aus dem DMG nicht zu prüfen.)
- Schritt 2: Genau drei KI-Tabs unter „Benutzerdefiniert“ („KI-Entscheidungen“, „KI-Vorschläge“, „KI-Suche“).
- Schritt 4: Drei Konten „Verbunden“ mit Modellanzahl; vom Schlüssel sind nur die letzten vier Zeichen sichtbar. Der Fehlerfall mit falschem Schlüssel wurde nicht geprüft (der Orchestrator gibt keine Schlüssel ein).
- Schritt 7: Budget je Crawl und Bestätigungsschwelle werden übernommen; Teilbudgets nur für `decision`, `suggest-title`, `suggest-meta`; Warnschwelle 80.
- Schritt 8: Fünf Systemfragen, schreibgeschützt; nach dem Aktivieren „Aktive Fragen: 3“. Editor für eigene Fragen nicht geprüft.
- Schritt 9: Feld „Kosten: 0,0000 / 1,0000 USD“ in der Statusleiste; während des Crawls kein Dialog, keine Anfrage, Einträge `Pending (consent)`.
- Schritt 18/18a (über die Schaltfläche im Tab, nicht über das Kontextmenü): „Vorschläge erzeugen“ → „Datenfluss bestätigen“ → „Kostenvoranschlag“ (89 Einträge, erwartet 0,0309 USD) → Lauf mit 89 Anfragen in 24 s, tatsächliche Kosten 0,0096 USD; Bereich „Vorschläge prüfen“ mit Kandidaten, Zeichen, Pixelbreite, „gültig“/„ungültig“ mit Grund, SERP-Vorschau; „Übernehmen“ und „Ablehnen“ wirken. „Bearbeiten“ und der Export wurden nicht geprüft.
- Schritt 23/24: Schalter aus → Bereich „KI“ der Einstellungen, KI-Tabs und Feld „Kosten“ verschwinden sofort; Schalter an → alles wieder da. Exporte bei ausgeschaltetem Schalter nicht geprüft.
- Nicht geprüft: Schritte 5, 12 bis 17 (hängen an A4-07), 19 (Protokoll mit Zeilen), 21, 22 (Ollama), 25 (MCP).

## Antworten auf die Fragen im Plan

| Schritt | Frage | Antwort des Nutzers |
|---|---|---|
| 6 | Modellwahl mit nicht wählbaren Modellen verständlich? | |
| 8 | JSON-Ansicht für eigene Fragen brauchbar? | |
| 10 | Dialog „Datenfluss bestätigen“ verständlich? | |
| 13 | Geteilte Breite von Tabelle und Bereich „KI-Entscheidungen“ brauchbar, auch bei 1 024 × 640? | |
| 18/18a | Ablauf und Qualität der Title-/Meta-Vorschläge brauchbar? | |
| 2, 20, 21 | Ist irgendwo ein Platzhalter sichtbar (leerer Tab, leerer Filter, Bericht nur mit Kopfzeile)? | |
| Abschluss | Gesamteindruck, Blocker für den 07.12.2026? | |
