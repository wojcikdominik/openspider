# Offene Spec-Fragen nach Welle 5 (K11, U01, D01, V01)

Stand 27.11.2026 (Planer). Quellen: Bauer- und Abnahmeberichte `k11.md`, `k11-tests.md`, `u01.md`, `u01-tests.md`,
`d01.md`, `d01-tests.md`, `v01.md`, `v01-tests.md` (gelesen aus `int/w5d` = `866242fe`), `docs/plan/M4.md`,
`docs/plan/M4-packages.json`, `docs/plan/M4-reports/n01-auflagen.md`, `docs/spec/08-ai.md`, `10-agent-interface.md`,
`04-custom-integrations.md` (Stand `main` = `fda6f861`; Spec und Plan sind auf `int/w5d` identisch) sowie die
Platzhalter `git grep -n "wartet auf M4-" int/w5d -- crates apps` (103 Treffer). Stichproben im Code von `int/w5d`
sind mit Datei und Zeile genannt.

Kennungen K4-26 … K4-53 setzen Abschnitt 7 von `M4.md` fort (letzte vergebene Nummer dort: K4-25). Sie sind
Vorschläge; in Abschnitt 7 trägt sie der Orchestrator mit seiner Entscheidung ein. Auflagen, die keine Entscheidung
brauchen, stehen in `n01-auflagen.md` (B11 ff., C7 ff., D5, E8 ff.).

Die Spec ist in diesem Auftrag **nicht** geändert worden: Ein reiner Widerspruch innerhalb der Spec, der sich ohne
Entscheidung aus dem Text auflösen ließe, ist nicht gefunden worden. Die beiden Kandidaten (K4-26 Spec gegen Bestand der
Crawl-Datei, K4-40 Exportnamen gegen Filternamen) brauchen beide eine Wahl.

## Übersicht

Status: **offen** = braucht eine Entscheidung; **geklärt (Spec)** = die Spec beantwortet die Frage eindeutig, es fehlt nur
die Umsetzung; **entschieden, Nachtrag fehlt** = der Orchestrator hat am 27.11.2026 entschieden (`v01-tests.md`,
„Entscheidungen“), die Spec trägt es noch nicht.

| Kennung | Thema | Status | Paket | blockiert D05 |
|---|---|---|---|---|
| K4-26 | Quelle von `html_lang` und `structured_data_types` nach dem Crawl | **entschieden 27.11.: (a)** | D05 | nein mehr (war ja) |
| K4-27 | Ort der erteilten Kostenbestätigung über einen Neustart | **entschieden 27.11.: (a)** | D05 | nein mehr (war ja) |
| K4-28 | D05 bricht `acceptance_f02_ai_ipc.rs` (Datei nicht in `owns`) | **entschieden 27.11.: (a)** | D05 | nein mehr (war ja) |
| K4-29 | Kontingentsperre je KI-Lauf: Adapter-Instanzen | geklärt (Spec) | D05 | nein (Auflage E8) |
| K4-30 | Platzhalter für 1.1-Kriterien, die auf Welle-6-Pakete warten | **entschieden 27.11.: (a)** | D03, D02, Planer | nein |
| K4-31 | Bedeutung des Filters `Open` (AI Suggestions) | **entschieden 28.11.: (b)**, Nachtrag eingetragen (08 AI-070) | N01 (C2) | nein |
| K4-32 | Kennzeichen „vorläufig“ nach Stoppen und anderen Laufenden | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-071) | N01 (C2) | nein |
| K4-33 | Umfang des Nachlaufs (Stufe 2): Lauf oder ganze Datei | **entschieden 28.11.: (c)**, Nachtrag eingetragen (08 AI-071) | N01 (C2) | nein |
| K4-34 | Fehlende Spalten in `0006` für Vorschläge | **entschieden 28.11.: (a)**, Auflage freigegeben (N01 B15) | N01 (nach D05) | nein |
| K4-35 | Optionen von `SuggestionConfig` (Profil oder Laufargument) | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-070) | N01 | nein |
| K4-36 | `usage` wird über `guard::execute` bei Ausgabegrenze nicht verbucht | geklärt (Spec) | N01 | nein (Auflage B11) |
| K4-37 | `Refusal Reason` leer über `guard::execute` | geklärt (Spec) | N01 | nein (Auflage B12) |
| K4-38 | Zell-Tooltip der Statuszelle in der generischen Tabelle | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-020) | N01 oder D02 | nein |
| K4-39 | Prüfbereich der Vorschläge als eigene React-Wurzel (Tabellenbereich) | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-076) | N01 | nein |
| K4-40 | Exportnamen „AI Suggestions: Accepted/All“ kollidieren mit Tab-Exporten | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-076) | Spec | nein |
| K4-41 | Pfad der Golden-Dateien von KI-Paketen | **entschieden 28.11.: (a)**, Auflage freigegeben (N01 B17, E9) | N01, D02, D03 | nein |
| K4-42 | Formelschutz der Vorschlagsexporte immer an | entschieden, Nachtrag eingetragen 27.11. | Spec | nein |
| K4-43 | AI-075: wie zählen Cache-Treffer der Reparaturrunden | entschieden, Nachtrag eingetragen 27.11. | Spec | nein |
| K4-44 | Format von `duplicate_of:` (volle Adresse) | entschieden, Nachtrag eingetragen 27.11. | Spec | nein |
| K4-45 | AI-030: sind `scope` und `thresholds` optional | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-030) | D03, D04 | nein |
| K4-46 | Teilbudgets je Aufgabentyp (AI-013) ohne Oberfläche | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-013) | N01 | nein |
| K4-47 | Antwortschema der Vorschläge liegt im Code statt unter `resources/ai/schemas/` | geklärt (Spec) | N01 | nein (Auflage B13) |
| K4-48 | Geltungsbereich der Vorschläge nur innerhalb von S | geklärt (Spec) | – | nein |
| K4-49 | Heartbeat in der Zukunft gilt unbegrenzt als aktuell | geklärt (Spec) | – | nein |
| K4-50 | Kostenvoranschlag der Vorschläge ohne Reparaturrunden | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-012) | N01 (C2) | nein |
| K4-51 | Antwort mit mehr als n Kandidaten | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-070) | – | nein |
| K4-52 | „Übernehmen“ eines ungültigen Kandidaten | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-076) | – | nein |
| K4-53 | Sammelbestätigung kleiner Bauauslegungen (V01 1, 2, 5, 6; U01 Fragen 4, 5) | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-011, AI-018, AI-070 … AI-072, AI-075) | Spec | nein |
| K4-54 | Ungültiger Schlüssel (HTTP 401) beendet den KI-Lauf nicht (nach der Abnahme D05, 28.11.2026) | offen | Spec, N01 (B20) | nein (nach D05) |
| K4-55 | Nicht dekodierbares Bild mit gemeldeter längster Kante > 2.048 px (nach N01 Teil 1, 28.11.2026) | **vertagt 28.11.: auf 1.2** (mit der Verdrahtung der Bildfragen) | Spec, Paket mit AI-056 (1.2) | nein |
| K4-56 | Neubewertung von `Skipped (segment)` nach geänderter Segmentzuordnung (zweite Runde, 28.11.2026) | **entschieden 28.11.: (b)**, Nachtrag eingetragen (08 AI-020) | Spec, N01 (F2) | nein |
| K4-57 | Menü der Ansicht „KI-Protokoll“ („Menü Crawl“ gibt es nicht) (zweite Runde, 28.11.2026) | **entschieden 28.11.: (a)** Menü „Ansicht“, Nachtrag eingetragen (08 AI-014) | Spec, U02 | nein |
| K4-58 | Ort der KI-Konten in 1.1: Reiter „Konten“ oder Dialog „API-Zugriff“ (dritte Runde, 28.11.2026) | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-009); Nachtrag in 04 INTEG-001 offen | Spec, U03 | nein (vor dem Start von U03) |
| K4-59 | Kein Besitzer: Suche/Preisspalten und `Long Context From` der Modellwahl, Meldung „nicht mehr verfügbar“, Hinweis „Preis möglicherweise veraltet“ (N01 Teil 2, Befund 4; fünfte Runde, 28.11.2026) | **entschieden 28.11.: (a)** alles zu M4-U03; `owns`-Änderung als Vorschlag in `M4.md` Abschnitt 7 | Plan, U03 | nein |
| K4-60 | Kostenlose Einträge (Reservierung 0, Cache-Treffer) bei im Lauf erreichtem Budget (AI-013; N01 Teil 2, Befund 2; fünfte Runde, 28.11.2026) | **entschieden 28.11.: (a)**, Nachtrag eingetragen (08 AI-013) | Spec, N01 (Teil 4, G9) | nein |
| K4-61 | `answer_false` erkennt die Prädikat-Antworten der Engine nicht: Standard-Geltungsbereich der Vorschläge ohne KI-Filter (D03 M1; sechste Runde, 29.11.2026) | **entschieden 29.11.: (a)** | neu M4-V01b, Spec 08 AI-070/AI-072 | nein (blockiert AI-070 … AI-072 in 1.1) |
| K4-62 | AI-054/AI-055 „Seite ohne Title/Meta Description → `Skipped (empty input)`“ mit den Spec-Eingaben nicht erreichbar (D03 M2) | **entschieden 29.11.: (a)**, Nachträge eingetragen (08 AI-030, AI-032, AI-054, AI-055); dem Nutzer zum Widerspruch gemeldet | neu M4-D01b, Spec 08 AI-030/AI-032/AI-054/AI-055 | nein (blockiert AI-054/AI-055 in 1.1) |
| K4-63 | Fragenbibliothek zur Laufzeit nicht eingebunden; KI-Lauf kennt nur Profilfragen (D03 M3) | **entschieden 29.11.: (a)** | neu M4-D01b, D06 | nein (blockiert A11 und den Reiter „System“ von D06) |
| K4-64 | CI-Test der Fallback-Schemas (AI-021) liest `library/` nicht (D03 M4) | **entschieden 29.11.: (a)** | neu M4-D01b | nein (Lücke in AI-021) |
| K4-65 | `source_url`/`verified_at` (Plan E8) für Fragendateien (D03 M5) | **entschieden 29.11.: (a)**, E8 berichtigt (`M4.md` 2) | Plan | nein |
| K4-66 | Ablageort der Bibliothek: 08 Abschnitt C gegen Bau (D03 M6) | **entschieden 29.11.: (a)**, Nachtrag eingetragen | Spec | nein |
| K4-67 | Format der Golden-Dateien `page-type.csv`/`search-intent.csv` (D03 Unklarheit 1) | **entschieden 29.11.: (a)** | D02a | nein (Teil der Filterprüfung durch D02a) |
| K4-68 | Seitentypen der Fixture-Seiten ohne Vorgabe (D03 Unklarheit 2) | **bestätigt 29.11.** (kein Handlungsbedarf) | – | nein |
| K4-69 | AI-051 „Konsistenztest gegen `prompt-library.json`“ – Datei gibt es erst mit P03 (1.2) (D03 Unklarheit 3) | **entschieden 29.11.: (a)**, Nachtrag eingetragen | Spec, P03 (1.2) | nein, wenn nachgetragen |
| K4-70 | AI-055 „Standardtexte, die auf vielen Seiten gleich sind“ – die Frage sieht keine anderen Seiten (D03 Unklarheit 4) | **entschieden 29.11.: (a)**, Nachtrag eingetragen (08 AI-055) | Spec | nein |
| K4-71 | Teilkriterien der 1.1-Fragen ohne Besitzer oder mit 1.2-Abhängigkeit (Issue, `Disagrees With Heuristic`, `Title 1`) (D03 „Ungeprüft“) | **entschieden 29.11.: (a)** | Spec, D02a, D01b | ja für die vollständige Abnahme von AI-053/AI-054/AI-055, wenn nichts entschieden wird |
| K4-72 | Schwellwerte je Frage (AI-037) haben im Profil keinen Ablageort – bei Systemfragen nicht einstellbar (Folge aus K4-61) | **entschieden 29.11.: (a)** | D02a | nein (Teil von D02a) |
| K4-73 | Seitentyp im Standardprofil: `structured_data_types` ohne Extraktion „nicht vorhanden“ → 22 × `Skipped (input unavailable)`, kein Ergebnis (Abnahme D03, U1) | offen – **Entscheidung Nutzer** (Vorschlag (b)) | Spec 08 AI-032/AI-050, M4-D01b | ja für AI-050 im Standardprofil (A11) |
| K4-74 | Reihenfolge der Wahrscheinlichkeiten in `<Q> Probabilities` nach der Definition (Abnahme D03, B2) | **festgelegt 29.11.** (Orchestrator), Zusatz D02a | D02a | nein |
| K4-75 | D03 nicht einzeln mergen; D01b startet von `ai/d03-tests`, gemeinsamer Merge; D01b/V01b in Welle 6a (Abnahme D03, B1) | **festgelegt 29.11.** (Orchestrator) | Plan, D01b | nein |
| K4-76 | Issues der Kategorie „AI Search“ (AI-123) nicht im Katalog; Katalogtests lesen `M4-filters.toml` nicht (S02 M1; siebte Runde, 29.11.2026) | **entschieden 29.11.: (a)**, Nachtrag eingetragen (05 UI-064) | neu M4-S02b | nein |
| K4-77 | Filter des Tabs „AI Search“ Platzhalter; feste Zählwerte der Registertests (S02 M2) | **entschieden 29.11.: (a)** mit E20, Nachtrag eingetragen (08 AI-123) | M4-S02b, D02a | nein |
| K4-78 | Fixture-Pfad `search-llms` statt Spec-Pfad `llms` (S02 M3) | **entschieden 29.11.: (a)** | M4-S02b | nein |
| K4-79 | Report „AI Crawler Access“ ohne Auswertung still leer, CLI-Weg, Name nicht in OUT-194 (S02 M4, U7) | **entschieden 29.11.: (a)**, Name bleibt, Nachtrag eingetragen (06 OUT-194) | M4-S02b | nein |
| K4-80 | Zeitpunkt der Auswertung von AI-121/AI-123 (S02 M5) | AI-121: **entschieden 29.11.: (b)**, Nachtrag eingetragen (08 AI-121); AI-123: offen – **Entscheidung Nutzer** (Arbeitsannahme (b), Nachtrag noch nicht eingetragen) | M4-S02b | nein |
| K4-81 | Konfiguration von AI-121/AI-123 nicht im Profil (S02 M6) | **entschieden 29.11.: (a)** | – (1.2) | nein |
| K4-82 | Lesen über `ai.searchRun` mit `tasks: ["results"]` (S02 M7) | **bestätigt 29.11.** | – | nein |
| K4-83 | Dateien außerhalb von `owns` von S02; `os-fetch/src/llms_txt.rs` nicht angelegt | **bestätigt 29.11.**, `owns` von S02 nachgetragen | Plan | nein |
| K4-84 | Auslegungen 1 – 6 des Bauers von S02 (AI-123) | **bestätigt 29.11.** (alle sechs), Nachtrag eingetragen (08 AI-123) | Spec | nein |
| K4-85 | „verlinkte URLs mitgecrawlt“ – gebaut als Einzelabruf (Fund des Planers) | **entschieden 29.11.: (a)**, Nachtrag eingetragen (08 AI-123), dem Nutzer zum Widerspruch gemeldet | Spec | nein |
| K4-86 | D01b M1: Pflichtfeld an `QuestionDef::required_inputs` statt an `InputSpec` | **entschieden 29.11.: (a)** (nach 1.2), Auflage an D06 | D06, N02 | nein |
| K4-87 | Abnahme S02, Befund B-1: `Blocked %` bei `robots.txt Error` mit „Host als gesperrt behandeln“ ist `0.00`, weil die Grundmenge leer ist; das Kriterium verlangt `100.00` | **entschieden 29.11.** (Orchestrator): `100.00` auch bei leerer Grundmenge, `Blocked URLs = 0`; Nachtrag eingetragen (08 AI-121); S02b behebt es (`ai_search/access.rs` bzw. `commands/ai_search.rs`, beide in owns) | S02b | nein |
| K4-88 | Voraussetzung des Reports `AI:AI Crawler Access` auf der Kommandozeile an der Crawl-Datei prüfen (S02b Meldung 2; achte Runde) | **entschieden 29.11.** (Orchestrator); Nachtrag 06 OUT-194 als `b19f48ee` auf `ai/s02b` (kommt mit dem Merge S02 + S02b) | S02b | nein |
| K4-89 | Schalter „KI (Vorschau)“ aus: CLI, MCP, `os-export`-eigene Wege und Vergleich zeigen KI-Tabs und KI-Issues (S02b Nacharbeit, Meldung 1) | **entschieden 29.11.: (a)**, neues Paket M4-F02b (Welle 6b), Nachtrag eingetragen (05 UI-004) | neu M4-F02b | nein |
| K4-90 | Sechs Auslegungen aus der Abnahme S02 (Zeilen der Befunde, `<!DOCTYPE`, `Matched Group`, MB, `Size`, Datei-URL) | **bestätigt 29.11.**, Nachträge eingetragen (08 AI-121, AI-123) | Spec | nein |
| K4-91 | Abnahme S02 „nicht geprüft“: mehrere Hosts, Weiterleitung, Rate-Limit | **entschieden 29.11.**: Auflage über den Orchestrator, Rest Q11; anderer Origin als Grenze (08 AI-123) | S02b-Abnahme, Q11 | nein |
| K4-92 | D01b U1: doppelte Felder in `inputs` | **entschieden 29.11.** wie vorgeschlagen, Nachtrag eingetragen | Spec, D06 | nein |
| K4-93 | D01b U2: `required: false` gegenüber fehlendem `required` | **entschieden 29.11.** wie vorgeschlagen, Nachtrag eingetragen | Spec | nein |
| K4-94 | D01b U3: Hinweis bei nicht aktiver/ausgeschlossener Systemfrage | **entschieden 29.11.** wie vorgeschlagen, Nachtrag eingetragen | Spec | nein |
| K4-95 | D01b U5: Hinweis in Warteschlange und CLI | **entschieden 29.11.** wie vorgeschlagen, Nachtrag eingetragen | Spec, D02a, D06, C01 | nein |
| K4-96 | D01b U6: `Title 1` bei leerem erstem Vorkommen | **entschieden 29.11.** wie vorgeschlagen, Nachtrag eingetragen | Spec | nein |

Zahl (Erststand): 28 Fragen – 19 offen (davon 2 Planfragen: K4-28, K4-30), 6 aus der Spec geklärt, 3 entschieden ohne
Spec-Nachtrag. D05 blockierten K4-26, K4-27, K4-28.

**Stand nach den Entscheidungen des Orchestrators vom 27.11.2026:** K4-26, K4-27, K4-28 und K4-30 entschieden (je
Möglichkeit a, eingetragen in 08 AI-032/AI-020, `M4-packages.json`, `M4.md` Abschnitt 7); Nachträge zu K4-42, K4-43,
K4-44 in 08 AI-075/AI-076 geschrieben. Offen bleiben 15 Fragen (K4-31 … K4-35, K4-38 … K4-41, K4-45, K4-46, K4-50 …
K4-53); keine davon blockiert D05.

**Ergänzt 28.11.2026 (Planer, nach der Abnahme von D05 auf `int/w5m`):** K4-54 (Abschnitt F) aus `d05.md` (Nacharbeit
R3) und `d05-tests.md` (R3, Runde 2). Offen damit 16 Fragen.

**Stand nach den Entscheidungen des Orchestrators vom 28.11.2026 (Planer):** K4-31 (b), K4-32 (a), K4-33 (c), K4-34 (a), K4-35 (a), K4-38 (a), K4-39 (a), K4-40 (a), K4-41 (a), K4-45 (a), K4-46 (a), K4-50 (a), K4-51 (a), K4-52 (a), K4-53 (a) entschieden; Nachträge in 08 (Fundstellen in der Tabelle und in den Abschnitten), Zeilen in `M4.md` Abschnitt 7, Auflagen in `n01-auflagen.md` („Ergänzt 28.11.2026, dritter Teil“). Offen bleibt 1 Frage: K4-54 (Entscheidung des Nutzers).

**Folgefragen des Planers (28.11.2026), am selben Tag entschieden:** Pause nur des Crawls (Kriterium in 1.1 nicht anwendbar), vorläufige Einträge nicht reserviert, übernommene URLs außen vor bis `Open`, Nachlauf nach einer Neuprüfung über die ganze Datei, Hinweis-ID vom Kern, Quelle der Seitensprache nach AI-032 (N01 C14), Optionen auf der Konfigurationsseite KI (N01 C15), `duplicate_candidate` und Reservierung bei `Edited` bestätigt. Einzelheiten: `M4.md` Abschnitt 7, Absatz zur Abnahme D05 (Punkt „Folgeentscheidungen des Orchestrators zu den acht Fragen des Planers“) und `n01-auflagen.md`, vierter Teil.

**Ergänzt 28.11.2026 (Planer, nach Teil 1 von N01):** Die offenen Orchestrator-Punkte E17, E18, E19, E23 und E26 aus `n01-auflagen.md` Abschnitt E sind entschieden (Abschnitt G); neu K4-55 (Abschnitt G). Offen damit 2 Fragen: K4-54 (Entscheidung des Nutzers), K4-55. Dazu offen ohne K4-Nummer: E27 (Hinweis bei Segment-Fragen, Besitz des Fragen-Editors) und C16 (Auslegung zu Bildfragen in 1.1, Bestätigung).

**Ergänzt 28.11.2026, zweite Runde (Planer):** E27 und C16 entschieden bzw. bestätigt (neue Pakete M4-D06 und M4-U02, `M4.md`); neu K4-56 und K4-57 (Abschnitt G). Offen damit 4 Fragen: K4-54, K4-55, K4-56, K4-57. Lückensuche für 1.1: Abschnitt H.

**Ergänzt 28.11.2026, dritte Runde (Planer):** K4-56 (b) und K4-57 (a) entschieden, K4-55 vertagt auf 1.2, Abschnitt H entschieden (neues Paket M4-U03); neu K4-58. Offen damit 2 Fragen: K4-54 (Nutzer), K4-58.

**Ergänzt 28.11.2026, vierte Runde (Planer):** K4-58 (a) entschieden; offen bleibt K4-54 (Nutzer). D02 ist in M4-D02a/M4-D02b geteilt – Zuordnungen „D02“ in Abschnitt H gelten nach Thema (Ergebnisse D02a, Laufsteuerung D02b; `M4.md` 4.5).

**Ergänzt 28.11.2026, fünfte Runde (Planer, Entscheidungen des Orchestrators zu N01 Teil 2 und Teil 3):** Segment-Fragen (E19) ergänzt und die acht Auslegungen aus Teil 3 bestätigt (08 AI-020), Anzeigename „Anfrageprotokoll“ (08 AI-014), Schließen während eines Vorschlagslaufs (08 AI-070), Blocker und Befunde 1/2 in N01 Teil 4, Befund 3 zu D02b; Einzelheiten Abschnitt I. Neu K4-59 und K4-60 (Abschnitt I). Offen damit 3 Fragen: K4-54 (Nutzer), K4-59, K4-60; K4-55 bleibt vertagt (1.2). **Noch am 28.11.2026 entschieden:** K4-59 (a) und K4-60 (a) (Abschnitt I); offen bleibt K4-54 (Nutzer), K4-55 vertagt.

**Ergänzt 29.11.2026, sechste Runde (Planer, Meldungen aus M4-D03):** neu K4-61 … K4-72 (Abschnitt J), dazu zwei neue kleine Pakete als Vorschlag (M4-D01b, M4-V01b). Offen damit 12 neue Fragen (davon K4-68 nur zur Bestätigung); K4-54 bleibt beim Nutzer, K4-55 vertagt. **Noch am 29.11.2026 entschieden (Orchestrator):** K4-61 … K4-72 je wie vorgeschlagen (Abschnitt J, „Entschieden“); Spec-Nachträge in 08 eingetragen. **Nachtrag 29.11.2026 (unabhängige Abnahme D03):** neu K4-73 (offen, Entscheidung Nutzer), K4-74 und K4-75 (vom Orchestrator festgelegt); Abschnitt J.

**Ergänzt 29.11.2026, siebte Runde (Planer, Meldungen aus M4-S02):** neu K4-76 … K4-86 (Abschnitt K), dazu das neue Paket M4-S02b und die Abweichung E20 (`M4.md` 2). **Noch am 29.11.2026 entschieden (Orchestrator):** alle wie vorgeschlagen (K4-79 mit Name `AI:AI Crawler Access`); K4-80 nur im AI-121-Teil – der AI-123-Teil ist **offen beim Nutzer** (Arbeitsannahme: nur Schaltfläche). Abweichung zur Reihenfolge: S02b startet vom Stand der Abnahme S02 (`ai/s02-tests`). Spec-Nachträge in 05 UI-064, 06 OUT-194, 08 AI-121, AI-123 (ohne K4-80) und AI-031 (Hinweis aus D01b) eingetragen. Offen beim Nutzer damit: K4-54, K4-73, K4-80 (AI-123-Teil); K4-85 zum Widerspruch gemeldet.

**Ergänzt 29.11.2026, achte Runde (Planer, Abnahmen S02 und D01b, Bau S02b):** K4-88 und die `owns`-Zusätze von S02b eingetragen (Entscheidungen des Orchestrators); neu K4-89 … K4-96 (Abschnitt L), davon K4-89 mit einem neuen Paket als Vorschlag (M4-F02b). Offen damit 8 Vorschläge beim Orchestrator; beim Nutzer unverändert K4-54, K4-73, K4-80 (AI-123-Teil), K4-85 (Widerspruch). **Noch am 29.11.2026 abends entschieden (Orchestrator):** K4-89 (a) mit neuem Paket M4-F02b (62 Pakete), K4-90 bestätigt, K4-91 über den Orchestrator bzw. Q11, K4-92 … K4-96 wie vorgeschlagen; Nachträge in 05 UI-004 und 08 AI-030, AI-031, AI-054, AI-055, AI-121, AI-123. Offen beim Nutzer: K4-54, K4-73, K4-80 (AI-123-Teil), K4-85 (Widerspruch), Verlegung der n04-live-Messung, macOS-Limit 50 → 65 min (Abschnitt L).

---

## A Fragen, die D05 blockieren

### K4-26 Quelle von `html_lang` und `structured_data_types` für einen KI-Lauf nach dem Crawl
- **Fundstelle:** `v01.md`, Auslegung 6 („`html lang` steht in 1.0 nicht in der Crawl-Datei“); 08 AI-032, Nachtrag K4-24
  Punkt (1): „Titel, Meta Description, H1, URL, Status, Wortzahl, `html_lang`, `hreflang_self` und strukturierte
  Datentypen kommen aus den vorhandenen Spalten“; 03 TECH-091 (1.x) führt die Spalte `HTML Lang` erst neu ein.
  Prüfung des Planers in `int/w5d`: Keine Migration `0001` … `0006` hat eine Spalte für `<html lang>`; der Parser liest
  das Attribut nur für die Rechtschreibprüfung (`crates/os-parse/src/spelling/lang.rs:138`). Strukturierte Datentypen
  stehen in `structured_data` nur, wenn die Extraktion eingeschaltet ist (`StructuredDataConfig`; Standardwert nicht
  geprüft). `hreflang_self` ist aus der Tabelle `hreflang` ableitbar.
- **Unklar:** Die Annahme in K4-24 trifft für `html_lang` nicht zu und für `structured_data_types` nur bedingt. D05
  baut `ai_input.rs` und die Tabelle der gespeicherten KI-Eingaben; Kriterium (b) von D05 verlangt `html_lang` und
  strukturierte Datentypen „während des Crawls und nach dem Crawl“ im Mock-Log.
- **Möglichkeiten:**
  - (a) Die gespeicherten KI-Eingaben (K4-24, Punkt 1) enthalten zusätzlich `html_lang` und `structured_data_types`
    (wenige Bytes je Seite); `hreflang_self` wird aus `hreflang` gelesen. Folge: alles in D05-`owns` (neue Tabelle),
    keine Änderung an 1.0-Tabellen; Spec-Nachtrag zu AI-032 nötig.
  - (b) Neue Spalte `html_lang` in `urls` (wie später TECH-091). Folge: Änderung an 1.0-Schema und Writer, nicht in
    D05-`owns`, mehr Risiko so kurz vor 1.1; TECH-091 würde vorgezogen.
  - (c) Nur aus `page_html` ableiten (K4-24, Punkt 2), sonst `Skipped (input unavailable)`. Folge: Fragen mit
    `html_lang` (AI-057, 1.2) laufen nach dem Crawl ohne gespeichertes HTML nie; widerspricht dem Zweck von K4-24.
- **Empfehlung:** (a). Kleinster Eingriff, bleibt in D05, erfüllt K4-24 („gleiche Eingabe in Pause und nach Neustart“).
  Den Satz in AI-032 entsprechend berichtigen (Planer, nach Entscheidung).
- **Paket:** D05 (Spec-Nachtrag: Planer). **Blockiert D05:** ja (Kriterium b, Tabellenaufbau in `0006`).
- **Entscheidung (Orchestrator, 27.11.2026): (a).** Präzisierung: `structured_data_types` nur bei eingeschalteter
  Extraktion; sonst NULL (unterscheidbar von leerer Liste) und `Skipped (input unavailable)`. Standardwert nachgesehen:
  JSON-LD, Microdata und RDFa sind aus (Spec 01 CRAWL-065 „OS-Default: aus“, 03 TECH-180/181/182 „Standard aus“; Code
  `StructuredDataConfig::default` in `crates/os-model/src/config/v2.rs:817-826` ebenso). Eingetragen: 08 AI-032
  (berichtigt), D05-Kriterium (k).

### K4-27 Wo liegt die erteilte Kostenbestätigung eines Laufs über einen Neustart?
- **Fundstelle:** `d01-tests.md` B3-1, `d01.md` Auslegung 16; 08 AI-020, Nachtrag K4-13, „Kostenbestätigung beim
  Fortsetzen“: „gilt nach dem Fortsetzen weiter, auch nach App-Neustart“; D05-Kriterium (f) „Fortsetzen ohne neuen
  Voranschlag“. `ai_runs` (`crates/os-store/migrations/0006_ai.sql:2-7`) hat kein Feld dafür; D01 übergibt nur
  `Confirmation::Granted`.
- **Unklar:** Das Verhalten ist festgelegt, der Speicherort nicht. D05-`owns` erlaubt in `0006` nur die neue Tabelle der
  KI-Eingaben und keine Änderung an `os_store::ai::answers` (`begin_run`/`finish_run`, D01). Außerdem: Gilt ein
  Fortsetzen als derselbe Lauf (dieselbe `ai_runs`-Zeile)?
- **Möglichkeiten:**
  - (a) Spalte `confirmed_at TEXT` in `ai_runs` (0006 ist in keinem Release), Fortsetzen = dieselbe Zeile; D05-`owns`
    um diese Spalte und die Schreibfunktion erweitern. Folge: abfragbar, auch für CLI `--resume` und MCP
    `resume_crawl`; `schema-v6`-Fixture neu erzeugen (macht D05 ohnehin).
  - (b) Schlüssel in `ai_runs.config_json` ohne Schemaänderung. Folge: keine Migration, aber Bedeutung in einem
    JSON-Feld versteckt; Schreibfunktion liegt trotzdem außerhalb von D05-`owns`.
  - (c) Speicher der App (wie `ai-consent.json`). Folge: CLI und MCP sehen die Bestätigung nicht; widerspricht
    „Fortsetzen (App, CLI, MCP)“.
- **Empfehlung:** (a), mit „Fortsetzen = dieselbe `ai_runs`-Zeile; ein neuer Lauf („KI-Analyse starten“) = neue Zeile“.
  Klar und für alle drei Einstiege gleich.
- **Paket:** D05. **Blockiert D05:** ja (`owns`).
- **Entscheidung (Orchestrator, 27.11.2026): (a).** Eingetragen: 08 AI-020 (Nachtrag 27.11.2026), D05-`owns` und
  Kriterium (l).

### K4-28 `ai.decisionsRun` bricht `acceptance_f02_ai_ipc.rs`; die Datei liegt nicht in D05-`owns`
- **Fundstelle:** `v01.md`, „Benötigte Änderungen“ 1; `u01.md`, Fremdänderung `acceptance_f02_ai_ipc.rs`;
  `crates/os-app/tests/acceptance_f02_ai_ipc.rs:201-245` (Listen `U01_IMPLEMENTED`, `IMPLEMENTED`);
  `crates/os-app/src/commands/ai_catalog.rs:56,101,130` (`ai.decisionsRun` ist Stub). D05-`owns` nennt die Testdatei nicht.
- **Unklar:** Der F02-Test verlangt, dass jeder `ai.*`-Command ein Stub ist. Sobald D05 den Handler setzt, wird er rot;
  nach den Paketregeln müsste D05 abbrechen. U01 und V01 haben je eine eigene Ausnahmeliste eingefügt (beim Merge
  Konflikt an derselben Stelle).
- **Möglichkeiten:**
  - (a) D05-`owns` um die Datei erweitern, nur Umbau auf „prüfe nur Commands mit Stub-Handler“ (Liste der Stubs aus
    `ai_catalog`, Vorschlag V01); danach braucht kein Paket mehr eine Ausnahme.
  - (b) D05-`owns` nur um eine dritte Ausnahme `ai.decisionsRun` erweitern; den Umbau macht N01 (Auflage C7).
  - (c) D05 lässt den Test rot und meldet; N01 korrigiert. Folge: Gate von D05 nicht grün.
- **Empfehlung:** (a). Einmalige Änderung, beseitigt die Konfliktquelle für D02, C02 und alle Folgepakete.
- **Paket:** D05 (sonst N01). **Blockiert D05:** ja (`owns`).
- **Entscheidung (Orchestrator, 27.11.2026): (a).** Eingetragen: D05-`owns` und Kriterium (m); Auflage N01 C7 damit
  erledigt.

---

## B Fragen und Klärungen, die D05 betreffen, aber nicht blockieren

### K4-29 Kontingentsperre „je KI-Lauf“: wo sie liegt — geklärt (Spec)
- **Fundstelle:** `d01-tests.md` B2-2, Frage 2; `d01.md`, Nacharbeit „Fundstelle zu B2-2“; 08 AI-020, Nachtrag
  26.11.2026 (Auslegung 15 aus D01, bestätigt): „Die Sperre … gilt je KI-Lauf … ein neuer Lauf versucht es wieder.“
- **Geklärt:** Die Spec legt die Wirkung eindeutig fest. Der Stand von D01 setzt die Sperre am Laufbeginn in den
  Adapter-Instanzen zurück; teilen zwei gleichzeitige Läufe (z. B. Decision-Fragen und Vorschläge) dieselben Instanzen,
  hebt der zweite Start die Sperre des ersten auf – das widerspricht „je KI-Lauf“.
- **Folge:** Auflage an D05 (`n01-auflagen.md` E8): Der Laufrahmen `os_ai::run` legt je KI-Lauf eigene
  Adapter-Instanzen an (Vorschlag aus `d01.md`). **Paket:** D05. **Blockiert D05:** nein.

### K4-30 Platzhalter für 1.1-Kriterien, die auf Pakete der Welle 6 warten
- **Fundstelle:** `crates/os-ai/tests/pending_m4_v01.rs:64` `default_scope_includes_ai_mismatch_filters`
  (`wartet auf M4-N01: Antwortformat der Fragen title-matches-content …`) – die Fragen AI-054/AI-055 baut D03
  (Welle 6, hängt an N01); ebenso `e2e/ai-cost/u01.spec.ts` (D02). `M4.md` E4: Auflösung durch N01 (Wellen 1–5) bzw.
  **N02 (Wellen 6–13, Release 1.2)**. AI-070 ist eine 1.1-ID (P0).
- **Unklar:** Niemand löst vor Q11 die Platzhalter auf, die auf D02, D03 oder S02 warten; N01 kann es nicht (läuft
  vorher), N02 kommt erst mit 1.2. Q11 misst die 1.1-IDs.
- **Möglichkeiten:**
  - (a) Jedes Welle-6-Paket löst die Platzhalter, die auf es warten, selbst auf (`owns` je Paket: nur das `#[ignore]` der
    genannten Tests in `pending_m4_*.rs`); der Grund wird vorher auf das richtige Paket gesetzt (N01, Auflage B14; `owns` E10).
  - (b) Kurzes Nacharbeitspaket „N01b“ nach Welle 6, vor Q11.
  - (c) Q11 führt sie als bekannte Lücke; Abdeckung der 1.1-IDs dann unvollständig.
- **Empfehlung:** (a). Kein neues Paket, das wartende Paket kennt den Test, Q11 misst vollständig.
- **Paket:** Planer (`M4-packages.json`: D02, D03, S02), N01 (Gründe umsetzen). **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 27.11.2026): (a).** Eingetragen: `owns` von D02, D03, S02; N01 Auflage B14.

---

## C Vorschläge (V01) – Anbindung, Datenhaltung, Oberfläche

### K4-31 Bedeutung des Filters `Open` im Tab „AI Suggestions“ — entschieden 28.11.2026: (b), Nachtrag eingetragen (08 AI-070)
- **Fundstelle:** `v01-tests.md` B2-2 (an Orchestrator/Planer verwiesen); `v01.md` Auslegung 9; 08 AI-070 (Filter
  `Open`), AI-076 (`Review Status` ∈ {`Open`, `Accepted`, `Edited`, `Rejected`}; „URLs mit `No valid suggestion` bleiben
  `Open`“).
- **Unklar:** Einträge ohne Kandidaten (`Pending`, `Error: …`, `Budget exceeded`) tragen `Review Status = Open`, stehen
  im Bau aber nicht im Filter `Open`. Die Spec sagt nicht, ob `Open` den Prüfstatus allein meint.
- **Möglichkeiten:**
  - (a) `Open` = `Review Status = Open`, gleich welcher Status. Folge: Filter enthält auch Fehler und wartende
    Einträge, die man nicht prüfen kann.
  - (b) `Open` = `Review Status = Open` und mindestens ein Kandidat (`Valid` oder `No valid suggestion`) – „prüfbar und
    offen“ (Stand des Baus). Folge: Fehler stehen in `Errors`, wartende nur in den Elementfiltern.
  - (c) `Open` = `Review Status = Open` und Status `Valid`. Folge: `No valid suggestion` fiele heraus, obwohl AI-076 sie
    ausdrücklich `Open` nennt.
- **Empfehlung:** (b). Der Filter ist die Arbeitsliste der Prüfung; deckt sich mit AI-076 und dem gebauten Stand. Dazu
  festhalten: `Accepted` umfasst `Accepted` und `Edited` (wie der Export „Accepted“).
- **Paket:** Spec-Nachtrag; Code unverändert (V01). **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (b).** Dazu: Filter `Accepted` umfasst `Accepted` und `Edited`. Code unverändert. Eingetragen: 08 AI-070, Nachtrag 28.11.2026 (K4-31).

### K4-32 Kennzeichen „vorläufig“ nach Stoppen, Budgetende, Abbruch und Pause — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-071)
- **Fundstelle:** `v01-tests.md` B2-5; 08 AI-071 („Bis der Nachlauf abgeschlossen ist, sind Status und Kandidat 1 als
  vorläufig gekennzeichnet“, Nachlauf „nach Abschluss des Laufs“); AI-020 Nachtrag K4-13 (Stoppen, Pause, Beenden).
  V01 kennt nur `RunControl::stop` für Pause und Stopp (`v01.md`, Schnittstelle); die Anbindung an den Laufrahmen ist
  Auflage N01 C2.
- **Unklar:** Läuft der Nachlauf (ohne Request) nach einem Stopp, nach erreichtem Budget, nach Abbruch durch Beenden?
  Heute bleiben fertige Einträge nach einem Stopp dauerhaft vorläufig.
- **Möglichkeiten:**
  - (a) Nachlauf bei jedem Laufende mit übernommenen Ergebnissen (fertig, Stopp, Budget, Kontingent), nicht bei Pause
    und nicht bei Abbruch/Absturz; danach kein Kennzeichen. Ein späterer Lauf wiederholt den Nachlauf (siehe K4-33).
  - (b) Nachlauf nur, wenn für das Element keine offenen Einträge mehr im Geltungsbereich sind; sonst bleibt „vorläufig“
    sichtbar, auch dauerhaft.
  - (c) Nachlauf auch bei Pause.
- **Empfehlung:** (a). Stopp ist endgültig, der Nutzer erwartet einen festen Stand; der Nachlauf kostet nichts; Pause
  und Abbruch setzen fort bzw. werden neu gesendet, dort bleibt das Kennzeichen zu Recht.
- **Paket:** N01 (C2), V02 übernimmt. **Blockiert D05:** nein (D05 liefert nur die Ende-Pfade).
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Eingetragen: 08 AI-071, Nachtrag 28.11.2026 (K4-32) mit Kriterien für Stoppen, Pause, Budget und Absturz gegen `tests/fixtures/ai/suggest/` und `mock-answers.d/v01.json`; Umsetzung N01 Auflage C13 (mit C2).

### K4-33 Umfang des Nachlaufs (Stufe 2 der Dublettenprüfung): Lauf oder ganze Datei — entschieden 28.11.2026: (c), Nachtrag eingetragen (08 AI-071)
- **Fundstelle:** `v01.md` Auslegung 4 („Nachlauf über alle Einträge des Elements in der Datei (nicht nur des Laufs) –
  strenger als ‚desselben Laufs‘“); 08 AI-071: „gegen die Kandidaten anderer URLs **desselben Laufs**“.
- **Unklar:** Der Bau weicht von der Spec ab. Folgen beider Lesarten: Nach Spec kann ein zweiter Lauf auf andere URLs
  denselben Kandidaten erneut vorschlagen (Dublette über Läufe). Nach dem Bau kann ein späterer Lauf mit einer
  kleineren Adresse Kandidat 1 einer früher fertigen URL verschieben (ohne Request, aber überraschend).
- **Möglichkeiten:**
  - (a) Wie Spec: nur Kandidaten desselben Laufs. V01 ändern.
  - (b) Wie Bau: alle Einträge des Elements in der Datei, Adressreihenfolge entscheidet.
  - (c) Lauf plus Bestand: Kandidaten des Laufs in Adressreihenfolge; Kandidat 1 früherer Läufe und übernommene Werte
    (`Accepted`/`Edited`) gelten als bereits reserviert und ändern sich nie.
- **Empfehlung:** (c). Keine Dubletten über Läufe und keine nachträgliche Änderung früherer Ergebnisse; bleibt
  deterministisch (AI-071, 20 Wiederholungen).
- **Paket:** N01 (mit C2), Spec-Nachtrag. **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (c).** Der Bau (V01) weicht ab; N01 Teil 2 stellt mit C2 um (Auflage C13). Eingetragen: 08 AI-071, Nachtrag 28.11.2026 (K4-33), Satz „gegen die Kandidaten anderer URLs desselben Laufs“ als ersetzt gekennzeichnet.

### K4-34 Fehlende Spalten in `0006_ai.sql` für Vorschläge — entschieden 28.11.2026: (a), Auflage freigegeben (N01 B15)
- **Fundstelle:** `v01.md`, „Datenhaltung im vorhandenen Schema“ und „Benötigte Änderungen“ 2;
  `crates/os-store/migrations/0006_ai.sql:87-93` (`ai_suggestions`: nur `value`, `status`, `violations_json`,
  `review_status DEFAULT 'unreviewed'`, `accepted_value`, `model`, `request_id`); 08 AI-071 (Spalten je Kandidat
  `… Length`, `… Pixel Width`), AI-076 (Export mit `Length`, `Pixel Width`, `Origin`, `Generated At`).
- **Unklar:** V01 legt Länge, Pixelbreite, Runde, „vorläufig“, Zeitpunkt, Fokus-Begriff, Lauf, Herkunft und die
  übernommenen Werte als JSON in `violations_json` bzw. als Pseudo-Element `focus` ab. 0006 steckt in keinem Release;
  nach 1.1 ginge es nur noch über `0007`.
- **Möglichkeiten:**
  - (a) Spalten jetzt in 0006 ergänzen (Liste aus `v01.md`), `review_status` mit `CHECK` auf die Werte aus AI-076 und
    Standard `open`, V01-Speicher umstellen, `schema-v6`-Fixture neu erzeugen. Folge: einmal Arbeit, sauberes Schema,
    abfragbar über SQL/MCP (AI-100).
  - (b) JSON lassen. Folge: funktioniert, aber Exporte und Abfragen hängen an einem internen JSON-Format; spätere
    Änderung nur mit Migration.
  - (c) eigene Tabelle `ai_suggestion_meta`. Folge: wie (a), aber zwei Tabellen für einen Eintrag.
- **Empfehlung:** (a), vor dem Release 1.1. Die Gelegenheit ist einmalig (wie B7 `normalized`). Reihenfolge: nach D05,
  das 0006 ebenfalls ändert.
- **Paket:** N01 (Auflage B15, Entscheidung offen). **Blockiert D05:** nein (nur Reihenfolge an 0006).
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Auflage B15 freigegeben (N01 Teil 1). Kein Spec-Nachtrag nötig (Datenhaltung, kein neues Verhalten).

### K4-35 Welche Optionen hat `SuggestionConfig`? — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-070)
- **Fundstelle:** `v01.md`, „Benötigte Änderungen“ 4; `crates/os-model/src/config/ai.rs:46-53` (`title`, `meta`, `h1`,
  `alt`, `style`, `segment_styles`); 08 AI-070 (Kandidatenzahl 1–5, Standard 3; Geltungsbereich; Fokus-Datei), AI-075
  (Reparaturrunden 0–3, Standard 2; Regeln (1)–(6) einzeln abschaltbar außer (2)), AI-074 (Option „H1 darf Title
  gleichen“, V02), AI-077 („Regelset je Profil“).
- **Unklar:** Die Spec nennt die Optionen unter „Eingaben/Konfiguration“, sagt aber nur für AI-077, dass sie im Profil
  liegen. Heute kommen Kandidatenzahl, Runden und Regeln nur als Command-Argumente; CLI und Zeitplanung (AI-022) hätten
  keinen Weg.
- **Möglichkeiten:**
  - (a) Im Profil: `candidates`, `repair_rounds`, `rules` (je Regel an/aus; Regel (2) nicht abschaltbar), später
    `h1_may_equal_title`; Geltungsbereich und Fokus-Datei je Lauf. Folge: Teil von Profil, Export/Import, CLI.
  - (b) Nur je Lauf (Stand). Folge: jede Ausführung muss alles mitgeben; CLI braucht eigene Optionen.
  - (c) Profil als Standard, Lauf darf überschreiben.
- **Empfehlung:** (a); (c) nur, wenn eine Oberfläche das Überschreiben braucht. Begründung: gleiche Behandlung wie die
  übrigen KI-Einstellungen, AI-022 „Aufgaben … kommen aus dem Konfigurationsprofil“.
- **Paket:** N01 (Auflage B16, Entscheidung offen; `config/ai.rs` additiv nach D05). **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Auflage B16 freigegeben (N01 Teil 2). Eingetragen: 08 AI-070, Nachtrag 28.11.2026 (K4-35).

### K4-36 `usage` wird nicht verbucht, wenn die Ausgabegrenze über `guard::execute` greift — geklärt (Spec)
- **Fundstelle:** `v01.md` Auslegung 11; `v01-tests.md` B1-1 (Entscheidung 27.11.2026: Lücke im Kern, Auflage N01);
  Test `crates/os-ai/tests/acceptance_v01_mock.rs:206`. Code: `crates/os-ai/src/provider.rs:249`
  (`ProviderError::OutputLimitReached { reason }` ohne `usage`).
- **Geklärt:** 08 AI-020 (Nachtrag 24.11.2026) „die gemeldeten Tokens werden verbucht“; AI-014 Kriterium „Szenario
  `output-limit` … `Output Tokens` = gesendete Grenze, `Cost` > 0“. Folge der Lücke: Ein Vorschlagslauf verbucht für
  solche Antworten 0 USD, der Budgetverbrauch liegt unter dem, was der Anbieter berechnet.
- **Folge:** Auflage B11 (fehlte in der Auflagenliste). **Paket:** N01. **Blockiert D05:** nein (D01-Weg verbucht korrekt).

### K4-37 Spalte `Refusal Reason` — geklärt (Spec)
- **Fundstelle:** `v01.md` Auslegung 11, letzter Satz („beim Refusal über diesen Weg fehlt der Refusal-Text (Spalte
  `Refusal Reason` leer)“); 08 AI-014 Kriterium (Refusal-Text gekürzt ≤ 500 Zeichen in `Refusal Reason`) und Nachtrag
  26.11.2026 (Spalte nach `Error Code`, vor `Duration ms`).
- **Geklärt:** Die Spalte fehlt nicht: `0006_ai.sql:44` hat `refusal_reason` mit Längenprüfung. Es fehlt die Befüllung auf
  dem Weg `AiProvider::execute` → `ProviderError::Refusal` (ohne Text, `provider.rs`).
- **Folge:** Auflage B12. **Paket:** N01. **Blockiert D05:** nein.

### K4-38 Zell-Tooltip der Statuszelle in der generischen Tabelle — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-020)
- **Fundstelle:** `v01.md`, „Benötigte Änderungen“ 3; Platzhalter `pending_m4_v01.rs:74`
  `status_cell_tooltip_in_the_table` (`wartet auf M4-N01`); 08 AI-020 (Tooltip der Statuszelle bei `Error: Output limit
  reached`), AI-020 Nachtrag 26.11.2026 und D02-`prompt_notes` (Hinweis zu `Skipped (input unavailable)` „Tooltip bzw.
  Detailbereich“).
- **Unklar:** Die generische Tabelle (`DataGrid`) hat keinen Anschluss für Zell-Tooltips; kein M4-Paket besitzt
  `apps/desktop/src/features/table/**`. D02 braucht denselben Anschluss.
- **Möglichkeiten:**
  - (a) N01 baut einen Tooltip-Anschluss je Spalte (z. B. Tooltip-Funktion in der Spaltenbeschreibung) als Auflage mit
    benannten Pfaden; V01-Platzhalter auflösen, D02 nutzt ihn.
  - (b) D02 baut ihn, weil es ihn zuerst für den eigenen Tab braucht; V01-Platzhalter dann „wartet auf M4-D02“.
  - (c) Kein Zell-Tooltip; Hinweis nur im Prüf- bzw. Detailbereich, Spec-Nachtrag zu AI-020.
- **Empfehlung:** (a). N01 liegt vor D02, ein gemeinsamer Anschluss statt zwei Lösungen.
- **Paket:** N01 (Auflage C9, Entscheidung offen), D02. **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** N01 baut den Anschluss je Spalte (Text bzw. Zuordnung vom Kern, kein Frontend-Text je Status), D02 nutzt ihn; Auflage C9 freigegeben mit Pfaden. Eingetragen: 08 AI-020, Nachtrag 28.11.2026 (K4-38).

### K4-39 Prüfbereich der Vorschläge als eigene React-Wurzel — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-076)
- **Fundstelle:** `v01.md` Auslegung 13 und „Benötigte Änderungen“ 3 (`registerTabPanel(tabId, Component)` in
  `features/table/UpperTable.tsx` bzw. `app/mainRegions.ts`); `v01-tests.md`, „Nicht geprüft“ (axe des Prüfbereichs,
  de/en).
- **Unklar:** Die Spec legt den Ort des Prüfbereichs nicht fest (AI-076 „im Tab“). Der Bau hängt ihn als eigene
  React-Wurzel rechts unten ans Dokument; das wird Vorbild für weitere KI-Tabs.
- **Möglichkeiten:**
  - (a) Anschluss für tab-eigene Bereiche in der Tabellenregion (N01), Prüfbereich dorthin verschieben.
  - (b) Prüfbereich als Abschnitt im unteren Detailbereich über die vorhandene Registrierung des Detailrahmens (wie D02
    für den KI-Abschnitt).
  - (c) Für 1.1 belassen; Q11 prüft axe und Tastaturbedienung des Bereichs, Umbau in 1.2.
- **Empfehlung:** (a). Kleiner Anschluss, vermeidet eine zweite Wurzel als Muster; axe-Prüfung des Bereichs in N01 mit
  aufnehmen.
- **Paket:** N01 (Auflage C10, Entscheidung offen). **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Anschluss `registerTabPanel` in der Tabellenregion, Prüfbereich dorthin, axe-Prüfung (auch Bearbeiten, de und en) in N01; Auflage C10 freigegeben mit Pfaden. Eingetragen: 08 AI-076, Nachtrag 28.11.2026 (K4-39).

### K4-40 Exportnamen „AI Suggestions: Accepted“ und „AI Suggestions: All“ — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-076)
- **Fundstelle:** `v01.md` Auslegung 12; 08 AI-076 (Ausgabe), AI-070 (Tab-Filter `Accepted`, dazu `All` je Tab);
  06 OUT-192 (Leerraum um `:` wird ignoriert), OUT-008 (Testfixture: keine Kollision zweier Exporte auf denselben
  Dateinamen).
- **Unklar:** Die Spec-Namen kollidieren mit den Tab-Exporten `AI Suggestions:Accepted` und `AI Suggestions:All`
  (gleiche Auflösung, gleicher Dateiname). Gebaut: `AI Suggestions:Accepted Suggestions`, `AI Suggestions:All
  Suggestions`.
- **Möglichkeiten:**
  - (a) Namen wie gebaut in die Spec übernehmen (Dateien `ai_suggestions_accepted_suggestions.csv`,
    `ai_suggestions_all_suggestions.csv`).
  - (b) Eigener Präfix ohne Tab-Bezug, z. B. `AI Suggestions Export:Accepted`. Folge: Umbenennen im Code.
  - (c) Die Exporte entfallen zugunsten der Tab-Exporte der Filter. Folge: Spalten aus AI-076 (`Current Value`,
    `New Value`, `Origin` …) passen nicht zu den Tabspalten.
- **Empfehlung:** (a). Keine Codeänderung, eindeutig, folgt dem Muster `<Bereich>:<Name>` aus OUT-008 (`Links:All
  Inlinks`). Dieselbe Prüfung vor D02 für Exporte des Tabs „AI Decisions“ (AI-039).
- **Paket:** Spec-Nachtrag (Planer); Hinweis an D02. **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Hinweis in den `prompt_notes` von D02 (dieselbe Kollisionsprüfung für die Exporte des Tabs „AI Decisions“). Eingetragen: 08 AI-076, Nachtrag 28.11.2026 (K4-40), alte Namen als ersetzt gekennzeichnet; 06 unverändert.

### K4-41 Pfad der Golden-Dateien von KI-Paketen — entschieden 28.11.2026: (a), Auflage freigegeben (N01 B17, E9)
- **Fundstelle:** `v01-tests.md` B3-1; 08 AI-076 (`tests/golden/ai/suggestions-accepted.csv`); gebaut
  `tests/fixtures/ai/suggest/golden/suggestions-accepted.csv` (V01-`owns` enthält `tests/golden/**` nicht). 08 nennt
  `tests/golden/ai/…` noch für AI-039, AI-041, AI-050, AI-051, AI-092, AI-101, AI-107, AI-124; D02- und D03-`owns`
  enthalten ihre Golden-Pfade ebenfalls nicht.
- **Unklar:** Spec an den Bau anpassen (wie bei D01, „Pfad an den Bau angepasst“) oder den Bau an die Spec.
- **Möglichkeiten:**
  - (a) Spec-Konvention `tests/golden/ai/` bleibt; N01 verschiebt die V01-Datei (Testpfad mit), Planer ergänzt die
    Golden-Pfade in den `owns` von D02, D03 und späteren Paketen.
  - (b) Golden-Dateien im Fixture-Ordner des jeweiligen Pakets; alle neun Stellen in 08 anpassen.
  - (c) Nur AI-076 anpassen, übrige bleiben. Folge: zwei Konventionen.
- **Empfehlung:** (a). Eine Konvention, wie in M1–M3 (`tests/golden/*`); eine Datei verschieben statt neun Spec-Stellen
  ändern.
- **Paket:** N01 (Auflage B17, Entscheidung offen), Planer (`owns` D02/D03, E9). **Blockiert D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Auflage B17 freigegeben (N01 Teil 1); Golden-Pfade in den `owns` von D02 und D03 (E9). Spec unverändert.

### K4-42 Formelschutz der Vorschlagsexporte — entschieden, Nachtrag eingetragen (08 AI-076, 27.11.2026)
- **Fundstelle:** `v01-tests.md` B1-2, B2-4 und „Entscheidungen 27.11.2026“ („B2-4 entfällt: Der CSV-Formelschutz ist
  für beide Vorschlags-Exporte immer an“); 08 AI-076 („CSV-Injection-Schutz nach OUT-016“); 06 OUT-016 (Option, P2,
  Standard aus), OUT-003 (in XLSX nie als Formel, Wert als Text).
- **Entschieden:** In CSV immer maskiert (`= + - @` mit `'`), auch ohne die Option aus OUT-016; in XLSX unverändert als
  Textzelle (nach OUT-003). Gebaut und abgenommen.
- **Vorschlag Nachtrag AI-076:** „Der Schutz nach OUT-016 ist für beide Exporte immer an, unabhängig von der Option
  (KI-Text ist nicht vertrauenswürdig); in XLSX gilt OUT-003 (Textzelle ohne `'`).“ **Paket:** Spec (Planer). **D05:** nein.

### K4-43 AI-075: wie zählen Cache-Treffer der Reparaturrunden — entschieden, Nachtrag eingetragen (08 AI-075, 27.11.2026)
- **Fundstelle:** `v01-tests.md` B2-1 und „Entscheidungen 27.11.2026“; `v01.md` Auslegung 7; 08 AI-075 („nach 1 + 2
  Requests“), AI-015 („Gleiche Eingabe … erzeugt keinen neuen Request“), AI-014 (Cache-Treffer = Zeile mit `Cache Hit`).
- **Entschieden:** Gezählt werden HTTP-Requests. Ist eine Reparaturrunde identisch mit der vorigen, ist sie ein
  Cache-Treffer: eine Protokollzeile mit `Cache Hit = true` und Kosten 0, kein HTTP-Request; die Runde zählt als Runde.
- **Vorschlag Nachtrag AI-075:** zweites Kriterium ergänzen um „liefert der Mock in jeder Runde dieselben Kandidaten, ist
  die dritte Runde ein Cache-Treffer (2 HTTP-Requests, 3 Protokollzeilen)“. **Paket:** Spec. **D05:** nein.

### K4-44 Format von `duplicate_of:` — entschieden, Nachtrag eingetragen (08 AI-075, 27.11.2026)
- **Fundstelle:** `v01-tests.md` B2-3 und „Entscheidungen 27.11.2026“; 08 AI-075 (Beispiel `duplicate_of:/b/`), AI-071
  (`duplicate_candidate:http://ai.test:8080/a/`).
- **Entschieden:** `duplicate_of` nennt die volle Adresse wie `duplicate_candidate`. **Vorschlag:** Beispiel in AI-075 auf
  `duplicate_of:http://ai.test:8080/b/` ändern. **Paket:** Spec. **D05:** nein.

### K4-47 Antwortschema der Vorschläge im Code — geklärt (Spec)
- **Fundstelle:** `v01.md`, „Benötigte Änderungen“ 5 (Schema in `prompt::schema`); 08 AI-021 (CI-Test „für alle Schemas
  unter `resources/ai/schemas/`“), Konventionen („Datendateien statt Code“).
- **Geklärt:** Das Schema gehört als Datei unter `resources/ai/schemas/`, damit der CI-Test aus AI-021 es erfasst.
- **Folge:** Auflage B13. **Paket:** N01. **D05:** nein.

### K4-48 Geltungsbereich der Vorschläge nur innerhalb von S — geklärt (Spec)
- **Fundstelle:** `v01.md` Auslegung 3 (Problemfilter ∩ S; noindex-Seite ohne Title erhält keinen Vorschlag).
- **Geklärt:** 08 Konventionen, „Grundmenge und Geltungsbereich“: S gilt für seitenbezogene KI-Aufgaben; „Abweichungen
  sind je Frage bzw. Aufgabe einstellbar“. Der Bau entspricht dem. Keine Änderung. **D05:** nein.

### K4-50 Kostenvoranschlag der Vorschläge ohne Reparaturrunden (gering) — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-012)
- **Fundstelle:** `v01.md` Auslegung 10; 08 AI-012 (Voranschlag je Aufgabe).
- **Unklar:** Der Voranschlag zählt nur Erstrequests; bei vielen ungültigen Kandidaten liegen die Kosten bis zum
  (1 + R)-fachen darüber.
- **Möglichkeiten:** (a) wie gebaut, Budget schützt über die Reservierung (AI-013); (b) erwartete Requests = Erstrequests
  × (1 + gelernte Reparaturquote je Aufgabe); (c) obere Schätzung mit 1 + R Requests (widerspricht „hoch = erwartet ×
  1,25“).
- **Empfehlung:** (a) für 1.1, (b) als Kandidat für die Kalibrierung in Q02. **Paket:** N01 (C2). **D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** (b) als Kandidat für die Kalibrierung in Q02 (`prompt_notes`). Eingetragen: 08 AI-012, Nachtrag 28.11.2026 (K4-50).

### K4-51 Antwort mit mehr als n Kandidaten (gering) — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-070)
- **Fundstelle:** `v01-tests.md` B3-2; 08 AI-070 (Kandidatenzahl n).
- **Möglichkeiten:** (a) die ersten n speichern, Rest verwerfen (Stand); (b) Schemaverstoß mit Reparaturversuch
  (kostet einen Request); (c) alle speichern.
- **Empfehlung:** (a). Kein Mehrpreis, deterministisch; als Satz in AI-070 festhalten. **D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Eingetragen: 08 AI-070, Nachtrag 28.11.2026 (K4-51).

### K4-52 „Übernehmen“ eines ungültigen Kandidaten (gering) — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-076)
- **Fundstelle:** `v01.md` Auslegung 8; 08 AI-076 („je URL einen Kandidaten übernehmen“, Massenaktion nur gültige).
- **Möglichkeiten:** (a) nur gültige übernehmbar, ungültige nur über „Bearbeiten“ (dann `Edited` mit Verstoßliste) –
  Stand; (b) jeder Kandidat übernehmbar, ungültige als `Accepted` mit Verstoßliste.
- **Empfehlung:** (a). Verstöße bleiben sichtbar (AI-076 „keine stille Korrektur“). **D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Eingetragen: 08 AI-076, Nachtrag 28.11.2026 (K4-52).

---

## D Decision-Engine und Einstellungen

### K4-45 AI-030: sind `scope` und `thresholds` optional? — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-030)
- **Fundstelle:** `d01-tests.md` B2-1 und Frage 1; 08 AI-030 („`scope` (…), `thresholds` (AI-037), optional `issues`
  und `segment`“). Hinweise in der Spec: AI-030 Nachtrag 26.11.2026 („Ohne Angabe in `scope` gilt eine Bildfrage für
  …“), Konventionen (Standard-Geltungsbereich S), AI-037 (Standardwerte aller Schwellwerte). Schema und Prüfung von D01
  behandeln beide als optional.
- **Möglichkeiten:**
  - (a) Optional mit Standard: fehlendes `scope` = S (Seitenfragen) bzw. interne Bilder mit 200 (Bildfragen), fehlende
    `thresholds` = Standards aus AI-037. Folge: Stand des Baus; Bibliotheksdateien kürzer.
  - (b) Pflicht; Schema und Bibliothek (D03) ergänzen. Folge: jede Frage nennt Werte, die meist den Standards gleichen.
- **Empfehlung:** (a), als Nachtrag in AI-030. **Paket:** D03 (Bibliothek), D04 (Editor). **D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Eingetragen: 08 AI-030, Nachtrag 28.11.2026 (K4-45), Aufzählung als ersetzt gekennzeichnet; Hinweis in den `prompt_notes` von D03.

### K4-46 Teilbudgets je Aufgabentyp (AI-013) ohne Oberfläche — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-013)
- **Fundstelle:** `u01.md` Frage 6; `n01-auflagen.md` E5 („Entscheidung offen“); 08 AI-013 (Eingabe „Teilbudgets je
  Aufgabentyp (optional)“, P0-Kriterium „Teilbudget `suggest-title = 0,50 USD` stoppt nur Title-Vorschläge“). Kern
  vorhanden: `crates/os-model/src/budget.rs:64` (`BudgetLimits::tasks`).
- **Unklar:** Wer baut die Eingabe auf der Konfigurationsseite KI (und den Abgleich in den `prompt_notes` von C01 für
  CLI)? Ohne sie ist das Kriterium nur über Profil-Import prüfbar.
- **Möglichkeiten:** (a) N01 als Auflage in `features/ai/settings/PolicyBudget.tsx` (U01-Pfad) plus Test; (b) D02;
  (c) auf 1.2 verschieben, Kriterium als 1.2 markieren (Änderung des 1.1-Umfangs, Nutzer).
- **Empfehlung:** (a). Kleine Oberfläche, Kern fertig, P0-ID bleibt in 1.1. D05 muss beim Laufstart die Teilbudgets aus
  `ai.budget` mitführen (`save_limits`), das gehört zu D05 Schritt (3).
- **Paket:** N01 (Auflage C11, Entscheidung offen). **D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Auflage C11 freigegeben (ersetzt E5); P0-Kriterium bleibt in 1.1; CLI über das Profil (`prompt_notes` von C01). Eingetragen: 08 AI-013, Nachtrag 28.11.2026 (K4-46).

### K4-49 Heartbeat in der Zukunft gilt unbegrenzt als aktuell — geklärt (Spec)
- **Fundstelle:** `k11.md` Hinweis (iv); `n01-auflagen.md` E6.
- **Geklärt:** 01 CRAWL-125, Nachtrag K4-22: „Eine Bezugszeit in der Zukunft gilt als aktuell“ (Kriterium „1 ms in der
  Zukunft → laufend“); 08 AI-020: „Grenze, Uhr und Zukunftsregel wie CRAWL-125“. Das Risiko (vorgehende Uhr eines
  anderen Rechners hält den Crawl belegt) ist Verhalten von 1.0 und bleibt; keine Änderung in 1.1. **D05:** nein.

### K4-53 Sammelbestätigung kleiner Bauauslegungen (gering) — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-011, AI-018, AI-070 … AI-072, AI-075)
- **Fundstelle und Inhalt:**
  - `v01.md` Auslegung 1: `Suggestion 1` ist der gewählte Kandidat (erster gültiger nach dem Nachlauf), gespeichert wird in
    Antwortreihenfolge.
  - `v01.md` Auslegung 2: Spaltennamen Meta nach AI-072 „analog“, zusätzliche Spalten `… Suggestion k Valid` und
    `… Suggestion Provisional` (nicht in der Spaltenliste von AI-071).
  - `v01.md` Auslegung 5: Zeilenumbruch/Anführungszeichen bei Titles sind Verstoß, bei Meta Descriptions werden sie
    entfernt (AI-072); `empty` immer Verstoß.
  - `v01.md` Auslegung 6: Seitensprache aus `<html lang>` (nur aus gespeichertem HTML), sonst whatlang ≥ 0,95 – hängt an
    K4-26.
  - `u01.md` Frage 4: Export der Datenflusstabelle über „CSV kopieren“/„Als CSV speichern“ statt Exportdialog (AI-018
    „Export als CSV“).
  - `u01.md` Frage 5: deutscher Spaltenname „Reasoning-Stufe“ statt Glossareintrag „Reasoning“.
  Die Nacharbeit U01 vom 26.11. sagt dazu nur „die übrigen Punkte bleiben wie berichtet“ – keine ausdrückliche
  Entscheidung.
- **Möglichkeiten:** (a) alle wie gebaut bestätigen, Nachtrag „bestätigte Auslegungen aus V01/U01“ in 08 (Muster wie bei
  D01); (b) einzeln entscheiden.
- **Empfehlung:** (a); Auslegung 6 erst nach K4-26. **Paket:** Spec (Planer). **D05:** nein.
- **Entscheidung (Orchestrator, 28.11.2026): (a).** Alle wie gebaut bestätigt, auch Auslegung 6 (K4-26 mit (a) entschieden). Eingetragen je Nachtrag 28.11.2026 (K4-53): 08 AI-070 (Auslegung 6), AI-071 (1, 2), AI-072 (2, 5), AI-075 (5), AI-011 (U01 Frage 5), AI-018 (U01 Frage 4).

---

## E Hinweise zur Planpflege (keine Fragen)

- Erledigt 27.11.2026: `M4.md` Abschnitt 7, Zeile K4-24, nannte die Speichergrenze 20.000 Zeichen noch „Vorschlag des Planers, zu bestätigen“;
  08 AI-032 trägt sie seit `cb882d40` als „bestätigt, Orchestrator 26.11.2026“. Zeile nachziehen.
- Erledigt 27.11.2026: Kopf von `n01-auflagen.md` auf „K11, U01, D01, V01 abgenommen, in `int/w5d`“.
- Platzhalter mit Gründen auf bereits gebaute Pakete (`wartet auf M4-D01/U01/K11` in `pending_m4_k0*.rs`,
  `pending_m4_v01.rs`, `e2e/ai-suggestions/suggestions.spec.ts:206`) hängen tatsächlich an D05 bzw. N01 C2; Gründe in
  N01 berichtigen (Auflage B14) bzw. mit C2 auflösen (Auflage C8).

---

## F Nach der Abnahme von D05 (28.11.2026)

### K4-54 Ungültiger Schlüssel (HTTP 401) beendet den KI-Lauf nicht
- **Fundstelle:** `d05-tests.md` R3 (Runde 1: ein Lauf mit Mock-Szenario `401` endete nicht in 60 s) und Runde 2
  („passt zu INTEG-005/AI-017 … kein Befund“); `d05.md` Nacharbeit R3 mit Test `run_queue_lifecycle.rs`
  `status_401_trips_the_breaker_after_ten_requests_without_retries`. Spec: 04 INTEG-005 („400/401/403/404 werden nicht
  wiederholt“); 08 AI-017 (Schutzschalter: nach 10 endgültigen Fehlern 5 Minuten keine Requests an den Anbieter;
  Ausnahmen nur Spend-Cap-429, endgültiges OpenRouter-402, OpenRouter-403 `refusal`, Ausgabegrenze); 08 AI-020
  (Kontingentsperre: weitere Einträge des Anbieters im selben Lauf `Quota exceeded` ohne Request).
- **Unklar:** Das Verhalten ist spec-gemäß, aber für den Nutzer ungünstig: Ein ungültiger Schlüssel gilt für jeden Eintrag
  als eigener endgültiger Fehler. Bei 22 Einträgen und einer gleichzeitigen Anfrage: 10 Requests, 300 s Pause, 10 Requests,
  300 s, 2 Requests – der Lauf endet nach gut 600 s mit 22 Requests, die alle mit derselben Ursache scheitern (`d05.md`,
  R3).
- **Möglichkeiten:**
  - (a) Eine Kontoablehnung (401/403 des Anbieters, ohne den Refusal-Fall von AI-005) beendet wie die Kontingentsperre alle
    offenen Einträge dieses Anbieters im selben KI-Lauf sofort (ohne Request, ohne Protokollzeile; Status
    `Error: <HTTP-Code> <Meldung>` bzw. nach Festlegung); mitzuentscheiden ist, ob der Fall dann wie Spend-Cap-429 und
    OpenRouter-402 („beenden bereits alle offenen Einträge“) nicht für den Schutzschalter zählt. Vorschlag des Orchestrators. Folge: Nachtrag in 08 AI-017/AI-020, Umsetzung N01
    (Auflage B20), Anpassung des D05-Tests.
  - (b) Wie die Spec belassen (Schutzschalter begrenzt die Zahl der Requests, der Lauf dauert entsprechend).
- **Empfehlung:** keine eigene; die Entscheidung liegt beim Orchestrator. Bei (a) zu klären: ob 403 ohne `refusal` bei
  allen Anbietern eine Kontoablehnung ist (Fehlerfälle je Anbieter in AI-002, AI-003, AI-005).
- **Paket:** Spec (Planer nach Entscheidung), N01 (B20). **D05:** nein (gebaut und abgenommen).

---

## G Nach Teil 1 von N01 (28.11.2026)

### Entschieden (Orchestrator, 28.11.2026) – offene Punkte aus `n01-auflagen.md` Abschnitt E
- **E17 Bildfragen im Laufrahmen — entschieden** (dem Nutzer zum Widerspruch gemeldet): In 1.1 laufen Fragen mit
  `subject = image` nicht; Verdrahtung (Quelle der Bildbytes nach dem Crawl, Einträge je Bild) in 1.2 mit AI-056;
  `subject = image` in der Oberfläche von 1.1 nicht wählbar; Bildverkleinerung (A1) bleibt gebaut und getestet. Spec 08
  AI-030, Nachtrag 28.11.2026 (dort auch die Auslegung des Planers zu importierten bzw. per Profil gesetzten Bildfragen,
  Bestätigung offen; Umsetzung N01 C16 erst danach).
- **E18 Seitentext im Rendering-Modus — entschieden:** für 1.1 gebaut in N01 Teil 3 (F1). Spec 08 AI-032, Nachtrag
  28.11.2026 (keine neue Regel, Kriterium).
- **E19 Fragen mit Segment-Bereich — entschieden** (dem Nutzer zum Widerspruch gemeldet): während des Crawls keine
  Einträge (auch kein `Skipped (segment)`), Lauf nach dem Crawl – in 1.1 nur der manuell gestartete –, dort
  `Skipped (segment)` wie spezifiziert. Spec 08 AI-020, Nachtrag 28.11.2026 (ersetzt teilweise „Ein offener Eintrag ist
  eine Zeile“), Verweise in AI-030, AI-039. Kernteil N01 Teil 3 (F2); Hinweis im Dialog: `n01-auflagen.md` E27 (offen).
- **E23 Schema-Werkzeug des MCP — entschieden (a):** `crawl_meta` neben `urls` vorn in `bounded_schema`, Unit-Test, N01
  Teil 1b. Grundproblem (jede weitere Tabelle kann verdrängen) bleibt offen für M5 (M4.md, Absatz „Stand N01 Teil 1 …“).
- **E26 Aufbewahrung direkt nach Sitzungsende — entschieden:** Test in N01 Teil 3 (F3), Windows-CI.

### K4-55 Nicht dekodierbares Bild, dessen Kopf eine längste Kante > 2.048 px meldet
- **Fundstelle:** `n01.md` (Zweig `ai/n01`), Teil 1, A1: „nicht dekodierbare Bytes → Original wie bisher“; dazu der
  D5-Befund (33-Byte-PNG-Kopf ohne Bilddaten wird unverändert gesendet). Spec: 08 AI-032 („Bilder mit längster
  Kante > 2.048 px werden vor dem Senden auf 2.048 px verkleinert“; Kriterium 3.000 × 2.000 → 2.048 × 1.365); AI-020
  (`Skipped (unsupported format)`, `Skipped (image too large)`); AI-056 (unterstützte Formate JPEG, PNG, WebP, GIF;
  SVG → `Skipped (unsupported format)`).
- **Unklar:** Lässt sich ein Bild nicht dekodieren (beschädigt, abgeschnitten, nur Dateikopf), meldet sein Kopf aber eine
  längste Kante über 2.048 px, kann die Verkleinerung nicht stattfinden. Heute werden die Originalbytes gesendet: Die
  Zusage aus AI-032 gilt dann nicht, der Anbieter lehnt das Bild vermutlich ebenfalls ab oder rechnet nach dem Originalmaß
  ab, und der Request kostet Geld.
- **Möglichkeiten:**
  - (a) Wie gebaut: Originalbytes senden; Ergebnis bzw. Fehler kommt vom Anbieter.
  - (b) Ohne Request `Skipped (unsupported format)` (Bild lässt sich nicht aufbereiten), keine Protokollzeile, keine
    Kosten; wie bei Formaten außerhalb der unterstützten Liste.
  - (c) Ohne Request `Skipped (image too large)` – vorhandener Status, aber irreführend, wenn die Datei klein ist.
- **Empfehlung:** (b) – kein Request mit Bytes, die vermutlich auch der Anbieter nicht verarbeiten kann; vorhandener
  Statuswert; prüfbar mit dem Fall aus D5 (nur Dateikopf → `Skipped (unsupported format)`, Mock-Log 0).
- **Paket:** Spec (Planer nach Entscheidung); Umsetzung im Kern (`crates/os-ai/src/decisions/input/**`) mit dem Paket,
  das AI-056 in 1.2 baut. In 1.1 laufen Bildfragen nicht (E17); die Entscheidung kann bis dahin warten. **D05/N01:** nein
  (bis zur Entscheidung Verhalten wie gebaut).

### Zweite Runde (28.11.2026) – Antworten des Orchestrators und neue Klärungen
- **E27 entschieden:** Fragen-Oberfläche als neues 1.1-Paket M4-D06 (Bibliotheksdialog, Fragen-Editor, `ai.questionsList`);
  dort die Ausblendung von `subject = image` und der Segment-Hinweis. **C16 bestätigt.** **KI-Protokoll:** neues 1.1-Paket
  M4-U02. **Exportname:** genau `AI:Request Log` (N01 B10b). **E19 präzisiert** (Zuordnung beim Laufstart, ausstehende
  Bedingungen, Warnzeile der CLI; 08 AI-020). **F1** mit Ableitung aus dem gespeicherten gerenderten DOM (08 AI-032).

### K4-56 Neubewertung von `Skipped (segment)` nach geänderter Segmentzuordnung
- **Fundstelle:** 08 AI-020, Nachtrag 26.11.2026 („Pause und Fortsetzen“: Fortsetzen sendet „keine fertigen Einträge“;
  „Gestoppt (endgültig)“: „KI-Analyse starten“ „sendet die offenen Einträge“), Statustabelle (`Skipped (…)` ist fertig);
  AI-031 („Neu analysieren“ nur beim Versionswechsel einer Frage); CRAWL-134 („Änderung der Segmente nach dem Crawl
  aktualisiert alle Ansichten ohne Neucrawl“); Nachtrag 28.11.2026 zu AI-020 (N01 E19).
- **Unklar:** Was aus 08 folgt: Ein späterer Lauf lässt `Skipped (segment)` stehen, auch wenn die URL inzwischen im Segment
  liegt; die Ansicht zeigt dann eine veraltete Aussage. Wie der Nutzer das auflöst, regelt 08 nicht (Umfang von „Neu
  analysieren“ außerhalb eines Versionswechsels ist nicht beschrieben).
- **Möglichkeiten:** (a) bleibt so; „Neu analysieren“ für eine Frage wird in 08 allgemein beschrieben (alle Einträge der
  Frage neu bewerten, Cache nach AI-015); (b) jeder neue KI-Lauf bewertet bei Fragen mit Segment-Bereich die Einträge
  `Skipped (segment)` und `Skipped (scope)` gegen die aktuelle Zuordnung neu (im Segment → offen und gesendet).
- **Empfehlung:** (b) – sonst bleibt nach jeder Änderung eines Segments eine falsche Aussage stehen, und der Lauf bleibt billig
  (nur bisher übersprungene Einträge). **Paket:** Spec, N01 Teil 3 (F2). **Blockiert:** F2 nur im Teil Neubewertung (ohne
  Entscheidung nicht bauen).

### K4-57 Menü der Ansicht „KI-Protokoll“
- **Fundstelle:** 08 AI-014 („Ansicht „KI-Protokoll“ (Menü Crawl)“); `apps/desktop/src/app/baseMenu.ts` (Menüs `app`, `file`,
  `edit`, `view`, `window`, `help`); in 05 kein Menü „Crawl“ gefunden (Suche nach „Menü „Crawl“/„Menü Crawl“ nur in 08).
- **Möglichkeiten:** (a) Menü „Ansicht“; (b) Menü „Datei“ bei den Crawl-Einträgen; (c) neues Menü „Crawl“ (Nachtrag in 05).
- **Empfehlung:** (a), ohne neues Menü. **Paket:** Spec, U02 (vor dem Start).

---

## H Lückensuche für Release 1.1 (28.11.2026, Planer)

Auftrag des Orchestrators vom 28.11.2026 (zweite Runde): vor Welle 6 prüfen, welche 1.1-Teile keinen Besitzer haben. Nur
gelesen, keine Pakete außer D06 und U02 angelegt. Quellen: `crates/os-app/src/commands/ai_catalog.rs` und die
`handler`-Funktionen in `ai_{settings,cost,consent,run,suggest}.rs` (Stand `main` = `34540f66`), `M4-packages.json`
(`owns`, `release_split`), `M4.md` 1.5 (43 IDs für 1.1), 08 (Felder „Eingaben/Konfiguration“ und „Ausgabe“ sowie
Kriterien), `apps/desktop/src/features/ai/**`, Berichte `u01.md`, `s01.md`. „Lücke“ = zu einer 1.1-ID gehört eine
Oberfläche bzw. ein Command, den weder ein gemergtes noch ein offenes 1.1-Paket baut.

### (a) Commands mit Rumpf `stub_handler!`

| Command | Katalog-Besitzer | 1.1-ID | Stand | vorgeschlagener Besitzer |
|---|---|---|---|---|
| `ai.questionsList` | M4-D01 | AI-030, AI-031 | Stub | **M4-D06** (entschieden 28.11.2026) |
| `ai.costLog` | M4-K05 | AI-014 | Stub | **M4-U02** (entschieden 28.11.2026) |
| `ai.searchRun` | M4-S01 | AI-121 (Report „AI Crawler Access“, Internal-Spalten) | Stub; Kern `access_report` gebaut, nicht verdrahtet; M4.md (Gate zu Welle 4, Festlegung 6): „offen für die 1.2-Etappe von S01“ | **Entschieden 28.11.2026 (dritte Runde):** M4-S02 (Report „AI Crawler Access“, Token-Auswahl, Verdrahtung); Internal-Spalten M4-D02; `release_split` geteilt (08 AI-120/AI-121, Nachträge) |
| `ai.accountsList`, `ai.accountsTest` | M4-P01 (1.2) | AI-009 (1.1, Schlüssel und „Verbinden“) | Stub; Reiter „Konten“ ist Platzhalter „bis M4-P01“ (`settings/AiSettingsSection.tsx`) | **Entschieden 28.11.2026 (dritte Runde):** neues 1.1-Paket **M4-U03** „KI-Konten (1.1-Teil)“, aus P01 herausgelöst; Ort offen (K4-58) |
| `ai.testerRun` | M4-D04 | – (AI-042 ist 1.2) | Stub | – |
| `ai.redirectsRun`, `ai.linksRun`, `ai.askRun`, `ai.auditRun`, `ai.promptsList`, `ai.semanticRun` | R01, L01, B01, M01, P02, E01 | – (alle 1.2) | Stub | – |

Umgesetzt (kein Stub): `ai.settingsGet/Set`, `ai.costEstimate`, `ai.costBudget`, `ai.consentStatus/Grant` (U01),
`ai.decisionsRun` (D05), `ai.suggestRun` (V01, über `REPLACED_IN_MATCH`, N01 C12). Die Commands von D02 (`ai_decisions.rs`)
stehen noch nicht im Katalog; D02 legt sie an.

### (b) 1.1-IDs mit Oberflächen-Anteil

| ID | Oberfläche / Command | Stand | vorgeschlagener Besitzer |
|---|---|---|---|
| AI-001 | Fähigkeitsmatrix im Dialog „KI-Anbieter“ | nicht gebaut (Reiter „Konten“ Platzhalter) | **Entschieden 28.11.2026 (dritte Runde):** M4-U03 |
| AI-002/AI-011 | Tabelle Aufgabe → Modell, Reasoning, `max_tokens`, Ersatzliste | gebaut (U01, `TaskTable.tsx`) | – |
| AI-003 | optionaler Organisations-/Projekt-Header | keine Oberfläche gefunden | **Entschieden 28.11.2026 (dritte Runde):** nur Profil in 1.1 (08 AI-003, Nachtrag) |
| AI-004/AI-033 | „max. Fragen je Request“ (1–10) | keine Oberfläche gefunden (nur Profil) | **Entschieden 28.11.2026 (dritte Runde):** nur Profil in 1.1 (08 AI-004, Nachtrag) |
| AI-005 | Modellauswahl mit Suche und Preisspalten; Routing-Präferenzen (Datensammlung ausschließen, ZDR, Anbieterreihenfolge, App-Kennung); Kontostand | Modellwahl gebaut (U01), Suche/Preisspalten **nicht geprüft**; Routing-Präferenzen und Kontostand keine Oberfläche gefunden | **Entschieden 28.11.2026 (dritte Runde):** Routing-Präferenzen nur Profil (08 AI-005, Nachtrag); Kontostand M4-U03; Suche/Preisspalten der Modellwahl weiter nicht geprüft |
| AI-006 | Server-URL von Ollama (INTEG-160, P01 1.2) | `settings.set` für `aiApp.providerEndpoints.<anbieter>` liefert in 1.1 `err-unknown-setting` (N01 E7) | **Entschieden 28.11.2026 (dritte Runde):** Server-URL in M4-U03, `settings.set` nimmt `ollama` an (08 AI-006, Nachtrag; Ausnahme zu N01 E7) |
| AI-009 | Schlüsselfeld je Anbieter, „Verbinden“, Status | nicht gebaut (siehe (a)) | **Entschieden 28.11.2026 (dritte Runde):** M4-U03 |
| AI-010 | Dialog „KI-Anbieter › Preise“ (Überschreibungen, „Preise zurücksetzen“, Preistabelle) | keine Oberfläche gefunden | **Entschieden 28.11.2026 (dritte Runde):** M4-U03, in 1.1 Pflicht (AI-010 Kriterium 1: Modelle ohne Preis laufen erst nach Eingabe eines Preises; Modellwahl bietet alle Live-Modelle) |
| AI-012 | Dialog „Kostenvoranschlag“, Schwelle | gebaut (U01) | – |
| AI-012 | Option „Token-Zählung über Anbieter-API für Stichprobe“ | keine Oberfläche gefunden | **Entschieden 28.11.2026 (dritte Runde):** nur Profil in 1.1 (08 AI-012, Nachtrag) |
| AI-013 | Statusleistenfeld, Budget, Teilbudgets | gebaut (U01) bzw. N01 C11 | – |
| AI-013 | Schaltfläche „Budget erhöhen und fortsetzen“ | Command-Weg gebaut (`ai.settingsSet` mit `raiseBudget`, `settings/api.ts`), **kein Aufrufer in der Oberfläche** gefunden | **Entschieden 28.11.2026 (dritte Runde):** M4-D02 |
| AI-014 | Ansicht „KI-Protokoll“, Filter, Summenzeile | – | **M4-U02** (entschieden) |
| AI-015 | „KI-Cache aus anderer Crawl-Datei übernehmen…“, „Cache für Aufgabe/Frage leeren“, „Refusals erneut versuchen“, Option „Cache verwenden“, Cache-Statistik im KI-Protokoll | keine Oberfläche gefunden (N01 C3: „Cache leeren …, sobald es eine Oberfläche dafür gibt“) | **Entschieden 28.11.2026 (dritte Runde):** Statistik, Übernehmen, Leeren, Option → M4-U02; „Refusals erneut versuchen“ → M4-D02 (08 AI-015, Nachtrag) |
| AI-017 | TPM je Modell, Schutzschalter an/aus | nur „gleichzeitige Anfragen“ gebaut (U01, Reiter „Erweitert“) | **Entschieden 28.11.2026 (dritte Runde):** nur Profil in 1.1, Oberfläche ab 1.2 (08 AI-017, Nachtrag) |
| AI-017 | Hinweis „<Anbieter> pausiert bis <Uhrzeit> (Rate-Limit)“ in der API-Fortschrittsanzeige (INTEG-007) | keine Oberfläche gefunden | **Entschieden 28.11.2026 (dritte Runde):** M4-D02 |
| AI-018 | Dialog „Datenfluss bestätigen“, Übersicht, Widerruf, CSV | gebaut (U01; C6 in N01) | – |
| AI-020 | Kontextmenü „KI → Fehlgeschlagene erneut anfragen“, Filter „Errors“, Zell-Hinweise | D02 (`prompt_notes`), C9 | – |
| AI-021 | Reparaturversuche (0–2) | keine Oberfläche gefunden | **Entschieden 28.11.2026 (dritte Runde):** nur Profil in 1.1 (08 AI-021, Nachtrag; Reparaturrunden der Vorschläge AI-075 bleiben auf der Konfigurationsseite, N01 C15) |
| AI-024 | Schwärzung an/aus, Musterliste | gebaut (U01) | – |
| AI-030, AI-031 | Fragen-Editor, Bibliotheksdialog | – | **M4-D06** (entschieden) |
| AI-031 | Hinweis „Frage aktualisiert (…) – neu analysieren?“, „Neu analysieren“ | nicht gebaut | D02 (Ergebnisansicht; in den `prompt_notes` von D02 seit 28.11.2026) |
| AI-032, AI-035 | Feldauswahl und Höchstlänge je Frage; Dropdown „Ausführung“ je Frage | – | M4-D06 (Etappe b, Formular); in Etappe a über die JSON-Ansicht |
| AI-034 | „Fragen im Fallback bündeln“ | keine Oberfläche gefunden | **Entschieden 28.11.2026 (dritte Runde):** nur Profil in 1.1 (08 AI-034, Nachtrag) |
| AI-036 … AI-039 | Tab „AI Decisions“, Filter, Schwellwertfelder, Refusals, Detailbereich, „KI-Analyse starten“, Option automatische Ausführung | Platzhalter (`features/ai/decisions/`) | D02 (offen, Welle 6) |
| AI-050, AI-051, AI-053 … AI-055 | Bibliotheksfragen (Daten) | – | D03; aktivierbar über D06 |
| AI-070 … AI-076 | Tab „AI Suggestions“, Prüfbereich, Optionen | gebaut (V01); C10, C15 in N01 | – |
| AI-120 | Katalogansicht, eigene Einträge (Benutzerkatalog) | nicht gebaut (`s01.md` „Nicht verdrahtet“ (d); M4.md: 1.2-Etappe von S01) | **Entschieden 28.11.2026 (dritte Runde):** Katalogansicht und Benutzerkatalog in 1.2 (1.2-Etappe von S01); 1.1 nur mitgelieferter Katalog (08 AI-120, Nachtrag) |
| AI-121 | Report „AI Crawler Access“, Internal-Spalten `AI … Bots Blocked`, Auswahl der Tokens | Kern gebaut, nicht verdrahtet; Internal-Spalten fehlen (`tabs/internal.rs`, nur KI-Spalten: D02) | **Entschieden 28.11.2026 (dritte Runde):** Report und Token-Auswahl M4-S02, Internal-Spalten M4-D02 (08 AI-121, Nachtrag). Abgrenzbar ohne Katalogansicht: AI-121 wertet „jedes Katalog-Token“ aus, die Ansicht ist nur Eingabe von AI-120 |
| AI-123 | Tab „AI Search“ › „llms.txt“ | Platzhalter (`features/ai/search/`) | S02 (offen, Welle 6) |
| AI-008, AI-025 | – (keine Oberfläche in 1.1) | – | – |

### (c) Feature-Gerüste unter `apps/desktop/src/features/ai/**`, die nur Platzhalter sind

Je drei Dateien (`index.tsx`, `i18n/{de,en}.ftl`) mit `AiPlaceholder`: `ask`, `audit`, `links`, `prompts`, `redirects`,
`semantic`, `tester` (alle 1.2-Pakete: B01, M01, L01, P02, R01, E01, D04 – keine 1.1-Lücke); `decisions` (D02, offen,
Welle 6); `search` (S02, offen, Welle 6; ohne AI-120/AI-121, siehe oben). Ohne Gerüst, neu: `questions` (D06), `log` (U02).
Platzhalter innerhalb gebauter Bereiche: Reiter „Konten“ in `settings/AiSettingsSection.tsx` („bis M4-P01“) – Lücke AI-009.

### Zusammenfassung (Stand vor den Entscheidungen; entschieden 28.11.2026, dritte Runde – Zuordnung in den Tabellen oben, Reihenfolge in `M4.md` 4.5)

Schwer (ohne Entscheidung keine benutzbare 1.1): **AI-009/AI-001/AI-010** (Schlüssel, Verbindung, Fähigkeiten, Preise – heute
nur Umgebungsvariablen). Mittel: AI-120/AI-121 (Teile einer 1.1-ID ohne Teilung in `release_split` nach 1.2 gelegt),
AI-013 „Budget erhöhen und fortsetzen“, AI-015 Cache-Oberfläche, AI-017 Rate-Limit-Hinweis, AI-005 Routing-Präferenzen,
AI-006 Ollama-URL. Gering (Einstellungen, die 1.1 auch nur über das Profil anbieten könnte – Entscheidung, ob das für 1.1
reicht): AI-003 Header, AI-004/AI-033 Fragen je Request, AI-012 Token-Zählung, AI-017 TPM/Schutzschalter, AI-021
Reparaturversuche, AI-034 Bündeln. **Nicht geprüft:** ob die Modellauswahl Suche und Preisspalten nach AI-005 hat; ob die
Profilfelder dieser Einstellungen in `os-model` überhaupt bestehen; Oberflächen außerhalb von `features/ai/**`, die eine
dieser Funktionen schon tragen könnten (gesucht nur nach Beschriftungen und `raiseBudget`).

### K4-58 Ort der KI-Konten in 1.1 (dritte Runde, 28.11.2026)
- **Fundstelle:** Vorgabe des Orchestrators (U03: „Reiter „Konten““ der KI-Einstellungen, heute Platzhalter in
  `apps/desktop/src/features/ai/settings/AiSettingsSection.tsx`); 08 AI-009 (Beschreibung: „nimmt OpenRouter als zusätzlichen
  Anbieter in den INTEG-001-Dialog auf“; Kriterium 2: „Der Dialog führt unter „KI“ damit fünf Anbieter“); 04 INTEG-001 (Dialog
  „API-Zugriff“, [M4] elf Einträge einschließlich Gemini). Gemini (AI-007) ist 1.2.
- **Unklar:** Die Spec verlangt die Konten im Dialog „API-Zugriff“, die Vorgabe nennt den Reiter „Konten“; außerdem kann die Zahl
  „elf“ in 1.1 nicht erreicht werden.
- **Möglichkeiten:** (a) Einträge im Dialog „API-Zugriff“ unter „KI“ (vier 1.1-Anbieter, gemeinsamer Zustandsautomat mit 04), der
  Reiter „Konten“ zeigt dieselbe Komponente bzw. verweist dorthin; in INTEG-001 für 1.1 „zehn Einträge“ nachtragen; (b) nur Reiter
  „Konten“, Nachtrag in AI-009 und INTEG-001 („Dialog ab 1.2“).
- **Empfehlung:** (a). **Paket:** Spec, U03. **Blockiert:** Start von U03.
- **Entschieden (Orchestrator, 28.11.2026, vierte Runde): (a).** U03 ist nicht mehr aufgehalten. Der Nachtrag in 04 INTEG-001 (zehn Einträge in 1.1) ist seit 28.11.2026 eingetragen.

---

## I Nach Teil 2 und Teil 3 von N01 (28.11.2026, fünfte Runde)

Quellen: `n01.md` (Zweig `ai/n01`, Abschnitt „Teil 2 (App und Platzhalter)“: Befunde, Blocker, Auslegungen), `n01-teil3.md` (Zweig
`ai/n01-teil3`, mit „Teil 3b“), 08 AI-005, AI-010, AI-012, AI-013, AI-020, `M4-packages.json` (nur gelesen).

### Entschieden (Orchestrator, 28.11.2026)
- **Segment-Fragen (E19, Teil 3):** Lauf in der Crawl-Pause = Lauf nach dem Crawl; die App ordnet eine veraltete Segmentzuordnung vor dem
  Laufstart neu zu; die acht Auslegungen aus Teil 3 bestätigt; `ai.decisionsRun` liefert `notices` (Anzeige D02a, D06). Spec 08 AI-020,
  Nachtrag 28.11.2026 (zu N01 Teil 3). Bau: N01 Teil 4, G1.
- **Teil 3b:** Überschreiben eines fertigen `Success` durch `Skipped (segment)` war ein Fehler gegen AI-020 („fertige bleiben
  unverändert“), behoben in `195048f6`; keine Spec-Lücke (Plan M4, Abschnitt 7, fünfte Runde).
- **Blocker:** B1 (Teil 3) und Blocker 1 – 6 (Teil 2) angenommen → N01 Teil 4 (`n01-auflagen.md` Abschnitt G). Befunde 1 und 2 (Teil 2)
  als Fehlerkorrekturen in Teil 4 (G8, G9); die Reichweite von G9 über Budget 0 hinaus hängt an K4-60.
- **Exportname:** `AI:Request Log` heißt in der Oberfläche „Anfrageprotokoll“ (de) bzw. „Request Log“ (en). Spec 08 AI-014.
- **Schließen während eines Vorschlagslaufs:** Regel wie beim Entscheidungslauf (AI-020, K4-13) – kein `busy`, Abbruch. Spec 08 AI-070,
  Querverweis in AI-020.
- **Befund 3 (Teil 2):** „Budget erhöhen und fortsetzen“ braucht eine Auswahl nur der `Budget exceeded`-Einträge → M4-D02b (`M4.md` 4.5).

### K4-59 Besitzer der Modellwahl-Teile und der Preishinweise (N01 Teil 2, Befund 4) — entschieden 28.11.2026: (a), alles zu M4-U03
- **Fundstelle:** `n01.md` Teil 2, Befund 4 und Platzhalter `pending_m4_k01::model_picker_shows_price_columns…`,
  `pending_m4_k09::openrouter_long_context_from_column`, `pending_m4_k04` (INTEG-160) mit Grund U01. Spec: 08 AI-005 („Modell je Aufgabe
  (Auswahl mit Suche und Preisspalten)“, Ausgabe „Modellauswahl mit `Model`, `Context`, `Input $/1M`, …“; Nachtrag 24.11.2026, Kriterium
  „die Modellauswahl zeigt für `M-LC` `Long Context From 1000`“); 08 AI-010 (Kriterien „Preis möglicherweise veraltet“ im
  Kostenvoranschlag und „nicht mehr verfügbar“ wie INTEG-160). Plan: 1.5 (AI-005, AI-010 in 1.1), `extra_spec_ids` von U03 (AI-005,
  AI-010 u. a.), `owns` von U01 (gebaut; `features/ai/{settings,cost}/**`) und U03 (`settings/accounts/**`, Reiter „Konten“, Dialog
  „API-Zugriff“ – **ohne** `TaskTable.tsx` und ohne `features/ai/cost/**`).
- **Unklar:** U01 hat die Modellwahl und den Voranschlag gebaut, aber diese vier Teile nicht; kein offenes 1.1-Paket hat die Dateien in
  `owns`.
- **Möglichkeiten:** (a) alles zu M4-U03, `owns` um `apps/desktop/src/features/ai/settings/TaskTable.tsx` (nur Modellwahl) und
  `apps/desktop/src/features/ai/cost/EstimateDialog.tsx` samt Feld im Voranschlag (`crates/os-app/src/commands/ai_cost.rs`, nur Hinweis)
  erweitert; (b) Modellwahl und Meldung zu U03, Hinweis „veraltet“ als kleine Auflage in N01 Teil 4; (c) alles 1.2 (P01), in 1.1
  bekannte Abweichung.
- **Empfehlung:** (a). Begründung: Kriterien von 1.1-IDs, die U03 schon trägt; alle vier Teile hängen an der Live-Modellliste bzw. den
  Preisquellen, die U03 mit „Verbinden“ und dem Preisdialog (AI-010; dort ohnehin Spalten `Long Context From` und `Verified At`) baut;
  die Reihenfolge in `features/ai/settings/**` steht (N01 Teil 2 → U03 → U02). Gegen (c): Modellwahl ohne Preise bei mehreren hundert
  OpenRouter-Modellen, ein nicht mehr gelistetes Modell endet erst im Lauf mit `Error: 400 …`. Wird U03 zu groß, ist (b) der
  kleinste Schnitt. **Paket:** Plan (`owns` in `M4-packages.json`, Orchestrator), danach Platzhaltergründe auf U03. **Blockiert:** Start
  von U03 im Umfang, nicht den Bau der übrigen Teile.
- **Entschieden (Orchestrator, 28.11.2026): (a).** `owns`/`prompt_notes` von U03 sind seit 29.11.2026 in
  `M4-packages.json` eingetragen (über `int/m4-plan5`, einschließlich der vier Platzhaltertests); Auflage an U03: die vier Platzhalter erhalten den Grund U03 statt U01.

### K4-60 Kostenlose Einträge bei erreichtem Budget (AI-013; N01 Teil 2, Befund 2) — entschieden 28.11.2026: (a), Nachtrag eingetragen (08 AI-013)
- **Fundstelle:** `n01.md` Teil 2, Befund 2 (`stops_all_ai_entries` markiert nach einer gescheiterten bezahlten Reservierung alle
  Einträge, auch kostenlose). 08 AI-013: Beschreibung „Ein Request wird nur gesendet, wenn seine Reservierung in das Crawl-Budget **und**
  in alle betroffenen Teilbudgets passt“ und „Ist das Crawl-Budget oder das Teilbudget „KI gesamt“ erreicht, erhalten alle offenen
  KI-Einträge `Budget exceeded`“; Eingabe „0 = keine kostenpflichtigen Aufrufe“; Kriterium „Bei Budget 0 werden ausschließlich
  Ollama-Aufgaben (Kosten 0) und Cache-Treffer ausgeführt“. Plan M4, Nachträge 24.11.2026 (Welle 2) Punkt 1 (Sperre nach überschrittener
  Reservierung: „kein weiterer Request“).
- **Prüfung des Spec-Texts:** Für **Budget 0** ist der Text eindeutig: Ollama-Einträge und Cache-Treffer laufen (Korrektur G9). Nicht
  eindeutig sind (1) ein im Lauf erschöpftes Budget – nach dem Wortlaut erhalten dann „alle offenen KI-Einträge“ `Budget exceeded`, also
  auch Ollama-Einträge; (2) ob „Kosten 0“ nur den Anbieter Ollama meint oder jeden Eintrag mit Reservierung 0 (Preis 0 aus API, Tabelle
  oder Nutzerüberschreibung); (3) ob die Sperre nach überschrittener Reservierung auch kostenlose Requests anhält.
- **Möglichkeiten:** (a) Einträge mit Reservierung 0 µUSD und Cache-Treffer laufen in allen Fällen weiter (Budget 0, erschöpftes
  Crawl-Budget, „KI gesamt“, Aufgaben-Teilbudget, Sperre nach überschrittener Reservierung); `Budget exceeded` nur für Einträge mit
  Reservierung > 0; `Skipped (price unknown)` bleibt; (b) nur bei Budget 0 wie (a), sonst Wortlaut der Beschreibung; (c) wie (a), aber
  kostenlos nur Ollama.
- **Empfehlung:** (a) – folgt „0 = keine kostenpflichtigen Aufrufe“ und der Sendebedingung (eine Reservierung von 0 passt immer);
  vermeidet, dass bei Budget 0 mehr läuft als bei einem kleinen, im Lauf erschöpften Budget. Nachtrag in 08 AI-013 mit Kriterium
  (z. B. Budget 0,004 USD, ein bezahlter Request erschöpft es, danach laufen die Einträge einer zweiten Aufgabe auf
  Ollama weiter, Mock-Log der bezahlten Anbieter 1). **Paket:** Spec, N01 Teil 4 (G9). **Blockiert:** nur die Reichweite von G9; G9 für Budget 0 ist frei.
- **Entschieden (Orchestrator, 28.11.2026): (a).** Nachtrag in 08 AI-013 mit drei Kriterien; ersetzt den Satz „… erhalten alle offenen
  KI-Einträge `Budget exceeded`“ der Beschreibung (jetzt: nur Einträge mit Reservierung > 0) und präzisiert die Kriterien zur Sperre nach
  überschrittener Reservierung und zu Budget 0. G9 in `n01-auflagen.md` entsprechend gefasst.

## J Sechste Runde (29.11.2026): Meldungen aus M4-D03

Quellen: Bericht `git show ai/d03:docs/plan/M4-reports/d03.md` (Zweig `ai/d03` = `c7ab40fd`, Basis `int/n01` = `e05de3f8`;
Abschnitte „Meldungen und Blocker“ M1 – M6, „Unklarheiten“ 1 – 4, „Ungeprüft“), `docs/spec/08-ai.md`,
`docs/spec/04-custom-integrations.md` (INTEG-173), `docs/plan/M4.md` (2, 4.2, 4.4, 4.5, 7), `docs/plan/M4-packages.json` (nur
gelesen). Zeilenangaben ohne Zweig beziehen sich auf `main` = `5cb15816` (N01 ist seit 29.11.2026 gemergt); Dateien aus dem
Paket mit `ai/d03:`. Nichts gebaut, nichts getestet.

**Gesamtbild:** Die fünf Fragendateien und ihre Tests sind in Ordnung; das Gate ist grün, und keine Meldung liegt in `owns` von
D03. **D03 kann unverändert gemergt werden.** Die Meldungen M1 – M4 sind echte Lücken außerhalb des Pakets: Zwei davon (M1 Prädikat-
Antwort, M3 Bibliothek nicht eingebunden) verhindern, dass die Bibliotheksfragen in der App überhaupt wirken; ohne Fix ist 1.1 nicht
abnahmefähig. Kein offenes Paket der Welle 6 besitzt die betroffenen Dateien (`ai_suggest.rs` zuletzt N01; `decisions/{format,input,
library}`, `run/items.rs`, Schema zuletzt D01/N01). Vorschlag: zwei kleine neue 1.1-Pakete **M4-D01b** (Kern: K4-62, K4-63, K4-64,
Teil von K4-71) und **M4-V01b** (Vorschläge: K4-61), JSON-Auszüge am Ende des Abschnitts.

### Entschieden (Orchestrator, 29.11.2026)
Alle Vorschläge zu K4-61 … K4-72 angenommen: K4-61 (a) M4-V01b, Nachtrag 08 AI-070; K4-62 (a) Pflichtfeld `required` in `inputs`
(Nachträge 08 AI-030, AI-032, AI-054, AI-055), gebaut in M4-D01b, die zwei Bibliotheksdateien bleiben 1.0.0, **dem Nutzer zum
Widerspruch gemeldet**; K4-63 (a) M4-D01b, bei gleicher `id` gewinnt die Systemfrage, der Profileintrag wird nicht verwendet und im
Lauf als Hinweis gemeldet (`notices`), „Aktivieren“ schreibt nur die `id` nach `ai.active_questions` (Nachtrag 08 AI-031); K4-64 in
M4-D01b; K4-65 E8 in `M4.md` berichtigt; K4-66 Nachtrag 08 Abschnitt C; K4-67, K4-68 bestätigt; K4-69 Nachtrag 08 AI-051; K4-70 (a)
Nachtrag 08 AI-055; K4-71 wie vorgeschlagen (Nachträge 08 AI-053, AI-054, AI-055) – D02a prüft zuerst, ob das ONPAGE-147-Ergebnis je
URL lesbar vorliegt, und meldet, falls nicht (dann geht `Disagrees With Heuristic` nach 1.2); K4-72 zu D02a. `M4-packages.json` über
`int/m4-plan6`.

### K4-61 Standard-Geltungsbereich der Vorschläge erkennt die echten Antworten von AI-054/AI-055 nicht (D03 M1) — entschieden 29.11.2026: (a)
- **Befund stimmt.** `crates/os-app/src/commands/ai_suggest.rs:103-107` (`answer_false`) erkennt nur `false`, `{"value": false}` und
  `{"answer": false}`; Aufruf im Standard-Geltungsbereich `ai_suggest.rs:352-362`. Die Engine speichert für Prädikate
  `{"type": "predicate", "probability": p}` (`crates/os-ai/src/adapters/openai_decisions/answer.rs:30-35`, serialisiert in
  `crates/os-ai/src/decisions/exec/mod.rs:1635-1643` `answer_value`, gelesen über `crates/os-store/src/ai/suggestions.rs:703-717`).
  Kein Wahrheitswert, also nie ein Treffer: Keine URL kommt über `Title Not Matching Content (AI)` bzw. `Meta Description Not
  Matching Content (AI)` in den Standard-Geltungsbereich (08 AI-070 Kriterium Zeile 1390, AI-072 Zeile 1441). Die Wahl-Antworten
  (`answer_text`, `ai_suggest.rs:95-101`, Feld `choice`) passen dagegen zum Format der Engine.
- **Wirkt es schon auf `main`?** Nur latent, hinter dem Schalter „KI (Vorschau)“: Auf `main` gibt es noch keine Bibliotheksdatei
  (`resources/ai/questions/` enthält nur `schema/`), und der Lauf kennt nur Profilfragen (K4-63). Treffen kann es heute nur einen
  Nutzer, der im Profil selbst eine Frage mit der `id` `title-matches-content` anlegt. Sichtbar wird der Fehler, sobald D03 und K4-63
  gemergt sind – dann fehlt die KI-Menge im Standard-Geltungsbereich ohne Meldung.
- **Schwellwert:** 08 AI-037 (Zeile 1169): `<Q> = true` bei Wahrscheinlichkeit ≥ `true_at`, Standard 0,5; `false` also bei
  `p < true_at`. `true_at` steht je Frage in `thresholds` (AI-030, Nachtrag K4-45: optional, fehlt es, gelten die Standards); im Kern
  `QuestionDef.thresholds: Option<Value>` (`crates/os-ai/src/decisions/format/mod.rs:306`, „ausgewertet von M4-D02“ – `decisions::results`
  ist Stub). AI-041 (Zeilen 1227/1228) leitet das Issue ebenfalls aus „AI-054 `false`“ ab. **Wichtig:** Die unveränderliche Kopie in
  `ai_questions` taugt nicht als Quelle, weil eine Schwellwertänderung die Version nicht erhöht (AI-031) – maßgeblich ist die aktive
  Definition (Profil bzw. Bibliothek). Schwellwerte für Systemfragen ohne Kopie: K4-72.
- **Welche Tests hätten es merken müssen:** `crates/os-app/tests/ai_suggest_v01.rs:458-462` und
  `crates/os-app/tests/acceptance_v01_app.rs:752-754` setzen Antworten in Formen ein, die die Engine nie schreibt (`'false'`,
  `{"value":false}`); V01 und D01 entstanden parallel in Welle 5, ein Vertragstest für `answer_json` fehlt. Der Ersatz des Platzhalters
  `pending_m4_v01::default_scope_includes_ai_mismatch_filters` (AI-070 [M4]) durch D03 (`ai/d03:crates/os-ai/tests/questions_library.rs:721`)
  prüft nur den Teil in `os-ai`/`os-store` (Antworten mit `p < 0,5` sind genau die unpassenden Seiten), nicht den Geltungsbereich in
  `os-app`. Er darf für Q11/G11 **nicht** als Abdeckung des AI-070-Kriteriums zählen; die echte Prüfung bringt M4-V01b.
- **Einordnung:** Produktfehler (Integrationsfehler zwischen V01 und D01), dazu eine kleine Spec-Lücke: Der Filtername im Kriterium ist
  der Issue-Name aus AI-041 (1.2); was er in 1.1 ohne Issues bedeutet, sagt die Spec nicht.
- **Möglichkeiten:** (a) neues kleines Paket **M4-V01b** (S): `answer_false` erkennt `{"type":"predicate","probability":p}` mit
  `p < true_at` (aktive Definition der Frage, sonst 0,5); Test mit Antworten, die ein `DecisionRun` gegen den ai-mock geschrieben hat;
  (b) als Auflage in D02a (dort entsteht die Schwellwertlogik; D02a ist aber schon über L und hat `ai_suggest.rs` nicht in `owns`);
  (c) bis D04 (1.2) liegen lassen – dagegen: AI-070 … AI-072 sind 1.1-IDs, der Fehler bliebe ohne Meldung.
- **Vorschlag: (a).** Die bisherigen Formen (`false`, `{"value": false}`, `{"answer": false}`) dürfen erkannt bleiben (Tests
  unverändert). D02a übernimmt danach die Schwellwertquelle (K4-72; `owns`-Zusatz unten), damit es nur eine Auswertung von `true_at` gibt.
- **Abnahmekriterium für V01b (Vorschlag Spec-Nachtrag 08 AI-070, Wortlaut):** „**Nachtrag 29.11.2026 (Klärung K4-61) – KI-Filter im
  Standard-Geltungsbereich in 1.1:** Bis zu den Issues aus AI-041 (Release 1.2) enthält `Title Not Matching Content (AI)` im
  Standard-Geltungsbereich der Title-Vorschläge die URLs, deren Antwort auf die Frage `title-matches-content` (AI-054) den Status
  `Success` oder `Success (cached)` hat und nach AI-037 `false` ist (Wahrscheinlichkeit < `true_at` der aktiven Frage, Standard 0,5);
  `Uncertain` ändert daran nichts. Für Meta Descriptions gilt dasselbe mit `meta-description-matches-content` (AI-055) und `Meta
  Description Not Matching Content (AI)` (AI-072).
  - [ ] Fixture-Site, Lauf der Bibliotheksfragen AI-054 und AI-055 gegen den ai-mock, danach Title-Vorschläge mit Standard-
    Geltungsbereich: Die Seite mit unpassendem Title (Wahrscheinlichkeit 0,08) liegt im Geltungsbereich; mit `true_at` = 0,05 nicht
    mehr, sofern sie in keinem anderen Filter der Vereinigung steht. Dasselbe für die Seite mit unpassender Meta Description.
  - [ ] Eine Antwort mit Wahrscheinlichkeit 0,50 bei `true_at` 0,5 bringt die URL nicht in den Geltungsbereich, 0,4999 schon.“
- **Paket:** neu M4-V01b (Welle 6, nach D03), 1.1. **Blockiert:** nicht AI-050/051/053/054/055, aber die Abnahme von AI-070,
  AI-071, AI-072 (1.1) und A11.

### K4-62 AI-054/AI-055 „Seite ohne Title bzw. ohne Meta Description → `Skipped (empty input)`“ (D03 M2) — entschieden 29.11.2026: (a)
- **Befund stimmt.** `crates/os-ai/src/decisions/input/mod.rs:304-359` (`build_values`): `Skipped (empty input)` nur, wenn **kein**
  gewähltes Feld einen Wert hat (`any`, Zeilen 355-358); einzige Ausnahme: Bildfragen ohne Bild (Zeilen 352-354 – ein implizites
  Pflichtfeld gibt es also schon). Schema und `QuestionDef` kennen kein Pflichtfeld (`resources/ai/questions/schema/question.schema.json`,
  `additionalProperties: false`; `format/mod.rs` `deny_unknown_fields`).
- **Spec wörtlich:** AI-054 (Zeilen 1322, 1325): Eingaben `title`, `h1`, `page_text` (max. 3.000); Kriterium „Seite ohne Title →
  `Skipped (empty input)` (kein Request)“. AI-055 (Zeilen 1333, 1336): Eingaben `meta_description`, `title`, `h1`, `page_text`;
  „Seite ohne Meta Description → `Skipped (empty input)`“. AI-032 (Zeile 1069): „Sind **alle** gewählten Felder einer URL leer (z. B.
  Title-Frage auf Seite ohne Title), wird nichts gesendet: `Skipped (empty input)` (wie INTEG-173)“. INTEG-173 (04, „Ist die
  Inhaltseingabe für eine URL leer …“) kennt nur **eine** Inhaltseingabe je Prompt. Mit mehreren Feldern widersprechen sich AI-032
  (alle leer) und AI-054/AI-055 (ein bestimmtes Feld leer) – das Beispiel in AI-032 setzt eine Frage nur mit `title` voraus.
- **Einordnung:** Spec-Lücke (Widerspruch innerhalb von 08), mit Kernfolge. Besitzer von Schema und `decisions::{format,input}`: D01
  (gemergt; `owns` `resources/ai/questions/schema/**`, `decisions/{format,…,input,…}/**`); in Welle 6 besitzt sie niemand.
- **Möglichkeiten:**
  (a) **Pflichtfeld am Eingabefeld:** Objektform eines `inputs`-Elements um `"required": true` erweitern (wie `max_chars`, AI-030
  Nachtrag 26.11.2026); ist ein Pflichtfeld leer → `Skipped (empty input)`, sonst gilt AI-032 unverändert. Vorteil: `required` gehört
  zu `inputs`, ist damit nach AI-031 ohne Zusatzregel eine inhaltliche Änderung; derselbe Mechanismus deckt in 1.2 AI-056 ab
  („Bilder mit leerem Alt werden nicht bewertet“), dort heute nur durch die Sonderregel für `image`.
  (b) eigenes Feld `required_inputs` (Vorschlag des Bauers): gleiche Wirkung, aber Zusatzregeln nötig (muss Teilmenge von `inputs`
  sein; ob inhaltliche Änderung, ausdrücklich in AI-031 nennen).
  (c) Spec-Nachtrag: Kriterium gilt nur, wenn Title **und** übrige Eingaben leer sind (Bau bleibt). Folge: Seiten ohne Title werden
  gefragt (Kosten; das Modell bewertet einen leeren Title), sichtbares Verhalten weicht vom heutigen Spec-Text ab → Nutzerentscheidung.
  (d) implizit „erstes Feld ist Pflicht“ – verdeckte Regel, trifft Nutzerfragen unerwartet; verworfen.
- **Vorschlag: (a).** Die D03-Dateien sind noch nicht ausgeliefert: `required` wird in den beiden Dateien bei Version **1.0.0** gesetzt
  (keine Erhöhung). Spaltenwerte der Fixture-Site ändern sich nicht (keine Fixture-Seite ohne Title oder Meta Description; geprüft
  per `grep` über `tests/fixtures/ai/site/**/*.html`), die Prüfwerte 22/23/111 bleiben.
- **Spec-Nachtrag (Textvorschlag, 08 AI-030):** „**Nachtrag 29.11.2026 (Klärung K4-62) – Pflichtfelder:** Ein Element von `inputs`
  darf als Objekt `{"field": "<feld>", "required": true}` angegeben werden; `required` ist für jedes Feld zulässig, `max_chars` weiter
  nur für `page_text`, beide zusammen sind erlaubt. Ist ein Pflichtfeld für eine URL (bzw. ein Bild) leer, wird nichts gesendet:
  `Skipped (empty input)`, auch wenn andere Felder Werte haben. Ohne Pflichtfeld gilt AI-032 unverändert. Bei `subject = image` ist
  `image` immer Pflichtfeld. Hinzufügen oder Entfernen von `required` ist eine Änderung von `inputs` (AI-031, Minor-Erhöhung).
  - [ ] Frage mit Eingaben `title` (Pflicht), `h1`, `page_text` auf einer Seite ohne Title mit H1 und Text → `Skipped (empty input)`,
    Mock-Log 0 Requests; dieselbe Frage ohne `required` → 1 Request.
  - [ ] `required` mit einem anderen Wert als `true`/`false` oder ein unbekanntes Feld im Objekt → Speicherfehler mit Feldangabe.“
  In AI-054 „Eingaben `title` (Pflichtfeld), `h1`, `page_text` …“, in AI-055 „`meta_description` (Pflichtfeld), …“; in AI-032 Kriterium
  Zeile 1069 der Zusatz „bzw. ein Pflichtfeld (AI-030, Nachtrag 29.11.2026)“.
- **Paket:** neu M4-D01b (Kern, Schema, die zwei Bibliotheksdateien nach dem Merge von D03, Tests „Seite ohne Title/Meta
  Description“ getaggt `// spec: AI-054` bzw. `AI-055`); D06 Etappe b (Formular) bekommt das Kästchen „Pflichtfeld“ (Zusatz
  `prompt_notes` unten). 1.1. **Blockiert:** je das erste Kriterium von AI-054 und AI-055.

### K4-63 Bibliothek zur Laufzeit nicht eingebunden; der KI-Lauf kennt nur Profilfragen (D03 M3) — entschieden 29.11.2026: (a)
- **Befund stimmt und reicht weiter als gemeldet.** (1) Kein Code außerhalb der Tests liest `resources/ai/questions/library/`; die
  übrigen Datendateien sind über `include_str!` eingebettet (`crates/os-ai/src/catalog/pricing.rs:21` `BUNDLED_PRICING`,
  `catalog/limits.rs:13`, `decisions/format/mod.rs:24` für das Schema). `library::load_dir` (`decisions/library/mod.rs:102-125`) braucht
  einen Pfad zur Laufzeit. (2) **Zusätzlich:** `crates/os-ai/src/run/items.rs:40-52` (`active_questions`) sucht jede aktive `id` nur in
  `cfg.ai.questions` (Profil) und meldet sonst „Frage nicht im Profil“ (Zeile 50). Alle Wege laufen hier durch (`run/job.rs:623, 726`,
  `run/queue.rs:183`, `os-app/src/commands/ai_run.rs:197, 289, 380`, `os-cli/src/exec.rs:418`). Eine aktivierte Systemfrage liefe also
  auch mit eingebetteter Bibliothek nicht, solange ihre Definition nicht ins Profil kopiert wird – und eine Kopie im Profil verfehlt
  AI-031 („Bibliotheksfragen werden mit App-Updates aktualisiert“). (3) `ai.questionsList` ist Stub (`crates/os-app/src/commands/ai_catalog.rs:57, 102`,
  Besitzer noch „M4-D01“).
- **Liegt es bei D06?** Nein. D06 besitzt nur `os-app`-Commands, DTO und Oberfläche; die `prompt_notes` sagen „Kern … nur aufrufen,
  nicht ändern – fehlt eine Kernfunktion, abbrechen und melden“ und „Systemfragen aus `resources/ai/questions/library/`“ ohne
  Ladeweg. D06 würde abbrechen. `library/mod.rs` hatte zuletzt N01 (nur C16), `run/items.rs` N01 Teil 3; beide gemergt, in Welle 6
  ohne Besitzer.
- **Einordnung:** Planlücke (Verdrahtung fehlt in allen `owns`).
- **Möglichkeiten:** (a) neues Kernpaket **M4-D01b**: `library::BUNDLED`/`bundled()` (eingebettet, je Datei geprüft), `active_questions`
  löst `id`s zuerst gegen die eingebettete Systembibliothek, dann gegen `ai.questions` auf; Test `bundled()` = `load_dir(library)`;
  D06 hängt für den Reiter „System“ an D01b; (b) D06 um die beiden Kerndateien erweitern (D06 ist schon L; Kernänderung ohne
  Kern-Tests im Paketzuschnitt); (c) D03 erweitern (D03 ist ein Datenpaket, Gate grün – dann neues Gate).
- **Vorschlag: (a).** Dazu Regel bei gleicher `id`: Systemfragen sind schreibgeschützt (AI-031), Benutzerkopien tragen `-custom`/`-copy`;
  ein Profileintrag mit der `id` einer Systemfrage wird nicht verwendet und im Lauf als Hinweis gemeldet (`notices`, 08 AI-020,
  Nachtrag 28.11.2026 (d)). D06: „Aktivieren“ einer Systemfrage schreibt nur die `id` nach `ai.active_questions`, keine Definition
  nach `ai.questions`.
- **Spec:** keine Änderung nötig (AI-031 deckt es); die Gleich-`id`-Regel ist eine Auslegung – Bestätigung durch den Orchestrator,
  bei Wunsch als Nachtrag in AI-031.
- **Paket:** neu M4-D01b; Zusatz D06 (`depends_on`, `prompt_notes`). 1.1. **Blockiert:** die Nutzung der fünf Fragen in App, CLI und
  Zeitplanung (A11) und den Reiter „System“ in D06; die Kerntests von AI-050 … AI-055 (über `load_dir`) nicht.

### K4-64 CI-Test der strikten Fallback-Schemas sieht die Bibliothek nicht (D03 M4) — entschieden 29.11.2026: (a)
- **Befund stimmt.** `crates/os-ai/tests/pending_m4_k06.rs:127-142` (`library_questions`) lädt `resources/ai/questions` (dort nur
  `schema/`, `load_dir` ist nicht rekursiv) und drei Fixture-Ordner; der Test `schema_generated_fallback_schemas_are_strict`
  (Zeilen 144-157, `// spec: AI-021 [M4]`) prüft die ausgelieferten Fragen also nicht. Kriterium 08 AI-021 Zeile 940: „… für alle
  automatisch erzeugten Fallback-Schemas (AI-034) der Fragenbibliothek“. `decisions_library.rs:299-308` liest richtig `library/`.
- **Einordnung:** Lücke im Test (kein Produktfehler); Datei gehörte N01 (gemergt) bzw. N02 (1.2), D03 nur für Ignores.
- **Möglichkeiten:** (a) in M4-D01b: `library_questions` lädt die Bibliothek über `library::bundled()` (K4-63) plus die Fixture-Ordner –
  der Test prüft dann genau das, was ausgeliefert wird; (b) Einzeiler `resources/ai/questions/library` in D03 nachziehen (D03-`owns`
  erweitern, neues Gate); (c) N02 (1.2) – zu spät für das 1.1-Kriterium.
- **Vorschlag: (a)**, Fallback (b), falls D01b nicht kommt. **Paket:** M4-D01b, 1.1. **Blockiert:** nur die Vollständigkeit von AI-021.

### K4-65 `source_url`/`verified_at` in Fragendateien (D03 M5) — entschieden 29.11.2026: (a)
- **Befund stimmt:** Schema `additionalProperties: false`, `QuestionDef` mit `deny_unknown_fields` (`format/mod.rs:287-289`). **Die Spec
  verlangt die Felder für Fragen nicht:** 08 Zeile 7 nennt sie nur für belegte Anbieterwerte in `pricing.json`, `provider-limits.json`,
  `provider-policies.json`, `ai-crawlers.json`; „Datendateien statt Code“ (Zeile 201) ohne Quellenpflicht. Weiter ist nur Plan E8
  (`M4.md` Zeile 173: „Preise, Limits, Richtlinien, Fragen, Prompts und der AI-Crawler-Katalog … mit `source_url` und `verified_at`“).
- **Einordnung:** Planlücke (E8 weiter als die Spec); kein Handlungsbedarf im Bau.
- **Möglichkeiten:** (a) E8 berichtigen: Quellenpflicht nur für die vier genannten Dateien; Fragen- und Prompttexte sind eigene
  Formulierungen ohne externe Quelle und tragen beide Felder nicht; (b) Schemafelder ergänzen – ohne Inhalt, nur Formalismus.
- **Vorschlag: (a).** Textvorschlag für `M4.md` 2, E8: „… Preise, Limits, Richtlinien und der AI-Crawler-Katalog liegen unter
  `resources/ai/` mit `source_url` und `verified_at` (08, Vorbemerkung); Fragen und Prompts liegen ebenfalls dort, als eigene
  Formulierungen ohne diese Felder (Klärung K4-65).“ **Paket:** Plan (Orchestrator). **Blockiert:** nichts.

### K4-66 Ablageort der Bibliothek (D03 M6) — entschieden 29.11.2026: (a)
- **Befund stimmt:** 08 Abschnitt C (Zeile 1272) „Alle Fragen liegen als `resources/ai/questions/<id>.question.json` vor“; Bau,
  `owns` von D03 und `decisions_library.rs:303`: `resources/ai/questions/library/`. AI-031 (Zeile 1045, „unter `resources/ai/questions/`“)
  passt zu beidem. Vorbild: AI-030 Zeile 1017 „(Pfad an den Bau angepasst, Entscheidung des Orchestrators 26.11.2026)“.
- **Einordnung:** Spec-Lücke (Pfad), kein Bauthema.
- **Vorschlag:** Spec-Nachtrag in Abschnitt C, Satz 1: „Alle Fragen liegen als `resources/ai/questions/library/<id>.question.json`
  vor (Pfad an den Bau angepasst, Klärung K4-66, 29.11.2026); das Schema liegt unter `resources/ai/questions/schema/` (AI-030).“
  **Hinweis für 1.2:** M4-R01 besitzt `resources/ai/questions/system/redirect-target.json` (interne Vorlage, ohne Endung
  `.question.json`, nicht Teil des Bibliotheksdialogs) – beim Neuschnitt (K4-18) Endung und Ladeweg (`bundled()` oder eigener) prüfen.
  **Paket:** Spec (Orchestrator). **Blockiert:** nichts.

### K4-67 Format der Golden-Dateien `page-type.csv` und `search-intent.csv` (D03 Unklarheit 1) — entschieden 29.11.2026: (a)
- **Befund:** 08 AI-050 (Zeile 1281) und AI-051 (Zeile 1293) nennen nur „Filterzähler entsprechen `tests/golden/ai/…`“. D03 hat
  festgelegt: `Filter,Count`, je Wert `<Q>: <value>` in Definitionsreihenfolge (auch Zähler 0), danach `<Q>: Low Confidence`; die Tests
  leiten die Zähler aus `ai_answers` ab, weil Filter (AI-037) noch nicht gebaut sind (D02a).
- **Einordnung:** Spec-Lücke (Format), kein Fehler. Die eigentliche Prüfung „Filterzähler“ kann erst D02a leisten.
- **Möglichkeiten:** (a) Format von D03 bestätigen; D02a prüft seine Filterzähler (rechte Übersicht) gegen beide Dateien, ohne sie zu
  ändern, und meldet Abweichungen; (b) D02a legt das Format fest und schreibt die Dateien neu (`owns`-Wechsel).
- **Vorschlag: (a).** Zusatz `prompt_notes` D02a (unten). **Paket:** D02a, 1.1. **Blockiert:** nichts zusätzlich (die Filterteile der
  Kriterien hängen ohnehin an D02a).

### K4-68 Seitentypen der Fixture-Seiten ohne Vorgabe (D03 Unklarheit 2) — bestätigt 29.11.2026
- **Befund:** 08 AI-050 legt nur 1 × `homepage`, 3 × `category`, 5 × `product`, 1 × `contact`, 1 × `legal`, 1 × `search-results` fest
  („u. a.“); Summe 22. Die übrigen acht (`article` × 6, `error` × 2, `other` × 2) setzt der Mock; `/wrong-title` und `/wrong-description`
  sind bewusst nicht `product`. Das widerspricht nichts in 08 (12 + 10 = 22).
- **Einordnung:** kein Handlungsbedarf. **Vorschlag:** als Festlegung des Mocks bestätigen; D02a und Q11 nehmen die Golden-Datei als
  Maßstab. **Paket:** –. **Blockiert:** nichts.
- **Nachtrag 29.11.2026 (Abnahme D03, U5):** Ob der Gesundheitsratgeber zu „Ratgeber → `informational`“ (AI-051) gehört, lässt die
  Spec offen; der Mock antwortet `informational`, die Golden-Datei zählt ihn so. Fällt unter diese Festlegung (Mock und Golden sind
  Maßstab), keine neue Klärung.

### K4-69 AI-051 „Konsistenztest gegen `prompt-library.json`“ (D03 Unklarheit 3) — entschieden 29.11.2026: (a)
- **Befund stimmt:** 08 AI-051 Zeile 1292 verlangt den Vergleich mit `prompt-library.json`; die Datei (04 INTEG-168, Zeile 1909:
  `resources/ai/prompt-library.json`) baut M4-P03 (1.2; `spec_ids` mit INTEG-168). D03 vergleicht in 1.1 mit der Wortliste aus dem
  Text von INTEG-168. **Nebenbefund:** P03 besitzt `resources/ai/prompts/**`, 04 nennt `resources/ai/prompt-library.json` – beim
  Neuschnitt von P03 (K4-18) klären.
- **Einordnung:** Spec-Lücke (Kriterium setzt eine 1.2-Datei voraus).
- **Möglichkeiten:** (a) Spec-Nachtrag: in 1.1 gegen die Wortliste in 04 INTEG-168, ab der Datei gegen die Datei; P03 stellt den Test
  um; (b) die Wortliste jetzt als Datei vorziehen – greift in den P03-Bereich (1.2) vor.
- **Vorschlag: (a).** Text 08 AI-051: „**Nachtrag 29.11.2026 (Klärung K4-69):** Bis `resources/ai/prompt-library.json` (INTEG-168,
  Release 1.2) ausgeliefert wird, prüft der Konsistenztest gegen die Antwort-Wortliste der Vorlage `search-intent` in 04 INTEG-168;
  danach gegen die Datei.“ Zusatz für P03 (1.2, unten). **Paket:** Spec; P03 (1.2). **Blockiert:** nichts, wenn nachgetragen.

### K4-70 AI-055 „Standardtexte, die auf vielen Seiten gleich sind“ (D03 Unklarheit 4) — entschieden 29.11.2026: (a)
- **Befund:** 08 AI-055 Zeile 1332 nennt als `false` u. a. „Standardtexte, die auf vielen Seiten gleich sind“. Die Frage bekommt nur
  die Felder **einer** URL (AI-032); ob ein Text auf anderen Seiten steht, kann das Modell nicht sehen. Auf der Fixture-Site sind die
  Meta Descriptions der Kategorien 1–3, Ratgeber 1–3 und Produkte 1–4 gleich; der Mock antwortet dort `true`, das Kriterium nennt nur
  die unpassende Seite (Zeile 1337). D03 hat die Anweisung als „stock text that could stand on many pages alike“ gefasst.
- **Einordnung:** Spec-Lücke (Beschreibung verspricht mehr, als die Eingaben erlauben).
- **Möglichkeiten:** (a) Spec-Nachtrag: gemeint sind erkennbar allgemeine Texte; seitenübergreifende Dubletten meldet ONPAGE-101 ff.
  (`Duplicate`), der ohnehin im Standard-Geltungsbereich der Meta-Description-Vorschläge liegt (AI-072); (b) neues Eingabefeld (z. B.
  Zahl der Seiten mit gleicher Meta Description) – neuer Umfang in AI-032, sichtbares Verhalten → Nutzer.
- **Vorschlag: (a).** Text 08 AI-055: „**Nachtrag 29.11.2026 (Klärung K4-70):** „Standardtexte, die auf vielen Seiten gleich sind“
  meint Texte, die erkennbar allgemein sind und auf jede Seite passen könnten; ob derselbe Text auf anderen Seiten steht, sieht die
  Frage nicht (Eingaben je URL, AI-032). Seitenübergreifend gleiche Meta Descriptions meldet der Filter `Duplicate` (ONPAGE-101 ff.).“
  **Paket:** Spec. **Blockiert:** nichts.

### K4-71 Teilkriterien der 1.1-Fragen ohne Besitzer oder mit 1.2-Abhängigkeit (D03 „Ungeprüft“) — entschieden 29.11.2026: (a)
- **Befund** (je Punkt Kriterium, Abhängigkeit, Stand):
  1. „… und im Issue“ (AI-054 Zeile 1326, AI-055 Zeile 1337), Issue `Soft 404 / Placeholder (AI)` (AI-053 Ausgabe): Issues aus
     Antworten sind AI-041 = M4-D04 (**1.2**); die D03-Dateien haben kein `issues`-Feld (Format legt D04 fest). In 1.1 nicht prüfbar.
  2. Filter `AI Soft 404: Disagrees With Heuristic` (AI-053 Zeilen 1312 und 1316, Kriterium „enthält die Platzhalterseite“): steht in keinen
     `prompt_notes`; gehört zu den Filtern des Tabs (D02a), braucht das Ergebnis von ONPAGE-147 je URL.
  3. Filterzähler `AI Soft 404: True` = 2, `Low Confidence`, Golden-Zähler (AI-050, AI-051, AI-053): D02a (Filter nach AI-037), siehe
     K4-67; heute nur aus `ai_answers` abgeleitet.
  4. „Bei mehreren Titles (ONPAGE-098) wird `Title 1` verwendet“ bzw. `Meta Description 1` (AI-054 Zeile 1327, AI-055 Zeile 1338):
     Verhalten ist gebaut (`crates/os-engine/src/ai_input.rs:199` liest `u.title_1`, `u.meta_desc_1`), aber kein Test trägt das
     Kriterium (`git grep "spec: AI-05[45]" main` ohne Treffer).
- **Einordnung:** Planlücke (2, 4) und Spec-Lücke für 1.1 (1, wie die Bildfragen in AI-030, Nachtrag 28.11.2026).
- **Möglichkeiten:** (a) (1) Spec-Nachtrag „in 1.1 nicht anwendbar, kommt mit AI-041“; (2) und (3) zu D02a; (4) Test in M4-D01b;
  (b) wie (a), aber (2) nach 1.2 (Nachtrag „in 1.1 nicht anwendbar“) – kleiner für D02a.
- **Vorschlag: (a);** wird D02a zu groß, (2) nach (b). Text für 08 AI-053, AI-054, AI-055 (je eine Zeile): „**Nachtrag 29.11.2026
  (Klärung K4-71):** Das Issue (AI-041) kommt mit Release 1.2; in 1.1 ist der Teil „im Issue“ der Kriterien nicht anwendbar.“ Für Q11
  in die `prompt_notes` (unten). **Paket:** Spec; D02a (2, 3); M4-D01b (4). 1.1. **Blockiert:** ohne Entscheidung meldet Q11 AI-053,
  AI-054 und AI-055 als unvollständig.
- **Hinweis 29.11.2026 (Abnahme D03, „Nicht geprüft“):** Der Testagent schreibt, die Phrasenerkennung aus ONPAGE-147 sei nicht gebaut.
  Das trifft nicht zu: `crates/os-analyze/src/tabs/content.rs:297` (Filter `Soft 404 Pages`) und `:334` (`SOFT404`, Abgleich von
  `url_ext.content.soft404_text` mit `content.soft404_phrases`), Test `crates/os-analyze/tests/n08_content.rs:77` (`// spec: ONPAGE-147`).
  Die Prüfung, die D02a zuerst macht, hat damit einen Ansatzpunkt; der Hinweis steht in den `prompt_notes` von D02a.

### K4-72 Schwellwerte je Frage haben im Profil keinen Ablageort (Folge aus K4-61) — entschieden 29.11.2026: (a)
- **Befund:** 08 AI-037 (Zeile 1169): Schwellwerte „je Frage einstellbar, wirken sofort ohne neue Requests und sind Teil von Profil
  und Crawl-Datei“. Heute stehen sie nur in der Fragendefinition (`QuestionDef.thresholds`); `crates/os-model/src/config/ai.rs`
  (`questions`, `active_questions`, Zeilen 12-13) hat kein Feld dafür. Für Benutzerfragen geht das über die Definition im Profil; für
  **Systemfragen** (nach K4-63 nicht im Profil, schreibgeschützt nach AI-031) gibt es keinen Ort. D02a baut die Schwellwertfelder,
  hat `os-model` aber nicht in `owns`.
- **Einordnung:** Planlücke.
- **Möglichkeiten:** (a) D02a legt ein Profilfeld der Schwellwerte je Frage-`id` an (Vorrang vor `thresholds` der Definition), Lesefunktion
  in `decisions::results`, und stellt den Standard-Geltungsbereich der Vorschläge (`ai_suggest.rs`, nach V01b) auf diese Funktion um;
  (b) Schwellwerte von Systemfragen in 1.1 nicht einstellbar (nur Standard bzw. Benutzerkopie) – Nachtrag in AI-037, sichtbares
  Verhalten → Nutzer.
- **Vorschlag: (a).** **Paket:** D02a (`owns`-/`prompt_notes`-Zusatz unten), 1.1. **Blockiert:** nicht die fünf IDs; AI-037 (D02a).

### Nachtrag 29.11.2026: unabhängige Abnahme von D03

Quelle: `git show ai/d03-tests:docs/plan/M4-reports/d03-tests.md` (Zweig `ai/d03-tests` = `80daa75d`; 25 Tests, 23 grün, 2 rot;
„ABNAHME MIT BEFUNDEN“). B1 (zwei rote Tests) ist K4-62, U2 ist K4-62, U3 ist K4-66, U4 ist K4-69; U5 fällt unter K4-68 (Nachtrag
dort); „Nicht geprüft“ geht nicht über K4-67 … K4-71 hinaus, bis auf die Berichtigung zu ONPAGE-147 (Hinweis unter K4-71). Neu:

### K4-73 Seitentyp im Standardprofil: `structured_data_types` nicht erhoben → kein Ergebnis (Abnahme D03, U1)
- **Befund stimmt** (Test `page_type_without_structured_data_extraction_follows_k4_26` auf `ai/d03-tests`, grün): Im Standardprofil
  erhält die Bibliotheksfrage Seitentyp auf allen 22 Seiten von S `Skipped (input unavailable)`, kein Request. Wer AI-050 mit
  Standardeinstellungen aktiviert, bekommt kein Ergebnis – auch nicht für Seiten, deren Typ aus URL, Title, H1 und Text klar ist.
- **Spec wörtlich:** AI-050 (08 Zeile 1286): Eingaben `url`, `title`, `h1`, `h2`, `structured_data_types`, `page_text`; Kriterium „die
  Summe aller Wert-Filterzähler ist 22 (= |S|)“ ohne Angabe zur Extraktion. AI-032, Nachtrag K4-24/K4-26 (Zeile 1084): „`structured_data_types`
  wird nur gefüllt, wenn die Extraktion strukturierter Daten im Crawl eingeschaltet war (… standardmäßig **aus**, die Extraktion ist
  opt-in). War sie aus, ist das Feld „nicht vorhanden“ (NULL) … Fragen, die das Feld brauchen, erhalten dann `Skipped (input unavailable)`“;
  Punkt (3) (Zeile 1088): „Einträge, denen ein Feld fehlt, erhalten `Skipped (input unavailable)`“; Kriterium Zeile 1094 (K4-26) ebenso.
  Spec und Bau sind also widerspruchsfrei – der Widerspruch liegt zwischen AI-050 (Standardfrage der Bibliothek, Kriterium „Summe 22“)
  und der Opt-in-Extraktion.
- **Einordnung:** Spec-Lücke mit sichtbarer Folge (eine Bibliotheksfrage wirkt im Standardprofil nicht) → Entscheidung Nutzer.
- **Möglichkeiten** (Kosten: Fixture-Site 22 Requests je Lauf statt 0; bei n Seiten in S n Requests – das ist der beabsichtigte
  Normalfall der Frage):
  (a) **Nicht erhobene Felder ohne Pflicht-Kennzeichen werden weggelassen** – allgemein für alle Felder: `Skipped (input unavailable)`
  nur noch, wenn ein Pflichtfeld (K4-62) oder alle gewählten Felder nicht vorhanden sind. Passt zum Pflichtfeld aus K4-62. Folge für die
  Qualität: fehlt `page_text` (Crawl ohne gespeicherte Eingaben und ohne HTML), laufen Fragen still mit Title/H1 – deutlich schwächere
  Antworten zum vollen Preis ohne Hinweis, außer die Fragen markieren `page_text` als Pflicht (dann wären die D03-Dateien weiter zu
  ändern). Ersetzt Punkt (3) des Nachtrags K4-24 und das Kriterium Zeile 1094.
  (b) **wie (a), aber nur für Felder, deren Erhebung eine Opt-in-Einstellung des Crawls ist** (heute nur `structured_data_types`): Ist die
  Extraktion aus, wird das Feld weggelassen wie ein leeres Feld; mit `required` bleibt `Skipped (input unavailable)`. `page_text`, `h2`,
  `image_context`, `html_lang` bleiben bei Punkt (3). Qualität: Seitentyp ohne Schema-Typen etwas schwächer (Signal `Product`,
  `BreadcrumbList` fehlt), sonst unverändert; Voranschlag zeigt dieselben 22 Requests wie mit Extraktion. Ersetzt nur den Teilsatz
  „Fragen, die das Feld brauchen, erhalten dann `Skipped (input unavailable)`“ für nicht verpflichtende Verwendung.
  (c) **AI-050 ohne `structured_data_types`:** Bibliotheksfrage ändert ihre Eingaben; verliert das Signal auch bei eingeschalteter
  Extraktion; das Kriterium „`structured_data_types` als kommagetrennte Liste“ entfällt für AI-050.
  (d) **Hinweis bzw. Angebot beim Aktivieren** (D06) und im Voranschlag: „Seitentyp nutzt strukturierte Daten; die Extraktion ist aus –
  einschalten?“ (schaltet JSON-LD im Profil ein). Wirkt erst ab dem nächsten Crawl; vorhandene Crawls bleiben ohne Ergebnis; Crawl
  etwas langsamer (Extraktion), keine KI-Mehrkosten. Mit (b) kombinierbar.
  (e) **Verhalten lassen**, Testfixture von AI-050 auf „Extraktion an“ festlegen und das Verhalten im Voranschlag sichtbar machen
  (22 × `Skipped (input unavailable)`).
- **Vorschlag: (b)**, optional zusätzlich (d) als Hinweis ohne Automatik. Begründung: Die Frage soll im Standardprofil wirken; (b)
  ändert nur das eine Feld, dessen Fehlen eine bewusste Crawl-Einstellung ist, und lässt die Schutzregel für fehlenden Seiteninhalt
  (K4-24) stehen; über `required` bleibt das strenge Verhalten wählbar.
- **Betroffene getaggte Tests (bei (a) oder (b) falsch, deshalb noch kein Spec-Nachtrag):** `crates/os-ai/tests/run_job.rs:276 ff.`
  (`// spec: AI-032 [M4]`, `structured_data_types`-Teil), `crates/os-app/tests/acceptance_d05_app.rs:542 ff.`
  (`k_structured_data_types_are_null_without_extraction`, `// spec: AI-032 [M4]`), auf `ai/d03-tests`
  `page_type_without_structured_data_extraction_follows_k4_26`. Nach der Entscheidung: Nachtrag in 08 AI-032 (ersetzt den Teilsatz bzw.
  Punkt (3)) und AI-050; die Tests passt das bauende Paket an (bei (b) M4-D01b, `decisions::input` – `owns`-Zusatz für die drei Tests
  nötig).
- **Status:** offen – **Entscheidung Nutzer**. **Paket:** bei (a)/(b) M4-D01b, bei (d) D06, bei (c) D01b (Bibliotheksdatei). 1.1.
  **Blockiert:** das Kriterium „Summe 22“ von AI-050 im Standardprofil und den Nutzen der Frage in A11.

### K4-74 Reihenfolge in `<Q> Probabilities` (Abnahme D03, B2) — festgelegt vom Orchestrator 29.11.2026
- **Befund:** `ai_answers.answer_json` übernimmt die Reihenfolge der Anbieterantwort (bei Produktseiten `product` zuerst); nach AI-033
  zulässig. AI-036 verlangt die Definitionsreihenfolge für die Spalte `<Q> Probabilities` – die baut D02a.
- **Einordnung:** kein Fehler; Auflage an D02a. **Entschieden:** Zusatz in den `prompt_notes` von D02a (eingetragen auf `int/m4-plan6`,
  Punkt (4) des Nachtrags 29.11.2026). Blockiert nichts.

### K4-75 D03 nicht einzeln mergen; D01b startet von `ai/d03-tests` (Abnahme D03, B1) — festgelegt vom Orchestrator 29.11.2026
- **Befund:** B1 = K4-62; die Abnahmetests `title_matches_content_skips_page_without_title` und
  `meta_description_skips_page_without_description` (`crates/os-app/tests/acceptance_d03_run.rs`) sind rot und werden erst mit M4-D01b grün.
- **Entschieden:** D03 wird nicht einzeln gemergt. M4-D01b startet vom Zweig `ai/d03-tests` (D03 + Abnahme); beide Tests sind
  Abnahmekriterium von D01b (ohne Änderung der Testdatei). D03, die Abnahme und D01b gehen gemeinsam nach `main` (Merge-Commit
  `m4: Merge d03 + d01b`, im Text zusätzlich `m4: Merge d01b`, damit die C1-Suche je Kurz-ID einen Treffer hat). Eingetragen auf
  `int/m4-plan6` (`start_condition` von D01b, Nachtrag bei D03); Reihenfolge `M4.md` 4.5.
- **Folge für die Wellen:** Weil `depends_on` nur auf frühere Wellen zeigen darf (`plan-check.py` P2), liegen D01b und V01b in
  **Welle 6a**; D06 (Reiter „System“) und D02a (Schwellwertquelle in `ai_suggest.rs`) bleiben in Welle 6 und ordnen sich über 4.5 und
  ihre `prompt_notes` ein, nicht über `depends_on` (Abweichung von den JSON-Vorschlägen oben, die `depends_on`-Zusätze für D06 und D02a
  nannten).

### Vorschläge für `M4-packages.json` (nicht geändert; Orchestrator über Integrationszweig)

**Stand 29.11.2026:** eingetragen auf `int/m4-plan6` (`a5ef5398`, nicht gepusht), mit diesen Abweichungen von den Auszügen unten:
D01b und V01b in Welle **6a** (statt 6), D01b mit `start_condition` nach K4-75 und dem Abnahmekriterium B1; V01b mit
`start_condition` „nach dem gemeinsamen Merge von D03 und D01b“; **keine** `depends_on`-Zusätze bei D06 (`M4-D01b`) und D02a (`M4-V01b`)
– P2 erlaubt keine Abhängigkeit auf eine spätere Welle; die Reihenfolge steht in deren `prompt_notes` und in `M4.md` 4.5; D02a zusätzlich
B2 (K4-74) und der Hinweis auf `os_analyze::tabs::content::SOFT404`; D03 mit Nachtrag zum gemeinsamen Merge.

**Neues Paket M4-D01b** (Kern-Nacharbeit nach D03; ID-Schema wie `M4-Q00b`):

```json
{
  "id": "M4-D01b",
  "kind": "package",
  "model": "opus",
  "wave": "6",
  "size": "M",
  "runner": "local-mac",
  "title": "Decision-Kern nach D03: Pflichtfelder in Fragen, eingebettete Fragenbibliothek, Systemfragen im KI-Lauf",
  "spec_ids": [],
  "extra_spec_ids": ["AI-030", "AI-031", "AI-032", "AI-021", "AI-054", "AI-055"],
  "depends_on": ["M4-D01", "M4-N01", "M4-D03"],
  "owns": [
    "crates/os-ai/src/decisions/format/** (nur Feld `required` im Objekt eines Eingabefelds und seine Prüfung; K4-62)",
    "crates/os-ai/src/decisions/input/mod.rs (nur `build_values`: Pflichtfelder; K4-62)",
    "resources/ai/questions/schema/question.schema.json (nur `required` im Objekt eines Eingabefelds; K4-62)",
    "resources/ai/questions/library/{title-matches-content,meta-description-matches-content}.question.json (nur `required` an `title` bzw. `meta_description`, Version bleibt 1.0.0; K4-62)",
    "crates/os-ai/src/decisions/library/mod.rs (nur eingebettete Systembibliothek `BUNDLED`/`bundled()`; K4-63)",
    "crates/os-ai/src/run/items.rs (nur `active_questions`: Systemfragen aus `library::bundled()`, Hinweis bei Profileintrag mit der `id` einer Systemfrage; K4-63)",
    "crates/os-ai/tests/pending_m4_k06.rs (nur `library_questions`: Bibliothek über `library::bundled()`; K4-64)",
    "crates/os-ai/tests/decisions_required_inputs*.rs (neu)",
    "crates/os-ai/tests/decisions_bundled_library*.rs (neu)",
    "crates/os-ai/tests/run_system_questions*.rs (neu)",
    "crates/os-engine/tests/ai_input_first_title*.rs (neu, nur Test `Title 1`/`Meta Description 1`; K4-71 Punkt 4)",
    "tests/fixtures/ai/decisions/required/** (neu)"
  ],
  "release": "1.1"
}
```

`prompt_notes` (Kern): Regelblock wie bei D01. „Klärungen K4-62, K4-63, K4-64, K4-71 Punkt 4 (`w5-offene-fragen.md` Abschnitt J).
(1) Pflichtfelder nach 08 AI-030, Nachtrag 29.11.2026 (K4-62): Objektform `{"field": …, "required": true}`, Schema und `format::parse`,
`build_values` gibt `Skipped (empty input)`, wenn ein Pflichtfeld leer ist; `required` zählt für `change_kind`/`next_version` als
Änderung von `inputs`; in den zwei Bibliotheksdateien `required` setzen (Version 1.0.0 bleibt, noch nicht ausgeliefert). Kriterien
wörtlich aus dem Nachtrag und aus AI-054/AI-055 („Seite ohne Title → `Skipped (empty input)` (kein Request)“, „Seite ohne Meta
Description → `Skipped (empty input)`“), Test gegen eine eigene Fixture-Seite (die Fixture-Site bleibt unverändert, Prüfwerte 22/23/111).
(2) Eingebettete Bibliothek (K4-63): `library::bundled()` über `include_str!` wie `catalog::pricing::BUNDLED_PRICING`, Test `bundled()` =
`load_dir(resources/ai/questions/library)` (gleiche Fragen, gleiche Reihenfolge); `run::items::active_questions` löst `id`s zuerst
gegen `bundled()`, dann gegen `ai.questions` auf; ein Profileintrag mit der `id` einer Systemfrage wird nicht verwendet und als Hinweis
gemeldet; Test: Profil nur mit `ai.active_questions = ["page-type"]` → Einträge für die Systemfrage, kein Fehler „Frage nicht im Profil“.
(3) `pending_m4_k06::library_questions` liest die Bibliothek über `bundled()` (K4-64), Test `// spec: AI-021 [M4]` bleibt sonst gleich.
(4) Test „Bei mehreren Titles (ONPAGE-098) wird `Title 1` verwendet“ / „`Meta Description 1`“ (AI-054/AI-055) über die KI-Eingabe
(`os-engine::ai_input`), ohne Codeänderung; rot = Befund an den Planer.“

**Neues Paket M4-V01b** (Fix M1):

```json
{
  "id": "M4-V01b",
  "kind": "package",
  "model": "opus",
  "wave": "6",
  "size": "S",
  "runner": "local-mac",
  "title": "Vorschläge: Standard-Geltungsbereich mit den Prädikat-Antworten von AI-054/AI-055 (Schwellwert nach AI-037)",
  "spec_ids": [],
  "extra_spec_ids": ["AI-070", "AI-071", "AI-072", "AI-037"],
  "depends_on": ["M4-N01", "M4-D03"],
  "owns": [
    "crates/os-app/src/commands/ai_suggest.rs (nur `answer_false` und sein Aufruf im Standard-Geltungsbereich; K4-61)",
    "crates/os-app/tests/ai_suggest_mismatch*.rs (neu)"
  ],
  "release": "1.1"
}
```

`prompt_notes` (Kern): Regelblock wie bei V01. „Klärung K4-61. `answer_false` erkennt zusätzlich `{"type": "predicate", "probability": p}`
(Format der Engine, `decisions::exec::answer_value`) und wertet `p < true_at` als `false`; `true_at` aus `thresholds` der **aktiven**
Definition der Frage (über `os_ai::run::items::active_questions`, nach M4-D01b auch Systemfragen), sonst 0,5 (08 AI-037, AI-030 Nachtrag
K4-45); nicht aus der Kopie in `ai_questions`. Bisherige Formen bleiben erkannt, vorhandene Tests unverändert. Kriterien wörtlich aus
08 AI-070, Nachtrag 29.11.2026 (K4-61), getaggt `// spec: AI-070 [M4]` bzw. `AI-072 [M4]`; die Antworten im Test schreibt ein
`DecisionRun` gegen den ai-mock mit den Bibliotheksfragen und `mock-answers.d/d03.json` (keine von Hand eingesetzten Antworten).“

**Zusätze zu bestehenden Paketen:**

- **M4-D06** – `depends_on` um `"M4-D01b"`; `prompt_notes` anhängen: „Nachtrag 29.11.2026 (K4-63, K4-62): Systemfragen über
  `os_ai::decisions::library::bundled()` (M4-D01b), nicht über einen Dateipfad. „Aktivieren“ einer Systemfrage schreibt nur ihre `id`
  nach `ai.active_questions`, keine Definition nach `ai.questions` (sonst wirken Bibliotheks-Updates nach AI-031 nicht). Etappe b:
  je Eingabefeld ein Kästchen „Pflichtfeld“ (`required`, 08 AI-030, Nachtrag 29.11.2026).“
- **M4-D02a** – `owns` ergänzen:
  `"crates/os-model/src/config/ai.rs (nur Feld der Schwellwerte je Frage-id; K4-72)"`,
  `"crates/os-app/src/commands/ai_suggest.rs (nur Schwellwertquelle des Standard-Geltungsbereichs, nach dem Merge von M4-V01b; K4-72)"`;
  `depends_on` um `"M4-V01b"` (nur wegen `ai_suggest.rs`);
  `prompt_notes` anhängen: „Nachtrag 29.11.2026 (K4-67, K4-71, K4-72): (1) Filterzähler AI-050/AI-051 gegen
  `tests/golden/ai/page-type.csv` und `search-intent.csv` prüfen (Format von D03: `Filter,Count`, je Wert `<Q>: <value>` in
  Definitionsreihenfolge einschließlich 0, danach `<Q>: Low Confidence`); die Dateien nur lesen, Abweichung melden. (2) Filter
  `AI Soft 404: Disagrees With Heuristic` (08 AI-053: KI `true` und nicht in ONPAGE-147 oder umgekehrt; Kriterium „enthält die
  Platzhalterseite“), `// spec: AI-053 [M4]`. (3) Schwellwerte je Frage im Profil (AI-037 „Teil von Profil und Crawl-Datei“), auch für
  Systemfragen; Vorrang vor `thresholds` der Definition; eine Lesefunktion in `decisions::results`, die auch der Standard-
  Geltungsbereich der Vorschläge nutzt (Umstellung in `ai_suggest.rs`, nach V01b); Test: `true_at` einer Systemfrage auf 0,05 → die
  Seite mit Wahrscheinlichkeit 0,08 ist `true` und nicht mehr im KI-Teil des Geltungsbereichs.“
- **M4-Q11** – `depends_on` um `"M4-D01b"`, `"M4-V01b"`; `prompt_notes` anhängen: „Nachtrag 29.11.2026 (K4-61, K4-71): Der Test
  `questions_library::default_scope_includes_ai_mismatch_filters` (D03) deckt nur den Kernteil; das AI-070-Kriterium zum
  Standard-Geltungsbereich gilt erst mit dem Test aus M4-V01b als abgedeckt. „Im Issue“ (AI-053, AI-054, AI-055) ist in 1.1 nicht
  anwendbar (AI-041, 1.2) – kein Befund.“
- **M4-P03** (1.2) – `owns` ergänzen: `"crates/os-ai/tests/questions_library.rs (nur Konsistenztest AI-051 auf resources/ai/prompt-library.json umstellen; K4-69)"`;
  `prompt_notes`: „K4-69: Ablageort der Prompt-Bibliothek mit 04 INTEG-168 abgleichen (`resources/ai/prompt-library.json` gegen
  `owns` `resources/ai/prompts/**`).“
- **M4-D03** – keine Änderung; Merge wie gebaut.

### Reihenfolge (für `M4.md` 4.5)

D03 (Merge wie gebaut) → parallel **M4-D01b** und **M4-V01b** → D06 (Reiter „System“ nach D01b; Etappe a kann vorher mit
`tests/fixtures/ai/questions-ui/` beginnen) und D02a (Schwellwertquelle in `ai_suggest.rs` nach V01b). Gemeinsame Dateien:
`resources/ai/questions/library/*.question.json` (D03 → D01b), `crates/os-app/src/commands/ai_suggest.rs` (V01b → D02a),
`crates/os-ai/tests/pending_m4_k06.rs` (D01b `library_questions`, D02b nur sein Ignore – getrennte Funktionen). D01b und V01b sind
klein (M, S); mit D03 sind höchstens drei Pakete gleichzeitig in Arbeit (E11).

**Ersetzt am 29.11.2026 (K4-75, Entscheidung des Orchestrators):** D03 wird nicht wie gebaut einzeln gemergt. Neue Reihenfolge:
**M4-D01b** (Welle 6a) auf Basis `ai/d03-tests` → gemeinsamer Merge D03 + Abnahme + D01b → **M4-V01b** (Welle 6a, Basis `main`) →
D02a stellt die Schwellwertquelle in `ai_suggest.rs` um; D06 erst mit dem Reiter „System“ nach dem gemeinsamen Merge.

---

## K Siebte Runde (29.11.2026): Meldungen aus M4-S02

Quellen: Bericht `ai/s02:docs/plan/M4-reports/s02.md` (Zweig `ai/s02` = `7b604231`, Basis `main` = `5cb15816`; „Lesefunktion“
Zeilen 51 – 60, „Dateien außerhalb von `owns`“ 72 – 79, „Meldungen / Blocker“ 1 – 7 Zeilen 88 – 122, „Auslegungen und
Unklarheiten“ 1 – 7 Zeilen 124 – 136), Code im Worktree `openspider-wt/ai-s02`; Bericht `ai/d01b:docs/plan/M4-reports/d01b.md`
(Meldung M1, Zeilen 133 – 144); Spec 08 AI-120 … AI-127, 05 UI-064, 06 OUT-194; `M4.md` 2, 4.4, 4.5; `M4-packages.json` und
`docs/plan/M4-filters.toml` (nur gelesen). Zeilenangaben zu Code ohne Zweig beziehen sich auf `ai/s02`, zu Plan und Spec auf
`plan/k4-s02` (= `int/m4-plan6`). Nichts gebaut, nichts getestet.

**Gesamtbild:** Der Kern von S02 ist belegt: AI-121 über den robots.txt-Parser des Crawls (Report „AI Crawler Access“, Auswahl der
Tokens, Werte je URL für D02a), AI-123 (Prüfung, Bereich „llms.txt“ mit Detailansicht), Gate grün. Für AI-123 (P0, 1.1) fehlen
aber zwei Teile der Spec-„Ausgabe“, die an fremden Tests und Registern hängen: die zwei Issues (K4-76) und die vier Filter im Tab
(K4-77). Ohne sie ist AI-123 in Q11 nicht abnahmefähig. Außerdem laufen beide Auswertungen nur auf Knopfdruck (K4-80); die
Internal-Spalten von D02a blieben nach jedem Crawl leer. Die Behauptungen des Berichts stimmen am Code bis auf eine Lücke: Der
Diff-Vorschlag zu Meldung 2 nennt nur eine von mindestens drei Stellen, die rot würden, und die Grundmenge des Tabs muss sich
mit ändern (K4-77). **Vorschlag:** S02 nicht einzeln mergen; neues kleines Paket **M4-S02b** auf `ai/s02` (Muster K4-75), danach
der unabhängige Testagent über S02 und S02b, gemeinsamer Merge. Eine Regel für feste Zählwerte in den Registertests (E20, K4-77)
gilt zugleich für D02a und die 1.2-Pakete. Eine Nutzerentscheidung: AI-123 in 1.1 nur auf Knopfdruck oder nach jedem Crawl (K4-80).

| Nr. | Thema | Vorschlag | entscheidet | Stand 29.11.2026 |
|---|---|---|---|---|
| K4-76 | Issues der Kategorie „AI Search“ (AI-123) nicht im Katalog (Meldung 1) | Katalogtests lesen `M4-filters.toml` wie `M2-filters.toml`; S02b trägt die zwei AI-123-Issues ein; Nachtrag UI-064 „1.1 = zwei Einträge“ | Orchestrator | **entschieden: (a)**, Nachtrag 05 UI-064 eingetragen |
| K4-77 | Filter des Tabs „AI Search“ bleiben Platzhalter; feste Zählwerte (Meldung 2) | Tab in S02b echt machen (Grundmenge, Spalten, vier Prädikate); Regel **E20** für Zählwerte, gilt auch für D02a | Orchestrator | **entschieden: (a)** mit E20, Nachtrag 08 AI-123 eingetragen |
| K4-78 | Fixture-Pfad `search-llms` statt Spec-Pfad `llms` (Meldung 3) | Umzug nach `tests/fixtures/ai/llms/` in S02b | Orchestrator | **entschieden: (a)** |
| K4-79 | Report ohne Auswertung still leer, CLI-Weg fehlt, Name nicht in OUT-194 (Meldung 4, Unklarheit 7) | Voraussetzung mit Warnung in `os-export`; CLI-Auswertung 1.2; Name bleibt, Nachtrag OUT-194 | Orchestrator | **entschieden: (a)**, Name `AI:AI Crawler Access` bleibt, Nachtrag 06 OUT-194 eingetragen |
| K4-80 | Zeitpunkt der Auswertung (Meldung 5) | AI-121 automatisch im Analyse-Teilschritt „AI Search“ der App; AI-123 in 1.1 auf Knopfdruck | AI-121: Orchestrator; AI-123: **Nutzer** | AI-121: **entschieden: (b)**, Nachtrag 08 AI-121 eingetragen. AI-123: **offen – Entscheidung Nutzer**; Arbeitsannahme (b), Nachtrag zu AI-123 **nicht** eingetragen |
| K4-81 | Konfiguration von AI-121/AI-123 nicht im Profil (Meldung 6) | 1.1 Laufargumente, mit dem Ergebnis gespeichert; Profil und CLI 1.2 | Orchestrator | **entschieden: (a)** |
| K4-82 | Lesen über `ai.searchRun` mit `tasks: ["results"]` (Meldung 7) | annehmen | Orchestrator | **bestätigt** |
| K4-83 | `ai_search/mod.rs`, `features/ai/tabs.ts` außerhalb von `owns`; `os-fetch/src/llms_txt.rs` nicht angelegt | annehmen, `owns` von S02 nachtragen; Abruf nach `os-fetch` erst in der 1.2-Etappe | Orchestrator | **bestätigt** |
| K4-84 | Auslegungen 1 – 6 des Bauers (Befundarten, „Missing“, Host-Zeile, Linkprüfung, ATX, `llms-full.txt`) | bestätigen, ein Sammelnachtrag in AI-123 | Orchestrator | **bestätigt** (alle sechs), Nachtrag 08 AI-123 eingetragen |
| K4-85 | „verlinkte URLs mitgecrawlt“: gebaut als Einzelabruf ohne Aufnahme in den Crawl (Fund des Planers) | in 1.1 Einzelabruf, Nachtrag; Mitcrawlen 1.2 | Orchestrator, dem Nutzer zum Widerspruch melden | **entschieden: (a)**, Nachtrag 08 AI-123 eingetragen, dem Nutzer zum Widerspruch gemeldet |
| K4-86 | D01b M1: Pflichtfeld an `QuestionDef::required_inputs` statt an `InputSpec` | Aufräumen nach 1.2; Auflage an D06 | Orchestrator | **entschieden: (a)** mit Auflage an D06 |

### Entschieden (Orchestrator, 29.11.2026)
Alle Vorschläge zu K4-76 … K4-86 angenommen: K4-76 (a); K4-77 (a) mit E20 im vorgeschlagenen Wortlaut; K4-78 (a); K4-79 (a), Name
`AI:AI Crawler Access` bleibt; K4-80 **nur im AI-121-Teil (b)** – der AI-123-Teil (nur Schaltfläche oder automatisch nach jedem Crawl)
bleibt **Entscheidung des Nutzers**; Arbeitsannahme für den Bau ist (b), der Nachtrag zu AI-123 (Zeitpunkt in 1.1) wird erst nach der
Entscheidung geschrieben; K4-81 (a); K4-82, K4-83 angenommen; K4-84 alle sechs Auslegungen bestätigt; K4-85 (a), dem Nutzer zum
Widerspruch gemeldet; K4-86 (a) mit Auflage an D06. Dazu aus M4-D01b (Unklarheiten 1 – 3, Meldung M2): Wortlaut und Art des Hinweises
„Profileintrag nicht verwendet“ als Nachtrag in 08 AI-031. **Abweichung zur Reihenfolge:** Der unabhängige Testagent für S02 läuft
bereits auf `ai/s02-tests`; S02b startet deshalb wie bei K4-75 vom Stand der Abnahme S02 (`ai/s02-tests`), darf die Abnahmetests
`acceptance_s02*` nicht ändern und macht sie grün, soweit sie K4-76 … K4-80 betreffen; ein Testagent prüft danach nur die neuen Teile
(`ai/s02b-tests`), dann gemeinsamer Merge. Eingetragen in `M4-packages.json` und `M4.md` (2, 1.5, 4.4, 4.5, 7) sowie in 05, 06 und 08.

### K4-76 Issues der Kategorie „AI Search“ (AI-123) nicht im Katalog (S02 Meldung 1) — entschieden 29.11.2026: (a)
- **Befund stimmt.**
  - Spec: 08 AI-123 Ausgabe (08-ai.md:1877) „Issues `Invalid llms.txt` (Warning, Low, `T-W2`/`P-L1`) und `llms.txt With Broken
    Links` (Issue, Low, `T-I1`/`P-L2`)“, Kriterium „Verlinkte interne URL mit 404 → in `Broken Links` gezählt und im Issue“ (:1882).
    05 UI-064, Kategorie „AI Search“ [M4] (05-ui.md:1197-1203): sechs Einträge aus AI-122, AI-123, AI-125, AI-126; Kriterium [M4]
    (:1242) „stimmen mit AI-041, AI-122, AI-123, AI-125 und AI-126 überein (Snapshot-Test gegen den Katalog …). Ohne … die jeweilige
    Prüfung erscheinen sie nicht im Issues-Tab.“ In 1.1 sind nur die zwei AI-123-Einträge baubar (AI-122 = 1.2-Etappe von S01,
    AI-125/AI-126 = 1.2-Etappe von S02, AI-041 = D04; `release_split`).
  - Code: `core/issues/catalog.d/ai_search.toml` ist Gerüst (`# STUB(M4-S01)`, nur `schema = 1`). Ein Eintrag macht rot:
    `crates/os-analyze/tests/issues_catalog.rs:19-23` liest als Register `M1-filters.toml`, `:59-63` zusätzlich `M2-filters.toml`,
    Prüfung `:104-108` („Katalogeintrag … fehlt in M1-filters.toml“); `crates/os-analyze/tests/catalog_split.rs:189-205` sammelt
    `issue = true` nur aus M1/M2, Prüfung `:336-341` („Katalogeintrag ohne issue = true“); `crates/os-analyze/tests/issues_texts.rs:235-258`
    verlangt je Eintrag `docs/issues/<doc_key>.md` (Erzeugung mit `UPDATE_GOLDEN=1`), `:262-279` keine Seite ohne Eintrag.
    `docs/plan/M4-filters.toml:70-114` (Tab „AI Search“, `package = "M4-S01"`) trägt kein `issue = true`.
  - Besitz: Die drei Tests gehören keinem M4-Paket. F01 durfte `catalog_split.rs` „nur Erwartungen um die M4-Register erweitern“
    (`owns` von F01), hat aber nur `filters_registry.rs` auf `M4-filters.toml` erweitert (`filters_registry.rs:75`, `:147`) – der
    Abgleich Katalog ↔ Register für M4 ist eine liegengebliebene F01-Aufgabe. `docs/issues/ai-search-*.md` steht in `owns` von S01,
    nicht von S02; `docs/issues/ai-*.md` von D04 (1.2) überdeckt `ai-search-*` mit.
  - Der Vorschlag `tests/fixtures/ai/search-llms/issues-proposal.toml` stimmt in Typ, Priorität und Codes mit AI-123 und UI-064 überein
    (nachgesehen); `needs_crawl_analysis = false` passt zur Art `live` (`issues_catalog.rs:135-154`).
- **Andere Pakete mit demselben Problem:** In 1.1 keines – D02a erzeugt keine Issues (AI-041 ist D04, 1.2; K4-71). In 1.2: S01-Etappe
  (AI-122, zwei Issues), S02-Etappe (AI-125, AI-126), D04 (Kategorie „AI“). Deshalb ein gemeinsamer Mechanismus statt je Paket ein
  Sonderweg.
- **Möglichkeiten:**
  (a) **Gemeinsamer Mechanismus, einmal eingerichtet in S02b:** `issues_catalog.rs` und `catalog_split.rs` lesen
  `docs/plan/M4-filters.toml` genauso wie `M2-filters.toml` (Katalogeintrag nur für registrierte Filter mit `issue = true`; ein
  M4-Befund-Filter ohne Eintrag gilt wie bei M2 als noch offen, `catalog_split.rs:349-359`). Jedes Paket setzt `issue = true` nur an
  seinen Filtern und legt Eintrag, Texte de/en und die eigenen Seiten `docs/issues/<doc_key>.md` an (E20, K4-77).
  (b) eigene Ausnahmeliste der M4-Issues in den Tests – zweite Quelle neben UI-064, Abgleich nicht mehr über das Register.
  (c) AI-123-Issues nach 1.2 – Abweichung einer P0-ID (Nutzer).
- **Vorschlag: (a).** Keine Lockerung: M4-Einträge werden danach genauso streng geprüft wie M2-Einträge. S02b setzt `issue = true`
  nur an `Invalid llms.txt` und `llms.txt With Broken Links`; die übrigen vier Einträge der Kategorie belegen ihre Pakete in 1.2.
  Texte: Vorschlag des Bauers (s02.md:97-99) als Ausgangspunkt, eigene Formulierung.
- **Spec-Nachtrag 05 UI-064** (Wortlaut): „**Nachtrag 29.11.2026 (Klärung K4-76) – Umfang in 1.1:** Von der Kategorie „AI Search“
  enthält der Katalog in Release 1.1 die Einträge aus AI-123 (`Invalid llms.txt`, `llms.txt With Broken Links`); die Einträge aus
  AI-122, AI-125 und AI-126 kommen mit diesen Funktionen in Release 1.2, die Kategorie „AI“ mit AI-041 (Release 1.2). Das
  [M4]-Kriterium gilt in 1.1 für die zwei AI-123-Einträge.“
- **Wer:** Orchestrator. **Paket:** M4-S02b. **Blockiert:** Abnahme AI-123 und UI-064 [M4] in Q11.

### K4-77 Filter des Tabs „AI Search“ bleiben Platzhalter; feste Zählwerte (S02 Meldung 2) — entschieden 29.11.2026: (a), mit E20
- **Befund stimmt, der Diff-Vorschlag ist unvollständig.**
  - Spec: AI-123 Ausgabe (08-ai.md:1877) Filter `Missing llms.txt`, `Invalid llms.txt`, `llms.txt With Broken Links`, `llms.txt Links To
    Non-Indexable`; Kriterium „Antwort 404 → im Filter `Missing llms.txt`, nicht `Invalid`“ (:1881). Spalten der URL-Liste des Tabs nennt
    für 1.1 keine ID (die Spalten aus AI-126, 08-ai.md:1917, sind 1.2).
  - Code: Der Tab ist `stub_tab` mit 14 Platzhalterfiltern (`crates/os-analyze/src/tabs/ai_search.rs:4`, `:22`); Prädikate und Marken
    sind fertig (`crates/os-analyze/src/ai_search/llms_txt.rs:55-87`). Gezählt wird über die Grundmenge (`crates/os-analyze/src/views/counts.rs:102`,
    `… WHERE {population}`), die beim Stub `"0"` ist (`crates/os-analyze/src/tabs/mod.rs:113-117`) – echte Prädikate allein zählen
    nichts. Mit anderer Grundmenge ist der Tab kein Stub mehr (`crates/os-analyze/src/defs.rs:318-320`) und braucht nach
    `filters_registry.rs:296-312` mehr als die Spalte `Address`.
  - Rot würden: `filters_registry.rs:349` (`m2_without_all + 18` → `+ 14`, wie berichtet), **außerdem** `filters_registry.rs:318-321`
    (`stubs, 3` → `2`) und der Modultest `crates/os-analyze/src/tabs/ai.rs:24` (Liste `implemented`; sonst verlangt `:38` nur
    Stub-Filter); voraussichtlich das Golden `tests/fixtures/out-m2-mail/compare.txt` (bei V01 mit den Zeilen „AI Suggestions / …“ neu
    erzeugt, `7a61085c`; nicht geprüft, ob Stub-Tabs dort fehlen). Präzedenz: V01 hat genau diese drei Stellen außerhalb von `owns`
    nachgezogen (`7a61085c`; `v01.md:130`, bestätigt in `v01-tests.md:134`).
  - Zählwerte heute: 18 M4-Stub-Filter = „AI“ 1 + „AI Decisions“ 4 + „AI Search“ 13 (`M4-filters.toml`); Stub-Tabs 3 („AI“,
    „AI Decisions“, „AI Search“; die Meldung im Test `:320` nennt noch M2-Tabs). Nach S02b 14 bzw. 2, nach D02a 10 bzw. 1.
  - **Risiko Host-Zeile:** `host_row` (`llms_txt.rs:795-815`) nimmt zuerst `<origin>/` ohne Bedingung an Klasse oder Status. Ist die
    Grundmenge „interne HTML-URLs“ (Vorschlag des Bauers) und die Startseite eine Weiterleitung, liegt die Marke außerhalb der
    Grundmenge: Filter und Issue zählen 0. Nicht am Laufzeitverhalten geprüft (welche `content_class` eine 3xx-Startseite trägt, nicht
    nachgesehen).
  - Gleiche Lage bei **D02a** (vier Filter von „AI Decisions“, `M4-filters.toml:15-33`; dieselben drei Stellen), in 1.2 bei P02
    („AI“), S01- und S02-Etappe („AI Search“), D04.
- **Möglichkeiten:** (a) Regel **E20** (unten) und S02b macht den Tab echt (Grundmenge, Spalten, vier Prädikate, Host-Zeile in der
  Grundmenge); (b) Zählwerte aus `M4-filters.toml` ableiten (neues Feld je Filter), Tests einmal umbauen – sauberer für 1.2, aber Umbau
  fremder Tests im Feature-Stopp und Prüfaufwand für Fable; (c) Filter nach 1.2 – Abweichung einer P0-ID (Nutzer).
- **Vorschlag: (a);** (b) beim Neuschnitt K4-18 vor Welle 9 erneut ansehen.
- **Textvorschlag `M4.md` Abschnitt 2, neue Abweichung E20:** „**E20 Feste Zählwerte der Registertests (Klärung K4-77,
  29.11.2026):** Setzt ein M4-Paket Filter oder einen ganzen KI-Tab aus `docs/plan/M4-filters.toml` um, passt es genau diese Stellen an,
  auch außerhalb seiner `owns`: die Zählwerte in `crates/os-analyze/tests/filters_registry.rs` (Stub-Tabs, M4-Stub-Filter), die Liste
  `implemented` im Modultest von `crates/os-analyze/src/tabs/ai.rs` und das Golden `tests/fixtures/out-m2-mail/compare.txt` (nur
  Neuerzeugung mit `UPDATE_GOLDEN=1`); bei Issues zusätzlich `issue = true` an den eigenen Filtern in `docs/plan/M4-filters.toml` und
  die eigenen Seiten `docs/issues/<doc_key>.md` (K4-76). Jeder Wert ändert sich genau um die umgesetzten Filter (Kommentar mit
  Paket-ID); keine Erwartung wird gelockert (K2-63). Konflikte in diesen Zeilen löst das später gemergte Paket nach Pull von `main`.
  Andere feste Werte (z. B. die Command-Liste in `crates/os-app/tests/manifest_contract.rs`) bleiben beim Besitzer oder brauchen einen
  ausdrücklichen `owns`-Zusatz.“
- **Spec-Nachtrag 08 AI-123** (Wortlaut): „**Nachtrag 29.11.2026 (Klärung K4-77) – URL-Liste des Tabs „AI Search“ in 1.1:**
  Grundmenge sind die gecrawlten internen HTML-URLs (wie AI-121, Nachtrag 25.11.2026); Spalten `Address`, `Status Code`, `Indexability`
  (OS-Festlegung; die Spalten aus AI-126 folgen mit Release 1.2). Die vier llms.txt-Filter sind Befunde je Host und zeigen je Host eine
  Zeile: die Startseite `<origin>/`, wenn sie zur Grundmenge gehört, sonst die interne HTML-URL des Origins mit der kleinsten Kennung;
  ohne solche URL erscheint der Host nur im Bereich „llms.txt“.
  - [ ] `llms-404.test` → genau eine Zeile in `Missing llms.txt`; ein Host, dessen Startseite mit 301 weiterleitet und dessen llms.txt
    ungültig ist → eine Zeile in `Invalid llms.txt` (nicht die Startseite), Issue `Invalid llms.txt` mit 1 URL.“
- **Wer:** Orchestrator (E20 und Spalten). **Paket:** S02b; D02a mit E20 (Zusatz in `prompt_notes`). **Blockiert:** Abnahme AI-123.

### K4-78 Fixture-Pfad (S02 Meldung 3) — entschieden 29.11.2026: (a)
- **Befund stimmt:** 08 AI-123 Testfixture (08-ai.md:1885) `tests/fixtures/ai/llms/`; `owns` von S02 `tests/fixtures/ai/search-llms/**`
  (`M4-packages.json`, Eintrag M4-S02). Ein Verzeichnis `tests/fixtures/ai/llms/` gibt es nicht. S01 hat seine Fixtures in der Nacharbeit
  auf die Spec-Pfade umgezogen (`s01.md:20`, `:162-163`).
- **Möglichkeiten:** (a) Umzug nach `tests/fixtures/ai/llms/` in S02b (Pfad in drei Testdateien; `issues-proposal.toml` entfällt mit
  K4-76); (b) Spec-Nachtrag auf den Plan-Pfad.
- **Vorschlag: (a)** – Planfehler in `owns`; Testagent und Q11 suchen nach dem Spec-Pfad. **Wer:** Orchestrator. **Paket:** S02b.

### K4-79 Report ohne Auswertung, CLI-Weg, Name in OUT-194 (S02 Meldung 4, Unklarheit 7) — entschieden 29.11.2026: (a), Name bleibt
- **Befund stimmt.** 06 OUT-194 (06-output-ops.md:1879-1882) nennt [M4] `AI:Action Plan`, `AI:AI Crawler Accessibility`, `AI:AI Search
  Readiness`, nicht `AI:AI Crawler Access`; Kriterium „Report mit unerfüllter Voraussetzung → Warnung, kein Abbruch, Exit-Code 0 (bzw. 4
  mit `--strict`)“ (:1886). `ReportRequirement` (`crates/os-export/src/catalog/reports.rs:15-31`) hat keine passende Variante; Muster mit
  Warnung: `Comparison` (`crates/os-export/src/reports/prereq.rs:117-119`). `os-cli` hängt nie an `os-app` (`docs/ARCHITECTURE.md:30`);
  der Adapter `CrawlRobots` liegt in `os-app` (`crates/os-app/src/commands/ai_search.rs:68-94`), weil weder `os-fetch` noch
  `os-analyze` (Abhängigkeiten nur `os-model`, `os-store`, `crates/os-analyze/Cargo.toml`) ihn ohne neue Kante tragen kann. AI-121 nennt
  keine CLI (08-ai.md:1843-1844); KI auf der Kommandozeile ist AI-022 (P1, C01, 1.2).
- **Möglichkeiten:** (a) 1.1: Voraussetzung „Auswertung AI-121 vorhanden“ mit Warnung in `os-export` (in der App wird der Menüeintrag nach
  OUT-112 dann ausgegraut, nicht geprüft); CLI-Auswertung in 1.2 (S02-Etappe zusammen mit C01, dort Abruf nach `os-fetch` und ein
  Adapter für die CLI); (b) CLI wertet schon in 1.1 aus: eigene Schritt-Registry in `crates/os-cli/src/exec.rs:457`, Variante von
  `trigger::run_after_crawl` mit Registry (`crates/os-analyze/src/analysis/trigger.rs:28`), Adapter doppelt in `os-cli` – zwei fremde
  Brennpunkt-Dateien (D05/N01); (c) Report in 1.1 auf der CLI unbekannt – widerspricht der Registrierung im Exportkatalog.
- **Vorschlag: (a).** Warnung: `report 'AI:AI Crawler Access' requires the AI crawler access evaluation (AI Search analysis step in the app)`.
  **Name** `AI:AI Crawler Access` bleibt (steht so in AI-121; von AI-125 durch „Accessibility“ unterschieden; deutsch „Zugriff der
  KI-Crawler“).
- **Spec-Nachtrag 06 OUT-194** (Wortlaut): „**Nachtrag 29.11.2026 (Klärung K4-79):** Zusätzlich registriert [M4] `AI:AI Crawler Access`
  (AI-121, Datei `ai_ai_crawler_access.csv`). Voraussetzung ist eine gespeicherte Auswertung nach AI-121; fehlt sie, gilt die
  Voraussetzungsregel (Warnung `report 'AI:AI Crawler Access' requires the AI crawler access evaluation …`, Datei nur mit Kopfzeile).
  In Release 1.1 wertet nur die App aus (AI-121, Nachtrag 29.11.2026); auf der Kommandozeile gilt bis Release 1.2 immer die
  Voraussetzungsregel.
  - [ ] [M4] `--save-report "AI:AI Crawler Access"` mit Schalter „KI (Vorschau)“ an und ohne Auswertung → Warnung, Datei mit Kopfzeile,
    Exit-Code 0 (4 mit `--strict`).“
- **Wer:** Orchestrator (AI-121 verlangt keine CLI). **Paket:** S02b (`os-export`: Variante, Prüfung, Test); CLI-Auswertung 1.2.

### K4-80 Zeitpunkt der Auswertung von AI-121 und AI-123 (S02 Meldung 5) — AI-121-Teil entschieden 29.11.2026: (b); AI-123-Teil offen (Entscheidung Nutzer)
- **Spec:** AI-121 (08-ai.md:1842) „Für jeden internen Host wird die bereits geladene robots.txt … ausgewertet“ – ohne Auslöser; das
  Kriterium „Request-Log der Fixture unverändert gegenüber Crawl ohne Funktion“ (:1851) setzt einen Crawl **mit** der Funktion voraus,
  und die Internal-Spalten (:1844) sind Crawl-Spalten. AI-123 (:1875-1876): „werden `/llms.txt` und `/llms-full.txt` abgerufen
  (einmal je Host, mit dem Crawl-User-Agent, unter Beachtung von robots.txt-Modus und Rate-Limit)“, verlinkte URLs „mitgecrawlt“,
  Konfiguration „llms.txt prüfen (Standard an)“. Eine Schaltfläche nennt keine der beiden IDs. **Lesart:** Beide sind als Teil von Crawl
  bzw. Crawl-Analyse gemeint; der Knopf ist eine zulässige Ergänzung, als einziger Weg aber eine Abweichung.
- **Code:** Nur `ai.searchRun` wertet aus (`crates/os-app/src/commands/ai_search.rs:167-219`). Der Teilschritt `ai_search::run` ist Stub
  (`NotApplicable`, `crates/os-analyze/src/ai_search/mod.rs:15-21`), eingetragen in `runner::default_registry`
  (`crates/os-analyze/src/analysis/runner.rs:31-33`), geschaltet über `analysis.ai_search` (Standard an,
  `crates/os-model/src/config.rs:1139`, `:1176`) und mit Schalter „KI (Vorschau)“ aus abgeschaltet (`crates/os-ai/src/preview.rs:49`,
  angewandt in `crates/os-app/src/session/analysis.rs:211-212`). Der Bericht hat recht, dass `os-analyze` keinen Parser hat; er übersieht
  den vorhandenen Einspeisepunkt `RunOptions.registry` (`runner.rs:57-66`): Die App ruft die Analyse mit `..Default::default()`
  (`session/analysis.rs:219-223`) und kann für `AiSearch` eine Schrittfunktion aus `commands/ai_search.rs` setzen, die `access_report` mit
  `parse_robots` aufruft und `access::save` schreibt – keine neue Abhängigkeitskante, kein Request, Schalter wirkt über `restrict`. Die
  Analyse läuft dort in einem Schreibauftrag (`write_queue().submit_file`, `:217-218`): passend für AI-121 (liest `robots_files`/`urls`),
  ungeeignet für AI-123 (HTTP-Abrufe hielten die Schreibwarteschlange).
- **Folge für D02a:** Mit dem Knopf allein sind `AI Search Bots Blocked`, `AI Training Bots Blocked`, `AI User Fetchers Blocked` nach
  jedem Crawl leer, bis jemand im Tab „AI Search“ „Zugriff auswerten“ wählt – im Tab Internal ohne Hinweis kaum zu verstehen.
- **Möglichkeiten:**
  (a) wie gebaut: beides nur auf Knopfdruck; Nachträge in AI-121 und AI-123; D02a zeigt einen Leerzustand mit Hinweis. Abweichung bei
  zwei P0-IDs.
  (b) **AI-121 automatisch** im Teilschritt „AI Search“ der Crawl-Analyse der App (über `RunOptions.registry`), mit der zuletzt
  gespeicherten Token-Auswahl, sonst der Standardauswahl; der Knopf bleibt für eine andere Auswahl. **AI-123 in 1.1 auf Knopfdruck**;
  automatisch mit dem Crawl und mit Mitcrawlen ab 1.2. Klein (eine Zeile in `session/analysis.rs`, Schrittfunktion, Tests).
  (c) wie (b), dazu AI-123 automatisch nach der Crawl-Analyse als eigene Operation der App (`run_llms` vorhanden, `ai_search.rs:396`) mit
  den Standardoptionen. Braucht ein Profilfeld „llms.txt prüfen“ zum Abschalten (K4-81 (b): `os-model`, `default.osconfig`, Schemas),
  Fortschritt und Abbruch nach dem Analyse-Ende; ein CLI-Crawl prüft weiter nicht (K4-79). Zusätzliche Requests nach jedem Crawl mit
  Schalter an: zwei je Host plus verlinkte interne URLs, die der Crawl nicht enthält. M statt S.
- **Vorschlag: (b).** AI-121 kostet keinen Request und macht Report und Internal-Spalten nach jedem Crawl verlässlich (spec-gemäß).
  Für AI-123 ist (c) näher an der Spec, aber größer, und das spec-gemäße „mitgecrawlt“ (K4-85) gelingt erst mit der Engine in 1.2.
- **Wer entscheidet:** AI-121-Teil Orchestrator (folgt der Spec). AI-123-Teil **Nutzer** (sichtbares Verhalten, Umfang einer P0-ID in
  1.1). Frage an den Nutzer: „Prüft OpenSpider 1.1 die llms.txt nur, wenn Sie im Tab „AI Search“ „llms.txt prüfen“ wählen (b), oder
  automatisch nach jedem Crawl mit eingeschaltetem Schalter „KI (Vorschau)“, mit zusätzlichen Abrufen nach dem Crawl (c)?“
- **Spec-Nachtrag 08 AI-121** (Wortlaut): „**Nachtrag 29.11.2026 (Klärung K4-80) – Zeitpunkt:** Die Auswertung ist Teil des
  Analyse-Teilschritts „AI Search“ (CRAWL-141) und läuft mit der Crawl-Analyse, wenn der Schalter „KI (Vorschau)“ an und der
  Teilschritt eingeschaltet ist. Ausgewertet werden die zuletzt gewählten Tokens (gespeichert mit dem Ergebnis in der Crawl-Datei),
  ohne Wahl die Standardauswahl. Die Schaltfläche „Zugriff auswerten“ im Tab „AI Search“ wertet mit einer anderen Auswahl neu aus. In
  Release 1.1 nur in der App (Kommandozeile: OUT-194, Nachtrag 29.11.2026).
  - [ ] `ai-mixed.test`, Schalter an, Standardprofil: nach der Crawl-Analyse enthalten der Report „AI Crawler Access“ und die
    Internal-Spalten die Werte, ohne „Zugriff auswerten“; Request-Log gleich einem Crawl mit `analysis.ai_search = false`.
  - [ ] Schalter aus → keine Auswertung; ein späterer Export vor erneuter Analyse verwirft eine gespeicherte Auswertung nicht.“
- **Spec-Nachtrag 08 AI-123** bei (b) (Wortlaut): „**Nachtrag 29.11.2026 (Klärung K4-80) – Zeitpunkt in 1.1:** In Release 1.1 startet
  die Prüfung über die Schaltfläche „llms.txt prüfen“ im Bereich „llms.txt“; „verlinkte URLs crawlen“ und die Größenwarnung sind Optionen
  dieses Laufs (Standard wie oben). Die automatische Prüfung mit dem Crawl und die Einstellung „llms.txt prüfen“ im Profil kommen mit
  Release 1.2. Ohne Prüfung sind die vier Filter leer, und es entstehen keine Issues.“ Bei (c) stattdessen: „… läuft nach der
  Crawl-Analyse, wenn „llms.txt prüfen“ an ist …“ mit Kriterium „Crawl von `llms-valid.test` mit Schalter an → Bereich gefüllt ohne
  Schaltfläche; mit „llms.txt prüfen“ aus → kein Abruf von `/llms.txt`“.
- **Auflage (beide Varianten):** Wege über `ensure_analysis` mit der Standard-Registry (z. B. vor analyseabhängigen Exporten,
  `crates/os-analyze/src/analysis/trigger.rs:66`) dürfen eine gespeicherte Auswertung nicht löschen; Test in S02b.
- **Paket:** S02b. **Blockiert:** Start von S02b nur im Umfang des AI-123-Teils; D02a-Internal-Spalten (Leerzustand) nach dem Merge.
- **Entschieden (Orchestrator, 29.11.2026) – AI-121-Teil: (b).** Nachtrag in 08 AI-121 im Wortlaut oben eingetragen; Bau in M4-S02b.
- **OFFEN – AI-123-Teil: Entscheidung des Nutzers** (Frage oben, (b) oder (c)). Arbeitsannahme für den Bau von S02b ist (b), nur
  Schaltfläche (wie gebaut). Der Nachtrag „Zeitpunkt in 1.1“ zu AI-123 ist **nicht** in die Spec geschrieben; nach der Entscheidung trägt
  der Planer den Wortlaut für (b) bzw. (c) ein. Wählt der Nutzer (c), erweitert sich S02b um ein Profilfeld „llms.txt prüfen“ (K4-81 (b),
  `owns`-Zusatz `os-model`, Goldens, Schemas) und die Folgeoperation nach der Crawl-Analyse.

### K4-81 Konfiguration von AI-121/AI-123 nicht im Profil (S02 Meldung 6) — entschieden 29.11.2026: (a)
- **Befund stimmt:** `os-model` kennt nur den Teilschritt-Schalter `analysis.ai_search` (`crates/os-model/src/config.rs:1139`), keine
  Token-Auswahl und keine llms.txt-Optionen. Spec: AI-121 „Auswahl der zu prüfenden Tokens (Standard: alle nicht veralteten)“
  (08-ai.md:1843); AI-123 „llms.txt prüfen“ (Standard an), „verlinkte URLs crawlen“ (Standard an), Größenwarnung (Standard 10 MB) (:1876).
  Gebaut als Laufargumente von `ai.searchRun`, gespeichert mit dem Ergebnis (`StoredAccess`, s02.md:14; `StoredLlms`).
- **Möglichkeiten:** (a) 1.1 wie gebaut; der automatische AI-121-Lauf (K4-80 (b)) nimmt die gespeicherte Auswahl; Profilfelder und
  CLI-Optionen in 1.2 mit der CLI-Auswertung (K4-79); (b) jetzt ein Profilabschnitt `ai_search` in `os-model` (Besitz F01-Bereich
  `config/**`, Goldens `tests/fixtures/config/default.osconfig`, `docs/spec/schemas/**`, `crates/os-model/tests/config_io.rs`) – nur
  nötig, wenn der Nutzer bei K4-80 (c) wählt, und dann nur „llms.txt prüfen“.
- **Vorschlag: (a)**; bei K4-80 (c) zusätzlich (b) für das eine Feld. Nachtrag: in den Wortlauten zu K4-80 enthalten („gespeichert mit
  dem Ergebnis“, „im Profil ab 1.2“). **Wer:** Orchestrator. **Paket:** keines in 1.1 (bei K4-80 (c): S02b mit `owns`-Zusatz `os-model`).

### K4-82 Lesen über `ai.searchRun` mit `tasks: ["results"]` (S02 Meldung 7) — bestätigt 29.11.2026
- **Befund stimmt:** Feste Command-Liste in `crates/os-app/tests/manifest_contract.rs:257`, `:316`; ein neuer Command `ai.searchResults`
  hätte sie, `apps/desktop/src/ipc/commands.json` und `ipc/gen/**` geändert. Katalogeintrag unverändert (`crates/os-app/src/commands/ai_catalog.rs:74`,
  `AiRunArgs` → `JsonValue`). `tasks: ["results"]` liest nur (`ai_search.rs:183-189`) und geht vor der Prüfung `writable` (`:190`), also
  auch bei schreibgeschützten Dateien. Die Spec nennt keine Commands.
- **Vorschlag:** annehmen, kein Nachtrag. Braucht 1.2 (MCP, C02) einen eigenen Lese-Command, dann mit `owns` für `manifest_contract.rs`.
  **Wer:** Orchestrator.

### K4-83 Dateien außerhalb von `owns`, nicht angelegtes `os-fetch/src/llms_txt.rs` — bestätigt 29.11.2026
- `crates/os-analyze/src/ai_search/mod.rs`: nur `pub mod access; pub mod llms_txt;` und Doku (`git diff main...ai/s02`); `run` unverändert.
  Gleiches Vorgehen wie S01 (`s01.md:17`, Commit `628857c6`) – **annehmen**, `owns` von S02 nachtragen.
- `apps/desktop/src/features/ai/tabs.ts`: Import und `registerTabPanel(SEARCH_TAB, AiSearchHost)` neben der Zeile für die Vorschläge
  (N01 C10, K4-39) – einzige Stelle für tab-eigene Bereiche; **annehmen**, `owns` nachtragen.
- `crates/os-fetch/src/llms_txt.rs` nicht angelegt, Abruf in `crates/os-app/src/commands/ai_search.rs` (`fetch_once`, `fetch_following`,
  `robots_allows`, ab `:265`). 08-ai.md:141 („liegen in `os-analyze`/`os-fetch`, nicht in `os-ai`“) zielt auf die Unabhängigkeit vom
  KI-Anbieter; `os-app` erfüllt das. **Annehmen für 1.1**; Eintrag in `owns` von S02 auf die 1.2-Etappe verschieben. Braucht die CLI
  oder die Engine den Abruf (K4-79, K4-80/K4-85 in 1.2), zieht er nach `os-fetch` (`lib.rs` additiv).
- **Wer:** Orchestrator. **Paket:** nur `M4-packages.json` (S02).

### K4-84 Auslegungen 1 – 6 des Bauers (S02 Unklarheiten 1 – 6) — bestätigt 29.11.2026 (alle sechs)
Je eine Zeile; die Spec schweigt jeweils, die Auslegung ist schlüssig. Unklarheit 3 hängt mit K4-77 zusammen, Unklarheit 7 ist K4-79.
1. Acht Befundcodes = Fehler (`Valid = false`), `large_file` = Warnung – **bestätigen** (08-ai.md:1880 nennt die Codes ohne Art, :1884
   „Warnung `large_file`“).
2. „Missing“ = keine 2xx-Antwort (auch 5xx) oder keine Antwort; nach robots.txt gesperrt zählt nicht als fehlend (`llms_txt.rs:488-497`,
   `:676-678`) – **bestätigen**; der Statuscode in der Bereichsspalte unterscheidet 404 und 5xx.
3. Host-Zeile – **bestätigen mit der Bedingung aus K4-77** (Startseite nur, wenn sie zur Grundmenge gehört).
4. Defekt = internes Ziel mit Status 0 oder ≥ 400; nicht indexierbar = laut Crawl `Non-Indexable`, nach robots.txt gesperrt, oder beim
   Einzelabruf 3xx bzw. `noindex`; extern = anderer Origin als die internen Origins, nie abgerufen – **bestätigen**.
5. Nur ATX-Überschriften, Setext-H1 gilt als fehlende H1; Fließtext ohne Listeneintrag kein Befund – **bestätigen** (eigener
   Zeilenleser; `pulldown-cmark` hängt nur an `os-export`, eine neue Kante für `os-analyze` lohnt für 1.1 nicht).
6. `llms-full.txt`: keine HTML-Seite, mindestens eine H1, keine Linkprüfung – **bestätigen**.
- **Spec-Sammelnachtrag 08 AI-123** (Wortlaut): „**Nachtrag 29.11.2026 (Klärung K4-84) – Auslegungen:** (1) Die acht Befundcodes sind
  Fehler (`Valid = false`); `large_file` ist eine Warnung und ändert `Valid` nicht. (2) `Missing llms.txt` = keine 2xx-Antwort (4xx,
  5xx) oder keine Antwort; eine nach dem robots.txt-Modus „Respektieren“ gesperrte Datei wird nicht abgerufen und zählt nicht als
  fehlend. (3) Host-Zeile der Filter: siehe Nachtrag K4-77. (4) Defekter Link = internes Ziel mit Status 0 oder ≥ 400; nicht
  indexierbar = Ziel laut Crawl `Non-Indexable`, nach robots.txt gesperrt oder beim Einzelabruf (Nachtrag K4-85) mit 3xx oder `noindex`
  (Header `X-Robots-Tag` oder `<meta name="robots">`); extern = anderer Origin als die internen Origins des Crawls, nie abgerufen, nur in
  `External Links` gezählt. (5) Überschriften gelten nur in ATX-Form (`#`); eine nur als Setext geschriebene H1 ergibt `missing_h1`. Text
  in einem Abschnitt ohne Listeneintrag ist kein Befund; ein Abschnitt ohne Linkeintrag ergibt `empty_section`. (6) Grundstruktur von
  `llms-full.txt`: keine HTML-Seite und mindestens eine H1; die Links werden nicht geprüft.“
- **Wer:** Orchestrator. **Paket:** keines (Bau entspricht); Tests mit `// spec: AI-123` decken (1), (2), (4) laut Bericht schon.

### K4-85 „Verlinkte URLs werden mitgecrawlt“ – gebaut als Einzelabruf (Fund des Planers) — entschieden 29.11.2026: (a), dem Nutzer zum Widerspruch gemeldet
- **Befund:** 08 AI-123 (08-ai.md:1875) „Die verlinkten URLs werden – sofern intern – mitgecrawlt oder mit vorhandenen Crawl-Daten
  abgeglichen“, Option „verlinkte URLs crawlen“ (:1876). Gebaut (s02.md:17): Abgleich mit Crawl-Daten, sonst ein Abruf ohne
  Weiterleitung, nur für die Linkprüfung (`noindex` aus Header/Meta, `ai_search.rs:377-378`); die URLs werden nicht Teil des Crawls (kein
  Eintrag in Internal, keine Analyse). Mitcrawlen nach dem Crawl-Ende hieße, den Crawl fortzusetzen (Engine).
- **Möglichkeiten:** (a) Nachtrag für 1.1 (Einzelabruf), Mitcrawlen ab 1.2 mit der automatischen Prüfung; (b) jetzt als Fortsetzung des
  Crawls mit den fehlenden URLs – groß, `os-engine`, Brennpunkt.
- **Vorschlag: (a).** Wortlaut 08 AI-123: „**Nachtrag 29.11.2026 (Klärung K4-85) – „verlinkte URLs crawlen“ in 1.1:** Verlinkte interne
  URLs, die der Crawl nicht enthält, werden einzeln abgerufen (Crawl-User-Agent, robots.txt-Modus und Rate-Limit, ohne Weiterleitungen
  zu folgen) und nur für `Broken Links` und `Non-Indexable Links` ausgewertet; sie werden nicht Teil des Crawls. Externe Ziele werden nie
  abgerufen. Mitcrawlen im Crawl ab Release 1.2.“
- **Wer:** Orchestrator; als sichtbare Abweichung dem Nutzer zum Widerspruch melden (mit K4-80). **Paket:** keines (Bau entspricht).

### K4-86 D01b M1: Pflichtfeld an `QuestionDef::required_inputs` statt an `InputSpec` — entschieden 29.11.2026: (a), Auflage an D06
- **Befund stimmt:** `ai/d01b:crates/os-ai/src/decisions/format/mod.rs:177` (`InputSpec` ohne `required`), `:326`
  (`required_inputs: BTreeSet<InputField>`), Dateiform über `InputSpecRepr` (`:402`, `:438`), `is_required` (`:430`). Grund:
  `crates/os-ai/tests/decisions_input.rs:22-25` baut `InputSpec { field, max_chars }` als Struct-Literal (außerhalb von `owns`).
  Dateiform und Verhalten sind gleich; der Typ geht nicht über ts-rs an die Oberfläche (keine Datei in `apps/desktop/src/ipc/gen/`).
- **Möglichkeiten:** (a) nach 1.2 aufräumen (eine Zeile in `decisions_input.rs`, `QuestionFile`/`required_inputs` entfallen; z. B. N02
  oder D04); (b) jetzt in D01b – D01b ist ohne vollständiges Gate (B1), jede weitere Änderung verlängert es.
- **Vorschlag: (a)**, mit Auflage an **D06**: Pflichtfelder nur über die Dateiform (`inputs_json`) bzw. `QuestionDef::is_required` lesen und
  schreiben, nicht über `required_inputs` direkt – dann berührt der Umbau D06 nicht. **Wer:** Orchestrator. **Paket:** Auflage D06
  (`prompt_notes`), Eintrag in die N02-Auflagenliste.

### Vorschläge für `M4-packages.json` (nicht geändert; Orchestrator über Integrationszweig)

**Stand 29.11.2026:** eingetragen auf `plan/k4-s02` (zweiter Lauf), mit dieser Abweichung von den Auszügen unten: S02b startet vom
**Stand der Abnahme S02** (`ai/s02-tests`), nicht von `ai/s02`; die Abnahmetests `acceptance_s02*` bleiben unverändert und werden grün,
soweit sie K4-76 … K4-80 betreffen; ein Testagent prüft danach nur die neuen Teile (`ai/s02b-tests`). Die `owns`-Einträge mit mehreren
Pfaden sind in einzelne Einträge aufgeteilt (damit die P4-Prüfung jeden Pfad erkennt). Q11 hängt zusätzlich an M4-S02b.

**Neues Paket M4-S02b** (Nacharbeit nach S02; ID-Schema wie `M4-D01b`). Größe M bei K4-80 (b); bei (c) zusätzlich `os-model`
(K4-81 (b)) und `crates/os-app/src/session/analysis.rs` für die Folgeoperation.

```json
{
  "id": "M4-S02b",
  "kind": "package",
  "model": "opus",
  "wave": "6a",
  "size": "M",
  "runner": "local-mac+ci",
  "title": "AI-Search nach S02: Issues und Filter von AI-123, AI-121 in der Crawl-Analyse, Voraussetzung des Reports",
  "spec_ids": [],
  "extra_spec_ids": ["AI-123", "AI-121", "UI-064", "OUT-194"],
  "depends_on": ["M4-S01", "M4-F02", "M4-S02"],
  "start_condition": "Basis ist der Zweig `ai/s02` (= `7b604231`), nicht `main`; die Abhängigkeit M4-S02 gilt mit diesem Stand als erfüllt (Ausnahme zu E1/C1 wie K4-75). S02 wird nicht einzeln gemergt: Der unabhängige Testagent prüft S02 und S02b gemeinsam auf `ai/s02b` (Zweig `ai/s02b-tests`), danach gemeinsamer Merge (`m4: Merge s02 + s02b`, im Text zusätzlich `m4: Merge s02b`)",
  "owns": [
    "core/issues/catalog.d/ai_search.toml, core/issues/texts/{de,en}.d/ai_search.toml (Einträge `Invalid llms.txt`, `llms.txt With Broken Links`; K4-76)",
    "docs/issues/ai-search-{invalid-llms-txt,llms-txt-with-broken-links}.md (neu, nur Erzeugung mit UPDATE_GOLDEN=1; K4-76)",
    "docs/plan/M4-filters.toml (nur `issue = true` an `Invalid llms.txt` und `llms.txt With Broken Links`; K4-76, E20)",
    "crates/os-analyze/tests/{issues_catalog,catalog_split}.rs (nur `docs/plan/M4-filters.toml` wie `M2-filters.toml` einlesen; K4-76)",
    "crates/os-analyze/tests/filters_registry.rs, crates/os-analyze/src/tabs/ai.rs (nur Test `implemented`), tests/fixtures/out-m2-mail/compare.txt (nur Neuerzeugung) – Zählwerte nach E20 (K4-77)",
    "crates/os-analyze/src/tabs/ai_search.rs (Grundmenge, Spalten, vier llms.txt-Prädikate; K4-77)",
    "crates/os-analyze/src/ai_search/{access,llms_txt}.rs",
    "crates/os-export/src/catalog/{reports,reports_ai_search}.rs, crates/os-export/src/reports/prereq.rs (nur Voraussetzung „Auswertung AI-121“ mit Warnung; K4-79)",
    "crates/os-export/tests/reports_ai_search*.rs (neu)",
    "crates/os-app/src/session/analysis.rs (nur `registry` der `RunOptions`: Teilschritt AiSearch der App; K4-80)",
    "crates/os-app/src/commands/ai_search.rs (Schrittfunktion AI-121 für die Crawl-Analyse; K4-80)",
    "apps/desktop/src/features/ai/search/**, apps/desktop/e2e/ai-search/** (Leerzustände nach K4-80)",
    "tests/fixtures/ai/llms/** (Umzug aus tests/fixtures/ai/search-llms/; K4-78)",
    "crates/os-analyze/tests/ai_search_*.rs, crates/os-app/tests/ai_search*.rs"
  ],
  "release": "1.1"
}
```

`prompt_notes` (Kern): Regelblock wie bei S02. „Klärungen K4-76 … K4-80, K4-84, K4-85 (`w5-offene-fragen.md` Abschnitt K). (1) Issues
von AI-123 nach K4-76: Katalogtests lesen `M4-filters.toml` wie `M2-filters.toml`, nichts lockern; Einträge aus
`issues-proposal.toml`, Texte de/en eigene Formulierung, Seiten mit `UPDATE_GOLDEN=1`; Kriterium UI-064 [M4] (Nachtrag K4-76) als
Snapshot gegen den Katalog, `// spec: UI-064 [M4]`. (2) Tab „AI Search“ nach Nachtrag K4-77: Grundmenge, Spalten, vier Prädikate aus
`llms_txt::LLMS_FILTERS`, Host-Zeile innerhalb der Grundmenge (Fixture-Fall Startseite 301); Zählwerte nach E20, jede Änderung mit Diff
im Bericht. (3) Fixture-Umzug nach `tests/fixtures/ai/llms/` (K4-78). (4) Voraussetzung des Reports `AI:AI Crawler Access` mit Warnung
(OUT-194, Nachtrag K4-79), Test über `os_export::save_report` und einen CLI-Lauf mit Schalter an. (5) AI-121 im Teilschritt „AI
Search“ der App über `RunOptions.registry` (Nachtrag K4-80 zu AI-121, Kriterien wörtlich), Schalter aus → keine Auswertung;
`ensure_analysis` mit Standard-Registry löscht keine Auswertung. (6) AI-123 nach der Entscheidung des Nutzers zu K4-80. Platzhalter und
Tests von S02 bleiben unverändert, außer den Pfaden aus (3).“

**Zusätze zu bestehenden Paketen:**

- **M4-S02** – `owns` nachtragen: `"crates/os-analyze/src/ai_search/mod.rs (nur Modulzeilen `access`, `llms_txt`; K4-83)"`,
  `"apps/desktop/src/features/ai/tabs.ts (nur Registrierung des Bereichs „KI-Suche“; K4-83)"`; `"crates/os-fetch/src/llms_txt.rs (neu)"`
  mit Zusatz „(1.2-Etappe; K4-83)“; Nachtrag in `prompt_notes`: „nicht einzeln gemergt, gemeinsam mit M4-S02b (K4-76 … K4-80)“.
- **M4-D02a** – `owns` ergänzen: `"crates/os-analyze/tests/filters_registry.rs, crates/os-analyze/src/tabs/ai.rs (nur Test `implemented`), tests/fixtures/out-m2-mail/compare.txt (nur Neuerzeugung) – Zählwerte nach E20 (K4-77)"`;
  `prompt_notes` anhängen: „Nachtrag 29.11.2026 (K4-77, K4-80): (1) Zählwerte der Registertests nach E20; Merge nach S02 + S02b,
  vorher `main` einziehen. (2) Internal-Spalten von AI-121 über `os_analyze::ai_search::access::INTERNAL_COLUMN_SQL`; die Werte entstehen
  mit dem Teilschritt „AI Search“ der Crawl-Analyse (Nachtrag K4-80); ohne gespeicherte Auswertung (Schalter aus, Analyse aus, ältere
  Crawl-Datei) bleiben sie leer, Leerzustand mit Hinweis; mit Schalter aus erscheinen sie nicht (E-2 b). (3) Vor dem Bau prüfen und
  melden, falls betroffen: `filters_registry.rs::dynamic_column_sources_are_registered_per_tab_and_names_are_interned` (`:437-460`, feste
  Spaltenliste von Internal mit Standardkonfiguration) und die Internal-Goldens.“
- **M4-Q11** – `depends_on` um `"M4-S02b"`; `prompt_notes` anhängen: „Nachtrag 29.11.2026 (K4-76 … K4-80): AI-123 gilt mit S02b als
  vollständig (Filter, Issues); UI-064 [M4] in 1.1 = zwei AI-123-Einträge; AI-121 mit dem Kriterium „ohne Zugriff auswerten nach der
  Crawl-Analyse“; `AI:AI Crawler Access` auf der CLI = Voraussetzungswarnung (kein Befund).“
- **M4-D06** – `prompt_notes` anhängen: „Nachtrag 29.11.2026 (K4-86): Pflichtfelder nur über die Dateiform bzw.
  `QuestionDef::is_required`, nicht über `required_inputs` direkt.“
- **M4-D04** (1.2) – `owns` `docs/issues/ai-*.md` → `docs/issues/ai-*.md (ohne ai-search-*)`.
- **M4-C01** bzw. 1.2-Etappe von S02 (K4-18) – Merkposten: CLI-Auswertung von AI-121/AI-123, Profilfelder (K4-79, K4-81), Abruf nach
  `os-fetch` (K4-83), Mitcrawlen (K4-85), automatische llms.txt-Prüfung (K4-80 (b)).

### Textvorschläge für `M4.md` (nicht geändert)

- Abschnitt 2: neue Abweichung **E20** (Wortlaut unter K4-77).
- 1.5, Zeile S02: „AI-123 (mit S02b; AI-121-Report und Verdrahtung S02/S02b)“.
- 4.4: neue Zeile `| S02b | 6a | AI-Search nach S02: Issues/Filter AI-123, AI-121 in der Crawl-Analyse, Report-Voraussetzung (neu
  29.11.2026, K4-76 … K4-80; Basis `ai/s02`, Merge mit S02) | 0 (+4) | M | local-mac+ci | 1.1 |`; Zeile S02 Zusatz „nicht einzeln
  gemergt (K4-76)“.
- 4.5, Tabelle der Pakete: S02 „vor D02a (Internal-Spalten, Zählwerte E20); seit 29.11.2026 nicht einzeln gemergt, sondern mit S02b“;
  neue Zeile „S02b (Welle 6a; K4-76 … K4-80) | M | S02 (Basis `ai/s02`), Merge gemeinsam mit S02 | D01b, V01b, D02b, D06, U02, U03; vor
  D02a“; D02a „für die AI-121-Spalten und die Zählwerte E20: nach dem gemeinsamen Merge S02 + S02b“.
- 4.5, gemeinsame Dateien: `crates/os-analyze/tests/filters_registry.rs`, `crates/os-analyze/src/tabs/ai.rs` (Test),
  `tests/fixtures/out-m2-mail/compare.txt` | S02b, D02a | S02b → D02a (E20); `crates/os-analyze/tests/{issues_catalog,catalog_split}.rs`,
  `docs/plan/M4-filters.toml` | S02b | nur S02b; `crates/os-app/src/session/analysis.rs` | S02b | nur S02b.
- 7: Zeilen K4-76 … K4-86 mit Verweis auf Abschnitt K.

### Reihenfolge (für `M4.md` 4.5)

~~S02 (fertig, nicht mergen) → M4-S02b (Basis `ai/s02`) → Testagent über S02 + S02b → gemeinsamer Merge~~ – **ersetzt am 29.11.2026
(Entscheidung des Orchestrators; der Testagent für S02 lief schon auf `ai/s02-tests`):**

S02 (fertig, nicht einzeln mergen) → unabhängige Abnahme S02 (`ai/s02-tests`, läuft) → **M4-S02b** (Welle 6a, Basis = Stand der
Abnahme S02 auf `ai/s02-tests`; K4-76 … K4-79 und der AI-121-Teil von K4-80 sofort, der AI-123-Teil nach Arbeitsannahme (b) bzw. nach der
Entscheidung des Nutzers; `acceptance_s02*` unverändert, grün soweit K4-76 … K4-80 betroffen) → Testagent nur für die neuen Teile
(`ai/s02b-tests`) → Fable über S02, Abnahme S02, S02b und deren Abnahme → gemeinsamer Merge `m4: Merge s02 + s02b` (im Text zusätzlich
`m4: Merge s02b`) → D02a zieht `main` ein (Internal-Spalten, Zählwerte E20). Ohne Überschneidung: D01b, V01b, D02b, D06, U02, U03. S02b
zählt für E11 (höchstens drei Pakete gleichzeitig in Arbeit); der Stand der übrigen Welle-6-Pakete ist hier nicht geprüft.

### Nicht geklärt

- Ob `tests/fixtures/out-m2-mail/compare.txt` Stub-Tabs auslässt (dann ändert S02b das Golden) – nicht nachgesehen.
- Welche `content_class` eine weiterleitende Startseite trägt (Risiko Host-Zeile, K4-77) – nicht nachgesehen.
- Ob der Menüeintrag „AI Crawler Access“ in der App bei fehlender Voraussetzung nach OUT-112 ausgegraut wird, sobald die Variante
  existiert (`prereq.rs:164` deutet auf einen zweiten Prüfweg) – nicht geprüft.
- Ob die Internal-Spalten von D02a feste Listen und Goldens außerhalb von D02a treffen (Auflage (3) an D02a).

---

## L Achte Runde (29.11.2026 abends): Abnahmen S02 und D01b, Bau S02b

Quellen: `ai/s02-tests:docs/plan/M4-reports/s02-tests.md` (Spec-Unklarheiten 1 – 9, Zeilen 94 – 114; „Nicht geprüft“ 116 – 125),
`ai/d01b-tests:docs/plan/M4-reports/d01b-tests.md` (Unklarheiten 1 – 7, Zeilen 73 – 95), `ai/s02b:docs/plan/M4-reports/s02b.md`
(„Meldungen“ 179 – 225, „Nacharbeit 29.11.“ 273 – 404). Code gelesen auf `ai/s02b` (= `b19f48ee`) und `int/d03-d01b` (= `11675d0e`);
Plan und Spec auf `int/m4-plan8` (Basis `main` = `2da3079c`). Nichts gebaut, nichts getestet. Klärungen ab K4-89 sind Vorschläge;
K4-88 und die `owns`-Zusätze von S02b sind vom Orchestrator schon entschieden und hier nur eingetragen.

**Gesamtbild:** Beide Abnahmen ohne offenen Befund (S02: B-1 = K4-87, B-2/B-3 durch S02b grün; D01b: 33/33). S02b ist mit
Nacharbeit gebaut. Offen ist eine echte Lücke: Mit Schalter „KI (Vorschau)“ aus zeigen die Wege **außerhalb der App** KI-Tabs und
KI-Issues (K4-89). Nach dem Code ist sie größer, als der S02b-Bericht sagt: Sie hängt nicht nur an Marken einer früheren Prüfung –
jeder Weg, der die Tabs selbst bildet, nimmt die umgesetzten KI-Tabs (seit V01 „AI Suggestions“, seit S02b „AI Search“) mit. Die
übrigen Unklarheiten sind Auslegungen, die der Bau schon schlüssig beantwortet (Vorschlag: bestätigen, kurze Nachträge).

### Eingetragen (Entscheidungen des Orchestrators, 29.11.2026)
- **K4-88:** Die Voraussetzung des Reports `AI:AI Crawler Access` wird an der Crawl-Datei geprüft, auch auf der Kommandozeile
  (S02b Meldung 2, `crates/os-export/src/catalog/mod.rs`, `export_table_with_options`; `prereq::file_requirement_warnings`). Der
  Spec-Nachtrag zu 06 OUT-194 liegt als `b19f48ee` auf `ai/s02b` und kommt mit dem Merge S02 + S02b; hier nicht doppelt geschrieben.
- **`owns`-Zusätze M4-S02b (Nacharbeit, gebaut):** `crates/os-app/src/commands/sidebar.rs` (nur `issues`),
  `crates/os-app/src/commands/export.rs` (nur `named` und `panel`), `crates/os-export/src/catalog/mod.rs` (nur
  `export_table_with_options`), `crates/os-export/src/reports/prereq.rs` (`file_requirement_warnings`),
  `crates/os-cli/tests/ai_search_report_cli.rs` (neu), `crates/os-app/tests/ai_search_s02b.rs`. S02b-Meldung 4 (Systemuhr für
  `evaluatedAt`) und Meldung 5 (Grundmenge des Tabs mit `in_tables = 1`, S01 unverändert) angenommen wie gebaut.
- **Fix `fix/segment-busy`** (kein Paket): Nachtrag zu 01 CRAWL-134 liegt dort als `26e2c1d3` (gültige Regel zum Aufruf,
  Zuordnung wartet auf die Schreibsperre); behebt den Wackler `acceptance_n01_app` e19; im Plan vermerkt (`M4.md` 7).

| Nr. | Thema | Vorschlag | entscheidet | Paket | Stand 29.11.2026 abends |
|---|---|---|---|---|---|
| K4-89 | Schalter aus: CLI, MCP und `os-export`-eigene Wege zeigen KI-Tabs und KI-Issues (S02b, Nacharbeit, Meldung 1) | (a) neues kleines 1.1-Paket **M4-F02b** mit einer gemeinsamen Tab-Filterung; Prüftest zuerst | Orchestrator (Auslegung E-2 b; Nutzer nur bei (c)) | neu M4-F02b | **entschieden: (a)**, M4-F02b eingetragen, Nachtrag 05 UI-004 |
| K4-90 | Sechs Auslegungen zu AI-121/AI-123 aus der Abnahme S02 (Unklarheiten 2, 3, 6 – 9) | wie gebaut bestätigen, ein Sammelnachtrag | Orchestrator | Spec | **bestätigt**, Nachträge 08 AI-121, AI-123 |
| K4-91 | Abnahme S02 „nicht geprüft“: mehrere interne Hosts, Weiterleitung der llms.txt, Rate-Limit | Auflage an den laufenden Testagenten von S02b, sonst Q11 | Orchestrator | S02b-Abnahme / Q11 | **entschieden**: Auflage über den Orchestrator, Rest Q11; anderer Origin als bekannte Grenze (08 AI-123) |
| K4-92 | D01b U1: doppelte Felder in `inputs` | Speicherfehler mit Feldangabe (wie gebaut), Nachtrag AI-030 | Orchestrator | Spec; D06 (Editor) | **entschieden**, Nachtrag 08 AI-030, Auflage D06 |
| K4-93 | D01b U2: `required: false` gegenüber fehlendem `required` | gleichwertig, keine Änderung von `inputs`, keine Versionserhöhung | Orchestrator | Spec | **entschieden**, Nachtrag 08 AI-030 |
| K4-94 | D01b U3: Hinweis bei Systemfrage, die nicht aktiv ist oder durch `tasks`/`only` ausgeschlossen ist | kein Hinweis (wie gebaut), Nachtrag AI-031 | Orchestrator | Spec | **entschieden**, Nachtrag 08 AI-031 |
| K4-95 | D01b U5: Hinweis in Warteschlange und CLI | 1.1: nur `notices` von `ai.decisionsRun` (Anzeige D02a, D06), Warteschlange nur Diagnose, CLI ab 1.2 (C01) | Orchestrator | Spec; D02a, D06, C01 | **entschieden: (a)**, Nachtrag 08 AI-031, Auflagen D02a, D06, C01 |
| K4-96 | D01b U6: `Title 1` bei leerem erstem Vorkommen | erstes Vorkommen, auch wenn leer (wie gebaut), Nachtrag AI-054/AI-055 | Orchestrator | Spec | **entschieden**, Nachtrag 08 AI-054, AI-055 |

D01b U4 (Wortlaut des Hinweises) ist mit dem Nachtrag zu 08 AI-031 vom 29.11.2026 erledigt (die Abnahme lief auf dem Stand davor);
D01b U7 ist K4-73. S02-Abnahme U1, U4, U5 sind durch OUT-194 (K4-79), AI-123 (K4-77) und AI-121 (K4-87) erledigt.

### Entschieden (Orchestrator, 29.11.2026 abends)
- **K4-89: (a).** Neues Paket **M4-F02b** (Welle 6b, M, Opus; `depends_on` M4-F02, M4-S02b) nach dem Entwurf unten, eingetragen in
  `M4-packages.json`. Gemeinsame Filterfunktion über die Tab-Kennung für alle Wege, die die Tab-Liste selbst bilden. Erster Schritt: je
  Weg ein Test, der gegen den Stand vor dem Fix rot ist (CLI-Crawl-Übersicht und MCP mit Schalter aus ohne KI-Tab); dazu prüfen, ob
  Zeitreihen-Metriken geplanter Aufgaben bei Schalter aus KI-Werte wählen lassen. Reihenfolge: startet sofort nach dem Merge S02 +
  S02b, liegt vor der nächsten Beta und **vor D02a auf `main`**. 61 → 62 Pakete. Spec-Grundlage: Nachtrag 05 UI-004 (29.11.2026,
  K4-89) mit je einem [M4]-Kriterium für CLI und MCP – der Satz fehlte; UI-004 regelte nur die Tab-Leiste, OUT-203 nur Namen,
  AGENT-030 nur das Werkzeugangebot.
- **K4-90:** wie gebaut bestätigt; Sammelnachtrag 08 AI-123 und Satz in AI-121 (MB = 2²⁰ Bytes ausdrücklich).
- **K4-91:** Auflage „mehrere interne Hosts, Weiterleitung der llms.txt“ gibt der Orchestrator selbst an den Testagenten von S02b;
  was er nicht mehr schafft, geht an Q11 (`prompt_notes` von Q11; Rate-Limit ohne eigenen Test). Weiterleitung auf einen anderen Origin:
  in 1.1 wie gebaut, als bekannte Grenze in 08 AI-123 vermerkt; Regelung in 1.2 als Auflage an das 1.2-Paket, das den Abruf nach
  `os-fetch` zieht (Merkposten in den `prompt_notes` von M4-S02, 1.2-Etappe).
- **K4-92 … K4-96:** jeweils wie vorgeschlagen; Nachträge 08 AI-030 (K4-92, K4-93), AI-031 (K4-94, K4-95), AI-054 und AI-055 (K4-96);
  Auflagen an D06, D02a, C01 in den `prompt_notes`.

### K4-89 Schalter „KI (Vorschau)“ aus: Wege außerhalb der App zeigen KI-Tabs und KI-Issues (S02b, Nacharbeit, Meldung 1) — entschieden 29.11.2026: (a), neues Paket M4-F02b
- **Befund des Bauers stimmt, die Reichweite ist größer.** In der App filtern seit F02/V01/S02b `catalog.filterCounts`,
  `sidebar.overview`, `sidebar.issues`, `export.named`/`panel`, `export_summary`, der Vergleich und seine Mail
  (`crates/os-app/src/commands/{catalog.rs:385,sidebar.rs:59,sidebar.rs:129,export.rs:822/866/1043,export_summary.rs:82,compare.rs:615/1167,compare/ui.rs:28}`)
  über `ai_preview::visible_tabs`/`shows_name`. Außerhalb der App bilden die Tabs ohne Schalter selbst
  (`tabs::configured_for_file`, `ai/s02b`):
  - `os-export`: `catalog/bulk_issues.rs:142` (Issues-Export), `reports/mod.rs:70` (Reports, darunter „Crawl Overview“ –
    `reports/overview.rs:122-134` listet die Filterzähler **aller** übergebenen Tabs), `compare.rs:213` (Vergleich),
    `pipeline.rs:458/640/830/1239/1296/1323` (Stapel, Presets, geplante Exporte), `tab_export.rs`, `segment.rs`.
  - `os-cli`: ruft diese Funktionen direkt (`exec.rs:1228`, `:1313`, `:1458-1462`); den Schalter nutzt es nur für Namen und die
    Laufkopie (`registry.rs:121-161`, `exec.rs:530`); Zeitreihe der Aufgaben `run_task.rs:128`.
  - `os-analyze`: Vergleich und Änderungsbenachrichtigung der geplanten Läufe (`compare/mod.rs:144`, `compare/change/auto.rs:129`,
    `compare/change/notification.rs:144`; Mail über `run_task.rs:44-46`).
  - `os-mcp` (STDIO-Server und In-App-MCP): filtert nur das Werkzeugangebot und `list_catalog` (`tools/mod.rs:41-47`); `list_issues.rs:105`,
    `crawl_overview.rs:58`, `query_urls.rs:92`, `url_details.rs:155/603` bilden die Tabs ohne Schalter.
- **Folge (nach dem Code, nicht gelaufen):** Mit Schalter aus nennen `--bulk-export "Issues:All Issues"`, `--save-report "Crawl Overview"`,
  ein Vergleich auf der CLI, die Benachrichtigung geplanter Läufe und die MCP-Werkzeuge `list_issues`/`crawl_overview` die Tabs „AI
  Suggestions“ und „AI Search“ samt Zählern; AI-Search-Issues erscheinen, sobald die Datei Marken einer Prüfung in der App trägt. Da die
  Grundmenge des Tabs „AI Search“ seit S02b nicht mehr leer ist, steht der Abschnitt „AI Search“ in jeder Crawl-Übersicht der CLI – also
  bei **jedem** Nutzer von 1.1, Schalter Standard aus. Mit D02a kommt „AI Decisions“ dazu. Keine Golden-Datei der CLI fängt das (kein
  Treffer für „AI Search“/„AI Suggestions“ unter `tests/golden`).
- **Regel:** `M4.md` E1 (E-2 b): „mit Schalter aus erscheint keine KI-Oberfläche“; F02-Nachtrag (3): KI-Exportnamen sind auf der
  Kommandozeile bei Schalter aus unbekannt (OUT-203); 05 UI-064 [M4]: „Ohne … die jeweilige Prüfung erscheinen sie nicht im Issues-Tab“.
  Die Spec sagt nichts zu Exporten und MCP bei Schalter aus; die Absicht von E-2 b (KI-Teile in 1.x verborgen) deckt sie.
- **Möglichkeiten:**
  (a) **Neues kleines 1.1-Paket M4-F02b** „Schalter KI (Vorschau) in `os-export`, CLI und MCP“: eine Filterfunktion in `os-analyze`
  (`tabs::without_ai(tabs)` über `compare::is_ai_task_tab`, `compare/mod.rs:48`), eine Option „KI-Tabs ausblenden“ in den
  Optionsstrukturen von `os-export` (Stapel `BatchOptions`, Report-/Bulk-Optionen), gesetzt von `os-cli` aus `registry::preview_in`, im
  Vergleich und in der Änderungsbenachrichtigung über denselben Schalter, in `os-mcp` als Feld des `ToolContext` (gesetzt in
  `os-mcp/src/cli.rs:79` und in `os-app/src/mcp`). Erster Schritt: ein CLI-Test „`--save-report "Crawl Overview"` mit Schalter aus
  enthält keinen KI-Tab“ (rot erwartet); ist er grün, schrumpft das Paket auf die Issues-Wege. Größe M.
  (b) wie (a), aber nach 1.2 (N02); in 1.1 als bekannte Abweichung in den Release-Notizen. Dagegen: betrifft jede CLI-Crawl-Übersicht
  von 1.1, nicht nur App-geprüfte Dateien.
  (c) KI-Tabs in Exporten und MCP bei Schalter aus zulassen und E-2 b auf „Oberfläche der App“ einschränken – sichtbares Verhalten,
  Änderung einer Nutzerentscheidung → **Nutzer**.
- **Vorschlag: (a).** Gemeinsame Filterfunktion statt einer Stelle je Weg (V01 und S02b haben in der App bisher je Stelle nachgezogen).
  Reihenfolge: nach dem gemeinsamen Merge S02 + S02b; vor Q11; unabhängig von D02a (Filter über die Tab-Kennung, gilt für „AI Decisions“
  mit). Überschneidung nur mit der In-App-MCP-Anbindung (`os-app/src/mcp`, F01/N01 gemergt) und `os-cli/src/exec.rs` (D05/N01 gemergt).
- **Wer:** Orchestrator (Auslegung von E-2 b für Wege außerhalb der App); nur (c) braucht den Nutzer. **Paket:** neu M4-F02b
  (Vorschlag unten; nicht in `M4-packages.json` eingetragen).

### K4-90 Sechs Auslegungen aus der Abnahme S02 (Unklarheiten 2, 3, 6 – 9) — bestätigt 29.11.2026 (wie gebaut)
Am Code nachgesehen (`ai/s02b`); je eine Zeile Vorschlag, alle Orchestrator:
1. **Zeile bei `missing_h1`, `not_utf8`, `h1_not_first`** (U2): gebaut `missing_h1` Zeile 1, `not_utf8` Zeile des ersten ungültigen
   Bytes (Angabe des Byte-Versatzes im Detail), `h1_not_first` Zeile der ersten Überschrift vor der H1
   (`crates/os-analyze/src/ai_search/llms_txt.rs:238-249`, `:437-443`) – **bestätigen**.
2. **`<!doctype`/`<html` ohne Beachtung der Groß-/Kleinschreibung, nach führendem Leerraum** (U3): gebaut so (`llms_txt.rs:255-267`) –
   **bestätigen**.
3. **Schreibweise von `Matched Group`** (U6): Schreibweise des Katalogs (`crates/os-analyze/src/ai_search/robots.rs:153-170`, „Gruppe des
   Tokens (Schreibweise des Katalogs)“), unabhängig von der Schreibweise in der robots.txt – **bestätigen**.
4. **„MB“** (U7): gebaut als 2²⁰ Bytes (`llms_txt.rs:31`, `:33`, 50·2²⁰ und 10·2²⁰) – **bestätigen**, Anzeige bleibt „MB“.
5. **`Size` bei abgeschnittenem Lesen** (U8): gebaut als Größe der Datei (unbeschnittene Länge bzw. `Content-Length`, sonst die gelesenen
   Bytes; `crates/os-app/src/commands/ai_search.rs:392-396`, Doku `llms_txt.rs:451`) – **bestätigen**; die Größenwarnung richtet sich
   danach.
6. **„Datei-URL“ nach Weiterleitung** (U9): gebaut als URL am Ende der Kette (bis 5 Weiterleitungen, `ai_search.rs:420-440`); Spalte
   `File` und Auflösung relativer Links nutzen sie – **bestätigen**. Nicht geklärt (keine Fundstelle in der Spec, nicht vorgeschlagen):
   Weiterleitung auf einen anderen Origin (heute geprüft wie eine eigene Datei, robots.txt nur am Ausgangs-Origin).
- **Spec-Sammelnachtrag 08 AI-123** (Wortlaut, Vorschlag): „**Nachtrag 29.11.2026 (Klärung K4-90) – weitere Auslegungen:** (1) Zeilen:
  `missing_h1` steht an Zeile 1, `not_utf8` an der Zeile des ersten ungültigen Bytes, `h1_not_first` an der ersten Überschrift vor
  der H1. (2) `html_instead_of_markdown` erkennt `<!doctype` und `<html` ohne Beachtung der Groß-/Kleinschreibung nach führendem
  Leerraum. (3) „MB“ bedeutet 2²⁰ Bytes (10 MB = 10 485 760 Bytes, 50 MB = 52 428 800 Bytes). (4) `Size` ist die Größe der Datei laut
  Antwort, auch wenn nur bis 50 MB gelesen wurde; ohne Größenangabe die gelesenen Bytes. (5) Folgt die llms.txt einer Weiterleitung
  (höchstens fünf), ist die URL am Ende der Kette die Datei-URL: Sie steht in `File`, gegen sie werden relative Links aufgelöst.“ Und
  08 AI-121: „**Nachtrag 29.11.2026 (Klärung K4-90):** `Matched Group` nennt eine Token-Gruppe in der Schreibweise des Katalogs, auch
  wenn die robots.txt das Token anders schreibt.“
- **Paket:** keines (Bau entspricht); die Testagenten prüfen künftig wörtlich.

### K4-91 Abnahme S02, „nicht geprüft“: mehrere interne Hosts, Weiterleitung der llms.txt, Rate-Limit — entschieden 29.11.2026: Auflage über den Orchestrator an die S02b-Abnahme, Rest Q11
- **Befund:** `s02-tests.md:116-125`. Mehrere Hosts und Weiterleitung sind Kriterien bzw. Auslegungen von 1.1 (AI-123 „Für jeden internen
  Host“, „einmal je Host“; K4-90 (5)); das Rate-Limit ist laut Bericht ohne Zeitsteuerung nicht deterministisch messbar (der Bauer prüft
  grob ≥ 90 ms bei 10/s, `s02.md:42`).
- **Vorschlag:** Auflage an den laufenden Testagenten von S02b, falls er noch nicht abgegeben hat (zwei interne Hosts in einem Crawl,
  llms.txt mit 301 auf eine andere Datei des Origins); sonst in die `prompt_notes` von Q11. Rate-Limit: kein eigener Test in 1.1 (Kriterium
  „unter Beachtung … Rate-Limit“ über den Fetcher der Crawl-Konfiguration, dessen Rate-Limit 01 schon prüft). **Wer:** Orchestrator.

### K4-92 D01b U1: doppelte Felder in `inputs` — entschieden 29.11.2026: wie vorgeschlagen
- **Befund:** gebaut als Speicherfehler mit Feldangabe unter `/inputs` (`d01b-tests.md:75-77`, Test
  `duplicate_field_with_required_is_rejected_or_stays_required`). AI-030 regelt doppelte Felder nicht.
- **Vorschlag:** bestätigen. Nachtrag 08 AI-030: „**Nachtrag 29.11.2026 (Klärung K4-92):** Jedes Feld steht höchstens einmal in `inputs`,
  gleich ob als Name oder als Objekt; ein doppeltes Feld ist ein Speicherfehler mit Feldangabe (`/inputs/<i>`).“ Auflage D06: Der
  Fragen-Editor lässt ein Feld nur einmal wählen. **Wer:** Orchestrator.

### K4-93 D01b U2: `required: false` gegenüber fehlendem `required` — entschieden 29.11.2026: wie vorgeschlagen
- **Befund:** beides kein Pflichtfeld; die Lieferung schreibt `required: false` als bloßen Feldnamen zurück; `change_kind` vergleicht
  `inputs_json()` der gelesenen Definition (`ai/d01b:crates/os-ai/src/decisions/library/mod.rs`, Bericht `d01b.md:15`), ein Wechsel
  `false` ↔ fehlend ändert sie nicht.
- **Vorschlag:** Nachtrag 08 AI-030: „`required: false` ist gleichbedeutend mit einem fehlenden `required`; der Wechsel zwischen beiden ist
  keine Änderung von `inputs` (keine Versionserhöhung nach AI-031), geschrieben wird der bloße Feldname.“ **Wer:** Orchestrator.

### K4-94 D01b U3: Hinweis „Profileintrag nicht verwendet“ bei nicht aktiver oder ausgeschlossener Systemfrage — entschieden 29.11.2026: wie vorgeschlagen
- **Befund:** gebaut nur für Systemfragen, die im Lauf enthalten sind (nach `ai.active_questions` und `tasks`/`only`); Nachtrag 08 AI-031
  (29.11.2026) sagt „nur, wenn die Systemfrage im Lauf aktiv ist“, ohne `tasks`/`only` zu nennen.
- **Vorschlag:** Satz ergänzen: „Aktiv im Lauf heißt: in `ai.active_questions` und nicht durch die Auswahl des Laufs (`tasks`, `only`)
  ausgeschlossen.“ **Wer:** Orchestrator.

### K4-95 D01b U5: Sichtbarkeit des Hinweises in Warteschlange und CLI — entschieden 29.11.2026: (a)
- **Befund:** `notices` gibt es nach 08 AI-020 (d) für `ai.decisionsRun`; die Warteschlange während des Crawls schreibt den Hinweis nur als
  Diagnose (`int/d03-d01b:crates/os-ai/src/run/queue.rs:191`, eigene Art `RunNotice::ProfileEntryShadowed`); `os-cli` gibt keine
  `notices` aus (`git grep notices int/d03-d01b -- crates/os-cli/src` ohne Treffer).
- **Möglichkeiten:** (a) 1.1 so lassen: sichtbar beim manuell gestarteten Lauf (D02a) und an der Frage (D06); Warteschlange nur Diagnose;
  CLI ab 1.2 mit C01 (Zusammenfassung am Ende nach AI-022); (b) jetzt auch auf stderr der CLI (Warnung ohne Exit-Code-Folge) – braucht einen
  Besitzer für `os-cli/src/exec.rs` (D05/N01 gemergt).
- **Vorschlag: (a)**, Nachtrag 08 AI-031: „In Release 1.1 erscheint der Hinweis in den `notices` von „KI-Analyse starten“ und an der Frage;
  während des Crawls nur im Diagnoseprotokoll; auf der Kommandozeile ab Release 1.2 (AI-022).“ **Wer:** Orchestrator. **Paket:** Auflagen
  D02a (Anzeige der `notices` beim Lauf, schon in den `prompt_notes`) und D06 (an der Frage, schon dort); Merkposten C01.

### K4-96 D01b U6: `Title 1` bei leerem erstem Vorkommen — entschieden 29.11.2026: wie vorgeschlagen
- **Befund:** gebaut als erstes Vorkommen, auch wenn leer (dann `Skipped (empty input)` bei Pflichtfeld; kein Rückgriff auf `Title 2`);
  Lesart aus 02 ONPAGE-098 („die ersten zwei Vorkommen in Dokumentreihenfolge als eigene Spalten“, zwei leere Titel → Missing).
- **Vorschlag:** bestätigen; Nachtrag 08 AI-054 und AI-055 (je ein Satz): „`Title 1` (bzw. `Meta Description 1`) ist das erste Vorkommen in
  Dokumentreihenfolge, auch wenn es leer ist; ein zweites Vorkommen ersetzt es nicht.“ **Wer:** Orchestrator.

### Auflagen an die Folgepakete (aus den Abnahmen und S02b)
- **D06:** Hinweis „Profileintrag nicht verwendet“ (`RunNotice::ProfileEntryShadowed`, Wortlaut 08 AI-031) an der Frage anzeigen
  (`notices` von `ai.decisionsRun`, schon Auflage); Editor lässt ein Feld nur einmal wählen (K4-92); Pflichtfeld nur über Dateiform bzw.
  `is_required` (K4-86).
- **D02a:** Internal-Spalten über `access::INTERNAL_COLUMN_SQL` (Marken in `url_flags` für die Grundmenge von AI-121 ohne `in_tables`);
  Internal zeigt nur `in_tables = 1` – Abweichung nur bei „gecrawlt, nicht gespeichert“ (S02b Meldung 5); keine weitere Regel nötig.
  Zählwerte nach E20 (Stub-Tabs 2 → 1, M4-Stub-Filter 14 → 10). K4-89 gilt für „AI Decisions“ mit; D02a muss dafür nichts bauen,
  wenn M4-F02b über die Tab-Kennung filtert.
- **V01b, U03, U02, D02b:** keine neuen Auflagen aus diesen Berichten.
- **Q11:** K4-91, falls der Testagent von S02b es nicht übernimmt; K4-89 als Prüfpunkt („CLI-Crawl-Übersicht und MCP bei Schalter aus
  ohne KI-Tabs“).

### Paket M4-F02b (Entwurf; eingetragen 29.11.2026 mit den Abweichungen unter „Entschieden“)

```json
{
  "id": "M4-F02b",
  "kind": "package",
  "model": "opus",
  "wave": "6b",
  "size": "M",
  "runner": "local-mac+ci",
  "title": "Schalter „KI (Vorschau)“ in os-export, CLI, MCP und Vergleich: KI-Tabs und KI-Issues ausblenden",
  "spec_ids": [],
  "extra_spec_ids": ["UI-064", "OUT-203"],
  "depends_on": ["M4-F02", "M4-S02b"],
  "start_condition": "Nach dem gemeinsamen Merge S02 + S02b (Basis `main`)",
  "owns": [
    "crates/os-analyze/src/tabs/mod.rs (nur neue Funktion `without_ai`; K4-89)",
    "crates/os-export/src/pipeline.rs (nur Option „KI-Tabs ausblenden“ und ihre Anwendung; K4-89)",
    "crates/os-export/src/catalog/bulk_issues.rs (nur Tab-Liste; K4-89)",
    "crates/os-export/src/reports/mod.rs (nur Tab-Liste; K4-89)",
    "crates/os-export/src/compare.rs (nur `tabs_of`; K4-89)",
    "crates/os-analyze/src/compare/change/{auto,notification}.rs (nur Tab-Liste; K4-89)",
    "crates/os-cli/src/exec.rs (nur Weitergabe des Schalters an os-export; K4-89)",
    "crates/os-cli/src/run_task.rs (nur Tab-Liste der Zeitreihe und der Benachrichtigung; K4-89)",
    "crates/os-mcp/src/tool.rs (nur Feld des Schalters im `ToolContext`; K4-89)",
    "crates/os-mcp/src/cli.rs (nur Setzen des Feldes; K4-89)",
    "crates/os-mcp/src/tools/{list_issues,crawl_overview,query_urls,url_details}.rs (nur Tab-Liste; K4-89)",
    "crates/os-app/src/mcp/** (nur Setzen des Feldes im In-App-MCP; K4-89)",
    "crates/os-cli/tests/ai_preview_exports*.rs (neu)",
    "crates/os-mcp/tests/ai_preview_tools*.rs (neu)"
  ],
  "release": "1.1"
}
```

Welle 6b (nicht 6a), damit die P4-Prüfung keine Überschneidung mit D01b (`crates/*/tests/*.rs`) meldet und `depends_on` S02b (6a) zulässig
ist. Kriterien (Vorschlag für die `prompt_notes`): Schalter aus → `--save-report "Crawl Overview"`, `--bulk-export "Issues:All Issues"`,
CLI-Vergleich und MCP `list_issues`/`crawl_overview` ohne KI-Tabs und KI-Issues, auch auf einer Datei mit llms.txt-Marken; Schalter an →
unverändert; `// spec: UI-064 [M4]`, Plan E1 (E-2 b).

### Offen beim Nutzer (Stand 29.11.2026 abends)
- **K4-73** (Seitentyp im Standardprofil ohne strukturierte Daten): offen beim Nutzer; Empfehlung des Planers bleibt (b).
- **K4-80, AI-123-Teil** (llms.txt nur auf Knopfdruck oder nach jedem Crawl): offen beim Nutzer; Arbeitsannahme (b), gebaut in S02b;
  Empfehlung bleibt (b).
- **K4-54**: unverändert beim Nutzer. **K4-85**: dem Nutzer zum Widerspruch gemeldet, keine Antwort.
- **Wackler `e2e/beta/n04-live.spec.ts:17`:** Messung in das Projekt ohne parallele Last verlegen (Empfehlung: ja; Grenze 1.000 ms
  bleibt).
- **CI: macOS-Gesamtlimit der Rust-Tests in `ci.yml` 50 → 65 min** (Antrag des Orchestrators; Empfehlung des Planers: keine eigene,
  die Zeitgrenze ist ein Budget nach K2-63 und gehört zur Entscheidung des Nutzers).
