# Nutzer-Abnahme 1.1 (M4-A11): Durchklickplan

Termin: Sonntag, 06.12.2026. Dauer: höchstens 45 Minuten (Ollama optional, dann 42 Minuten ohne). Build: siehe `build.md`.
Grundlage: Umfang von Release 1.1 (`docs/plan/M4.md`, Abschnitt 1.5), Spec 08 (AI-070, Nachtrag K4-105) und 05 UI-004 (Nachträge K4-19,
K4-106), 10 AGENT-042 (Nachtrag K4-104). Die erwarteten Beschriftungen stammen aus den Sprachdateien des Zweigs `int/w6h-1201`.

**So den Plan benutzen:** Die Schritte der Reihe nach durchklicken. Jeder Schritt nennt, was zu tun ist, und unter
**Erwartet**, was passieren soll. Weicht etwas ab oder wirkt es unbrauchbar, in der Zeile **Befund** kurz notieren (wo, was,
was erwartet, Fenstergröße, Sprache); der Orchestrator überträgt es als A4-nn nach `befunde.md`. Wo ein Schritt eine Frage
stellt („wirkt das brauchbar?“), ist eine kurze Einschätzung gewünscht, auch wenn alles funktioniert.

**Vorbereitung (vor dem Start der Uhr):**

- Ein eigener API-Schlüssel für Anthropic, OpenAI oder OpenRouter mit wenigen USD Guthaben. Die Abnahme setzt voraus, dass
  der Schlüssel in der App hinterlegt wird (nicht über Umgebungsvariablen).
- Eine eigene, kleine Website (am besten 50 bis 200 URLs, mit mindestens einer Weiterleitung oder `noindex`-Seite).
- Optional: Ollama läuft lokal mit mindestens einem geladenen Modell (für Schritt 22).
- Claude Code oder Claude Desktop installiert (für Schritt 25).
- Sprache Deutsch, Fenster normal groß (etwa 1 500 × 1 000); für Schritt 13 zusätzlich einmal 1 024 × 640.

| Block | Schritte | Minuten |
|---|---|---|
| A Installation bzw. Update, nichts wird gesendet | 1–3 | 5 |
| B Konto verbinden | 4–5 | 4 |
| C Modell, Budget, Fragen | 6–8 | 5 |
| D Crawl, Einwilligung, Kostenvoranschlag | 9–11 | 7 |
| E Ergebnisse und Schwellwerte im Tab „KI-Entscheidungen“ | 12–15 | 5 |
| F Wiederholen und Budget | 16–17 | 3 |
| G Title-/Meta-Vorschläge erzeugen, prüfen, übernehmen, exportieren | 18–18a | 6 |
| H KI-Protokoll | 19 | 2 |
| I KI-Suche | 20–21 | 2 |
| J Ollama (optional) | 22 | 3 |
| K Schalter aus | 23–24 | 2 |
| L MCP mit Claude | 25 | 1 + Wartezeit |
| **Summe** | | **45** |

## A Installation bzw. Update – Schalter an, nichts wird gesendet (5 min)

1. **Update von 1.0.4** (bevorzugt; alternativ neue Installation): In 1.0.4 Hilfe → „Nach Updates suchen“ bzw. den Build
   aus `build.md` installieren, App starten.
   - **Erwartet:** Der Dialog „Neu in OpenSpider 1.1.0“ zeigt die Notes (deutscher Teil). Unter Einstellungen → Allgemein steht
     der Schalter „KI“, eingeschaltet, mit dem Hinweis „Blendet die KI-Funktionen ein. …“. Nirgends steht „Vorschau“ oder
     „(Vorschau)“ für die KI.
   - **Befund:** A4-__
2. Einstellungen durchsehen: Bereich „KI“ mit den Reitern „Kosten und Datenschutz“, „KI-Datenfluss“, „Erweitert“, „Konten“.
   Im Hauptfenster in der Navigation „Benutzerdefiniert ▾“ öffnen.
   - **Erwartet:** Genau drei KI-Tabs stehen unter „Benutzerdefiniert“: „KI-Entscheidungen“, „KI-Vorschläge“ und „KI-Suche“
     (kein Tab „KI“). Unter Konfiguration → Spider gibt es die Seite „KI“. Es ist kein Platzhalter sichtbar: kein Eintrag
     „folgt in einer späteren Version“, kein leerer Tab, keine Funktion ohne Wirkung.
   - **Befund:** A4-__
3. **Nichts wird gesendet:** Ohne Konto einen kurzen Crawl der eigenen Site starten (oder einen gespeicherten Crawl öffnen),
   danach Ansicht → „KI-Protokoll“ öffnen.
   - **Erwartet:** Der Crawl läuft wie in 1.0.4. Das KI-Protokoll hat keine Zeilen („Keine Protokollzeilen für diese
     Auswahl.“). In der Statusleiste steht kein Feld „Kosten“ (es ist noch keine Frage aktiv). Der Tab „KI-Entscheidungen“ zeigt
     „Keine aktiven Fragen. Fragen in der Fragenbibliothek aktivieren.“
   - **Befund:** A4-__

## B Konto mit eigenem Schlüssel verbinden (4 min)

4. Einstellungen → KI → „Konten“ → Anbieter wählen, Schlüssel in „API-Schlüssel <Anbieter>“ einfügen, „Schlüssel merken“
   gesetzt lassen, „Schlüssel speichern“, dann „Verbinden“.
   - **Erwartet:** Zustand „Verbunden“, „<n> Modelle verfügbar“; bei OpenRouter zusätzlich der Kontostand. Vom Schlüssel sind
     nur die letzten vier Zeichen sichtbar („Schlüssel …1234 im Schlüsselbund“). Ein falscher Schlüssel (testweise ein
     Zeichen ändern) ergibt eine Fehlermeldung ohne den Schlüssel im Text.
   - **Befund:** A4-__
5. Konfiguration → „API-Zugriff“ öffnen.
   - **Erwartet:** Im Abschnitt „KI“ steht dasselbe Konto mit demselben Zustand.
   - **Befund:** A4-__

## C Modellwahl, Budget, Fragen (5 min)

6. Konfiguration → Spider → KI → „Modellwahl je Aufgabe“: Für die Aufgabe der Entscheidungsfragen prüfen, welches Modell gilt.
   Gehört der Standard nicht zum verbundenen Anbieter, über „Modelle für … durchsuchen“ ein Modell des verbundenen Anbieters
   wählen.
   - **Erwartet:** Die Modellliste zeigt Modelle des verbundenen Kontos mit Preisen; nicht geeignete Modelle sind als „Nicht
     wählbar – es fehlt: …“ markiert. Die Tabelle „Modellwahl je Aufgabe“ und die Teilbudgets nennen nur Aufgaben, die in 1.1
     etwas tun (Entscheidungsfragen, Title- und Meta-Vorschläge). Verständlich?
   - **Befund:** A4-__
7. Auf derselben Seite unter „Crawl-Budget bezahlter APIs“ das „Budget je Crawl (USD)“ auf 1,00 setzen. Danach Einstellungen →
   KI → „Kosten und Datenschutz“: „Bestätigung verlangen ab“ auf 0 setzen und „Übernehmen“; prüfen, dass „Personenbezogene
   Daten vor dem Senden schwärzen“ an ist.
   - **Erwartet:** Beide Werte werden übernommen. Teilbudgets und Warnschwelle (80) sind sichtbar.
   - **Befund:** A4-__
8. Konfiguration → Spider → KI → Abschnitt „KI-Fragen“ → „Fragenbibliothek öffnen …“. Im Reiter „System“ „AI Page Type“,
   „AI Soft 404“ und „AI Title Matches Content“ aktivieren. Kurz im Reiter „Benutzer“ „Neue Frage …“ öffnen und ein
   ungültiges JSON eintippen (z. B. `{"id": "X"}`), dann abbrechen.
   - **Erwartet:** Fünf Systemfragen, schreibgeschützt. Nach dem Aktivieren „Aktive Fragen: 3“. Der Editor meldet Fehler mit
     Feldangabe während der Eingabe. Wirkt die JSON-Ansicht für eigene Fragen brauchbar?
   - **Befund:** A4-__

## D Crawl der eigenen Site, Einwilligung, Kostenvoranschlag (7 min)

9. Neuen Crawl der eigenen Site starten. Im Tab „KI-Entscheidungen“ ist „KI-Fragen automatisch während des Crawls ausführen“ an.
   Während des Crawls Statusleiste und KI-Protokoll ansehen.
   - **Erwartet:** Das Feld „Kosten: 0,… / 1,… USD“ erscheint in der Statusleiste. Da noch keine Einwilligung vorliegt, sendet
     der Crawl nichts: Die Spalten „… Status“ zeigen `Pending (consent)`, das KI-Protokoll bleibt leer. Es erscheint während
     des Crawls kein Dialog. (Falls doch ein Dialog kommt oder Anfragen hinausgehen: Befund.)
   - **Befund:** A4-__
10. Nach dem Crawl-Ende im Tab „KI-Entscheidungen“ „KI-Analyse starten“.
    - **Erwartet:** Dialog „Datenfluss bestätigen“ mit je Aufgabe Anbieter, Modell, Host und den gesendeten Feldern (z. B.
      Seitentext bis 3.000 Zeichen für „AI Soft 404“), Stand der Schwärzung „an“, Angaben zu Training und Speicherung beim
      Anbieter. Verständlich? „Bestätigen“.
    - **Befund:** A4-__
11. Danach erscheint der „Kostenvoranschlag“ (Schwelle 0).
    - **Erwartet:** Abschnitt „KI“ mit Modell, Einträgen, davon im Cache, geschätzten Tokens und Kosten; „Summe (niedrig /
      erwartet / hoch)“, „Crawl-Budget“ 1,00, „Verbrauch“, „Restbudget“. Die Beträge wirken plausibel für die Größe der Site.
      „Starten“.
    - **Befund:** A4-__

## E Ergebnisse und Schwellwerte im Tab „KI-Entscheidungen“ (5 min)

12. Lauf beobachten, bis er endet.
    - **Erwartet:** Das Feld „Kosten“ steigt; die Einträge wechseln von `Pending (consent)` zu `Success`; Weiterleitungen,
      `noindex`- und Fehlerseiten tragen `Skipped (scope)`. Kein Eintrag bleibt ohne Grund offen.
    - **Befund:** A4-__
13. **Layout:** Tabelle und Bereich „KI-Entscheidungen“ (Schwellwerte, Meldungen, Leiste „KI-Lauf“) teilen sich die Breite.
    Einmal bei normaler Fenstergröße und einmal bei 1 024 × 640 ansehen, im Bereich scrollen, in der Tabelle nach rechts
    scrollen.
    - **Erwartet:** Der Bereich nimmt höchstens die Hälfte der Breite ein und scrollt für sich; die erste Datenzeile der
      Tabelle bleibt anklickbar. **Frage: Wirkt die geteilte Breite brauchbar, auch im kleinen Fenster?**
    - **Befund:** A4-__
14. Schwellwerte: Bei „AI Soft 404: true ab“ 0,5 auf 0,2 ändern, dann einen ungültigen Wert (1,5) eingeben.
    - **Erwartet:** Spalte „AI Soft 404“ und die Filterzähler (`AI Soft 404: True` / `False` / `Uncertain`) ändern sich
      sofort; im KI-Protokoll kommen keine neuen Zeilen hinzu. 1,5 ergibt „Wert muss zwischen 0 und 1 liegen.“ am Feld und
      wird nicht gespeichert. Wert wieder auf 0,5 setzen.
    - **Befund:** A4-__
15. Eine Zeile wählen, im Detailbereich den Tab „KI-Entscheidungen“ öffnen. Danach Bulk-Export → KI-Entscheidungen →
    „Alle Antworten“ exportieren und die CSV öffnen.
    - **Erwartet:** Detail zeigt je Frage Wert, Status, Quelle, Modell, Version und die Verteilung als Balken. Die CSV hat die
      Spalten `Address, Question ID, Question Version, Type, Value, Probability, Score, Confidence, Source, Model, Status` und
      eine Zeile je URL und Frage.
    - **Befund:** A4-__

## F Fehlgeschlagene erneut, Budget erhöhen (3 min)

16. Budget knapp machen: Konfiguration → Spider → KI → „Budget je Crawl (USD)“ auf den bisherigen Verbrauch plus 0,01 setzen,
    in der Fragenbibliothek zusätzlich „AI Meta Description Matches Content“ aktivieren, „KI-Analyse starten“, Dialoge
    bestätigen.
    - **Erwartet:** Einige Einträge der neuen Frage tragen `Budget exceeded` (greift der geänderte Wert für den geöffneten
      Crawl nicht, als Befund notieren); der Lauf endet ohne Absturz, der Crawl bleibt
      unverändert. Der Filter „Fehler“ enthält genau diese Einträge.
    - **Befund:** A4-__
17. „Budget erhöhen und fortsetzen …“ wählen, 1,00 eingeben, „Erhöhen und fortsetzen“. Danach Rechtsklick auf eine Zeile:
    „KI → Fehlgeschlagene erneut anfragen“ ansehen (nicht unbedingt ausführen).
    - **Erwartet:** Nur die Einträge mit `Budget exceeded` werden gesendet (KI-Protokoll: neue Zeilen nur für diese); danach
      `Success`. Das Kontextmenü zeigt „KI → Fehlgeschlagene erneut anfragen“, „KI → Refusals erneut versuchen“ und „KI →
      Refusals mit anderem Modell erneut versuchen …“. Während eines Laufs ist „Stoppen“ bedienbar.
    - **Befund:** A4-__

## G Title-/Meta-Vorschläge erzeugen, prüfen, übernehmen, exportieren (6 min)

18. **Erzeugen:** Im Tab „Seitentitel“ zwei, drei URLs markieren, Rechtsklick → „KI → Vorschläge für markierte URLs
    erzeugen…“. Im Dialog „Vorschläge erzeugen“ die Elemente „Seitentitel“ und „Meta-Beschreibung“ ansehen, den
    Geltungsbereich zwischen „Markierte URLs (n)“, „Standard (Problemfilter)“ und „Alle indexierbaren“ wechseln, dann
    „Markierte URLs“ lassen und „Weiter“. Danach im Tab „KI-Vorschläge“ zusätzlich die Schaltfläche „Vorschläge erzeugen…“
    öffnen und wieder „Abbrechen“.
    - **Erwartet:** Der Eintrag wechselt in den Tab „KI-Vorschläge“ und öffnet den Dialog mit „Markierte URLs“ vorbelegt. Die
      Anzeige „<n> URLs · <m> Einträge“ ändert sich mit Geltungsbereich und Elementen; „Segment“ erscheint nur, wenn das Profil
      Segmente hat. Nach „Weiter“ fragt „Datenfluss bestätigen“ nach der Einwilligung für genau die gewählten Elemente (Felder prüfen), danach
      erscheint der „Kostenvoranschlag“ (Schwelle 0) mit dem Geltungsbereich des Dialogs; nach „Starten“ läuft der Lauf, und
      „Stoppen“ in der Leiste „KI-Lauf“ (Tab „KI-Entscheidungen“) wäre bedienbar. Ohne Markierung ist der Kontextmenüeintrag
      ausgegraut („Keine URLs markiert.“); während eines laufenden Crawls sind Eintrag und Schaltfläche ausgegraut.
    - **Befund:** A4-__
18a. **Prüfen, übernehmen, exportieren:** Im Tab „KI-Vorschläge“ eine URL wählen. Einen Kandidaten „Übernehmen“, bei einer
    zweiten URL „Bearbeiten“, den Text ändern und „Bearbeitet übernehmen“, bei einer dritten „Ablehnen“. Danach Bulk-Export →
    KI-Vorschläge → „Accepted Suggestions“ exportieren und die CSV öffnen.
    - **Erwartet:** Der Bereich „Vorschläge prüfen“ zeigt „Aktueller Wert“, Kandidaten mit Zeichen und Pixelbreite, „gültig“
      bzw. „ungültig“ mit Grund und die „SERP-Vorschau des gewählten Kandidaten“; beim Bearbeiten läuft die Prüfung während der
      Eingabe. Die Filter „Übernommen“ und „Abgelehnt“ zählen mit. Die CSV enthält genau die übernommenen und bearbeiteten
      Werte mit aktuellem und neuem Wert. Wirken Qualität der Vorschläge und Ablauf brauchbar?
    - **Befund:** A4-__

## H KI-Protokoll öffnen und filtern (2 min)

19. Ansicht → „KI-Protokoll“: Filter „Status“ auf `Success`, „Modell“ auf das verwendete Modell, „Von“/„Bis“ auf das heutige
    Datum (JJJJ-MM-TT); danach „Filter zurücksetzen“. „Exportieren …“ ausführen. Im Bereich „KI-Cache“ die Zahlen ansehen.
    - **Erwartet:** Je Anfrage eine Zeile mit Aufgabe, Modell, Tokens, Kosten und Status; Summenzeilen je Aufgabe und Modell
      und „Gesamt“; die Gesamtkosten passen zum Feld „Kosten“. Der Export „Anfrageprotokoll“ enthält alle Zeilen ohne Filter.
      Der KI-Cache zeigt Einträge, Treffer und Größe.
    - **Befund:** A4-__

## I KI-Suche (2 min)

20. Tab „KI-Suche“: Tabelle „Zugriff der KI-Crawler“ ansehen (die Crawl-Analyse hat sie schon gefüllt), dann „Zugriff
    auswerten“.
    - **Erwartet:** Je Host und Token Betreiber, Kategorie, greifende Gruppe und Regel, Zugriff („Erlaubt“, „Teilweise
      gesperrt“, „Gesperrt“ …). Es gehen dabei keine Anfragen hinaus. Berichte → KI → „Zugriff der KI-Crawler“ exportiert die
      Tabelle. Unter Berichte → KI steht kein Bericht, der nur eine Kopfzeile liefert (kein Platzhalter).
    - **Befund:** A4-__
21. „llms.txt prüfen“ wählen.
    - **Erwartet:** Je internem Host eine Zeile für `/llms.txt` und `/llms-full.txt` (geprüft, fehlt …); fehlt die Datei, ist das
      kein Fehler. Die Filter „llms.txt fehlt“, „Ungültige llms.txt“, „llms.txt mit defekten Links“ und „llms.txt verlinkt
      nicht indexierbare Seiten“ zeigen passende Zahlen. Der Tab hat keine weiteren, leeren Filter (kein Platzhalter).
    - **Befund:** A4-__

## J Ollama lokal (optional, 3 min)

22. Einstellungen → KI → Konten → Ollama: „Server-URL“ (Standard `http://localhost:11434`), „Verbinden“. Dann in der
    Modellwahl für die Entscheidungsfragen ein Ollama-Modell wählen, einen kleinen Crawl (z. B. 20 URLs) mit einer aktiven
    Frage, danach „KI-Analyse starten“.
    - **Erwartet:** Liste der lokalen Modelle. Der Dialog „Datenfluss bestätigen“ erscheint erneut, diesmal für Ollama mit dem
      lokalen Host. Die Einträge enden mit `Success`, die Kosten bleiben 0. Antwortzeit pro Seite notieren.
    - **Befund:** A4-__

## K Schalter aus = keine KI in App und Export (2 min)

23. Einstellungen → Allgemein → „KI“ ausschalten, ohne Neustart ins Hauptfenster wechseln. Im Crawl aus Block D den Tab
    „Intern“ exportieren und Berichte → „Crawl-Übersicht“ erzeugen.
    - **Erwartet:** Die drei KI-Tabs, der Bereich „KI“ in den Einstellungen, die Seite „KI“ der Konfiguration, Ansicht →
      „KI-Protokoll“ und das Feld „Kosten“ verschwinden sofort. Der Export von „Intern“ enthält keine KI-Spalte, „Crawl-Übersicht“
      keinen KI-Tab.
    - **Befund:** A4-__
24. Schalter wieder einschalten.
    - **Erwartet:** Tabs, Ergebnisse und Einstellungen sind unverändert wieder da; nichts wurde neu angefragt.
    - **Befund:** A4-__

## L MCP mit Claude (1 min plus Wartezeit)

25. Menü MCP → „Mit Claude Code verbinden…“ bzw. „Mit Claude Desktop verbinden…“, neue Sitzung starten. Claude fragen:
    „Welche OpenSpider-Werkzeuge hast du?“ und „Zeig mir die Übersicht des letzten Crawls“. Dann in der App den Schalter
    „KI“ aus, dieselbe Übersicht erneut abfragen, Schalter wieder an.
    - **Erwartet:** 17 Werkzeuge wie in 1.0.4, keines davon löst KI-Fragen oder Vorschläge aus. Mit Schalter an enthält die Übersicht
      (`crawl_overview`) den Tab „AI Decisions“ (über MCP englisch benannt) mit den Antworten; mit Schalter aus fehlen die KI-Tabs, ohne Neustart des
      Servers. Optional: `openspider --help` im Terminal nennt keine KI-Optionen.
    - **Befund:** A4-__

## Abschluss

- Gesamteindruck in zwei, drei Sätzen: Ist die KI für eine erste Veröffentlichung verständlich und vertrauenswürdig genug?
- Blocker für die Veröffentlichung am 07.12.2026? _(ja/nein, welche A4-nn)_
