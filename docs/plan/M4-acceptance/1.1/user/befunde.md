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

## Fix-Stand

Stand 08.12.2026, 03:20 MEZ. Die Fixes liegen auf main (Merge `46c3821f` von `int/a11-1207`, Stand `cc133b42`) und auf `rel/1.1`
(`6e36656d`). Geprüft sind sie automatisch (GitHub-CI, UI-Tests, Mini-Gate, Release-Trockenlauf) und am Release-Stand in WebKit
angesehen; das Durchklicken am installierten Build 4237 steht aus (Abschnitt „Zweite Abnahme“).

| ID | Stand | Commit |
|---|---|---|
| A4-01 bis A4-05 | behoben | `d1a6d652` |
| A4-06 | behoben (nicht zuweisbare Modelle eingeklappt) | `095135c7` |
| A4-07 | behoben; Test gegen den Pflicht-Dialog und unabhängige Abnahme | `3164e301`, `63189551`, `d82bc88f` |
| A4-10 | behoben | `21f303df` |
| A4-13 | behoben (Tabellen waagerecht rollbar) | `54493f18` |
| A4-08, A4-09, A4-11, A4-12 | offen; werden bei der zweiten Abnahme neu bewertet, sonst 1.1.x | – |

## Zweite Abnahme (Build 4237)

Stand 08.12.2026, 03:20 MEZ. Build 1.1.0, Build-Nummer 4237, Commit `6e36656d` (`build.md`), aus dem DMG nach „Programme“ installiert
(Build 4226 ersetzt). Der Orchestrator sollte die Schritte in der Nacht per Bildschirmsteuerung durchklicken. Die Freigabe dafür war
verfallen und ließ sich ohne den Nutzer nicht erneuern; **das Durchklicken am installierten Build ist deshalb offen.** Ersatzweise
geprüft:

1. **Oberfläche am Release-Stand in WebKit.** Auf dem Mac mini (Baum gleich `6e36656d` bis auf das Datum im Changelog) liefen
   `e2e/ai-accounts/layout.spec.ts` und `e2e/ai-run/d05.spec.ts` gegen die Bridge, 9 von 9 grün; an den geprüften Stellen wurden
   Bilder geschrieben und angesehen. Das ist dieselbe Oberfläche wie im Build, aber im Test-Browser, mit Test-Anbietern und ohne
   echte Schlüssel.
2. **MCP und CLI am installierten Build** (Schritt 25, ohne den Teil „Schalter aus“): `openspider mcp` meldet Version 1.1.0 und mit
   allen Werkzeugklassen 17 Werkzeuge (mit den Einstellungen des Nutzers 15, mit `--read-only` 10); keines löst KI-Fragen oder
   Vorschläge aus. `crawl_overview` für den Crawl der ersten Abnahme enthält „AI Decisions“, „AI Suggestions“ und „AI Search“.
   `openspider --help` nennt keine KI-Optionen.

| ID | Ergebnis | Beleg |
|---|---|---|
| A4-01 | behoben: „Übernehmen“ in einer Zeile mit dem Feld, Felder unter „Erweitert“ gleich breit, Hinweis darunter | Bild (WebKit) |
| A4-02 | behoben laut Layout-Test; nicht im Bild gesehen | Test |
| A4-03 | behoben: Status in gedämpfter Schrift unter dem Anbieternamen | Bild (WebKit) |
| A4-04 | behoben: waagerechte Reiterzeile | Bild (WebKit) |
| A4-05 | behoben bei 1 030 × 700: Auswahlfelder einzeilig mit Auslassungszeichen, keine Überlagerung, letzte Spalte durch Rollen erreichbar | Bilder (WebKit) |
| A4-06 | behoben: „4 Modelle nicht zuweisbar“ eingeklappt, Liste auf Wunsch aufklappbar | Bild (WebKit) |
| A4-07 | behoben im Test: Für eine Systemfrage erscheint „Datenfluss bestätigen“ (Aufgabe `decision`, Felder Title, H1, Page Text), danach kein `Pending (consent)`. Der Lauf mit echtem Anbieter am installierten Build ist offen. | Bild (WebKit), Test |
| A4-10 | behoben laut Layout-Test; nicht im Bild gesehen | Test |
| A4-13 | behoben: Tabelle „Zugriff der KI-Crawler“ lesbar, einzeilige Köpfe, waagerecht rollbar | Bilder (WebKit) |
| A4-09 | weiter offen: Im Dialog „Datenfluss bestätigen“ ist die Spalte „Training Use“ rechts abgeschnitten, Spaltenköpfe englisch | Bild (WebKit) |
| A4-08, A4-11, A4-12 | nicht neu bewertet (nur am installierten Build prüfbar) | – |

Offen für das Durchklicken am installierten Build: Start und Dialog „Neu in OpenSpider 1.1.0“, Schritte 5, 10 bis 17 mit echtem
Anbieter (Kostengrenze 2 USD gesamt, 1 USD je Crawl), 18a (Bearbeiten, Export), 19, 21, 23 (Exporte bei ausgeschaltetem Schalter),
25 (Schalter aus), dazu A4-08, A4-11 und A4-12.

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

### Geprüft und in Ordnung (Orchestrator, Stand 11:10)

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
